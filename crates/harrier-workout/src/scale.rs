//! Scales a workout's volume and intensity, as plans progress it from week
//! to week. Volume lengthens the work steps (not warm-up, cool-down,
//! recovery or rest); intensity raises targets given in watts, bpm, speed
//! or percentages. Zones and RPE stay as they are.

use crate::model::{StepLength, TargetKind, Workout, for_each_step_mut};

/// `w` with its work steps' lengths times `volume` and its absolute and
/// percentage targets times `intensity`. Lengths round to 5 s, 10 m or a
/// whole rep; targets to 0.5 %, 1 W or 1 bpm. Factors of 1 change nothing.
pub fn scale(w: &Workout, volume: f64, intensity: f64) -> Workout {
    let mut out = w.clone();
    if volume == 1.0 && intensity == 1.0 {
        return out;
    }
    for_each_step_mut(&mut out.items, &mut |step| {
        if volume != 1.0 && step.intensity.is_work() {
            step.length = match step.length {
                StepLength::Time { seconds } => StepLength::Time {
                    seconds: round_to(seconds * volume, 5.0).max(5.0),
                },
                StepLength::Distance { metres } => StepLength::Distance {
                    metres: round_to(metres * volume, 10.0).max(10.0),
                },
                StepLength::Reps { reps } => StepLength::Reps {
                    reps: ((reps as f64 * volume).round() as u32).max(1),
                },
                StepLength::Open => StepLength::Open,
            };
        }
        if intensity != 1.0 {
            if let Some(t) = step.target.as_mut() {
                let step_size = match t.kind {
                    TargetKind::Percent { .. } => Some(0.5),
                    TargetKind::Power | TargetKind::HeartRate => Some(1.0),
                    TargetKind::Speed => Some(0.0),
                    TargetKind::Zone { .. }
                    | TargetKind::Rpe
                    | TargetKind::Rir
                    | TargetKind::Weight => None,
                };
                if let Some(size) = step_size {
                    t.range.low = round_to(t.range.low * intensity, size);
                    t.range.high = round_to(t.range.high * intensity, size);
                }
            }
        }
    });
    out
}

/// `v` to the nearest multiple of `step`; unrounded for a step of 0.
fn round_to(v: f64, step: f64) -> f64 {
    if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{parse_steps, print_steps};
    use harrier_core::Sport;

    fn w(text: &str) -> Workout {
        Workout {
            name: "w".into(),
            sport: Sport::Bike,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps(text, Sport::Bike).unwrap(),
        }
    }

    #[test]
    fn volume_lengthens_only_the_work() {
        let base = w("Warmup\n- 10m Z1\n\nMain 4x\n- 8m 95%\n- Recover 3m Z1\n\n- 10reps RPE 8");
        let s = scale(&base, 1.25, 1.0);
        assert_eq!(
            print_steps(&s.items, Sport::Bike),
            "Warmup\n- 10m Z1\n\nMain 4x\n- 10m 95%\n- Recover 3m Z1\n\n- 13reps RPE 8"
        );
    }

    #[test]
    fn intensity_raises_absolute_and_relative_targets() {
        let base = w("- 8m 95-100%\n- 5m 250w\n- 10m Z2\n- 5m RPE 7");
        let s = scale(&base, 1.0, 1.03);
        assert_eq!(
            print_steps(&s.items, Sport::Bike),
            "- 8m 98-103%\n- 5m 258w\n- 10m Z2\n- 5m RPE 7"
        );
        assert_eq!(scale(&base, 1.0, 1.0), base);
    }
}
