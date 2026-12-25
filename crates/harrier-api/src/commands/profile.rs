//! Athlete settings, body metrics, thresholds, zones and CP fitting.

use std::path::PathBuf;

use chrono::NaiveDate;
use harrier_core::{Athlete, BodyMetric, Sport, Threshold, ZoneSet};
use harrier_import::body_csv::BodyCsvMapping;
use harrier_metrics::cp::Effort;
use harrier_metrics::zones::ZoneTemplate;
use harrier_service::body_csv::{BodyCsvPreview, BodyCsvResult};
use harrier_service::jobs::Job;
use harrier_service::load::{CpFitRequest, SavedCpFit};

use crate::{AppResult, Session};

/// Profile edits mark metrics stale; recompute in the background.
fn recompute(state: &Session) {
    state.jobs.submit(Job::Recompute);
}

commands! {
    fn athlete_get(state: &Session) -> AppResult<Athlete> {
        Ok(state.lib.athlete_settings()?)
    }

    fn athlete_update(state: &Session, athlete: Athlete) -> AppResult<Athlete> {
        let a = state.lib.update_athlete_settings(&athlete)?;
        recompute(state);
        Ok(a)
    }

    fn body_metrics_list(
        state: &Session,
        kinds: Vec<String>,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> AppResult<Vec<BodyMetric>> {
        Ok(state.lib.body_metrics(&kinds, from, to)?)
    }

    fn body_metrics_upsert(
        state: &Session,
        metric: BodyMetric,
    ) -> AppResult<BodyMetric> {
        let m = state.lib.upsert_body_metric(&metric)?;
        recompute(state);
        Ok(m)
    }

    fn body_metrics_delete(state: &Session, id: i64) -> AppResult<()> {
        state.lib.delete_body_metric(id)?;
        recompute(state);
        Ok(())
    }

    fn body_csv_preview(state: &Session, path: PathBuf) -> AppResult<BodyCsvPreview> {
        Ok(state.lib.body_csv_preview(&path)?)
    }

    fn body_csv_import(
        state: &Session,
        path: PathBuf,
        mapping: BodyCsvMapping,
        overwrite: bool,
    ) -> AppResult<BodyCsvResult> {
        let r = state.lib.body_csv_import(&path, &mapping, overwrite)?;
        recompute(state);
        Ok(r)
    }

    fn thresholds_list(state: &Session) -> AppResult<Vec<Threshold>> {
        Ok(state.lib.thresholds()?)
    }

    fn thresholds_upsert(state: &Session, threshold: Threshold) -> AppResult<Threshold> {
        let t = state.lib.upsert_threshold(&threshold)?;
        recompute(state);
        Ok(t)
    }

    fn thresholds_delete(state: &Session, id: i64) -> AppResult<()> {
        state.lib.delete_threshold(id)?;
        recompute(state);
        Ok(())
    }

    fn zone_sets_list(state: &Session) -> AppResult<Vec<ZoneSet>> {
        Ok(state.lib.zone_sets()?)
    }

    fn zone_sets_upsert(state: &Session, zone_set: ZoneSet) -> AppResult<ZoneSet> {
        let z = state.lib.upsert_zone_set(&zone_set)?;
        recompute(state);
        Ok(z)
    }

    fn zone_sets_delete(state: &Session, id: i64) -> AppResult<()> {
        state.lib.delete_zone_set(id)?;
        recompute(state);
        Ok(())
    }

    fn zone_templates(state: &Session) -> AppResult<Vec<ZoneTemplate>> {
        Ok(state.lib.zone_templates())
    }

    fn zone_sets_propose(
        state: &Session,
        template: String,
        fit: Option<i64>,
        valid_from: NaiveDate,
    ) -> AppResult<ZoneSet> {
        Ok(state.lib.propose_zones(&template, fit, valid_from)?)
    }

    fn cp_efforts(state: &Session, request: CpFitRequest) -> AppResult<Vec<Effort>> {
        Ok(state.lib.cp_efforts(&request)?)
    }

    fn fit_cp(state: &Session, request: CpFitRequest) -> AppResult<SavedCpFit> {
        Ok(state.lib.fit_cp(&request)?)
    }

    fn cp_fits(state: &Session, sport: Option<Sport>) -> AppResult<Vec<SavedCpFit>> {
        Ok(state.lib.cp_fits(sport)?)
    }

    /// Deletes a saved fit; thresholds saved from it are kept.
    fn cp_fits_delete(state: &Session, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_cp_fit(id)?)
    }

    /// Promotes a cached draft fit so it stays in "Previous fits".
    fn cp_save_fit(state: &Session, fit: i64) -> AppResult<()> {
        Ok(state.lib.save_cp_fit(fit)?)
    }

    fn cp_save_thresholds(
        state: &Session,
        fit: i64,
        valid_from: Option<NaiveDate>,
    ) -> AppResult<Vec<Threshold>> {
        let t = state.lib.save_cp_thresholds(fit, valid_from)?;
        recompute(state);
        Ok(t)
    }
}
