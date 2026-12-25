//! The host as one client sees it: the athlete it has open. Commands run
//! in a session, so `state.lib` and `state.jobs` are that athlete's while
//! everything else (watchers, backups, the feed server) is the host's.

use std::ops::Deref;
use std::sync::Arc;

use harrier_core::AthleteId;
use harrier_service::Library;
use harrier_service::jobs::AthleteJobs;
use specta::Types;
use specta::datatype::DataType;
use specta::function::FunctionArg;

use crate::Host;

pub struct Session<'a> {
    host: &'a Host,
    /// The athlete's view of the library.
    pub lib: Arc<Library>,
    /// The job queue, queueing for the athlete.
    pub jobs: AthleteJobs,
}

impl<'a> Session<'a> {
    pub(crate) fn new(host: &'a Host, athlete: AthleteId) -> Self {
        Self {
            host,
            lib: Arc::new(host.lib.for_athlete(athlete)),
            jobs: host.jobs.for_athlete(athlete),
        }
    }

    /// The host the session is of.
    pub fn host(&self) -> &'a Host {
        self.host
    }
}

impl Deref for Session<'_> {
    type Target = Host;

    fn deref(&self) -> &Host {
        self.host
    }
}

/// Commands take the session first; it is not one of their arguments in
/// the typed bindings.
impl FunctionArg for &Session<'_> {
    fn to_datatype(_: &mut Types) -> Option<DataType> {
        None
    }
}
