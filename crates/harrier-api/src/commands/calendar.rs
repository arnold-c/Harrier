//! Calendar, day notes, seasons and events.

use chrono::{NaiveDate, Weekday};
use harrier_core::calendar::{DayNote, Event, Season};
use harrier_service::calendar::CalendarView;

use crate::{AppResult, Host};

fn week_start(state: &Host) -> Weekday {
    match state
        .lib
        .setting("week_start")
        .ok()
        .flatten()
        .and_then(|v| v.as_str().map(str::to_string))
        .as_deref()
    {
        Some("sun") => Weekday::Sun,
        Some("sat") => Weekday::Sat,
        _ => Weekday::Mon,
    }
}

commands! {
    fn get_calendar(
        state: &Host,
        from: NaiveDate,
        to: NaiveDate,
    ) -> AppResult<CalendarView> {
        Ok(state.lib.calendar(from, to, week_start(state))?)
    }

    fn upsert_day_note(state: &Host, note: DayNote) -> AppResult<()> {
        Ok(state.lib.upsert_day_note(&note)?)
    }

    fn seasons_list(state: &Host) -> AppResult<Vec<Season>> {
        Ok(state.lib.seasons()?)
    }

    fn seasons_upsert(state: &Host, season: Season) -> AppResult<Season> {
        Ok(state.lib.upsert_season(&season)?)
    }

    fn seasons_delete(state: &Host, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_season(id)?)
    }

    fn events_list(
        state: &Host,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> AppResult<Vec<Event>> {
        Ok(state.lib.events(from, to)?)
    }

    fn events_upsert(state: &Host, event: Event) -> AppResult<Event> {
        Ok(state.lib.upsert_event(&event)?)
    }

    fn events_delete(state: &Host, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_event(id)?)
    }
}
