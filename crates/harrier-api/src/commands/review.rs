//! The auto-import's review list, its ignore list, and library copies of
//! files left in watched folders.

use harrier_core::ActivityId;
use harrier_service::ImportReport;
use harrier_service::auto_import::StagedActivity;
use harrier_service::jobs::Job;
use harrier_service::sources::CopyCleanup;
use harrier_store::imports::IgnoredFile;

use crate::{AppResult, Session};

commands! {
    /// Activities the auto-import read that wait for review, oldest first.
    fn staged_list(state: &Session) -> AppResult<Vec<StagedActivity>> {
        Ok(state.lib.staged()?)
    }

    /// Moves staged activities into the library and queues matching their
    /// segment efforts. Returns the job id.
    fn staged_accept(state: &Session, ids: Vec<ActivityId>) -> AppResult<u32> {
        state.lib.accept_staged(&ids)?;
        Ok(state.jobs.submit(Job::MatchSegments { activities: ids }) as u32)
    }

    /// Drops staged activities; with `forever`, the auto-import does not offer
    /// their files again.
    fn staged_skip(
        state: &Session,
        ids: Vec<ActivityId>,
        forever: bool,
    ) -> AppResult<()> {
        Ok(state.lib.skip_staged(&ids, forever)?)
    }

    /// Keeps activities offered to merge as activities of their own: staged
    /// ones go into the library, and a duplicate scan no longer pairs any two
    /// of them. Queues matching the segment efforts of those accepted and
    /// returns the job id.
    fn staged_keep_separate(state: &Session, ids: Vec<ActivityId>) -> AppResult<u32> {
        let accepted = state.lib.keep_separate(&ids)?;
        Ok(state.jobs.submit(Job::MatchSegments { activities: accepted }) as u32)
    }

    /// Queues a scan of the library for sessions recorded twice: close pairs
    /// are stacked onto the activity kept, others move to the review list.
    /// Returns the job id.
    fn duplicates_scan(state: &Session) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::ScanDuplicates) as u32)
    }

    /// Files the auto-import does not offer again, most recent first.
    fn ignored_files_list(state: &Session) -> AppResult<Vec<IgnoredFile>> {
        Ok(state.lib.ignored_files()?)
    }

    /// Lets the auto-import offer a file again.
    fn ignored_files_allow(state: &Session, file_hash: String) -> AppResult<()> {
        Ok(state.lib.unignore_file(&file_hash)?)
    }

    /// Takes a file off the ignore list and stages it for review at once,
    /// never folding it into a library activity.
    fn ignored_files_review(
        state: &Session,
        file_hash: String,
    ) -> AppResult<Vec<ImportReport>> {
        Ok(state.lib.review_ignored(&file_hash)?)
    }

    /// Library copies of original files that are also in a watched folder at
    /// their recorded path; with `remove`, deletes those copies.
    fn originals_redundant(state: &Session, remove: bool) -> AppResult<CopyCleanup> {
        Ok(state.lib.redundant_copies(remove)?)
    }
}
