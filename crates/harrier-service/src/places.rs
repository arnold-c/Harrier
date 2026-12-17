//! Place names for activities, looked up offline from their GPS tracks (see
//! [`harrier_geo::place`]) so the activity list can be searched by place.

use harrier_core::{Channel, Streams};
use harrier_store::activities;

use crate::{Library, Result};

/// The places a track passes, where it starts first; empty without GPS.
pub fn route_places(streams: &Streams) -> Vec<String> {
    match (streams.get(Channel::Lat), streams.get(Channel::Lon)) {
        (Some(lat), Some(lon)) => harrier_geo::places_along(lat, lon),
        _ => Vec::new(),
    }
}

impl Library {
    /// Looks up the places of activities stored before places were recorded.
    /// Returns how many were looked up.
    pub fn place_unplaced(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<usize> {
        let ids = activities::unplaced(&self.conn(), self.athlete())?;
        for (i, id) in ids.iter().enumerate() {
            let places = route_places(&self.streams(*id, &[Channel::Lat, Channel::Lon])?);
            activities::set_places(&self.conn(), *id, &places)?;
            progress(i + 1, ids.len());
        }
        Ok(ids.len())
    }

    /// The workout codes in use, the most used first.
    pub fn workout_codes(&self) -> Result<Vec<String>> {
        Ok(activities::workout_codes(&self.conn(), self.athlete())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};

    #[test]
    fn imports_record_places_and_old_activities_get_them() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files/activities");
        let ids: Vec<i64> = crate::import::collect_files(&[fixtures])
            .unwrap()
            .iter()
            .flat_map(|f| lib.import_file(f, DuplicatePolicy::Ask))
            .filter_map(|r| match r.outcome {
                ImportOutcome::Imported { id } => Some(id),
                _ => None,
            })
            .collect();
        let placed: Vec<Vec<String>> = ids
            .iter()
            .map(|id| lib.activity(*id).unwrap().fields.places)
            .collect();
        assert!(placed.iter().any(|p| !p.is_empty()), "{placed:?}");

        // As if stored before places were recorded.
        lib.conn()
            .execute("UPDATE activity SET places_json = NULL", [])
            .unwrap();
        let mut seen = 0;
        assert_eq!(lib.place_unplaced(&mut |d, _| seen = d).unwrap(), ids.len());
        assert_eq!(seen, ids.len());
        let again: Vec<Vec<String>> = ids
            .iter()
            .map(|id| lib.activity(*id).unwrap().fields.places)
            .collect();
        assert_eq!(again, placed);
        assert_eq!(lib.place_unplaced(&mut |_, _| ()).unwrap(), 0);
    }
}
