//! What a metric sees: one activity's summary, streams, laps and sets, and
//! the profile values in effect on its date.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::profile::WeightUsed;

use crate::ant::{self, AntTest};
use crate::drift::{self, Drift, DriftInput};
use crate::formulas::grade_adjusted_speed;
use harrier_core::{
    Activity, Channel, Lap, Profile, RawSet, Sport, Streams, ThresholdKind, ZoneKind, ZoneSet,
};

pub struct ActivityCtx<'a> {
    pub sport: Sport,
    pub sub_sport: Option<&'a str>,
    pub date: NaiveDate,
    pub duration_s: f64,
    pub moving_s: f64,
    pub distance_m: Option<f64>,
    pub ascent_m: Option<f64>,
    pub rpe: Option<f64>,
    /// The activity's own weight, if set.
    pub own_weight_kg: Option<f64>,
    pub streams: &'a Streams,
    pub laps: &'a [Lap],
    pub sets: &'a [RawSet],
    pub profile: &'a Profile,
    values: RefCell<BTreeMap<String, f64>>,
    aet_test: OnceCell<Option<Drift>>,
    ant_test: OnceCell<Option<AntTest>>,
}

impl<'a> ActivityCtx<'a> {
    pub fn new(
        a: &'a Activity,
        streams: &'a Streams,
        laps: &'a [Lap],
        sets: &'a [RawSet],
        profile: &'a Profile,
    ) -> Self {
        let f = &a.fields;
        Self {
            sport: f.sport,
            sub_sport: f.sub_sport.as_deref(),
            date: a.local_date(),
            duration_s: f.duration_s,
            moving_s: f.moving_s,
            distance_m: f.distance_m,
            ascent_m: f.ascent_m,
            rpe: f.rpe,
            own_weight_kg: f.weight_kg,
            streams,
            laps,
            sets,
            profile,
            values: RefCell::new(BTreeMap::new()),
            aet_test: OnceCell::new(),
            ant_test: OnceCell::new(),
        }
    }

    pub fn channel(&self, c: Channel) -> Option<&'a [f32]> {
        self.streams
            .get(c)
            .filter(|v| v.iter().any(|x| x.is_finite()))
    }

    /// True for samples that were recorded (not inside a pause or dropout).
    pub fn recorded(&self) -> Vec<bool> {
        let n = self.streams.len();
        let finite_any: Vec<bool> = (0..n)
            .map(|i| {
                self.streams.channels().any(|(c, v)| {
                    c != Channel::Moving && c != Channel::Distance && v[i].is_finite()
                })
            })
            .collect();
        finite_any
    }

    /// The `moving` mask as booleans, or all recorded samples without one.
    pub fn moving(&self) -> Vec<bool> {
        match self.streams.get(Channel::Moving) {
            Some(m) => m.iter().map(|v| *v > 0.5).collect(),
            None => self.recorded(),
        }
    }

    /// Grade-adjusted speed where there is grade, else speed.
    pub fn gap_speed(&self) -> Option<Vec<f32>> {
        Some(grade_adjusted_speed(
            self.channel(Channel::Speed)?,
            self.channel(Channel::Grade),
        ))
    }

    /// Runs `f` on the channels drift is measured on; `None` without HR.
    pub fn with_drift_input<T>(&self, f: impl FnOnce(&DriftInput) -> T) -> Option<T> {
        let speed = self.gap_speed();
        let moving = self.moving();
        Some(f(&DriftInput {
            hr: self.channel(Channel::Hr)?,
            power: self.channel(Channel::Power),
            speed: speed.as_deref(),
            moving: &moving,
        }))
    }

    /// The aerobic threshold test stretch and its drift, worked out once.
    pub fn aet_test(&self) -> Option<&Drift> {
        self.aet_test
            .get_or_init(|| self.with_drift_input(drift::aet_test).flatten())
            .as_ref()
    }

    /// The hardest half hour, as an anaerobic threshold test, worked out
    /// once.
    pub fn ant_test(&self) -> Option<&AntTest> {
        self.ant_test
            .get_or_init(|| self.with_drift_input(ant::ant_test).flatten())
            .as_ref()
    }

    pub fn threshold(&self, kind: ThresholdKind) -> Option<f64> {
        self.profile
            .threshold_value(kind, self.sport, self.sub_sport, self.date)
    }

    /// The zone kinds to try for this activity, most preferred first.
    pub fn zone_order(&self) -> &'a [ZoneKind] {
        self.profile.zone_order(self.sport, self.sub_sport)
    }

    /// The first kind in [`Self::zone_order`] with data and zones in effect.
    pub fn preferred_zones(&self) -> Option<ZoneKind> {
        self.profile
            .preferred_zones(self.sport, self.sub_sport, self.date, |k| {
                self.channel(k.channel()).is_some()
            })
            .map(|(k, _, _)| k)
    }

    /// The zone set in effect and its lower bounds for this activity.
    pub fn zones(&self, kind: ZoneKind) -> Option<(&'a ZoneSet, Vec<f64>)> {
        let z = self
            .profile
            .zones(kind, self.sport, self.sub_sport, self.date)?;
        Some((
            z,
            self.profile
                .zone_bounds(z, self.sport, self.sub_sport, self.date)?,
        ))
    }

    pub fn weight(&self) -> Option<WeightUsed> {
        self.profile.activity_weight(self.own_weight_kg, self.date)
    }

    pub fn weight_kg(&self) -> Option<f64> {
        self.weight().map(|w| w.kg).filter(|kg| *kg > 0.0)
    }

    /// A metric computed earlier in this pass.
    pub fn metric(&self, key: &str) -> Option<f64> {
        self.values.borrow().get(key).copied()
    }

    pub(crate) fn set(&self, key: &str, v: f64) {
        self.values.borrow_mut().insert(key.to_string(), v);
    }

    pub(crate) fn values(&self) -> BTreeMap<String, f64> {
        self.values.borrow().clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use harrier_core::{NewActivity, SourceFormat};

    /// Owns everything a context borrows, for tests.
    pub struct Owned {
        pub activity: Activity,
        pub streams: Streams,
        pub laps: Vec<Lap>,
        pub sets: Vec<RawSet>,
        pub profile: Profile,
    }

    impl Owned {
        pub fn ctx(&self) -> ActivityCtx<'_> {
            ActivityCtx::new(
                &self.activity,
                &self.streams,
                &self.laps,
                &self.sets,
                &self.profile,
            )
        }
    }

    pub fn owned(sport: Sport, streams: Streams, profile: Profile) -> Owned {
        let len = streams.len() as f64;
        Owned {
            activity: Activity {
                id: 1,
                equipment_ids: Vec::new(),
                hidden: false,
                fields: NewActivity {
                    athlete_id: 1,
                    start_utc: Utc.with_ymd_and_hms(2025, 6, 1, 8, 0, 0).unwrap(),
                    tz_offset_s: 0,
                    sport,
                    sub_sport: None,
                    custom_sport: None,
                    name: "test".into(),
                    duration_s: len,
                    moving_s: len,
                    distance_m: None,
                    ascent_m: None,
                    device: None,
                    format: SourceFormat::Fit,
                    file_hash: None,
                    source_path: None,
                    rpe: None,
                    weight_kg: None,
                    workout_zone: None,
                    workout_code: None,
                    keywords: Vec::new(),
                    places: Vec::new(),
                    notes_md: String::new(),
                    manual: false,
                    is_test: false,
                    edited_fields: Vec::new(),
                },
            },
            streams,
            laps: vec![],
            sets: vec![],
            profile,
        }
    }

    pub fn empty_ctx() -> Owned {
        owned(Sport::Bike, Streams::new(0), Profile::default())
    }
}
