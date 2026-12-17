//! Estimates a workout's duration, distance and training load before it is
//! done, in each of the PMC's load models, from its targets resolved on
//! the planned date.

use harrier_core::strength::rpe_from_rir;
use harrier_core::{Sport, ThresholdKind};
use harrier_metrics::formulas;
use harrier_metrics::pmc::LoadModel;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{StepIntensity, StepLength, Workout, WorkoutStep};
use crate::resolve::{Context, Measure, ResolvedTarget};

/// Seconds a press-the-lap-button step is taken to last.
pub const OPEN_STEP_S: f64 = 300.0;
/// Seconds per strength repetition.
pub const REP_S: f64 = 4.0;

/// What a workout is expected to come to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Estimate {
    pub duration_s: f64,
    /// Metres, where the steps' lengths or speeds give it.
    pub distance_m: f64,
    /// Coggan-style load: Σ IF² × hours × 100. Skiba's load is estimated
    /// the same way, since a plan has no variability for xPower to see.
    pub tss: f64,
    /// TRIMP relative to an hour at LTHR × 100; `None` without LTHR, max
    /// and resting HR.
    pub hrtss: Option<f64>,
    /// Raw Banister TRIMP; `None` without max and resting HR.
    pub trimp: Option<f64>,
    /// Session RPE load: minutes × RPE.
    pub session_rpe_load: f64,
    /// √(TSS / (hours × 100)).
    pub intensity_factor: f64,
}

impl Estimate {
    /// The load a PMC in `model` adds for this workout. Strength sessions
    /// load the PMC through session RPE whatever the model.
    pub fn load(&self, model: LoadModel, sport: Sport) -> f64 {
        if sport == Sport::Strength {
            return self.session_rpe_load;
        }
        match model {
            LoadModel::Coggan | LoadModel::Skiba => self.tss,
            LoadModel::Trimp => self.hrtss.unwrap_or(0.0),
            LoadModel::TrimpRaw => self.trimp.unwrap_or(0.0),
        }
    }

    /// Every load figure times `k`, for calibrating to what was done.
    pub fn scaled_load(&self, k: f64) -> Self {
        Self {
            tss: self.tss * k,
            hrtss: self.hrtss.map(|v| v * k),
            trimp: self.trimp.map(|v| v * k),
            session_rpe_load: self.session_rpe_load * k,
            ..*self
        }
    }
}

/// Intensity factor for RPE 1 to 10 (index 0 is RPE 1).
const RPE_IF: [f64; 10] = [0.45, 0.5, 0.55, 0.62, 0.7, 0.77, 0.85, 0.92, 1.0, 1.08];

fn rpe_to_if(rpe: f64) -> f64 {
    interpolate(&RPE_IF, rpe.clamp(1.0, 10.0) - 1.0)
}

fn if_to_rpe(intensity: f64) -> f64 {
    let i = RPE_IF.partition_point(|v| *v < intensity);
    match i {
        0 => 1.0,
        10 => 10.0,
        _ => {
            let (a, b) = (RPE_IF[i - 1], RPE_IF[i]);
            i as f64 + (intensity - a) / (b - a)
        }
    }
}

fn interpolate(table: &[f64], x: f64) -> f64 {
    let i = (x.floor() as usize).min(table.len() - 2);
    table[i] + (x - i as f64) * (table[i + 1] - table[i])
}

/// A speed for distance steps without one, m/s.
fn typical_speed(sport: Sport) -> f64 {
    match sport {
        Sport::Bike => 8.3,
        Sport::Run => 3.0,
        Sport::Swim => 1.1,
        Sport::Walk => 1.4,
        Sport::Hike => 1.1,
        Sport::Row => 3.5,
        Sport::Ski => 4.0,
        Sport::Strength | Sport::Other => 2.0,
    }
}

/// One step's intensity: intensity factor at its start and end (equal
/// unless ramped), heart rate if targeted, and RPE if targeted.
struct Effort {
    if_start: f64,
    if_end: f64,
    hr: Option<f64>,
    rpe: Option<f64>,
    speed: Option<f64>,
}

impl Effort {
    fn steady(intensity: f64) -> Self {
        Self {
            if_start: intensity,
            if_end: intensity,
            hr: None,
            rpe: None,
            speed: None,
        }
    }

    /// Mean IF² over the step, exact for a linear ramp.
    fn if_squared(&self) -> f64 {
        let (a, b) = (self.if_start, self.if_end);
        (a * a + a * b + b * b) / 3.0
    }

    fn mean_if(&self) -> f64 {
        0.5 * (self.if_start + self.if_end)
    }
}

/// One step as done, for drawing a workout: when it starts, how long it
/// lasts, and its intensity factor at either end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreviewStep {
    pub start_s: f64,
    pub duration_s: f64,
    pub intensity: StepIntensity,
    pub if_start: f64,
    pub if_end: f64,
    pub target: Option<ResolvedTarget>,
    pub label: Option<String>,
}

impl Context<'_> {
    /// The workout's estimate on this context's date.
    pub fn estimate(&self, w: &Workout) -> Estimate {
        self.preview(w).0
    }

    /// The estimate, and every step in order with repeats expanded.
    pub fn preview(&self, w: &Workout) -> (Estimate, Vec<PreviewStep>) {
        let ctx = Context {
            sport: w.sport,
            sub_sport: w.sub_sport.as_deref(),
            ..*self
        };
        let hr = HrModel::new(&ctx);
        let mut e = Estimate::default();
        let mut steps = Vec::new();
        let mut trimp = 0.0;
        for step in w.expanded() {
            let effort = ctx.effort(step);
            let seconds = ctx.seconds(step, &effort);
            steps.push(PreviewStep {
                start_s: e.duration_s,
                duration_s: seconds,
                intensity: step.intensity,
                if_start: effort.if_start,
                if_end: effort.if_end,
                target: step.target.as_ref().and_then(|t| ctx.resolve(t)),
                label: step.label.clone(),
            });
            e.duration_s += seconds;
            e.distance_m += match step.length {
                StepLength::Distance { metres } => metres,
                _ => effort.speed.map_or(0.0, |v| v * seconds),
            };
            let endurance = w.sport != Sport::Strength && step.intensity != StepIntensity::Rest;
            if endurance {
                e.tss += effort.if_squared() * seconds / 36.0;
            }
            let rpe = effort.rpe.unwrap_or_else(|| match step.intensity {
                StepIntensity::Rest => 1.0,
                _ if w.sport == Sport::Strength => 7.0,
                _ => if_to_rpe(effort.mean_if()),
            });
            e.session_rpe_load += seconds / 60.0 * rpe;
            if let Some(m) = &hr {
                let bpm = effort.hr.unwrap_or_else(|| m.from_if(effort.mean_if()));
                trimp +=
                    seconds * formulas::trimp_weight(formulas::hrr(bpm, m.rest, m.max), m.female);
            }
        }
        if let Some(m) = &hr {
            e.trimp = Some(trimp);
            e.hrtss = m.hour_at_lthr().map(|h| trimp / h * 100.0);
        }
        let hours = e.duration_s / 3600.0;
        e.intensity_factor = if hours > 0.0 {
            (e.tss / (hours * 100.0)).sqrt()
        } else {
            0.0
        };
        (e, steps)
    }

    fn seconds(&self, step: &WorkoutStep, effort: &Effort) -> f64 {
        match step.length {
            StepLength::Time { seconds } => seconds,
            StepLength::Distance { metres } => {
                let speed = effort
                    .speed
                    .or_else(|| {
                        self.threshold(ThresholdKind::ThresholdPace)
                            .map(|t| t * effort.mean_if().max(0.5))
                    })
                    .unwrap_or_else(|| typical_speed(self.sport));
                metres / speed.max(0.1)
            }
            StepLength::Reps { reps } => reps as f64 * REP_S,
            StepLength::Open => OPEN_STEP_S,
        }
    }

    fn effort(&self, step: &WorkoutStep) -> Effort {
        let fallback = match step.intensity {
            StepIntensity::Active => 0.7,
            StepIntensity::Warmup | StepIntensity::Cooldown => 0.6,
            StepIntensity::Recovery => 0.5,
            StepIntensity::Rest => 0.0,
        };
        let Some(t) = step.target.as_ref().and_then(|t| self.resolve(t)) else {
            return Effort::steady(fallback);
        };
        let ends = |f: &dyn Fn(f64) -> Option<f64>| -> Option<(f64, f64)> {
            let (lo, hi) = (f(t.range.low)?, f(t.range.high)?);
            Some(if t.ramp {
                (lo, hi)
            } else {
                (0.5 * (lo + hi), 0.5 * (lo + hi))
            })
        };
        let from = |pair: Option<(f64, f64)>| match pair {
            Some((a, b)) => Effort {
                if_start: a,
                if_end: b,
                hr: None,
                rpe: None,
                speed: None,
            },
            None => Effort::steady(fallback),
        };
        match t.measure {
            Measure::Power => from(ends(&|w| Some(w / self.threshold_power()?))),
            Measure::Speed => Effort {
                speed: Some(t.range.mid()),
                ..from(ends(&|v| {
                    Some(v / self.threshold(ThresholdKind::ThresholdPace)?)
                }))
            },
            Measure::HeartRate => {
                let lthr = self.threshold(ThresholdKind::Lthr);
                let rest = self.threshold(ThresholdKind::RestHr).unwrap_or(0.0);
                Effort {
                    hr: Some(t.range.mid()),
                    ..from(ends(&|bpm| {
                        let l = lthr?;
                        (l > rest).then(|| ((bpm - rest) / (l - rest)).max(0.0))
                    }))
                }
            }
            Measure::Rpe => Effort {
                rpe: Some(t.range.mid()),
                ..from(ends(&|r| Some(rpe_to_if(r))))
            },
            // Reps in reserve read as RPE (10 − RIR), as done sets are.
            Measure::Rir => Effort {
                rpe: Some(rpe_from_rir(t.range.mid())),
                ..from(ends(&|r| Some(rpe_to_if(rpe_from_rir(r)))))
            },
            Measure::Weight => Effort::steady(fallback),
        }
    }
}

/// Heart rate from intensity, and TRIMP's constants, for an athlete with
/// max and resting HR.
struct HrModel {
    rest: f64,
    max: f64,
    lthr: Option<f64>,
    female: bool,
}

impl HrModel {
    fn new(ctx: &Context) -> Option<Self> {
        let rest = ctx.threshold(ThresholdKind::RestHr)?;
        let max = ctx.threshold(ThresholdKind::MaxHr).filter(|m| *m > rest)?;
        Some(Self {
            rest,
            max,
            lthr: ctx.threshold(ThresholdKind::Lthr).filter(|l| *l > rest),
            female: ctx.profile.sex.as_deref() == Some("female"),
        })
    }

    /// Heart rate at an intensity factor: resting HR plus that share of
    /// the reserve to LTHR (90 % of max HR without LTHR), capped at max.
    fn from_if(&self, intensity: f64) -> f64 {
        let lthr = self.lthr.unwrap_or(0.9 * self.max);
        (self.rest + intensity * (lthr - self.rest)).min(self.max)
    }

    fn hour_at_lthr(&self) -> Option<f64> {
        let lthr = self.lthr?;
        Some(3600.0 * formulas::trimp_weight(formulas::hrr(lthr, self.rest, self.max), self.female))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::tests::{day, profile};
    use crate::text::parse_steps;

    fn workout(sport: Sport, text: &str) -> Workout {
        Workout {
            name: "t".into(),
            sport,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps(text, sport).unwrap(),
        }
    }

    #[test]
    fn an_hour_at_ftp_is_100() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let e = ctx.estimate(&workout(Sport::Bike, "- 1h 100%"));
        assert!((e.tss - 100.0).abs() < 1e-9);
        assert!((e.intensity_factor - 1.0).abs() < 1e-9);
        assert_eq!(e.duration_s, 3600.0);
        assert!(
            (e.hrtss.unwrap() - 100.0).abs() < 1e-6,
            "IF 1 is taken as LTHR"
        );
        assert!(e.trimp.unwrap() > 0.0);
        assert_eq!(e.load(LoadModel::Trimp, Sport::Bike), e.hrtss.unwrap());
    }

    #[test]
    fn intervals_add_up_and_ramps_average_their_square() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let e = ctx.estimate(&workout(Sport::Bike, "4x\n- 5m 120%\n- 5m 60%"));
        let expected = 4.0 * (1.44 + 0.36) * 300.0 / 36.0;
        assert!((e.tss - expected).abs() < 1e-9);
        assert_eq!(e.duration_s, 2400.0);
        let ramp = ctx.estimate(&workout(Sport::Bike, "- 1h ramp 50-100%"));
        assert!((ramp.tss - 100.0 * (0.25 + 0.5 + 1.0) / 3.0).abs() < 1e-9);
    }

    #[test]
    fn distance_steps_take_their_time_from_pace() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Run, day());
        let e = ctx.estimate(&workout(Sport::Run, "- 10km 100%"));
        assert!(
            (e.duration_s - 2500.0).abs() < 1e-9,
            "threshold pace is 4 m/s"
        );
        assert!((e.distance_m - 10_000.0).abs() < 1e-9);
        assert!((e.tss - 2500.0 / 36.0).abs() < 1e-9);
        let easy = ctx.estimate(&workout(Sport::Run, "- 45m Z2 HR"));
        assert!(easy.tss > 20.0 && easy.tss < 60.0, "{}", easy.tss);
    }

    #[test]
    fn strength_loads_through_session_rpe() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Strength, day());
        let e = ctx.estimate(&workout(
            Sport::Strength,
            "3x\n- Squat 5reps RPE 8\n- Rest 2m",
        ));
        assert_eq!(e.tss, 0.0);
        let expected = 3.0 * (20.0 / 60.0 * 8.0 + 2.0);
        assert!((e.session_rpe_load - expected).abs() < 1e-9);
        assert_eq!(
            e.load(LoadModel::Coggan, Sport::Strength),
            e.session_rpe_load
        );
    }

    #[test]
    fn previews_lay_steps_end_to_end() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let (e, steps) = ctx.preview(&workout(Sport::Bike, "- 10m Z1\n2x\n- 5m 120%\n- 5m 60%"));
        assert_eq!(steps.len(), 5);
        assert_eq!(steps[3].start_s, 1200.0);
        assert!((steps[1].if_start - 1.2).abs() < 1e-9);
        assert_eq!(steps[1].target.unwrap().range.low, 300.0);
        assert_eq!(e.duration_s, 1800.0);
    }

    #[test]
    fn rir_targets_load_like_their_rpe() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Strength, day());
        let by_rir = ctx.estimate(&workout(
            Sport::Strength,
            "3x\n- Squat 5reps RIR 2\n- Rest 2m",
        ));
        let by_rpe = ctx.estimate(&workout(
            Sport::Strength,
            "3x\n- Squat 5reps RPE 8\n- Rest 2m",
        ));
        assert!((by_rir.session_rpe_load - by_rpe.session_rpe_load).abs() < 1e-9);
        let easier = ctx.estimate(&workout(
            Sport::Strength,
            "3x\n- Squat 5reps RIR 4\n- Rest 2m",
        ));
        assert!(easier.session_rpe_load < by_rir.session_rpe_load);
    }

    #[test]
    fn rpe_and_intensity_tables_invert() {
        for r in [1.0, 3.5, 7.0, 10.0] {
            assert!((if_to_rpe(rpe_to_if(r)) - r).abs() < 1e-9);
        }
    }
}
