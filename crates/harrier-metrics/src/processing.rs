//! The user's processing rules: per sport, sub-sport and stream, whether
//! anomalies are looked for, how hard, whether they are filled in, and
//! how a stream is smoothed. Rules are applied to streams as they are
//! loaded, so stored streams stay as read and any rule can change later.
//!
//! The most specific matching rule wins, field by field: a rule leaves a
//! field unset to take it from the next rule down. From most to least
//! specific: sport + sub-sport + stream, sport + stream, stream,
//! sport + sub-sport, sport, then the global settings.

use std::collections::BTreeMap;

use harrier_core::{Channel, Sport, Streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::anomalies::{self, DEFAULT_SENSITIVITY};
use crate::smoothing::{self, Smoothing};

/// What is done with anomalies found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FixMode {
    /// Flagged for review only.
    #[default]
    Flag,
    /// Filled in with a straight line between the samples either side.
    Fill,
}

/// What a rule sets. Unset fields come from less specific rules.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ProcessingParams {
    /// Whether anomalies are looked for.
    pub detect: Option<bool>,
    /// Robust standard deviations from the local median before a sample
    /// is a spike; lower finds more.
    pub sensitivity: Option<f64>,
    pub fix: Option<FixMode>,
    pub smoothing: Option<Smoothing>,
}

impl ProcessingParams {
    /// `self`, with the fields it leaves unset taken from `under`.
    fn over(&self, under: &ProcessingParams) -> ProcessingParams {
        ProcessingParams {
            detect: self.detect.or(under.detect),
            sensitivity: self.sensitivity.or(under.sensitivity),
            fix: self.fix.or(under.fix),
            smoothing: self.smoothing.or(under.smoothing),
        }
    }
}

/// A rule for activities of a sport (and sub-sport), a stream, or both.
/// A rule naming neither is not allowed: the global settings are that.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ProcessingRule {
    pub sport: Option<Sport>,
    /// Only with a sport.
    pub sub_sport: Option<String>,
    pub channel: Option<Channel>,
    pub params: ProcessingParams,
}

impl ProcessingRule {
    fn matches(&self, sport: Sport, sub_sport: Option<&str>, channel: Channel) -> bool {
        self.sport.is_none_or(|s| s == sport)
            && self
                .sub_sport
                .as_deref()
                .is_none_or(|s| Some(s) == sub_sport)
            && self.channel.is_none_or(|c| c == rule_channel(channel))
    }

    /// Higher is more specific.
    fn rank(&self) -> (bool, bool, bool) {
        (
            self.channel.is_some(),
            self.sport.is_some(),
            self.sub_sport.is_some(),
        )
    }
}

/// The channel a stream's rules are written for: longitude follows
/// latitude, as both are the position.
fn rule_channel(channel: Channel) -> Channel {
    match channel {
        Channel::Lon => Channel::Lat,
        c => c,
    }
}

/// The global settings and the rules over them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ProcessingOptions {
    pub global: ProcessingParams,
    pub rules: Vec<ProcessingRule>,
}

/// What applies to one stream of one activity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Resolved {
    pub detect: bool,
    pub sensitivity: f64,
    pub fix: FixMode,
    pub smoothing: Smoothing,
}

impl Default for Resolved {
    /// Anomalies flagged for review, nothing filled or smoothed.
    fn default() -> Self {
        Self {
            detect: true,
            sensitivity: DEFAULT_SENSITIVITY,
            fix: FixMode::Flag,
            smoothing: Smoothing::default(),
        }
    }
}

/// What the rules do to one stream: anomalies found and filled in, then
/// smoothing. Streams with the same effect come out of processing alike,
/// whatever rules gave it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Effect {
    /// The sensitivity anomalies are found at to be filled in.
    pub fill: Option<f64>,
    pub smoothing: Option<Smoothing>,
}

impl Resolved {
    /// What it does to a stream; none when the stream stays as it is.
    pub fn effect(&self) -> Option<Effect> {
        let fill = (self.detect && self.fix == FixMode::Fill).then_some(self.sensitivity);
        let smoothing = (!self.smoothing.is_none()).then_some(self.smoothing);
        (fill.is_some() || smoothing.is_some()).then_some(Effect { fill, smoothing })
    }

    /// Whether streams change under it.
    pub fn changes(&self) -> bool {
        self.effect().is_some()
    }
}

/// Channels processing never touches: the moving mask and the channels
/// worked out from others.
const UNPROCESSED: &[Channel] = &[
    Channel::Moving,
    Channel::Grade,
    Channel::GapSpeed,
    Channel::NpPower,
    Channel::Xpower,
];

impl ProcessingOptions {
    /// Why the options cannot be used, if they cannot.
    pub fn problem(&self) -> Option<String> {
        let params = std::iter::once(&self.global).chain(self.rules.iter().map(|r| &r.params));
        for p in params {
            if p.sensitivity.is_some_and(|s| !(0.5..=20.0).contains(&s)) {
                return Some("sensitivity must be 0.5 to 20".into());
            }
            if p.smoothing.is_some_and(|s| s.window_s > 600) {
                return Some("smoothing windows can be at most 600 s".into());
            }
        }
        if self
            .rules
            .iter()
            .any(|r| r.sport.is_none() && r.channel.is_none())
        {
            return Some("a rule needs a sport, a stream or both".into());
        }
        if self
            .rules
            .iter()
            .any(|r| r.sub_sport.is_some() && r.sport.is_none())
        {
            return Some("a rule with a sub-sport needs its sport".into());
        }
        None
    }

    /// What applies to `channel` of a `sport` (`sub_sport`) activity.
    pub fn resolve(&self, sport: Sport, sub_sport: Option<&str>, channel: Channel) -> Resolved {
        let mut matching: Vec<&ProcessingRule> = self
            .rules
            .iter()
            .filter(|r| r.matches(sport, sub_sport, channel))
            .collect();
        matching.sort_by_key(|r| r.rank());
        let params = matching
            .iter()
            .fold(self.global.clone(), |under, r| r.params.over(&under));
        let d = Resolved::default();
        Resolved {
            detect: params.detect.unwrap_or(d.detect),
            sensitivity: params.sensitivity.unwrap_or(d.sensitivity),
            fix: params.fix.unwrap_or(d.fix),
            smoothing: params.smoothing.unwrap_or(d.smoothing),
        }
    }

    /// What the options do to each of `channels` of a `sport`
    /// (`sub_sport`) activity, for the channels they change.
    pub fn effects(
        &self,
        sport: Sport,
        sub_sport: Option<&str>,
        channels: impl IntoIterator<Item = Channel>,
    ) -> BTreeMap<Channel, Effect> {
        channels
            .into_iter()
            .filter(|c| !UNPROCESSED.contains(c))
            .filter_map(|c| Some((c, self.resolve(sport, sub_sport, c).effect()?)))
            .collect()
    }

    /// Whether any stream of a `sport` (`sub_sport`) activity changes.
    pub fn changes(&self, sport: Sport, sub_sport: Option<&str>) -> bool {
        !self
            .effects(sport, sub_sport, Channel::ALL.iter().copied())
            .is_empty()
    }

    /// Whether the options are the defaults, which change no stream.
    pub fn is_default(&self) -> bool {
        self == &ProcessingOptions::default()
    }
}

/// Which samples of each channel were edited by hand, so processing
/// leaves them as they are.
pub type Pinned = BTreeMap<Channel, Vec<bool>>;

/// `s` as the options make it for a `sport` (`sub_sport`) activity:
/// anomalies filled where asked for, then each stream smoothed. Detection
/// reads the streams as they came in.
pub fn process(
    s: &Streams,
    options: &ProcessingOptions,
    sport: Sport,
    sub_sport: Option<&str>,
    pinned: &Pinned,
) -> Streams {
    let mut out = s.clone();
    let no_pins = Vec::new();
    let pins = |c: Channel| pinned.get(&c).unwrap_or(&no_pins);
    for (c, effect) in options.effects(sport, sub_sport, s.channels().map(|(c, _)| c)) {
        let mut values = s.get(c).unwrap_or_default().to_vec();
        if let Some(sensitivity) = effect.fill {
            let found = anomalies::detect(s, sport, rule_channel(c), sensitivity);
            values = anomalies::fill(&values, &found, pins(c));
        }
        if let Some(smoothing) = effect.smoothing {
            values = smoothing::smooth(&values, &smoothing, pins(c));
        }
        out.insert(c, values);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smoothing::SmoothMethod;

    fn smooth_by(window_s: u32) -> Option<Smoothing> {
        Some(Smoothing {
            method: SmoothMethod::Mean,
            window_s,
        })
    }

    fn rule(
        sport: Option<Sport>,
        sub_sport: Option<&str>,
        channel: Option<Channel>,
        params: ProcessingParams,
    ) -> ProcessingRule {
        ProcessingRule {
            sport,
            sub_sport: sub_sport.map(str::to_string),
            channel,
            params,
        }
    }

    #[test]
    fn defaults_flag_and_change_nothing() {
        let o = ProcessingOptions::default();
        let r = o.resolve(Sport::Run, None, Channel::Hr);
        assert!(r.detect && r.fix == FixMode::Flag && r.smoothing.is_none());
        assert!(!o.changes(Sport::Run, None));
        assert!(o.is_default());
    }

    #[test]
    fn the_most_specific_rule_wins_field_by_field() {
        let o = ProcessingOptions {
            global: ProcessingParams {
                smoothing: smooth_by(3),
                sensitivity: Some(5.0),
                ..Default::default()
            },
            rules: vec![
                rule(
                    Some(Sport::Swim),
                    None,
                    None,
                    ProcessingParams {
                        smoothing: smooth_by(0),
                        ..Default::default()
                    },
                ),
                rule(
                    None,
                    None,
                    Some(Channel::Speed),
                    ProcessingParams {
                        smoothing: smooth_by(5),
                        fix: Some(FixMode::Fill),
                        ..Default::default()
                    },
                ),
                rule(
                    Some(Sport::Run),
                    Some("treadmill"),
                    Some(Channel::Speed),
                    ProcessingParams {
                        smoothing: smooth_by(30),
                        ..Default::default()
                    },
                ),
            ],
        };
        let window = |sport, sub, c| o.resolve(sport, sub, c).smoothing.window_s;
        assert_eq!(window(Sport::Run, None, Channel::Hr), 3, "global");
        assert_eq!(window(Sport::Swim, None, Channel::Hr), 0, "sport");
        // A stream's rule beats a sport's.
        assert_eq!(window(Sport::Swim, None, Channel::Speed), 5);
        assert_eq!(window(Sport::Run, None, Channel::Speed), 5);
        let treadmill = o.resolve(Sport::Run, Some("treadmill"), Channel::Speed);
        assert_eq!(treadmill.smoothing.window_s, 30);
        // Fields the treadmill rule leaves unset come from those under it.
        assert_eq!(treadmill.fix, FixMode::Fill);
        assert_eq!(treadmill.sensitivity, 5.0);
    }

    #[test]
    fn longitude_follows_latitudes_rules() {
        let o = ProcessingOptions {
            rules: vec![rule(
                None,
                None,
                Some(Channel::Lat),
                ProcessingParams {
                    smoothing: smooth_by(5),
                    ..Default::default()
                },
            )],
            ..Default::default()
        };
        assert_eq!(
            o.resolve(Sport::Run, None, Channel::Lon).smoothing.window_s,
            5
        );
    }

    #[test]
    fn effects_name_only_the_streams_that_change() {
        let o = ProcessingOptions {
            global: ProcessingParams {
                sensitivity: Some(3.0),
                ..Default::default()
            },
            rules: vec![
                rule(
                    Some(Sport::Bike),
                    None,
                    Some(Channel::Power),
                    ProcessingParams {
                        smoothing: smooth_by(5),
                        ..Default::default()
                    },
                ),
                rule(
                    None,
                    None,
                    Some(Channel::Hr),
                    ProcessingParams {
                        fix: Some(FixMode::Fill),
                        ..Default::default()
                    },
                ),
            ],
        };
        let channels = [Channel::Power, Channel::Hr, Channel::Speed, Channel::Moving];
        let bike = o.effects(Sport::Bike, None, channels);
        assert_eq!(bike.len(), 2, "{bike:?}");
        assert_eq!(bike[&Channel::Power].smoothing, smooth_by(5));
        // Sensitivity counts only where anomalies are filled.
        assert_eq!(bike[&Channel::Power].fill, None);
        assert_eq!(bike[&Channel::Hr].fill, Some(3.0));
        // Only the channels asked about.
        assert!(o.effects(Sport::Bike, None, [Channel::Speed]).is_empty());
        let run = o.effects(Sport::Run, None, channels);
        assert_eq!(run.keys().copied().collect::<Vec<_>>(), [Channel::Hr]);
    }

    #[test]
    fn rules_need_a_sport_or_a_stream() {
        let mut o = ProcessingOptions::default();
        o.rules
            .push(rule(None, None, None, ProcessingParams::default()));
        assert!(o.problem().is_some());
        o.rules[0] = rule(
            None,
            Some("treadmill"),
            Some(Channel::Speed),
            Default::default(),
        );
        assert!(o.problem().is_some());
        o.rules[0].sport = Some(Sport::Run);
        assert_eq!(o.problem(), None);
        o.global.sensitivity = Some(0.0);
        assert!(o.problem().is_some());
    }

    #[test]
    fn processing_fills_and_smooths_but_keeps_pins() {
        let mut hr: Vec<f32> = (0..60).map(|i| 140.0 + (i % 3) as f32).collect();
        hr[30] = 200.0;
        let mut s = Streams::new(60);
        s.insert(Channel::Hr, hr.clone());
        s.insert(Channel::Moving, vec![1.0; 60]);

        let flag_only = process(
            &s,
            &ProcessingOptions::default(),
            Sport::Run,
            None,
            &Pinned::new(),
        );
        assert_eq!(flag_only.get(Channel::Hr).unwrap()[30], 200.0);

        let fill = ProcessingOptions {
            global: ProcessingParams {
                fix: Some(FixMode::Fill),
                ..Default::default()
            },
            ..Default::default()
        };
        let filled = process(&s, &fill, Sport::Run, None, &Pinned::new());
        let v = filled.get(Channel::Hr).unwrap()[30];
        assert!((140.0..=142.0).contains(&v), "{v}");
        assert_eq!(filled.get(Channel::Moving), s.get(Channel::Moving));

        let mut pins = Pinned::new();
        let mut at_30 = vec![false; 60];
        at_30[30] = true;
        pins.insert(Channel::Hr, at_30);
        let kept = process(&s, &fill, Sport::Run, None, &pins);
        assert_eq!(kept.get(Channel::Hr).unwrap()[30], 200.0);
    }
}
