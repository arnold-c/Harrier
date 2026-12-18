//! The built-in metrics, defined as a table of key, description and
//! function.

use harrier_core::geo::ascent_with_hysteresis;
use harrier_core::strength;
use harrier_core::{Channel, Sport, ThresholdKind, Unit, ZoneKind, zone_index};

use crate::ant::AntTest;
use crate::context::ActivityCtx;
use crate::drift::{self, Drift};
use crate::{Metric, MetricInfo, derived, formulas, series};

type Compute = Box<dyn Fn(&ActivityCtx) -> Option<f64> + Send + Sync>;

struct Builtin {
    info: MetricInfo,
    f: Compute,
}

impl Metric for Builtin {
    fn info(&self) -> &MetricInfo {
        &self.info
    }
    fn compute(&self, ctx: &ActivityCtx) -> Option<f64> {
        (self.f)(ctx)
    }
}

/// Highest zone count with its own time-in-zone metric.
pub const MAX_ZONES: usize = 7;

/// Durations of the peak-power metrics, in seconds, with their key suffix.
pub const PEAK_DURATIONS: &[(usize, &str)] = &[
    (5, "5s"),
    (60, "1m"),
    (300, "5m"),
    (1200, "20m"),
    (3600, "60m"),
];

struct Def {
    key: String,
    name: String,
    unit: Unit,
    group: &'static str,
    sports: Vec<Sport>,
    deps: Vec<String>,
    description: String,
    higher_is_better: bool,
    version: u32,
}

fn def(key: impl Into<String>, name: impl Into<String>, unit: Unit, group: &'static str) -> Def {
    Def {
        key: key.into(),
        name: name.into(),
        unit,
        group,
        sports: vec![],
        deps: vec![],
        description: String::new(),
        higher_is_better: true,
        version: 1,
    }
}

impl Def {
    fn sports(mut self, s: &[Sport]) -> Self {
        self.sports = s.to_vec();
        self
    }
    fn deps(mut self, d: &[&str]) -> Self {
        self.deps = d.iter().map(|s| s.to_string()).collect();
        self
    }
    fn about(mut self, d: impl Into<String>) -> Self {
        self.description = d.into();
        self
    }
    fn lower_is_better(mut self) -> Self {
        self.higher_is_better = false;
        self
    }
    /// Bumped when the formula changes, so cached values are computed again.
    fn version(mut self, v: u32) -> Self {
        self.version = v;
        self
    }
    fn f(self, f: impl Fn(&ActivityCtx) -> Option<f64> + Send + Sync + 'static) -> Box<dyn Metric> {
        Box::new(Builtin {
            info: MetricInfo {
                key: self.key,
                name: self.name,
                unit: self.unit,
                sports: self.sports,
                depends_on: self.deps,
                version: self.version,
                group: self.group.into(),
                description: self.description,
                higher_is_better: self.higher_is_better,
            },
            f: Box::new(f),
        })
    }
}

/// Every built-in metric.
pub fn all() -> Vec<Box<dyn Metric>> {
    let mut v = basics();
    v.extend(power());
    v.extend(heart_rate());
    v.extend(run());
    v.extend(normalised());
    v.extend(strength());
    v.extend(preferred_zones());
    v.extend(aerobic());
    v.extend(anaerobic());
    v.extend(skiba());
    v.push(
        def("load", "Training load", Unit::Score, "load")
            .deps(&["tss", "rtss", "hrtss"])
            .about(
                "TSS-like load for the PMC: power TSS, pace rTSS or hrTSS, the first there is \
                 in the athlete's zone priority for the sport (power, pace, HR unless set).",
            )
            .f(|c| {
                c.zone_order()
                    .iter()
                    .find_map(|k| c.metric(load_metric(*k)))
            }),
    );
    v
}

/// Foot sports, whose Skiba load is GOVSS.
const FOOT: [Sport; 3] = [Sport::Run, Sport::Walk, Sport::Hike];

/// Rolling window of GOVSS's lactate-normalised power, s.
const LNP_WINDOW: usize = 120;

/// Height standing in for a missing one in GOVSS's frontal area, m.
const DEFAULT_HEIGHT_M: f64 = 1.75;

/// Skiba's metrics: xPower, relative intensity and BikeScore from power;
/// lactate-normalised running power and GOVSS from speed and grade; and the
/// Skiba load for the PMC.
fn skiba() -> Vec<Box<dyn Metric>> {
    vec![
        def("skiba_xpower", "xPower", Unit::Watts, "power")
            .about("Skiba's xPower: 25 s exponentially weighted power, fourth-power mean, fourth root.")
            .f(|c| {
                let xp: Vec<f64> = derived::xpower(c.channel(Channel::Power)?)
                    .iter()
                    .map(|v| *v as f64)
                    .collect();
                series::fourth_power_mean(&xp, &c.recorded())
            }),
        def("skiba_ri", "Relative intensity", Unit::Ratio, "power")
            .deps(&["skiba_xpower"])
            .about("xPower over CP (or FTP; running CP for runs).")
            .f(|c| Some(c.metric("skiba_xpower")? / skiba_cp(c)?)),
        def("bikescore", "BikeScore", Unit::Score, "power")
            .deps(&["skiba_xpower"])
            .about("Skiba's BikeScore: recorded seconds × xPower × RI / (CP × 3600) × 100.")
            .f(|c| {
                let power = c.channel(Channel::Power)?;
                let seconds = power.iter().filter(|p| p.is_finite()).count() as f64;
                Some(formulas::tss(seconds, c.metric("skiba_xpower")?, skiba_cp(c)?))
            }),
        def("govss_lnp", "Lactate-normalised power", Unit::Watts, "run")
            .sports(&FOOT)
            .about(
                "Skiba's running power from speed, grade, weight and height (1.75 m when \
                 unset), 120 s rolled, fourth-power mean, fourth root.",
            )
            .f(|c| {
                let power = running_power_channel(c)?;
                let rolled = series::rolling_mean_zero_filled(&power, LNP_WINDOW);
                let mask: Vec<bool> = c
                    .recorded()
                    .into_iter()
                    .enumerate()
                    .map(|(i, r)| r && i + 1 >= LNP_WINDOW)
                    .collect();
                series::fourth_power_mean(&rolled, &mask)
            }),
        def("govss", "GOVSS", Unit::Score, "run")
            .sports(&FOOT)
            .deps(&["govss_lnp"])
            .about(
                "Skiba's GOVSS: seconds × LNP × (LNP / threshold power) / (threshold power × \
                 3600) × 100, threshold power being the running power at threshold pace on the flat.",
            )
            .f(|c| {
                let speed = c.channel(Channel::Speed)?;
                let seconds = speed.iter().filter(|s| s.is_finite()).count() as f64;
                let threshold = c
                    .threshold(ThresholdKind::ThresholdPace)
                    .filter(|t| *t > 0.0)?;
                let rtp = formulas::running_power(threshold, 0.0, c.weight_kg()?, height_m(c));
                Some(formulas::tss(seconds, c.metric("govss_lnp")?, rtp))
            }),
        def("load_skiba", "Training load (Skiba)", Unit::Score, "load")
            .deps(&["bikescore", "govss", "hrtss"])
            .about(
                "Skiba's load for the PMC: GOVSS for foot sports, BikeScore for anything with \
                 power, else hrTSS.",
            )
            .f(|c| {
                let order: &[&str] = if FOOT.contains(&c.sport) {
                    &["govss", "bikescore", "hrtss"]
                } else {
                    &["bikescore", "hrtss"]
                };
                order.iter().find_map(|k| c.metric(k))
            }),
    ]
}

/// CP for Skiba's metrics, FTP standing in; running CP for runs.
fn skiba_cp(c: &ActivityCtx) -> Option<f64> {
    c.threshold(ThresholdKind::Cp)
        .or_else(|| c.threshold(ThresholdKind::Ftp))
        .filter(|t| *t > 0.0)
}

fn height_m(c: &ActivityCtx) -> f64 {
    c.profile
        .height_cm
        .filter(|h| *h > 0.0)
        .map_or(DEFAULT_HEIGHT_M, |h| h / 100.0)
}

/// Skiba's running power for each second, gaps kept.
fn running_power_channel(c: &ActivityCtx) -> Option<Vec<f32>> {
    let speed = c.channel(Channel::Speed)?;
    let grade = c.channel(Channel::Grade);
    let (weight, height) = (c.weight_kg()?, height_m(c));
    Some(
        speed
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if !s.is_finite() {
                    return f32::NAN;
                }
                let g = grade
                    .and_then(|g| g.get(i))
                    .filter(|g| g.is_finite())
                    .map_or(0.0, |g| *g as f64 / 100.0);
                formulas::running_power(*s as f64, g, weight, height) as f32
            })
            .collect(),
    )
}

/// The load metric computed from the data a zone kind divides.
fn load_metric(kind: ZoneKind) -> &'static str {
    match kind {
        ZoneKind::Power => "tss",
        ZoneKind::Pace => "rtss",
        ZoneKind::Hr => "hrtss",
    }
}

fn channel_avg(key: &str, name: &str, ch: Channel) -> Box<dyn Metric> {
    def(key, name, ch.unit(), "basics")
        .f(move |c| series::masked_mean(c.channel(ch)?, &c.recorded()))
}

fn channel_max(key: &str, name: &str, ch: Channel) -> Box<dyn Metric> {
    def(key, name, ch.unit(), "basics").f(move |c| series::max(c.channel(ch)?))
}

fn basics() -> Vec<Box<dyn Metric>> {
    vec![
        def("duration", "Duration", Unit::Seconds, "basics").f(|c| Some(c.duration_s)),
        def("moving_time", "Moving time", Unit::Seconds, "basics").f(|c| Some(c.moving_s)),
        def("distance", "Distance", Unit::Metres, "basics").f(|c| c.distance_m),
        def("ascent", "Ascent", Unit::Metres, "basics")
            .about("Total climb; from the file, else altitude with 3 m hysteresis.")
            .f(|c| {
                c.ascent_m
                    .or_else(|| Some(ascent_with_hysteresis(c.channel(Channel::Alt)?, 3.0)))
            }),
        def(
            "avg_speed",
            "Average speed",
            Unit::MetresPerSecond,
            "basics",
        )
        .about("Distance over moving time.")
        .f(|c| Some(c.distance_m? / c.moving_s).filter(|_| c.moving_s > 0.0)),
        channel_max("max_speed", "Max speed", Channel::Speed),
        channel_avg("avg_hr", "Average HR", Channel::Hr),
        channel_max("max_hr", "Max HR", Channel::Hr),
        channel_avg("avg_power", "Average power", Channel::Power),
        channel_max("max_power", "Max power", Channel::Power),
        def("avg_cadence", "Average cadence", Unit::Rpm, "basics")
            .about("Mean of non-zero cadence.")
            .f(|c| {
                let cad = c.channel(Channel::Cadence)?;
                let pedalling: Vec<bool> = cad.iter().map(|v| *v > 0.0).collect();
                series::masked_mean(cad, &pedalling)
            }),
        channel_max("max_cadence", "Max cadence", Channel::Cadence),
        channel_avg("avg_temp", "Average temperature", Channel::Temp),
    ]
}

/// FTP then CP for most sports; running uses running CP first.
fn power_threshold(c: &ActivityCtx) -> Option<f64> {
    let (first, second) = match c.sport {
        Sport::Run => (ThresholdKind::Cp, ThresholdKind::Ftp),
        _ => (ThresholdKind::Ftp, ThresholdKind::Cp),
    };
    c.threshold(first)
        .or_else(|| c.threshold(second))
        .filter(|t| *t > 0.0)
}

/// Seconds in one zone of the zone set of `kind` in effect. Pace counts
/// moving samples only: standing still has no pace.
fn time_in_zone(c: &ActivityCtx, kind: ZoneKind, zone: usize) -> Option<f64> {
    let values = c.channel(kind.channel())?;
    let (_, bounds) = c.zones(kind)?;
    if zone >= bounds.len() {
        return None;
    }
    let moving = (kind == ZoneKind::Pace).then(|| c.moving());
    let n = values
        .iter()
        .enumerate()
        .filter(|(i, _)| moving.as_ref().is_none_or(|m| m.get(*i) == Some(&true)))
        .filter(|(_, v)| v.is_finite() && zone_index(&bounds, **v as f64) == Some(zone))
        .count();
    Some(n as f64)
}

/// HR drift over the activity, and the aerobic threshold test: the drift
/// over the longest steady 40 to 60 minutes after the first 10, with the
/// first half's heart rate, power and grade-adjusted speed (what the
/// aerobic threshold would be if the drift is 3.5 to 5 %).
fn aerobic() -> Vec<Box<dyn Metric>> {
    let test = |key: &str, name: &str, unit: Unit, about: &str, f: fn(&Drift) -> Option<f64>| {
        def(key, name, unit, "aerobic")
            .about(about)
            .f(move |c| f(c.aet_test()?))
    };
    vec![
        def("hr_drift", "HR drift", Unit::Percent, "aerobic")
            .lower_is_better()
            .about(
                "Aerobic decoupling (Pw:HR, or Pa:HR on grade-adjusted pace without power) \
                 leaving out the first and last 10 minutes.",
            )
            .f(|c| Some(c.with_drift_input(drift::activity_drift)??.percent)),
        test(
            "aet_drift",
            "AeT test drift",
            Unit::Percent,
            "HR drift over the longest steady 40–60 minutes after the first 10; 3.5–5 % marks the aerobic threshold.",
            |d| Some(d.percent),
        ),
        test(
            "aet_hr",
            "AeT test heart rate",
            Unit::Bpm,
            "Mean HR over the first half of the AeT test stretch.",
            |d| Some(d.hr),
        ),
        test(
            "aet_power",
            "AeT test power",
            Unit::Watts,
            "Mean power over the first half of the AeT test stretch.",
            |d| d.power,
        ),
        test(
            "aet_speed",
            "AeT test speed",
            Unit::MetresPerSecond,
            "Mean grade-adjusted speed over the first half of the AeT test stretch.",
            |d| d.speed,
        ),
        test(
            "aet_start",
            "AeT test start",
            Unit::Seconds,
            "When the AeT test stretch starts.",
            |d| Some(d.start_s),
        ),
        test(
            "aet_duration",
            "AeT test length",
            Unit::Seconds,
            "How long the AeT test stretch is.",
            |d| Some(d.end_s - d.start_s),
        ),
    ]
}

/// The hardest half hour as an anaerobic threshold test (Uphill Athlete's
/// DIY test): its mean heart rate, power and grade-adjusted speed, where it
/// starts, and how its heart rate compares with the LTHR in effect.
fn anaerobic() -> Vec<Box<dyn Metric>> {
    let test = |key: &str, name: &str, unit: Unit, about: &str, f: fn(&AntTest) -> Option<f64>| {
        def(key, name, unit, "anaerobic")
            .about(about)
            .f(move |c| f(c.ant_test()?))
    };
    vec![
        test(
            "ant_hr",
            "AnT test heart rate",
            Unit::Bpm,
            "Mean HR over the hardest 30 minutes (by power, else grade-adjusted pace).",
            |t| Some(t.hr),
        ),
        test(
            "ant_power",
            "AnT test power",
            Unit::Watts,
            "Mean power over the hardest 30 minutes.",
            |t| t.power,
        ),
        test(
            "ant_speed",
            "AnT test speed",
            Unit::MetresPerSecond,
            "Mean grade-adjusted speed over the hardest 30 minutes.",
            |t| t.speed,
        ),
        test(
            "ant_start",
            "AnT test start",
            Unit::Seconds,
            "When the hardest 30 minutes start.",
            |t| Some(t.start_s as f64),
        ),
        def("ant_hr_over_lthr", "AnT test HR over LTHR", Unit::Bpm, "anaerobic")
            .about("The hardest 30 minutes' mean HR minus the LTHR in effect; above 0 suggests a higher LTHR.")
            .f(|c| Some(c.ant_test()?.hr - c.threshold(ThresholdKind::Lthr)?)),
    ]
}

/// Share of the time in zones, at a zone or above it, that makes it the
/// zone a session targeted.
const SESSION_ZONE_SHARE: f64 = 0.2;

/// The zone (from 1) a session most likely targeted, from its seconds in
/// each zone: the highest holding at least [`SESSION_ZONE_SHARE`] of the
/// time, counting the time above it. Five 10-minute efforts in Z4 within
/// an hour make it Z4, though most of the hour is easier.
pub fn session_zone(seconds: &[f64]) -> Option<usize> {
    let total: f64 = seconds.iter().sum();
    (total > 0.0).then_some(())?;
    (0..seconds.len())
        .rev()
        .find(|z| seconds[*z..].iter().sum::<f64>() >= SESSION_ZONE_SHARE * total)
        .map(|z| z + 1)
}

/// `tiz_1` to `tiz_7`: time in the zones of the first kind in the
/// athlete's zone priority that the activity has data and zones for; and
/// the zone the session most likely targeted.
fn preferred_zones() -> Vec<Box<dyn Metric>> {
    let keys: Vec<String> = (1..=MAX_ZONES).map(|z| format!("tiz_{z}")).collect();
    let deps: Vec<&str> = keys.iter().map(String::as_str).collect();
    let suggested = def(
        "suggested_zone",
        "Suggested workout zone",
        Unit::Count,
        "zones",
    )
    .deps(&deps)
    .about(
        "The highest zone holding at least 20 % of the time in zones, counting the time above it.",
    )
    .f(move |c| {
        let seconds: Vec<f64> = keys.iter().map(|k| c.metric(k).unwrap_or(0.0)).collect();
        session_zone(&seconds).map(|z| z as f64)
    });
    let mut v: Vec<Box<dyn Metric>> = (0..MAX_ZONES)
        .map(|z| {
            def(
                format!("tiz_{}", z + 1),
                format!("Time in zone {}", z + 1),
                Unit::Seconds,
                "zones",
            )
            .about("In power, pace or HR zones: the first the activity has, in the athlete's zone priority for the sport.")
            .f(move |c| time_in_zone(c, c.preferred_zones()?, z))
        })
        .collect();
    v.push(suggested);
    v
}

/// `tiz_<kind>_1` to `tiz_<kind>_7`.
fn times_in_zones(kind: ZoneKind, label: &str, group: &'static str) -> Vec<Box<dyn Metric>> {
    (0..MAX_ZONES)
        .map(|z| {
            def(
                format!("tiz_{}_{}", kind.as_str(), z + 1),
                format!("Time in {label} zone {}", z + 1),
                Unit::Seconds,
                group,
            )
            .f(move |c| time_in_zone(c, kind, z))
        })
        .collect()
}

fn power() -> Vec<Box<dyn Metric>> {
    let mut v = vec![
        def("np", "Normalised power", Unit::Watts, "power")
            .about("30 s rolling average, fourth-power mean, fourth root.")
            .f(|c| series::normalised(c.channel(Channel::Power)?, &c.recorded())),
        def("if", "Intensity factor", Unit::Ratio, "power")
            .deps(&["np"])
            .about("NP over FTP (or CP; running CP for runs).")
            .f(|c| Some(c.metric("np")? / power_threshold(c)?)),
        def("tss", "TSS", Unit::Score, "power")
            .deps(&["np"])
            .about("Recorded seconds × NP × IF / (FTP × 3600) × 100.")
            .f(|c| {
                let power = c.channel(Channel::Power)?;
                let seconds = power.iter().filter(|p| p.is_finite()).count() as f64;
                Some(formulas::tss(seconds, c.metric("np")?, power_threshold(c)?))
            }),
        def("vi", "Variability index", Unit::Ratio, "power")
            .deps(&["np", "avg_power"])
            .lower_is_better()
            .f(|c| Some(c.metric("np")? / c.metric("avg_power")?).filter(|v| v.is_finite())),
        def("work", "Work", Unit::Kilojoules, "power").f(|c| {
            Some(
                c.channel(Channel::Power)?
                    .iter()
                    .map(|p| series::finite_or_zero(*p))
                    .sum::<f64>()
                    / 1000.0,
            )
        }),
        def(
            "w_prime_bal_min",
            "Lowest W′ balance",
            Unit::Joules,
            "power",
        )
        .lower_is_better()
        .about("Deepest point of W′ balance (Skiba differential model) using CP and W′.")
        .f(|c| {
            let cp = c.threshold(ThresholdKind::Cp)?;
            let wp = c.threshold(ThresholdKind::WPrime)?;
            formulas::w_prime_balance(c.channel(Channel::Power)?, cp, wp)
                .into_iter()
                .reduce(f64::min)
        }),
    ];
    for (secs, label) in PEAK_DURATIONS {
        let secs = *secs;
        v.push(
            def(
                format!("peak_power_{label}"),
                format!("Peak {label} power"),
                Unit::Watts,
                "curves",
            )
            .f(move |c| series::best_average(c.channel(Channel::Power)?, secs, true)),
        );
    }
    v.extend(times_in_zones(ZoneKind::Power, "power", "power"));
    v
}

fn hr_reserve(c: &ActivityCtx) -> Option<(f64, f64, bool)> {
    let rest = c.threshold(ThresholdKind::RestHr)?;
    let max = c.threshold(ThresholdKind::MaxHr)?;
    let female = c.profile.sex.as_deref() == Some("female");
    (max > rest).then_some((rest, max, female))
}

fn heart_rate() -> Vec<Box<dyn Metric>> {
    let mut v = vec![
        def("trimp", "TRIMP", Unit::Score, "hr")
            .about("Banister TRIMP from heart-rate reserve.")
            .f(|c| {
                let (rest, max, female) = hr_reserve(c)?;
                Some(formulas::trimp(c.channel(Channel::Hr)?, rest, max, female))
            }),
        def("hrtss", "hrTSS", Unit::Score, "hr")
            .deps(&["trimp"])
            .about("TRIMP relative to an hour at LTHR, × 100.")
            .f(|c| {
                let (rest, max, female) = hr_reserve(c)?;
                Some(formulas::hrtss(
                    c.metric("trimp")?,
                    c.threshold(ThresholdKind::Lthr)?,
                    rest,
                    max,
                    female,
                ))
            }),
    ];
    v.extend(times_in_zones(ZoneKind::Hr, "HR", "hr"));
    v
}

fn run() -> Vec<Box<dyn Metric>> {
    let foot = [Sport::Run, Sport::Walk, Sport::Hike];
    let mut v = vec![
        def(
            "ngp",
            "Normalised graded pace",
            Unit::MetresPerSecond,
            "run",
        )
        .sports(&foot)
        .about("Grade-adjusted speed (Minetti cost), 30 s rolled, fourth-power mean.")
        .f(|c| {
            let adj = formulas::grade_adjusted_speed(
                c.channel(Channel::Speed)?,
                c.channel(Channel::Grade),
            );
            series::normalised(&adj, &c.moving())
        }),
        def("rtss", "rTSS", Unit::Score, "run")
            .sports(&foot)
            .deps(&["ngp"])
            .about("Pace TSS: moving seconds × (NGP / threshold pace)² / 36.")
            .f(|c| {
                let threshold = c
                    .threshold(ThresholdKind::ThresholdPace)
                    .filter(|t| *t > 0.0)?;
                let intensity = c.metric("ngp")? / threshold;
                Some(c.moving_s * intensity * intensity / 36.0)
            }),
    ];
    v.extend(times_in_zones(ZoneKind::Pace, "pace", "run"));
    v
}

fn per_kg(key: &str, name: &str, unit: Unit, source: &'static str, scale: f64) -> Box<dyn Metric> {
    def(key, name, unit, "normalised")
        .deps(&[source])
        .f(move |c| Some(c.metric(source)? * scale / c.weight_kg()?))
}

fn normalised() -> Vec<Box<dyn Metric>> {
    vec![
        def("weight", "Body weight used", Unit::Kilograms, "normalised")
            .about("The activity's own weight, else the latest weight on or before its date, else the profile default.")
            .f(|c| c.weight_kg()),
        per_kg(
            "avg_power_wkg",
            "Average power (W/kg)",
            Unit::WattsPerKg,
            "avg_power",
            1.0,
        ),
        per_kg("np_wkg", "NP (W/kg)", Unit::WattsPerKg, "np", 1.0),
        per_kg(
            "work_kjkg",
            "Work (kJ/kg)",
            Unit::KilojoulesPerKg,
            "work",
            1.0,
        ),
        per_kg(
            "peak_power_5m_wkg",
            "Peak 5m power (W/kg)",
            Unit::WattsPerKg,
            "peak_power_5m",
            1.0,
        ),
        per_kg(
            "peak_power_20m_wkg",
            "Peak 20m power (W/kg)",
            Unit::WattsPerKg,
            "peak_power_20m",
            1.0,
        ),
    ]
}

fn working_sets<'a>(c: &'a ActivityCtx) -> impl Iterator<Item = &'a harrier_core::RawSet> {
    c.sets.iter().filter(|s| !s.warmup)
}

fn strength() -> Vec<Box<dyn Metric>> {
    vec![
        def("session_rpe", "Session RPE", Unit::Ratio, "strength")
            .about(
                "The session's own RPE, else the mean effort of its rated working sets, \
                 RIR read as RPE (10 − RIR).",
            )
            .f(|c| c.rpe.or_else(|| strength::session_rpe_from_sets(c.sets))),
        def(
            "session_rpe_load",
            "Session RPE load",
            Unit::Score,
            "strength",
        )
        .deps(&["session_rpe"])
        .about("Session RPE × minutes (Foster). Not in TSS units; the PMC scales it.")
        .f(|c| Some(c.metric("session_rpe")? * c.duration_s / 60.0)),
        def("tonnage", "Tonnage", Unit::Kilograms, "strength")
            .sports(&[Sport::Strength])
            .about("Σ reps × load over working sets.")
            .f(|c| {
                let t: f64 = working_sets(c)
                    .filter_map(|s| Some(s.reps? as f64 * s.load_kg?))
                    .sum();
                (!c.sets.is_empty()).then_some(t)
            }),
        def("working_sets", "Working sets", Unit::Count, "strength")
            .sports(&[Sport::Strength])
            .f(|c| (!c.sets.is_empty()).then(|| working_sets(c).count() as f64)),
        def("hard_sets", "Hard sets", Unit::Count, "strength")
            .sports(&[Sport::Strength])
            .about("Working sets at RPE ≥ 7 or RIR ≤ 3; sets without either count as hard.")
            .f(|c| {
                let hard = |s: &&harrier_core::RawSet| {
                    strength::set_rpe(s.rpe, s.rir).is_none_or(|r| r >= 7.0)
                };
                (!c.sets.is_empty()).then(|| working_sets(c).filter(hard).count() as f64)
            }),
        def("total_reps", "Total reps", Unit::Count, "strength")
            .sports(&[Sport::Strength])
            .f(|c| {
                (!c.sets.is_empty())
                    .then(|| working_sets(c).filter_map(|s| s.reps).sum::<u32>() as f64)
            }),
        def(
            "best_e1rm_ratio",
            "Best e1RM ÷ body weight",
            Unit::Ratio,
            "strength",
        )
        .sports(&[Sport::Strength])
        .about("Highest Epley e1RM of the session relative to body weight, from each set's reps plus its reps in reserve.")
        .version(2)
        .f(|c| {
            let best = working_sets(c)
                .filter_map(|s| Some(formulas::e1rm_set(s.load_kg?, s.reps?, s.rpe, s.rir)))
                .reduce(f64::max)?;
            Some(best / c.weight_kg()?)
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;
    use crate::context::tests::owned;
    use chrono::NaiveDate;
    use harrier_core::{Profile, RawSet, Streams, Threshold};

    fn threshold(kind: ThresholdKind, sport: Option<Sport>, value: f64) -> Threshold {
        Threshold {
            id: None,
            sport,
            sub_sport: None,
            kind,
            value,
            valid_from: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            source: "test".into(),
        }
    }

    fn profile() -> Profile {
        Profile {
            sex: None,
            default_weight_kg: Some(75.0),
            thresholds: vec![
                threshold(ThresholdKind::Ftp, Some(Sport::Bike), 250.0),
                threshold(ThresholdKind::Cp, Some(Sport::Bike), 260.0),
                threshold(ThresholdKind::WPrime, Some(Sport::Bike), 20_000.0),
                threshold(ThresholdKind::RestHr, None, 50.0),
                threshold(ThresholdKind::MaxHr, None, 190.0),
                threshold(ThresholdKind::Lthr, None, 170.0),
                threshold(ThresholdKind::ThresholdPace, Some(Sport::Run), 4.0),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn steady_hour_at_ftp() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Power, vec![250.0; 3600]);
        s.insert(Channel::Hr, vec![170.0; 3600]);
        let o = owned(Sport::Bike, s, profile());
        let m = Registry::builtin().compute(&o.ctx());
        assert!((m["np"] - 250.0).abs() < 1e-6);
        assert!((m["if"] - 1.0).abs() < 1e-9);
        assert!((m["tss"] - 100.0).abs() < 1e-6);
        assert!((m["load"] - 100.0).abs() < 1e-6);
        assert!((m["hrtss"] - 100.0).abs() < 1e-6);
        assert!((m["work"] - 900.0).abs() < 1e-6);
        assert!((m["np_wkg"] - 250.0 / 75.0).abs() < 1e-9);
        assert_eq!(m["weight"], 75.0);
        assert_eq!(m["peak_power_20m"], 250.0);
        assert_eq!(m["w_prime_bal_min"], 20_000.0);
        assert!(!m.contains_key("ngp"), "run-only metric skipped for bikes");
    }

    #[test]
    fn an_activitys_own_weight_beats_the_profile() {
        let mut s = Streams::new(600);
        s.insert(Channel::Power, vec![200.0; 600]);
        let mut o = owned(Sport::Bike, s, profile());
        o.activity.fields.weight_kg = Some(80.0);
        let m = Registry::builtin().compute(&o.ctx());
        assert_eq!(m["weight"], 80.0);
        assert!((m["avg_power_wkg"] - 2.5).abs() < 1e-9);
    }

    #[test]
    fn run_pace_load() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Speed, vec![4.0; 3600]);
        s.insert(Channel::Grade, vec![0.0; 3600]);
        let o = owned(Sport::Run, s, profile());
        let m = Registry::builtin().compute(&o.ctx());
        assert!((m["ngp"] - 4.0).abs() < 1e-4);
        assert!((m["rtss"] - 100.0).abs() < 0.1);
        assert!((m["load"] - m["rtss"]).abs() < 1e-9);
    }

    #[test]
    fn steady_hour_at_cp_is_about_100_bikescore() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Power, vec![260.0; 3600]);
        let m = Registry::builtin().compute(&owned(Sport::Bike, s, profile()).ctx());
        assert!(
            (m["skiba_xpower"] - 260.0).abs() < 3.0,
            "{}",
            m["skiba_xpower"]
        );
        assert!((m["skiba_ri"] - 1.0).abs() < 0.02);
        assert!((m["bikescore"] - 100.0).abs() < 2.0, "{}", m["bikescore"]);
        assert_eq!(m["load_skiba"], m["bikescore"]);
    }

    #[test]
    fn steady_hour_at_threshold_pace_is_about_100_govss() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Speed, vec![4.0; 3600]);
        s.insert(Channel::Grade, vec![0.0; 3600]);
        let m = Registry::builtin().compute(&owned(Sport::Run, s, profile()).ctx());
        assert!((m["govss"] - 100.0).abs() < 1.0, "{}", m["govss"]);
        assert_eq!(m["load_skiba"], m["govss"]);
        assert!(!m.contains_key("bikescore"), "no power, no BikeScore");
    }

    #[test]
    fn skiba_load_falls_back_to_hrtss() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Hr, vec![170.0; 3600]);
        let m = Registry::builtin().compute(&owned(Sport::Bike, s, profile()).ctx());
        assert!((m["load_skiba"] - m["hrtss"]).abs() < 1e-9);
    }

    fn run_pace_zones() -> harrier_core::ZoneSet {
        let t = crate::zones::builtin_templates()
            .into_iter()
            .find(|t| t.id == "run-pace-5")
            .unwrap();
        crate::zones::propose(
            &t,
            None,
            None,
            NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            "test",
        )
    }

    #[test]
    fn time_in_pace_zones_counts_moving_seconds() {
        // Threshold pace is 4 m/s: a minute standing, ten easy (3 m/s, 75%),
        // five at threshold (4 m/s, 100%).
        let mut s = Streams::new(960);
        let speed: Vec<f32> = (0..960)
            .map(|i| match i {
                0..60 => 0.0,
                60..660 => 3.0,
                _ => 4.0,
            })
            .collect();
        s.insert(
            Channel::Moving,
            speed.iter().map(|v| f32::from(*v > 0.0)).collect(),
        );
        s.insert(Channel::Speed, speed);
        let mut p = profile();
        p.zone_sets.push(run_pace_zones());
        let o = owned(Sport::Run, s, p);
        let m = Registry::builtin().compute(&o.ctx());
        assert_eq!(m["tiz_pace_1"], 600.0);
        assert_eq!(m["tiz_pace_4"], 300.0);
        assert_eq!(m["tiz_pace_2"], 0.0);
        assert!(!m.contains_key("tiz_power_1"), "no power, no power zones");
        assert_eq!(
            m["tiz_1"], m["tiz_pace_1"],
            "pace comes before HR by default"
        );
    }

    #[test]
    fn a_session_targets_its_highest_substantial_zone() {
        // An hour: 35 minutes easy, five 5-minute efforts in Z4.
        assert_eq!(session_zone(&[600.0, 1500.0, 0.0, 1500.0, 0.0]), Some(4));
        // A steady Z2 run with a little Z3.
        assert_eq!(session_zone(&[300.0, 3000.0, 200.0, 0.0, 0.0]), Some(2));
        assert_eq!(session_zone(&[0.0; 5]), None);
    }

    #[test]
    fn a_steady_run_is_an_aet_test() {
        // 10 minutes' warm-up, then an hour at 3 m/s with HR rising 145 → 152.
        let n = 4800;
        let mut s = Streams::new(n);
        s.insert(Channel::Speed, vec![3.0; n]);
        s.insert(Channel::Moving, vec![1.0; n]);
        s.insert(
            Channel::Hr,
            (0..n)
                .map(|i| {
                    if i < 600 {
                        130.0
                    } else {
                        145.0 + 7.0 * (i - 600) as f32 / 4200.0
                    }
                })
                .collect(),
        );
        let m = Registry::builtin().compute(&owned(Sport::Run, s, profile()).ctx());
        assert_eq!((m["aet_start"], m["aet_duration"]), (600.0, 3600.0));
        assert!(
            m["aet_drift"] > 2.0 && m["aet_drift"] < 3.0,
            "{}",
            m["aet_drift"]
        );
        assert!((m["aet_speed"] - 3.0).abs() < 1e-6);
        assert!(m["aet_hr"] > 145.0 && m["aet_hr"] < 147.0);
        assert!(!m.contains_key("aet_power"));
        assert!(m["hr_drift"] > 0.0);
    }

    #[test]
    fn zone_priority_picks_time_in_zones_and_load() {
        let mut s = Streams::new(3600);
        s.insert(Channel::Power, vec![250.0; 3600]);
        s.insert(Channel::Hr, vec![170.0; 3600]);
        let mut p = profile();
        let hr = crate::zones::builtin_templates()
            .into_iter()
            .find(|t| t.id == "hr-lthr-5")
            .unwrap();
        p.zone_sets.push(crate::zones::propose(
            &hr,
            None,
            None,
            NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            "test",
        ));
        let o = owned(Sport::Bike, s.clone(), p.clone());
        let m = Registry::builtin().compute(&o.ctx());
        // No power zones: time in zones falls back to HR; load stays TSS.
        assert_eq!(m["tiz_4"], 3600.0);
        assert_eq!(m["tiz_hr_4"], 3600.0);
        assert!((m["load"] - m["tss"]).abs() < 1e-9);

        p.zone_priorities = vec![harrier_core::ZonePriority {
            sport: Some(Sport::Bike),
            sub_sport: None,
            kinds: vec![ZoneKind::Hr],
        }];
        let o = owned(Sport::Bike, s, p);
        let m = Registry::builtin().compute(&o.ctx());
        assert!((m["load"] - m["hrtss"]).abs() < 1e-9);
    }

    #[test]
    fn strength_session() {
        let mut o = owned(Sport::Strength, Streams::new(0), profile());
        o.activity.fields.rpe = Some(8.0);
        o.activity.fields.duration_s = 3000.0;
        let set = |reps, load, rpe, warmup| RawSet {
            exercise: "back-squat".into(),
            reps: Some(reps),
            load_kg: Some(load),
            rpe,
            warmup,
            ..Default::default()
        };
        o.sets = vec![
            set(5, 60.0, None, true),
            set(5, 100.0, Some(8.0), false),
            set(5, 100.0, Some(6.0), false),
        ];
        let m = Registry::builtin().compute(&o.ctx());
        assert_eq!(m["session_rpe_load"], 400.0);
        assert_eq!(m["session_rpe"], 8.0, "the session's own rating wins");
        assert_eq!(m["tonnage"], 1000.0);
        assert_eq!(m["working_sets"], 2.0);
        assert_eq!(m["hard_sets"], 1.0);
        assert_eq!(m["total_reps"], 10.0);
        // The RPE 6 set, 4 reps in reserve, could have gone to 9 reps.
        assert!((m["best_e1rm_ratio"] - 100.0 * (1.0 + 9.0 / 30.0) / 75.0).abs() < 1e-9);

        // Unrated, the sets' RPE and RIR stand in.
        o.activity.fields.rpe = None;
        o.sets[2].rpe = None;
        o.sets[2].rir = Some(3.0);
        let m = Registry::builtin().compute(&o.ctx());
        assert_eq!(m["session_rpe"], 7.5);
        assert_eq!(m["session_rpe_load"], 375.0);
        assert_eq!(m["hard_sets"], 2.0, "RIR 3 is hard");
    }
}
