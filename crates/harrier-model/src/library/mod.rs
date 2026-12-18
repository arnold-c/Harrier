//! Session template library, load-level tags, and threshold-to-load conversion.

use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Qualitative load level tagged on each template per physiological system.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum LoadLevel {
    None,
    Low,
    Medium,
    High,
}

impl LoadLevel {
    pub fn is_high(self) -> bool {
        matches!(self, LoadLevel::High)
    }

    pub fn numeric(self, levels: &TagLevels) -> f64 {
        match self {
            LoadLevel::None => levels.none,
            LoadLevel::Low => levels.low,
            LoadLevel::Medium => levels.medium,
            LoadLevel::High => levels.high,
        }
    }
}

/// Numeric mapping for qualitative tag levels, configurable in settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct TagLevels {
    pub none: f64,
    pub low: f64,
    pub medium: f64,
    pub high: f64,
}

impl Default for TagLevels {
    fn default() -> Self {
        Self {
            none: 0.0,
            low: 0.35,
            medium: 0.70,
            high: 1.0,
        }
    }
}

/// System-level load tags attached to a session template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SystemTags {
    pub aerobic: LoadLevel,
    pub legs: LoadLevel,
    pub upper_body: LoadLevel,
    /// Anatomical areas meaningfully loaded by this template (used by injury overrides).
    #[serde(default)]
    pub body_areas: Vec<String>,
}

/// Six-channel daily or session load vector.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct LoadVector {
    /// Power capped at CP (or HR TRIMP), scaled so 1 h at CP = 100.
    pub aerobic: f64,
    /// Severe-domain work above CP allocated to W′.
    pub glycolytic: f64,
    /// Supramaximal share of power above CP allocated to Pmax.
    pub neuromuscular: f64,
    /// Leg strength volume weighted by RPE/RIR.
    pub leg_strength: f64,
    /// Upper-body strength volume weighted by RPE/RIR.
    pub upper_strength: f64,
    /// Internal load (session-RPE / HR), used for fatigue observations.
    pub internal: f64,
}

impl LoadVector {
    pub fn zero() -> Self {
        Self::default()
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            aerobic: self.aerobic + other.aerobic,
            glycolytic: self.glycolytic + other.glycolytic,
            neuromuscular: self.neuromuscular + other.neuromuscular,
            leg_strength: self.leg_strength + other.leg_strength,
            upper_strength: self.upper_strength + other.upper_strength,
            internal: self.internal + other.internal,
        }
    }

    pub fn scale(self, factor: f64) -> Self {
        Self {
            aerobic: self.aerobic * factor,
            glycolytic: self.glycolytic * factor,
            neuromuscular: self.neuromuscular * factor,
            leg_strength: self.leg_strength * factor,
            upper_strength: self.upper_strength * factor,
            internal: self.internal * factor,
        }
    }

    /// Scalar summary load suitable for ramp-rate checks and Phase 1 load targets.
    pub fn total_load(&self) -> f64 {
        self.aerobic
            + self.glycolytic
            + self.neuromuscular
            + self.leg_strength
            + self.upper_strength
    }

    pub fn as_array(&self) -> [f64; 6] {
        [
            self.aerobic,
            self.glycolytic,
            self.neuromuscular,
            self.leg_strength,
            self.upper_strength,
            self.internal,
        ]
    }

    pub fn from_array(a: [f64; 6]) -> Self {
        Self {
            aerobic: a[0],
            glycolytic: a[1],
            neuromuscular: a[2],
            leg_strength: a[3],
            upper_strength: a[4],
            internal: a[5],
        }
    }

    pub fn dot(&self, weights: &[f64; 6]) -> f64 {
        self.as_array()
            .iter()
            .zip(weights.iter())
            .map(|(v, w)| v * w)
            .sum()
    }
}

/// One interval block inside an endurance template, scaled as % of CP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct IntervalBlock {
    pub label: String,
    pub reps: u32,
    pub work_min: f64,
    pub rest_min: f64,
    pub pct_cp_low: f64,
    pub pct_cp_high: f64,
}

impl IntervalBlock {
    /// Returns concrete watt/speed targets for a given CP.
    pub fn target_range(&self, cp: f64) -> (f64, f64) {
        (cp * self.pct_cp_low / 100.0, cp * self.pct_cp_high / 100.0)
    }
}

/// One exercise block inside a strength template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ExerciseBlock {
    pub exercise: String,
    pub sets: u32,
    pub reps: u32,
    pub target_rpe: f64,
    /// Optional target % of e1RM.
    pub pct_1rm: Option<f64>,
}

/// Structured workout contents for a template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TemplateContents {
    Rest,
    Endurance { intervals: Vec<IntervalBlock> },
    Strength { exercises: Vec<ExerciseBlock> },
}

/// A reusable session template chosen by the planner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SessionTemplate {
    pub id: String,
    pub name: String,
    /// `None` for Rest.
    pub sport: Option<Sport>,
    pub tags: SystemTags,
    pub length_min: u32,
    pub is_key: bool,
    /// Capacity key tested by this template (e.g. `"bike_cp_curve"`), if any.
    pub test_of: Option<String>,
    pub contents: TemplateContents,
    pub enabled: bool,
    /// Typical expected session RPE (1–10).
    pub expected_rpe: f64,
    /// Typical intensity factor relative to CP (e.g., 0.65 for Z2, 0.92 for threshold).
    pub intensity_factor: f64,
}

impl SessionTemplate {
    pub fn is_rest(&self) -> bool {
        self.sport.is_none() || matches!(self.contents, TemplateContents::Rest)
    }

    pub fn is_test(&self) -> bool {
        self.test_of.is_some()
    }

    pub fn is_hard_or_test(&self) -> bool {
        self.is_key || self.is_test()
    }

    pub fn is_easy_aerobic_or_rest(&self) -> bool {
        if self.is_rest() {
            return true;
        }
        !self.is_key
            && !self.is_test()
            && matches!(
                self.sport,
                Some(Sport::Bike | Sport::Run | Sport::Walk | Sport::Swim)
            )
            && self.tags.aerobic <= LoadLevel::Medium
            && self.tags.legs <= LoadLevel::Medium
    }

    pub fn loads_body_area(&self, area: &str) -> bool {
        let needle = area.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        if self.tags.body_areas.iter().any(|a| {
            a.to_ascii_lowercase().contains(&needle) || needle.contains(&a.to_ascii_lowercase())
        }) {
            return true;
        }
        // Fallback mapping for common body areas when tags don't list them explicitly.
        match needle.as_str() {
            "knee" | "quad" | "hamstring" | "calf" | "ankle" | "hip" | "legs" | "leg" => {
                self.tags.legs >= LoadLevel::Medium
            }
            "shoulder" | "elbow" | "wrist" | "chest" | "upper_body" | "upper" | "arm" => {
                self.tags.upper_body >= LoadLevel::Medium
            }
            "back" | "lower_back" => {
                self.tags.legs == LoadLevel::High || self.tags.upper_body == LoadLevel::High
            }
            _ => false,
        }
    }
}

/// Athlete thresholds on a planned date, used to translate templates into load and targets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct ThresholdSnapshot {
    pub bike_cp_w: f64,
    pub bike_w_prime_j: f64,
    pub bike_pmax_w: f64,
    pub run_cp_w: f64,
    pub lower_e1rm_kg: f64,
    pub upper_e1rm_kg: f64,
}

impl Default for ThresholdSnapshot {
    fn default() -> Self {
        Self {
            bike_cp_w: 280.0,
            bike_w_prime_j: 20_000.0,
            bike_pmax_w: 1000.0,
            run_cp_w: 300.0,
            lower_e1rm_kg: 120.0,
            upper_e1rm_kg: 80.0,
        }
    }
}

/// Predicted load and concrete workout targets for a scheduled template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TemplateLoad {
    pub tss: f64,
    pub srpe_load: f64,
    pub vector: LoadVector,
    pub target_summary: String,
}

/// Converts a template into predicted TSS, session-RPE load, 6-channel load vector,
/// and human-readable scaled targets for the given thresholds.
pub fn template_to_load(
    template: &SessionTemplate,
    thresholds: &ThresholdSnapshot,
    tag_levels: &TagLevels,
) -> TemplateLoad {
    if template.is_rest() {
        return TemplateLoad {
            tss: 0.0,
            srpe_load: 0.0,
            vector: LoadVector::zero(),
            target_summary: "Rest / recovery".to_string(),
        };
    }

    let hours = template.length_min as f64 / 60.0;
    let srpe_load = template.length_min as f64 * template.expected_rpe;

    match (&template.sport, &template.contents) {
        (Some(Sport::Bike | Sport::Run), TemplateContents::Endurance { intervals }) => {
            let cp = if template.sport == Some(Sport::Run) {
                thresholds.run_cp_w.max(50.0)
            } else {
                thresholds.bike_cp_w.max(50.0)
            };
            let pmax = thresholds.bike_pmax_w.max(cp + 100.0);

            // Accumulate 3D impulse-response channels from interval blocks if present,
            // with remaining session time at easy warmup/cooldown (60% CP).
            let mut aero_s = 0.0;
            let mut w_prime_s = 0.0;
            let mut pmax_s = 0.0;
            let mut accounted_min = 0.0;
            let mut parts = Vec::new();

            for blk in intervals {
                let pct_mid = 0.5 * (blk.pct_cp_low + blk.pct_cp_high);
                let p = cp * pct_mid / 100.0;
                let work_s = blk.reps as f64 * blk.work_min * 60.0;
                let rest_s = blk.reps as f64 * blk.rest_min * 60.0;
                accounted_min += blk.reps as f64 * (blk.work_min + blk.rest_min);

                let p_aero = p.min(cp);
                let above = (p - cp).max(0.0);
                let p_pm = if above > 0.0 {
                    (above * above) / (pmax - cp).max(1.0)
                } else {
                    0.0
                };
                let p_wp = (above - p_pm).max(0.0);

                aero_s += p_aero * work_s + (cp * 0.55) * rest_s;
                w_prime_s += p_wp * work_s;
                pmax_s += p_pm * work_s;

                let (lo, hi) = blk.target_range(cp);
                if blk.reps > 1 {
                    parts.push(format!(
                        "{} × {:.0} min at {:.0}–{:.0} W ({:.0}–{:.0}% CP)",
                        blk.reps, blk.work_min, lo, hi, blk.pct_cp_low, blk.pct_cp_high
                    ));
                } else {
                    parts.push(format!(
                        "{:.0} min at {:.0}–{:.0} W ({:.0}–{:.0}% CP)",
                        blk.work_min, lo, hi, blk.pct_cp_low, blk.pct_cp_high
                    ));
                }
            }

            let rem_min = (template.length_min as f64 - accounted_min).max(0.0);
            aero_s += (cp * 0.60) * rem_min * 60.0;

            // Scale so 1 hour at CP gives 100 aerobic units.
            let norm = 100.0 / (cp * 3600.0);
            let aerobic = aero_s * norm;
            let glycolytic = w_prime_s * norm * 4.0;
            let neuromuscular = pmax_s * norm * 8.0;
            let tss = (hours * template.intensity_factor.powi(2) * 100.0).max(aerobic * 0.5);

            TemplateLoad {
                tss,
                srpe_load,
                vector: LoadVector {
                    aerobic,
                    glycolytic,
                    neuromuscular,
                    leg_strength: 0.0,
                    upper_strength: 0.0,
                    internal: srpe_load / 10.0,
                },
                target_summary: if parts.is_empty() {
                    format!(
                        "{} min at ~{:.0} W",
                        template.length_min,
                        cp * template.intensity_factor
                    )
                } else {
                    parts.join("; ")
                },
            }
        }
        (Some(Sport::Strength), TemplateContents::Strength { exercises }) => {
            let leg_tag = template.tags.legs.numeric(tag_levels);
            let upper_tag = template.tags.upper_body.numeric(tag_levels);
            let total_tag = (leg_tag + upper_tag).max(0.1);

            let mut weighted_sets = 0.0;
            let mut parts = Vec::new();
            for ex in exercises {
                let rpe_factor = ((ex.target_rpe - 4.0) / 6.0).clamp(0.25, 1.2);
                weighted_sets += ex.sets as f64 * (ex.reps as f64).sqrt() * rpe_factor;
                parts.push(format!(
                    "{} {}×{} @ RPE {:.1}",
                    ex.exercise, ex.sets, ex.reps, ex.target_rpe
                ));
            }
            let base_strength_load = if weighted_sets > 0.0 {
                weighted_sets * 2.2
            } else {
                hours * 55.0
            };
            let leg_strength = base_strength_load * (leg_tag / total_tag);
            let upper_strength = base_strength_load * (upper_tag / total_tag);
            let aerobic = template.tags.aerobic.numeric(tag_levels) * 15.0 * hours;
            let tss = leg_strength + upper_strength + aerobic;

            TemplateLoad {
                tss,
                srpe_load,
                vector: LoadVector {
                    aerobic,
                    glycolytic: 0.0,
                    neuromuscular: 0.0,
                    leg_strength,
                    upper_strength,
                    internal: srpe_load / 10.0,
                },
                target_summary: if parts.is_empty() {
                    format!("{} min strength", template.length_min)
                } else {
                    parts.join(", ")
                },
            }
        }
        _ => {
            let aerobic = hours * template.intensity_factor.powi(2) * 100.0;
            TemplateLoad {
                tss: aerobic,
                srpe_load,
                vector: LoadVector {
                    aerobic,
                    glycolytic: 0.0,
                    neuromuscular: 0.0,
                    leg_strength: template.tags.legs.numeric(tag_levels) * 20.0,
                    upper_strength: template.tags.upper_body.numeric(tag_levels) * 20.0,
                    internal: srpe_load / 10.0,
                },
                target_summary: format!("{} min {}", template.length_min, template.name),
            }
        }
    }
}

/// Built-in default session library matching the specification in `adaptive-training.html`.
pub fn default_templates() -> Vec<SessionTemplate> {
    vec![
        SessionTemplate {
            id: "rest".into(),
            name: "Rest".into(),
            sport: None,
            tags: SystemTags {
                aerobic: LoadLevel::None,
                legs: LoadLevel::None,
                upper_body: LoadLevel::None,
                body_areas: vec![],
            },
            length_min: 0,
            is_key: false,
            test_of: None,
            contents: TemplateContents::Rest,
            enabled: true,
            expected_rpe: 0.0,
            intensity_factor: 0.0,
        },
        SessionTemplate {
            id: "recovery_spin".into(),
            name: "Recovery spin".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::Low,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into()],
            },
            length_min: 45,
            is_key: false,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "Easy spin".into(),
                    reps: 1,
                    work_min: 45.0,
                    rest_min: 0.0,
                    pct_cp_low: 50.0,
                    pct_cp_high: 60.0,
                }],
            },
            enabled: true,
            expected_rpe: 3.0,
            intensity_factor: 0.55,
        },
        SessionTemplate {
            id: "z2_ride".into(),
            name: "Z2 endurance ride".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::Medium,
                legs: LoadLevel::Low,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into()],
            },
            length_min: 120,
            is_key: false,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "Endurance".into(),
                    reps: 1,
                    work_min: 120.0,
                    rest_min: 0.0,
                    pct_cp_low: 65.0,
                    pct_cp_high: 75.0,
                }],
            },
            enabled: true,
            expected_rpe: 5.0,
            intensity_factor: 0.70,
        },
        SessionTemplate {
            id: "threshold_intervals".into(),
            name: "Threshold intervals".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::Medium,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into(), "quad".into()],
            },
            length_min: 75,
            is_key: true,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "Threshold".into(),
                    reps: 3,
                    work_min: 12.0,
                    rest_min: 4.0,
                    pct_cp_low: 95.0,
                    pct_cp_high: 100.0,
                }],
            },
            enabled: true,
            expected_rpe: 8.0,
            intensity_factor: 0.88,
        },
        SessionTemplate {
            id: "vo2_intervals".into(),
            name: "VO2 intervals".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::Medium,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into(), "quad".into()],
            },
            length_min: 60,
            is_key: true,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "VO2max".into(),
                    reps: 5,
                    work_min: 4.0,
                    rest_min: 4.0,
                    pct_cp_low: 112.0,
                    pct_cp_high: 120.0,
                }],
            },
            enabled: true,
            expected_rpe: 9.0,
            intensity_factor: 0.90,
        },
        SessionTemplate {
            id: "easy_run".into(),
            name: "Easy run".into(),
            sport: Some(Sport::Run),
            tags: SystemTags {
                aerobic: LoadLevel::Medium,
                legs: LoadLevel::Medium,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into(), "calf".into(), "ankle".into()],
            },
            length_min: 45,
            is_key: false,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "Easy aerobic run".into(),
                    reps: 1,
                    work_min: 45.0,
                    rest_min: 0.0,
                    pct_cp_low: 72.0,
                    pct_cp_high: 80.0,
                }],
            },
            enabled: true,
            expected_rpe: 4.5,
            intensity_factor: 0.76,
        },
        SessionTemplate {
            id: "run_intervals".into(),
            name: "Run intervals".into(),
            sport: Some(Sport::Run),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::High,
                upper_body: LoadLevel::None,
                body_areas: vec![
                    "legs".into(),
                    "knee".into(),
                    "calf".into(),
                    "hamstring".into(),
                ],
            },
            length_min: 50,
            is_key: true,
            test_of: None,
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "Tempo/VO2 run".into(),
                    reps: 5,
                    work_min: 4.0,
                    rest_min: 2.0,
                    pct_cp_low: 102.0,
                    pct_cp_high: 110.0,
                }],
            },
            enabled: true,
            expected_rpe: 8.5,
            intensity_factor: 0.91,
        },
        SessionTemplate {
            id: "lower_strength".into(),
            name: "Lower-body strength".into(),
            sport: Some(Sport::Strength),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::High,
                upper_body: LoadLevel::Low,
                body_areas: vec![
                    "legs".into(),
                    "knee".into(),
                    "quad".into(),
                    "hamstring".into(),
                    "lower_back".into(),
                ],
            },
            length_min: 55,
            is_key: true,
            test_of: None,
            contents: TemplateContents::Strength {
                exercises: vec![
                    ExerciseBlock {
                        exercise: "Back Squat".into(),
                        sets: 4,
                        reps: 5,
                        target_rpe: 8.0,
                        pct_1rm: Some(80.0),
                    },
                    ExerciseBlock {
                        exercise: "Romanian Deadlift".into(),
                        sets: 3,
                        reps: 8,
                        target_rpe: 7.5,
                        pct_1rm: Some(72.0),
                    },
                    ExerciseBlock {
                        exercise: "Split Squat".into(),
                        sets: 3,
                        reps: 8,
                        target_rpe: 7.5,
                        pct_1rm: None,
                    },
                ],
            },
            enabled: true,
            expected_rpe: 8.0,
            intensity_factor: 0.75,
        },
        SessionTemplate {
            id: "upper_strength".into(),
            name: "Upper-body strength".into(),
            sport: Some(Sport::Strength),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::None,
                upper_body: LoadLevel::High,
                body_areas: vec![
                    "upper_body".into(),
                    "shoulder".into(),
                    "chest".into(),
                    "elbow".into(),
                ],
            },
            length_min: 50,
            is_key: false,
            test_of: None,
            contents: TemplateContents::Strength {
                exercises: vec![
                    ExerciseBlock {
                        exercise: "Bench Press".into(),
                        sets: 4,
                        reps: 6,
                        target_rpe: 8.0,
                        pct_1rm: Some(78.0),
                    },
                    ExerciseBlock {
                        exercise: "Pull-up".into(),
                        sets: 4,
                        reps: 8,
                        target_rpe: 8.0,
                        pct_1rm: None,
                    },
                    ExerciseBlock {
                        exercise: "Plank / Core".into(),
                        sets: 3,
                        reps: 12,
                        target_rpe: 7.0,
                        pct_1rm: None,
                    },
                ],
            },
            enabled: true,
            expected_rpe: 7.5,
            intensity_factor: 0.65,
        },
        SessionTemplate {
            id: "full_strength".into(),
            name: "Full-body strength".into(),
            sport: Some(Sport::Strength),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::Medium,
                upper_body: LoadLevel::Medium,
                body_areas: vec![
                    "legs".into(),
                    "upper_body".into(),
                    "knee".into(),
                    "shoulder".into(),
                    "lower_back".into(),
                ],
            },
            length_min: 60,
            is_key: true,
            test_of: None,
            contents: TemplateContents::Strength {
                exercises: vec![
                    ExerciseBlock {
                        exercise: "Back Squat".into(),
                        sets: 3,
                        reps: 5,
                        target_rpe: 7.5,
                        pct_1rm: Some(77.0),
                    },
                    ExerciseBlock {
                        exercise: "Overhead Press".into(),
                        sets: 3,
                        reps: 6,
                        target_rpe: 7.5,
                        pct_1rm: Some(75.0),
                    },
                    ExerciseBlock {
                        exercise: "Barbell Row".into(),
                        sets: 3,
                        reps: 8,
                        target_rpe: 7.5,
                        pct_1rm: None,
                    },
                ],
            },
            enabled: true,
            expected_rpe: 7.5,
            intensity_factor: 0.70,
        },
        SessionTemplate {
            id: "bike_test_20m".into(),
            name: "Bike test (20 min)".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::High,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into(), "quad".into()],
            },
            length_min: 60,
            is_key: false,
            test_of: Some("bike_cp_curve".into()),
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "20-min maximal test".into(),
                    reps: 1,
                    work_min: 20.0,
                    rest_min: 0.0,
                    pct_cp_low: 103.0,
                    pct_cp_high: 107.0,
                }],
            },
            enabled: true,
            expected_rpe: 9.5,
            intensity_factor: 0.95,
        },
        SessionTemplate {
            id: "bike_test_3m".into(),
            name: "Bike test (3 min)".into(),
            sport: Some(Sport::Bike),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::High,
                upper_body: LoadLevel::None,
                body_areas: vec!["legs".into(), "knee".into(), "quad".into()],
            },
            length_min: 50,
            is_key: false,
            test_of: Some("bike_cp_curve".into()),
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "3-min maximal test".into(),
                    reps: 1,
                    work_min: 3.0,
                    rest_min: 0.0,
                    pct_cp_low: 130.0,
                    pct_cp_high: 145.0,
                }],
            },
            enabled: true,
            expected_rpe: 10.0,
            intensity_factor: 0.85,
        },
        SessionTemplate {
            id: "run_test".into(),
            name: "Run test".into(),
            sport: Some(Sport::Run),
            tags: SystemTags {
                aerobic: LoadLevel::High,
                legs: LoadLevel::High,
                upper_body: LoadLevel::None,
                body_areas: vec![
                    "legs".into(),
                    "knee".into(),
                    "calf".into(),
                    "hamstring".into(),
                ],
            },
            length_min: 45,
            is_key: false,
            test_of: Some("run_cp_curve".into()),
            contents: TemplateContents::Endurance {
                intervals: vec![IntervalBlock {
                    label: "12-min maximal run test".into(),
                    reps: 1,
                    work_min: 12.0,
                    rest_min: 0.0,
                    pct_cp_low: 104.0,
                    pct_cp_high: 109.0,
                }],
            },
            enabled: true,
            expected_rpe: 9.5,
            intensity_factor: 0.95,
        },
        SessionTemplate {
            id: "strength_test_lower".into(),
            name: "Strength test (lower e1RM)".into(),
            sport: Some(Sport::Strength),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::High,
                upper_body: LoadLevel::None,
                body_areas: vec![
                    "legs".into(),
                    "knee".into(),
                    "quad".into(),
                    "lower_back".into(),
                ],
            },
            length_min: 60,
            is_key: false,
            test_of: Some("e1rm_back_squat".into()),
            contents: TemplateContents::Strength {
                exercises: vec![ExerciseBlock {
                    exercise: "Back Squat".into(),
                    sets: 1,
                    reps: 3,
                    target_rpe: 9.5,
                    pct_1rm: Some(92.0),
                }],
            },
            enabled: true,
            expected_rpe: 9.5,
            intensity_factor: 0.80,
        },
        SessionTemplate {
            id: "strength_test_upper".into(),
            name: "Strength test (upper e1RM)".into(),
            sport: Some(Sport::Strength),
            tags: SystemTags {
                aerobic: LoadLevel::Low,
                legs: LoadLevel::None,
                upper_body: LoadLevel::High,
                body_areas: vec!["upper_body".into(), "shoulder".into(), "chest".into()],
            },
            length_min: 60,
            is_key: false,
            test_of: Some("e1rm_bench_press".into()),
            contents: TemplateContents::Strength {
                exercises: vec![ExerciseBlock {
                    exercise: "Bench Press".into(),
                    sets: 1,
                    reps: 3,
                    target_rpe: 9.5,
                    pct_1rm: Some(92.0),
                }],
            },
            enabled: true,
            expected_rpe: 9.5,
            intensity_factor: 0.75,
        },
    ]
}
