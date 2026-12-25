//! The library's athletes. Each client opens one, and a [`Library`] handle
//! is one athlete's view (see [`Library::for_athlete`]): their
//! activities, profile, plans and pages. The library opens on the athlete
//! used most recently.

use harrier_core::AthleteId;
use harrier_store::athletes;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// An athlete of the library, as they are listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AthleteName {
    pub id: AthleteId,
    pub name: String,
}

fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ServiceError::Invalid("an athlete needs a name".into()));
    }
    Ok(name)
}

impl Library {
    /// Every athlete, by name.
    pub fn athletes(&self) -> Result<Vec<AthleteName>> {
        Ok(athletes::list(&self.conn())?
            .into_iter()
            .map(|(id, name)| AthleteName { id, name })
            .collect())
    }

    /// Whether the library has the athlete `id`.
    pub fn has_athlete(&self, id: AthleteId) -> Result<bool> {
        Ok(athletes::exists(&self.conn(), id)?)
    }

    /// Adds an athlete, with the built-in pages.
    pub fn create_athlete(&self, name: &str) -> Result<AthleteName> {
        let name = checked_name(name)?;
        let id = athletes::create(&self.conn(), name)?;
        Ok(AthleteName {
            id,
            name: name.to_string(),
        })
    }

    pub fn rename_athlete(&self, id: AthleteId, name: &str) -> Result<()> {
        Ok(athletes::rename(&self.conn(), id, checked_name(name)?)?)
    }

    /// Removes an athlete and everything that is theirs, their Garmin
    /// Connect key included, but not the last one. Original files stay, as
    /// other athletes may share them.
    pub fn delete_athlete(&self, id: AthleteId) -> Result<()> {
        let others: Vec<AthleteId> = athletes::list(&self.conn())?
            .into_iter()
            .map(|(a, _)| a)
            .filter(|a| *a != id)
            .collect();
        let Some(&heir) = others.first() else {
            return Err(ServiceError::Invalid(
                "the library's only athlete cannot be removed".into(),
            ));
        };
        // A key file that cannot be deleted is left; the athlete goes.
        let _ = self.for_athlete(id).delete_garmin_key();
        athletes::delete(&self.conn(), id)?;
        // Built-in pages are kept under one athlete for all of them; they
        // went if it was this one.
        self.for_athlete(heir).seed_builtin_pages()
    }

    /// Records this handle's athlete as the one used most recently.
    pub fn mark_athlete_used(&self) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        Ok(athletes::touch(&self.conn(), self.athlete(), now)?)
    }

    /// The athlete used most recently.
    pub fn most_recent_athlete(&self) -> Result<AthleteId> {
        athletes::most_recent(&self.conn())?
            .ok_or_else(|| ServiceError::Invalid("the library has no athletes".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_store::DEFAULT_ATHLETE;

    #[test]
    fn athletes_are_added_renamed_and_removed_but_never_the_last() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let sam = lib.create_athlete("  Sam ").unwrap();
        assert_eq!(sam.name, "Sam");
        assert!(lib.create_athlete(" ").is_err());
        lib.rename_athlete(DEFAULT_ATHLETE, "Alex").unwrap();
        let names: Vec<String> = lib
            .athletes()
            .unwrap()
            .into_iter()
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["Alex", "Sam"]);

        lib.for_athlete(sam.id).mark_athlete_used().unwrap();
        assert_eq!(lib.most_recent_athlete().unwrap(), sam.id);
        drop(lib);
        let lib = Library::open(dir.path()).unwrap();
        assert_eq!(lib.athlete(), sam.id, "opens on the athlete used last");

        lib.delete_athlete(DEFAULT_ATHLETE).unwrap();
        assert!(!lib.has_athlete(DEFAULT_ATHLETE).unwrap());
        assert!(
            !lib.pages("activities").unwrap().is_empty(),
            "the built-in pages stay"
        );
        assert!(lib.delete_athlete(sam.id).is_err());
    }

    #[test]
    fn integrations_are_each_athletes_own_and_other_settings_shared() {
        let dir = tempfile::tempdir().unwrap();
        let me = Library::open(dir.path()).unwrap();
        let sam = me.for_athlete(me.create_athlete("Sam").unwrap().id);
        let feed = crate::ics::CalendarFeed {
            enabled: true,
            ..Default::default()
        };
        sam.set_calendar_feed(&feed).unwrap();
        assert!(sam.calendar_feed().unwrap().enabled);
        assert!(!me.calendar_feed().unwrap().enabled);
        let (mine, theirs) = (me.calendar_feed_path(&feed), sam.calendar_feed_path(&feed));
        assert_ne!(mine, theirs);
        assert!(theirs.is_file(), "written on saving");

        me.set_setting("week_start", &"sun".into()).unwrap();
        assert_eq!(
            sam.setting("week_start").unwrap(),
            Some(serde_json::Value::from("sun"))
        );
    }
}
