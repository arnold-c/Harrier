//! Calendar, day notes, seasons and events.

use chrono::{NaiveDate, Weekday};
use harrier_core::calendar::{DayNote, Event, Season};
use harrier_service::calendar::CalendarView;
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

fn week_start(state: &AppState) -> Weekday {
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

#[tauri::command(async)]
#[specta::specta]
pub fn get_calendar(
    state: State<'_, AppState>,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<CalendarView> {
    Ok(state.lib.calendar(from, to, week_start(&state))?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn upsert_day_note(state: State<'_, AppState>, note: DayNote) -> AppResult<()> {
    Ok(state.lib.upsert_day_note(&note)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn seasons_list(state: State<'_, AppState>) -> AppResult<Vec<Season>> {
    Ok(state.lib.seasons()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn seasons_upsert(state: State<'_, AppState>, season: Season) -> AppResult<Season> {
    Ok(state.lib.upsert_season(&season)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn seasons_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_season(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn events_list(
    state: State<'_, AppState>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<Event>> {
    Ok(state.lib.events(from, to)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn events_upsert(state: State<'_, AppState>, event: Event) -> AppResult<Event> {
    Ok(state.lib.upsert_event(&event)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn events_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_event(id)?)
}
