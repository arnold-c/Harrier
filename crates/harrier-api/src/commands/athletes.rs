//! The library's athletes, and the one a client has open. A client sends
//! its athlete with every command (see `ATHLETE_HEADER`); these list,
//! add, rename and remove athletes and open one.

use harrier_core::AthleteId;
use harrier_service::athletes::AthleteName;

use crate::{AppResult, Session};

commands! {
    /// Every athlete, by name.
    fn athletes_list(state: &Session) -> AppResult<Vec<AthleteName>> {
        Ok(state.lib.athletes()?)
    }

    /// Opens the session's athlete (the athlete used most recently when the
    /// client sends none): records them as used most recently, so the
    /// library opens on them next, and does their start-up work if it is
    /// not done. Returns them.
    fn athletes_open(state: &Session) -> AppResult<AthleteName> {
        state.lib.mark_athlete_used()?;
        state.start_up();
        Ok(AthleteName {
            id: state.lib.athlete(),
            name: state.lib.athlete_settings()?.name,
        })
    }

    /// Adds an athlete. Returns them.
    fn athletes_create(state: &Session, name: String) -> AppResult<AthleteName> {
        let athlete = state.lib.create_athlete(&name)?;
        crate::Session::new(state.host(), athlete.id).start_integrations();
        Ok(athlete)
    }

    fn athletes_rename(state: &Session, id: AthleteId, name: String) -> AppResult<()> {
        Ok(state.lib.rename_athlete(id, &name)?)
    }

    /// Removes an athlete and everything that is theirs, but not the last.
    fn athletes_delete(state: &Session, id: AthleteId) -> AppResult<()> {
        state.lib.delete_athlete(id)?;
        state.host().forget_athlete(id);
        Ok(())
    }

    /// Re-reads files older readers read and computes stale metrics for
    /// every athlete, not just the open one. Returns how many jobs were
    /// queued.
    fn recompute_every_athlete(state: &Session) -> AppResult<u32> {
        Ok(state.recompute_every_athlete()?.len() as u32)
    }
}
