//! Undoing merges. A committed merge keeps the activities it was built
//! from hidden (unless set otherwise): undoing it puts them back where
//! they were, in the library or the review list, and deletes the merged
//! activity. Deleting a merged activity deletes its hidden parts too, or
//! with `merge_delete_parts` off, puts them back.

use harrier_core::{Activity, ActivityId};
use harrier_store::activities;
use harrier_store::imports::IgnoreReason;
use harrier_store::merges;

use crate::{Library, Result, ServiceError};

/// Whether deleting a merged activity deletes the activities hidden for
/// it (the default) rather than putting them back.
pub const MERGE_DELETE_PARTS_SETTING: &str = "merge_delete_parts";

impl Library {
    /// The activities merged into `id` and kept hidden, in plan order.
    pub fn merged_from(&self, id: ActivityId) -> Result<Vec<Activity>> {
        let parts = merges::parts(&self.conn(), id)?;
        parts.iter().map(|p| self.activity(p.part)).collect()
    }

    /// The merged activity `id` is kept hidden for, if it is.
    pub fn merged_into(&self, id: ActivityId) -> Result<Option<ActivityId>> {
        Ok(merges::merged_into(&self.conn(), id)?)
    }

    /// Undoes the merge that made `id`: the activities it was built from
    /// go back where they were, and `id` is deleted. Returns them.
    pub fn undo_merge(&self, id: ActivityId) -> Result<Vec<ActivityId>> {
        let restored = self.restore_merged_parts(id)?;
        if restored.is_empty() {
            return Err(ServiceError::Invalid(format!(
                "activity {id} keeps no merged activities to put back"
            )));
        }
        self.regrouping(&[id], || Ok(activities::delete(&self.conn(), id)?))?;
        Ok(restored)
    }

    /// Puts the activities hidden for merge `id` back where they were, and
    /// forgets them as its parts. Returns them.
    fn restore_merged_parts(&self, id: ActivityId) -> Result<Vec<ActivityId>> {
        let conn = self.conn();
        let parts = merges::parts(&conn, id)?;
        for p in &parts {
            activities::set_stage(&conn, p.part, p.prior)?;
        }
        merges::forget_parts(&conn, id)?;
        Ok(parts.iter().map(|p| p.part).collect())
    }

    /// Deletes the activities hidden for merge `id`, and theirs if they
    /// are merges too; their files are not offered again.
    fn delete_merged_parts(&self, id: ActivityId) -> Result<()> {
        let parts = merges::parts(&self.conn(), id)?;
        for p in parts {
            self.delete_merged_parts(p.part)?;
            self.ignore_file_of(p.part, IgnoreReason::Merged)?;
            activities::delete(&self.conn(), p.part)?;
        }
        Ok(())
    }

    /// Before a merged activity is deleted: deletes the activities hidden
    /// for it, or as set, puts them back.
    pub(crate) fn release_merged_parts(&self, id: ActivityId) -> Result<()> {
        let delete = self
            .setting(MERGE_DELETE_PARTS_SETTING)?
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        if delete {
            self.delete_merged_parts(id)
        } else {
            self.restore_merged_parts(id).map(drop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::insert;
    use crate::merge::{MergeMode, MergeSources};
    use crate::{DuplicatePolicy, ImportOutcome};
    use harrier_store::activities::Stage;

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";
    const SKI: &str = "20250102-112940-activity_17896212725.fit";

    /// A library with the ride in the library and the ski waiting for review.
    fn library() -> (tempfile::TempDir, Library, ActivityId, ActivityId) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let path = |f: &str| harrier_fixtures::path("activities").join(f);
        let ImportOutcome::Imported { id: ride } =
            lib.import_file(&path(RIDE), DuplicatePolicy::Ask)[0].outcome
        else {
            panic!("ride not imported")
        };
        let bytes = std::fs::read(path(SKI)).unwrap();
        let n = lib.read_bytes(&bytes, None).unwrap().activities.remove(0);
        let ski = insert(&mut lib.conn(), &n, Stage::Review).unwrap();
        (dir, lib, ride, ski)
    }

    fn merge(lib: &Library, ids: &[ActivityId]) -> ActivityId {
        let setup = lib.suggest_merge(MergeMode::Join, ids).unwrap();
        let preview = lib.preview_merge(&setup.plan, None).unwrap();
        lib.commit_merge(preview, ids, MergeSources::Hide).unwrap();
        preview
    }

    fn listed(lib: &Library) -> Vec<ActivityId> {
        let list = lib.list_activities(&Default::default()).unwrap();
        list.iter().map(|a| a.id).collect()
    }

    #[test]
    fn a_merge_hides_its_parts_until_undone() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, ride, ski) = library();
        let merged = merge(&lib, &[ski, ride]);

        // Only the merged activity shows; the parts wait, hidden, in order.
        assert_eq!(listed(&lib), vec![merged]);
        assert!(lib.staged().unwrap().is_empty());
        let parts: Vec<ActivityId> = lib
            .merged_from(merged)
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(parts, vec![ski, ride]);
        assert_eq!(lib.merged_into(ride).unwrap(), Some(merged));
        assert!(merges::plan(&lib.conn(), merged).unwrap().is_some());
        assert!(lib.delete_activity(ride).is_err(), "hidden until undone");
        assert!(lib.suggest_merge(MergeMode::Join, &[ride, merged]).is_err());

        // Undoing puts the ride back in the library and the ski in review.
        let mut restored = lib.undo_merge(merged).unwrap();
        restored.sort_unstable();
        let mut expected = vec![ride, ski];
        expected.sort_unstable();
        assert_eq!(restored, expected);
        assert_eq!(listed(&lib), vec![ride]);
        assert_eq!(lib.staged().unwrap()[0].activity.id, ski);
        assert!(lib.activity(merged).is_err());
        assert!(lib.ignored_files().unwrap().is_empty());
        assert!(lib.undo_merge(ride).is_err(), "not a merge");
    }

    #[test]
    fn deleting_a_merge_takes_its_parts_along_unless_set_otherwise() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, ride, ski) = library();
        let merged = merge(&lib, &[ski, ride]);
        lib.delete_activity(merged).unwrap();
        assert!(listed(&lib).is_empty());
        assert!(lib.activity(ride).is_err() && lib.activity(ski).is_err());
        // Their files are not offered again; the merge had none.
        let ignored = lib.ignored_files().unwrap();
        assert_eq!(ignored.len(), 2);
        assert!(ignored.iter().all(|f| f.reason == IgnoreReason::Merged));

        let (_dir, lib, ride, ski) = library();
        lib.set_setting(MERGE_DELETE_PARTS_SETTING, &false.into())
            .unwrap();
        let merged = merge(&lib, &[ski, ride]);
        lib.delete_activity(merged).unwrap();
        assert_eq!(listed(&lib), vec![ride]);
        assert_eq!(lib.staged().unwrap()[0].activity.id, ski);
    }
}
