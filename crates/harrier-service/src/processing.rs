//! The user's processing rules (see [`harrier_metrics::processing`]),
//! kept as the `processing` setting and applied to streams as they load.

use harrier_core::{ActivityId, Channel, Sport, StreamKey, Streams};
use harrier_metrics::processing::{Pinned, ProcessingOptions, process};
use sha2::{Digest, Sha256};

use crate::{Library, Result, ServiceError};

/// Setting holding the [`ProcessingOptions`].
pub const SETTING: &str = "processing";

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
        Ok(match self.setting(SETTING)? {
            Some(v) => {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))?
            }
            None => ProcessingOptions::default(),
        })
    }

    /// Saves the rules. Activities whose streams they change have their
    /// metrics computed again, as the cache's signature follows them.
    pub fn set_processing_options(&self, options: &ProcessingOptions) -> Result<()> {
        if let Some(problem) = options.problem() {
            return Err(ServiceError::Invalid(problem));
        }
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(SETTING, &value)
    }

    /// A short hash of the rules, or none for the defaults (which change no
    /// stream), for the metric cache's signature.
    pub(crate) fn processing_signature(&self) -> Result<Option<String>> {
        let options = self.processing_options()?;
        if options.is_default() {
            return Ok(None);
        }
        let json =
            serde_json::to_string(&options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        Ok(Some(hex::encode(&Sha256::digest(json.as_bytes())[..8])))
    }

    /// What processing does to activity `id`: nothing when the rules
    /// change none of its streams.
    pub(crate) fn processing_of(&self, id: ActivityId) -> Result<Processing> {
        let options = self.processing_options()?;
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
}

/// The rules and an activity's sport and sub-sport, when they change its
/// streams.
pub(crate) struct Processing(Option<(ProcessingOptions, Sport, Option<String>)>);

impl Processing {
    /// `s` as the rules make it.
    pub(crate) fn apply(&self, s: Streams) -> Streams {
        match &self.0 {
            Some((options, sport, sub)) => {
                process(&s, options, *sport, sub.as_deref(), &Pinned::new())
            }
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
    fn rules_are_checked_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        assert!(lib.processing_options().unwrap().is_default());
        assert_eq!(lib.processing_signature().unwrap(), None);
        let mut bad = ProcessingOptions::default();
        bad.global.fix = Some(FixMode::Fill);
        bad.global.sensitivity = Some(100.0);
        assert!(lib.set_processing_options(&bad).is_err());
        let good = smoothing_speed(Sport::Bike);
        lib.set_processing_options(&good).unwrap();
        assert_eq!(lib.processing_options().unwrap(), good);
        assert!(lib.processing_signature().unwrap().is_some());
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
        // A rule for another sport changes nothing.
        lib.set_processing_options(&smoothing_speed(Sport::Run))
            .unwrap();
        let other = lib.streams(id, &[Channel::Speed]).unwrap();
        assert_eq!(
            bits(other.get(Channel::Speed)),
            bits(raw.get(Channel::Speed))
        );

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
        // The rules are part of the metric cache's signature.
        assert!(lib.stale_count().unwrap() > 0);
    }
}
