//! Metric catalogue, custom metrics, exercises and the chart data path.

use harrier_core::ActivityId;
use harrier_core::strength::Exercise;
use harrier_metrics::MetricInfo;
use harrier_metrics::custom::{CustomMetricDef, Diagnostics};
use harrier_query::{RequestEnvelope, ResultEnvelope};
use harrier_service::jobs::Job;

use crate::{AppResult, Session};

commands! {
    fn metric_infos(state: &Session) -> AppResult<Vec<MetricInfo>> {
        Ok(state.lib.metric_infos())
    }

    fn custom_metrics_list(state: &Session) -> AppResult<Vec<CustomMetricDef>> {
        Ok(state.lib.custom_metrics()?)
    }

    fn custom_metrics_validate(
        state: &Session,
        metric: CustomMetricDef,
        sample: Option<ActivityId>,
    ) -> AppResult<Diagnostics> {
        Ok(state.lib.validate_custom_metric(&metric, sample)?)
    }

    fn custom_metrics_save(
        state: &Session,
        metric: CustomMetricDef,
    ) -> AppResult<CustomMetricDef> {
        let m = state.lib.save_custom_metric(&metric)?;
        state.jobs.submit(Job::Recompute);
        Ok(m)
    }

    fn custom_metrics_delete(state: &Session, key: String) -> AppResult<()> {
        state.lib.delete_custom_metric(&key)?;
        state.jobs.submit(Job::Recompute);
        Ok(())
    }

    fn exercises_list(state: &Session) -> AppResult<Vec<Exercise>> {
        Ok(state.lib.exercises()?)
    }

    fn exercises_upsert(state: &Session, exercise: Exercise) -> AppResult<Exercise> {
        Ok(state.lib.upsert_exercise(&exercise)?)
    }

    /// Resolves chart data requests as JSON.
    fn resolve_requests(
        state: &Session,
        requests: Vec<RequestEnvelope>,
    ) -> AppResult<Vec<ResultEnvelope>> {
        Ok(harrier_query::resolve_all(&state.lib, &requests))
    }
}
