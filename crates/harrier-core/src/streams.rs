use std::collections::BTreeMap;

use crate::Channel;

/// Columnar 1 Hz channels of one activity. Every channel has the same length;
/// a missing sample is `NaN`, never zero, so gaps draw as breaks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Streams {
    len: usize,
    channels: BTreeMap<Channel, Vec<f32>>,
}

impl Streams {
    pub fn new(len: usize) -> Self {
        Self {
            len,
            channels: BTreeMap::new(),
        }
    }

    /// Number of samples, which is also the elapsed duration in seconds.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Adds or replaces a channel.
    ///
    /// # Panics
    /// If `values` does not have `self.len()` samples.
    pub fn insert(&mut self, channel: Channel, values: Vec<f32>) {
        assert_eq!(
            values.len(),
            self.len,
            "channel {channel} has the wrong length"
        );
        self.channels.insert(channel, values);
    }

    pub fn get(&self, channel: Channel) -> Option<&[f32]> {
        self.channels.get(&channel).map(Vec::as_slice)
    }

    pub fn has(&self, channel: Channel) -> bool {
        self.channels.contains_key(&channel)
    }

    pub fn channels(&self) -> impl Iterator<Item = (Channel, &[f32])> {
        self.channels.iter().map(|(c, v)| (*c, v.as_slice()))
    }

    pub fn remove(&mut self, channel: Channel) -> Option<Vec<f32>> {
        self.channels.remove(&channel)
    }

    /// Seconds flagged as moving, or the full length when there is no mask.
    pub fn moving_seconds(&self) -> usize {
        self.get(Channel::Moving)
            .map(|m| m.iter().filter(|v| **v > 0.5).count())
            .unwrap_or(self.len)
    }
}

/// Mean of the finite values, or `None` when there are none.
pub fn finite_mean(values: &[f32]) -> Option<f64> {
    let (sum, n) = values
        .iter()
        .filter(|v| v.is_finite())
        .fold((0.0f64, 0usize), |(s, n), v| (s + *v as f64, n + 1));
    (n > 0).then(|| sum / n as f64)
}

/// Maximum of the finite values, or `None` when there are none.
pub fn finite_max(values: &[f32]) -> Option<f64> {
    values
        .iter()
        .filter(|v| v.is_finite())
        .fold(None, |m: Option<f32>, v| Some(m.map_or(*v, |m| m.max(*v))))
        .map(f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_skip_gaps() {
        let v = [1.0, f32::NAN, 3.0];
        assert_eq!(finite_mean(&v), Some(2.0));
        assert_eq!(finite_max(&v), Some(3.0));
        assert_eq!(finite_mean(&[f32::NAN]), None);
    }

    #[test]
    #[should_panic]
    fn rejects_wrong_length() {
        Streams::new(3).insert(Channel::Hr, vec![1.0]);
    }

    #[test]
    fn moving_seconds_defaults_to_length() {
        let mut s = Streams::new(4);
        assert_eq!(s.moving_seconds(), 4);
        s.insert(Channel::Moving, vec![1.0, 0.0, 1.0, 0.0]);
        assert_eq!(s.moving_seconds(), 2);
    }
}
