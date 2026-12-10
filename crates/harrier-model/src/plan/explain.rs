//! Structured explanation builder for planned days.

use harrier_core::Sport;

use crate::library::SessionTemplate;
use crate::plan::problem::PreparedProblem;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Stored explanation for why a specific day received its template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DayExplanation {
    pub applied_rules: Vec<String>,
    pub binding_constraint: Option<String>,
    pub summary: String,
}

/// Generates deterministic, constraint-grounded explanations for every day of a plan.
pub fn explain_plan(
    templates: &[SessionTemplate],
    prep: &PreparedProblem,
    chosen: &[(usize, usize)],
) -> Vec<DayExplanation> {
    let n_days = chosen.len();
    let mut out = Vec::with_capacity(n_days);

    // Pre-identify test days and aerobic key days for lookahead freshness explanations.
    let mut aerobic_freshness_targets: Vec<(usize, &str)> = Vec::new();
    let mut upper_freshness_targets: Vec<(usize, &str)> = Vec::new();
    for (d, &(s0, s1)) in chosen.iter().enumerate() {
        for s in [s0, s1] {
            let t = &templates[s];
            if matches!(t.sport, Some(Sport::Bike | Sport::Run)) && t.is_hard_or_test() {
                aerobic_freshness_targets.push((d, t.name.as_str()));
            }
            if t.is_test() && t.tags.upper_body.is_high() {
                upper_freshness_targets.push((d, t.name.as_str()));
            }
        }
    }

    for d in 0..n_days {
        let (s0, s1) = chosen[d];
        let tpl = &templates[s0];
        let avail = &prep.day_avail[d];
        let ready = &prep.day_readiness[d];
        let mut applied_rules = Vec::new();
        let mut binding: Option<String> = None;

        if prep.fixed_template_idx[d].is_some() {
            applied_rules.push("Manually pinned template".into());
            binding = Some("User swapped/fixed this day".into());
        } else if !avail.available {
            applied_rules.push("Unavailable day".into());
            binding = Some("Availability constraint: unavailable".into());
        } else if ready.force_rest {
            applied_rules.push("Illness override: rest required".into());
            for r in &ready.reasons {
                applied_rules.push(r.clone());
            }
            binding = Some(
                ready
                    .reasons
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Illness override: rest".into()),
            );
        } else {
            if let Some(ps) = avail.pinned_sport {
                applied_rules.push(format!("Pinned sport: {}", ps.as_str()));
                if binding.is_none() {
                    binding = Some(format!("Day pinned to {}", ps.as_str()));
                }
            } else {
                applied_rules.push("Free sport choice".into());
            }

            if ready.easy_aerobic_or_rest_only {
                applied_rules.push("Readiness override: easy aerobic or rest only".into());
                for r in &ready.reasons {
                    applied_rules.push(r.clone());
                }
                binding = Some(
                    ready
                        .reasons
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Readiness override: low HRV / elevated RHR".into()),
                );
            } else if ready.no_hard_sessions {
                applied_rules.push("Post-illness ramp: no hard sessions".into());
                for r in &ready.reasons {
                    applied_rules.push(r.clone());
                }
                binding = Some("Post-illness easy recovery ramp".into());
            } else if ready.block_tests {
                applied_rules.push("Tests deferred: readiness outside normal range".into());
            } else {
                applied_rules.push("Readiness normal".into());
            }

            if !ready.blocked_body_areas.is_empty() {
                let areas = ready.blocked_body_areas.join(", ");
                applied_rules.push(format!("Injury block: {areas}"));
                if binding.is_none() {
                    binding = Some(format!("Injury override blocking {areas}"));
                }
            }

            if let Some(cap) = &tpl.test_of {
                let due = prep.due_tests.iter().find(|dt| &dt.capacity == cap);
                if due.is_some_and(|dt| dt.triggered_by_sd) {
                    applied_rules.push(format!("Test triggered early by uncertainty on {cap}"));
                    binding = Some(format!("Uncertainty threshold exceeded for {cap}"));
                } else {
                    applied_rules.push(format!("Scheduled test due for {cap}"));
                    binding = Some(format!("Test due for {cap}"));
                }
            }

            // Check if freshness before an upcoming test/key blocked high leg or upper load today.
            for &(target_d, target_name) in &aerobic_freshness_targets {
                if target_d > d && target_d - d <= 2 {
                    let target_wd = prep.dates[target_d].format("%a");
                    let rule = format!(
                        "48h leg freshness rule before {target_name} on {target_wd}"
                    );
                    applied_rules.push(rule.clone());
                    if !tpl.tags.legs.is_high() {
                        binding = Some(format!(
                            "High leg load blocked: {target_name} on {target_wd} (freshness rule)"
                        ));
                    }
                }
            }

            for &(target_d, target_name) in &upper_freshness_targets {
                if target_d > d && target_d - d <= 2 {
                    let target_wd = prep.dates[target_d].format("%a");
                    let rule = format!(
                        "48h upper-body freshness rule before {target_name} on {target_wd}"
                    );
                    applied_rules.push(rule);
                    if !tpl.tags.upper_body.is_high() {
                        binding = Some(format!(
                            "High upper-body load blocked: {target_name} on {target_wd} (freshness rule)"
                        ));
                    }
                }
            }

            // Muscle recovery after previous day's high load.
            let prev_high_legs = if d == 0 {
                prep.prior_high_legs[1]
            } else {
                templates[chosen[d - 1].0].tags.legs.is_high()
                    || templates[chosen[d - 1].1].tags.legs.is_high()
            };
            if prev_high_legs && !tpl.tags.legs.is_high() {
                applied_rules.push("48h leg muscle recovery after yesterday's high leg load".into());
                if binding.is_none() {
                    binding = Some("Leg recovery rule (<48h since high leg load)".into());
                }
            }

            if avail.preferred_long_day && tpl.length_min >= 90 {
                applied_rules.push("Preferred long-session day".into());
            }

            if s1 != prep.rest_idx {
                applied_rules.push(format!(
                    "Double session: secondary {}",
                    templates[s1].name
                ));
            }
        }

        let summary = match &binding {
            Some(b) => format!("{}: {b}", tpl.name),
            None => format!("{}: chosen by optimiser within availability and load rules", tpl.name),
        };

        out.push(DayExplanation {
            applied_rules,
            binding_constraint: binding,
            summary,
        });
    }

    out
}
