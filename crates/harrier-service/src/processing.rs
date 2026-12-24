//! The user's processing rules (see [`harrier_metrics::processing`]),
//! kept as the `processing` setting and applied to streams as they load.

use std::collections::BTreeSet;

use harrier_core::{ActivityId, Channel, Sport, StreamKey, Streams};
use harrier_metrics::anomalies::{self, Anomaly};
use harrier_metrics::processing::{Pinned, ProcessingOptions, process};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::edits::EditsView;
use crate::{Library, Result, ServiceError};

/// How streams load: with which edits, then which rules.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct StreamView {
    pub processing: StreamProcessing,
    pub edits: EditsView,
}

impl StreamView {
    /// Saved edits under the rules set: what charts and metrics see.
    pub fn processed() -> Self {
        Self::default()
    }
}

/// Which rules shape streams as they load.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamProcessing {
    /// The rules as set.
    #[default]
    Processed,
    /// None: the streams as stored.
    Unprocessed,
    /// These rules instead of those set, to preview them.
    Trial { options: ProcessingOptions },
}

/// Setting holding the [`ProcessingOptions`].
pub const SETTING: &str = "processing";

/// Setting holding the [`RulesRecompute`].
pub const RECOMPUTE_SETTING: &str = "processing_recompute";

/// When metrics follow a change of the rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RulesRecompute {
    /// At once, for the activities whose streams the change affects.
    #[default]
    Immediately,
    /// When asked: until then those activities keep the metrics the
    /// rules before made, and other recomputes leave them alone.
    OnRequest,
}

/// Channels the detectors read besides the one they check, loaded with any
/// stream that processing changes.
pub const DETECTOR_SOURCES: &[Channel] = &[
    Channel::Distance,
    Channel::Moving,
    Channel::Cadence,
    Channel::Lat,
    Channel::Lon,
];

impl Library {
    pub fn processing_options(&self) -> Result<ProcessingOptions> {
        self.setting_or_default(SETTING)
    }

    /// Setting `key` as a `T`, or `T`'s default when it is not set.
    fn setting_or_default<T: DeserializeOwned + Default>(&self, key: &str) -> Result<T> {
        Ok(match self.setting(key)? {
            Some(v) => {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))?
            }
            None => T::default(),
        })
    }

    /// Saves the rules. Activities whose streams now come out differently
    /// have stale metrics, as their cache's signature follows what the
    /// rules do to them.
    pub fn set_processing_options(&self, options: &ProcessingOptions) -> Result<()> {
        if let Some(problem) = options.problem() {
            return Err(ServiceError::Invalid(problem));
        }
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(SETTING, &value)
    }

    /// When metrics follow a change of the rules.
    pub fn rules_recompute(&self) -> Result<RulesRecompute> {
        self.setting_or_default(RECOMPUTE_SETTING)
    }

    pub fn set_rules_recompute(&self, when: RulesRecompute) -> Result<()> {
        let value = serde_json::to_value(when).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(RECOMPUTE_SETTING, &value)
    }

    /// The rules `how` names.
    fn rules(&self, how: &StreamProcessing) -> Result<ProcessingOptions> {
        Ok(match how {
            StreamProcessing::Processed => self.processing_options()?,
            StreamProcessing::Unprocessed => ProcessingOptions::default(),
            StreamProcessing::Trial { options } => options.clone(),
        })
    }

    /// What processing `how` does to activity `id`: nothing when the rules
    /// change none of its streams.
    pub(crate) fn processing_of(
        &self,
        id: ActivityId,
        how: &StreamProcessing,
    ) -> Result<Processing> {
        let options = self.rules(how)?;
        if options.is_default() {
            return Ok(Processing(None));
        }
        let a = self.activity(id)?.fields;
        Ok(Processing(
            options.changes(a.sport, a.sub_sport.as_deref()).then_some((
                options,
                a.sport,
                a.sub_sport,
            )),
        ))
    }

    /// The anomalies of activity `id` its streams show with `view`'s
    /// edits, for the streams whose rules (`view`'s) look for them, in
    /// order of time. Detection reads the streams before processing.
    pub fn anomalies(&self, id: ActivityId, view: &StreamView) -> Result<Vec<Anomaly>> {
        let options = self.rules(&view.processing)?;
        let a = self.activity(id)?.fields;
        let s = self.edited_streams(id, view.edits)?;
        let mut found: Vec<Anomaly> = anomalies::DETECTED
            .iter()
            .flat_map(|c| {
                let r = options.resolve(a.sport, a.sub_sport.as_deref(), *c);
                match r.detect {
                    true => anomalies::detect(&s, a.sport, *c, r.sensitivity),
                    false => Vec::new(),
                }
            })
            .collect();
        found.sort_by_key(|x| (x.start, x.end));
        Ok(found)
    }
}

/// A short hash of what `options` do to the `channels` of a `sport`
/// (`sub_sport`) activity, for its metric cache's signature; none when
/// they leave its streams as they are. Rules that do the same to an
/// activity give it the same hash, so a rule for other sports or streams
/// leaves its metrics current. The sport is in the hash, as anomalies
/// are found by sport.
pub(crate) fn rules_signature(
    options: &ProcessingOptions,
    sport: Sport,
    sub_sport: Option<&str>,
    channels: &BTreeSet<Channel>,
) -> Option<String> {
    let effects = options.effects(sport, sub_sport, channels.iter().copied());
    if effects.is_empty() {
        return None;
    }
    let effects: Vec<_> = effects.into_iter().collect();
    let json = serde_json::to_string(&(sport, sub_sport, effects)).unwrap_or_default();
    Some(hex::encode(&Sha256::digest(json.as_bytes())[..8]))
}

/// The rules and an activity's sport and sub-sport, when they change its
/// streams.
pub(crate) struct Processing(Option<(ProcessingOptions, Sport, Option<String>)>);

impl Processing {
    /// `s` as the rules make it, `pinned` samples (edited by hand) left
    /// as they are.
    pub(crate) fn apply(&self, s: Streams, pinned: &Pinned) -> Streams {
        match &self.0 {
            Some((options, sport, sub)) => process(&s, options, *sport, sub.as_deref(), pinned),
            None => s,
        }
    }

    /// The streams processing reads beside `keys`.
    pub(crate) fn sources(&self, keys: &[StreamKey]) -> Vec<StreamKey> {
        match self.0 {
            Some(_) => DETECTOR_SOURCES
                .iter()
                .map(|c| StreamKey::from(*c))
                .filter(|k| !keys.contains(k))
                .collect(),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_metrics::processing::{FixMode, ProcessingParams, ProcessingRule};
    use harrier_metrics::smoothing::{SmoothMethod, Smoothing};

    const RIDE: &str = "activities/20260201-110758-activity_21769983496.fit";

    fn smoothing_speed(sport: Sport) -> ProcessingOptions {
        ProcessingOptions {
            rules: vec![ProcessingRule {
                sport: Some(sport),
                sub_sport: None,
                channel: Some(Channel::Speed),
                params: ProcessingParams {
                    smoothing: Some(Smoothing {
                        method: SmoothMethod::Mean,
                        window_s: 31,
                    }),
                    ..Default::default()
                },
            }],
            ..Default::default()
        }
    }

    #[test]
    fn anomalies_follow_the_rules_that_look_for_them() {
        harrier_fixtures::require!(RIDE);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let path = harrier_fixtures::path(RIDE);
        let crate::ImportOutcome::Imported { id } =
            lib.import_file(&path, crate::DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        let found = lib.anomalies(id, &StreamView::processed()).unwrap();
        assert!(
            found.iter().any(|a| a.channel == Channel::Speed),
            "{found:?}"
        );
        assert!(found.windows(2).all(|w| w[0].start <= w[1].start));

        let trial = |options| StreamView {
            processing: StreamProcessing::Trial { options },
            edits: EditsView::Saved,
        };
        let no_speed = ProcessingOptions {
            rules: vec![ProcessingRule {
                sport: None,
                sub_sport: None,
                channel: Some(Channel::Speed),
                params: ProcessingParams {
                    detect: Some(false),
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        let without = lib.anomalies(id, &trial(no_speed)).unwrap();
        assert!(!without.is_empty() && without.iter().all(|a| a.channel != Channel::Speed));
        let none = ProcessingOptions {
            global: ProcessingParams {
                detect: Some(false),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(lib.anomalies(id, &trial(none)).unwrap().is_empty());
    }

    #[test]
    fn rules_are_checked_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        assert!(lib.processing_options().unwrap().is_default());
        let mut bad = ProcessingOptions::default();
        bad.global.fix = Some(FixMode::Fill);
        bad.global.sensitivity = Some(100.0);
        assert!(lib.set_processing_options(&bad).is_err());
        let good = smoothing_speed(Sport::Bike);
        lib.set_processing_options(&good).unwrap();
        assert_eq!(lib.processing_options().unwrap(), good);
    }

    #[test]
    fn the_rules_signature_follows_what_they_do_to_an_activity() {
        let speed = BTreeSet::from([Channel::Speed, Channel::Hr]);
        let sig = |o: &ProcessingOptions, sport, channels: &BTreeSet<Channel>| {
            rules_signature(o, sport, None, channels)
        };
        let bike = smoothing_speed(Sport::Bike);
        assert!(sig(&bike, Sport::Bike, &speed).is_some());
        // Rules for other sports or streams do nothing to it.
        assert_eq!(sig(&bike, Sport::Run, &speed), None);
        assert_eq!(
            sig(&bike, Sport::Bike, &BTreeSet::from([Channel::Hr])),
            None
        );
        // Nor does a sensitivity anomalies are only flagged at.
        let mut flagged = bike.clone();
        flagged.global.sensitivity = Some(2.0);
        assert_eq!(
            sig(&flagged, Sport::Bike, &speed),
            sig(&bike, Sport::Bike, &speed)
        );
        let mut longer = bike.clone();
        longer.rules[0].params.smoothing = Some(Smoothing {
            method: SmoothMethod::Mean,
            window_s: 61,
        });
        assert_ne!(
            sig(&longer, Sport::Bike, &speed),
            sig(&bike, Sport::Bike, &speed)
        );
    }

    #[test]
    fn streams_load_processed_and_metrics_follow_the_rules() {
        harrier_fixtures::require!(RIDE);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let path = harrier_fixtures::path(RIDE);
        let crate::ImportOutcome::Imported { id } =
            lib.import_file(&path, crate::DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        let raw = lib.streams(id, &[Channel::Speed]).unwrap();
        let wiggle = |s: &Streams| {
            let v = s.get(Channel::Speed).unwrap();
            v.windows(2)
                .filter(|w| w[0].is_finite() && w[1].is_finite())
                .map(|w| (w[1] - w[0]).abs() as f64)
                .sum::<f64>()
        };

        // Gaps are NaN, so compare bit for bit.
        let bits = |v: Option<&[f32]>| v.unwrap().iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        // A rule for another sport changes nothing, so the metrics stay.
        lib.set_processing_options(&smoothing_speed(Sport::Run))
            .unwrap();
        let other = lib.streams(id, &[Channel::Speed]).unwrap();
        assert_eq!(
            bits(other.get(Channel::Speed)),
            bits(raw.get(Channel::Speed))
        );
        assert_eq!(lib.stale_count().unwrap(), 0);

        lib.set_processing_options(&smoothing_speed(Sport::Bike))
            .unwrap();
        let smooth = lib.streams(id, &[Channel::Speed]).unwrap();
        assert!(wiggle(&smooth) < wiggle(&raw) / 2.0);
        // Only what was asked for comes back.
        assert_eq!(smooth.channels().count(), 1);
        let all = lib.streams(id, &[]).unwrap();
        assert_eq!(
            bits(all.get(Channel::Speed)),
            bits(smooth.get(Channel::Speed))
        );
        // Stored streams stay as read.
        let stored = harrier_store::streams::load(&lib.conn(), id, &[Channel::Speed]).unwrap();
        assert_eq!(
            bits(stored.get(Channel::Speed)),
            bits(raw.get(Channel::Speed))
        );
        // What the rules do to the ride is part of its cache's signature.
        assert_eq!(lib.stale_count().unwrap(), 1);
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        assert_eq!(lib.stale_count().unwrap(), 0);
    }

    #[test]
    fn rule_changes_can_wait_for_a_recompute_asked_for() {
        use crate::metrics::{MetricsStatus, RecomputeScope};
        harrier_fixtures::require!(RIDE);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.import_file(&harrier_fixtures::path(RIDE), crate::DuplicatePolicy::Ask);
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        assert_eq!(lib.rules_recompute().unwrap(), RulesRecompute::Immediately);

        lib.set_rules_recompute(RulesRecompute::OnRequest).unwrap();
        lib.set_processing_options(&smoothing_speed(Sport::Bike))
            .unwrap();
        let status = |stale, rules_changed| MetricsStatus {
            stale,
            rules_changed,
            activities: 1,
        };
        assert_eq!(lib.metrics_status().unwrap(), status(0, 1));
        // Recomputes for other reasons leave it alone.
        assert_eq!(lib.stale_count().unwrap(), 0);
        assert_eq!(lib.recompute_stale(&mut |_, _| ()).unwrap(), 0);

        let rules_changed = lib.recompute(RecomputeScope::OutOfDate, &mut |_, _| ());
        assert_eq!(rules_changed.unwrap(), 1);
        assert_eq!(lib.metrics_status().unwrap(), status(0, 0));
        assert_eq!(
            lib.recompute(RecomputeScope::OutOfDate, &mut |_, _| ())
                .unwrap(),
            0
        );
        assert_eq!(
            lib.recompute(RecomputeScope::All, &mut |_, _| ()).unwrap(),
            1
        );
    }

    #[test]
    fn what_is_out_of_date_is_counted_from_the_last_recompute_not_the_last_save() {
        harrier_fixtures::require!(RIDE);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.import_file(&harrier_fixtures::path(RIDE), crate::DuplicatePolicy::Ask);
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        lib.set_rules_recompute(RulesRecompute::OnRequest).unwrap();
        let rules_changed = || lib.metrics_status().unwrap().rules_changed;

        // Two saves since the ride was computed: a rule for the ride, then
        // one that leaves runs out of date but not rides, would be nothing
        // to recompute if counted between the saves.
        lib.set_processing_options(&smoothing_speed(Sport::Bike))
            .unwrap();
        let mut both = smoothing_speed(Sport::Bike);
        both.rules.extend(smoothing_speed(Sport::Run).rules);
        lib.set_processing_options(&both).unwrap();
        assert_eq!(rules_changed(), 1);

        // Saving rules that do to the ride what it was computed under puts
        // it back up to date, whatever was saved between.
        lib.set_processing_options(&smoothing_speed(Sport::Run))
            .unwrap();
        assert_eq!(rules_changed(), 0);

        // After a recompute, later saves count from it.
        lib.set_processing_options(&both).unwrap();
        lib.recompute(crate::metrics::RecomputeScope::OutOfDate, &mut |_, _| ())
            .unwrap();
        lib.set_processing_options(&smoothing_speed(Sport::Run))
            .unwrap();
        lib.set_processing_options(&ProcessingOptions::default())
            .unwrap();
        assert_eq!(rules_changed(), 1);
    }
}
