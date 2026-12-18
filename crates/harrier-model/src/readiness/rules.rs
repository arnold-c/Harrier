//! Readiness override rules evaluated before the MILP optimiser.
//!
//! Readiness rules are not medical advice; symptoms always override the plan.

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::plan::DayReadinessOverride;
use crate::readiness::baselines::{ReadinessBand, ReadinessStatus};

/// Structured day-note health/life tag parsed from calendar day notes or events.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HealthTagKind {
    Illness,
    Injury { body_area: String },
    Travel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HealthTag {
    pub date: NaiveDate,
    pub tag: HealthTagKind,
    /// Set true when the tag is explicitly cleared on this date.
    #[serde(default)]
    pub cleared: bool,
}

/// Parses free-form day-note tag strings (e.g. `"illness"`, `"injury:knee"`, `"travel"`)
/// into structured `HealthTagKind`s.
pub fn parse_day_note_tag(raw: &str) -> Option<HealthTagKind> {
    let s = raw.trim().to_ascii_lowercase();
    if s == "illness" || s == "sick" || s == "fever" || s == "cold" || s == "flu" {
        return Some(HealthTagKind::Illness);
    }
    if s == "travel" || s == "holiday" || s == "vacation" {
        return Some(HealthTagKind::Travel);
    }
    if let Some(area) = s
        .strip_prefix("injury:")
        .or_else(|| s.strip_prefix("injury-"))
        .or_else(|| s.strip_prefix("sore:"))
    {
        let area = area.trim();
        if !area.is_empty() {
            return Some(HealthTagKind::Injury {
                body_area: area.to_string(),
            });
        }
    }
    if s == "injury" {
        return Some(HealthTagKind::Injury {
            body_area: "legs".to_string(),
        });
    }
    None
}

/// Evaluates readiness and health override rules for a planning horizon starting at
/// `horizon_start` (`horizon_days` days), using the latest `ReadinessStatus` and recent `HealthTag`s.
pub fn build_readiness_overrides(
    horizon_start: NaiveDate,
    horizon_days: usize,
    latest_status: Option<&ReadinessStatus>,
    health_tags: &[HealthTag],
) -> Vec<DayReadinessOverride> {
    let mut out = Vec::with_capacity(horizon_days);

    // Determine active illness state and most recent illness date before/on horizon_start.
    let mut sorted_tags = health_tags.to_vec();
    sorted_tags.sort_by_key(|t| t.date);

    let mut illness_active = false;
    let mut last_illness_date: Option<NaiveDate> = None;
    let mut active_injuries: Vec<String> = Vec::new();

    for t in &sorted_tags {
        if t.date > horizon_start {
            continue;
        }
        match &t.tag {
            HealthTagKind::Illness => {
                if t.cleared {
                    illness_active = false;
                } else {
                    illness_active = true;
                    last_illness_date = Some(t.date);
                }
            }
            HealthTagKind::Injury { body_area } => {
                if t.cleared {
                    active_injuries.retain(|a| a != body_area);
                } else if !active_injuries.contains(body_area) {
                    active_injuries.push(body_area.clone());
                }
            }
            HealthTagKind::Travel => {}
        }
    }

    // If an illness tag wasn't explicitly cleared and is older than 5 days with no new tag,
    // treat it as ended on `last_illness_date` so the 2-day easy ramp applies naturally;
    // if it's on horizon_start - 1 or horizon_start (today/yesterday), it remains active.
    if illness_active {
        if let Some(last) = last_illness_date {
            if (horizon_start - last).num_days() > 1 {
                illness_active = false;
            }
        }
    }

    for d in 0..horizon_days {
        let date = horizon_start + Duration::days(d as i64);
        let mut ov = DayReadinessOverride {
            date,
            ..Default::default()
        };

        // 1. Illness tag: rest until cleared, then 2 easy days before any hard session.
        let illness_today = health_tags
            .iter()
            .any(|t| t.date == date && !t.cleared && matches!(t.tag, HealthTagKind::Illness));
        if (d == 0 && illness_active) || illness_today {
            ov.force_rest = true;
            ov.block_tests = true;
            ov.reasons
                .push("Illness tag active: rest required (symptoms override the plan)".into());
        } else if let Some(last_ill) = last_illness_date {
            let days_since = (date - last_ill).num_days();
            if (1..=2).contains(&days_since) {
                ov.no_hard_sessions = true;
                ov.block_tests = true;
                ov.reasons.push(format!(
                    "Post-illness recovery (day {days_since} of 2): easy sessions only before hard work"
                ));
            }
        }

        // 2. Injury tags: block templates loading that body area until cleared.
        for area in &active_injuries {
            ov.blocked_body_areas.push(area.clone());
            ov.reasons.push(format!(
                "Injury tag ({area}): templates loading {area} blocked"
            ));
        }

        // 3. HRV + RHR readiness rules apply to tomorrow (d == 0) using latest morning reading.
        if d == 0 {
            if let Some(st) = latest_status {
                if st.active {
                    if st.band == ReadinessBand::Strained {
                        ov.easy_aerobic_or_rest_only = true;
                        ov.block_tests = true;
                        ov.reasons.push(format!(
                            "7-day HRV below normal range for {} days with resting HR elevated: easy aerobic or rest only, no test",
                            st.hrv_below_streak
                        ));
                    } else if st.band == ReadinessBand::Caution {
                        // A test only goes ahead when readiness is in the normal range.
                        ov.block_tests = true;
                        ov.reasons.push(
                            "Readiness outside normal range: test deferred to next allowed day"
                                .into(),
                        );
                    }
                }
            }
        }

        if ov.force_rest
            || ov.easy_aerobic_or_rest_only
            || ov.no_hard_sessions
            || ov.block_tests
            || !ov.blocked_body_areas.is_empty()
        {
            out.push(ov);
        }
    }

    out
}
