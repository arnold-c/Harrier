//! Binary envelope for request results, so stream arrays cross IPC as raw
//! `f32` instead of JSON.
//!
//! Layout: `u32` little-endian header length `H`, `H` bytes of JSON
//! ([`BinaryHeader`]), zero padding to a multiple of 4, then the `f32`
//! little-endian arrays. Every streams series has its `x` and `y` emptied
//! in the header; their data follow in order (`x` then `y`, series by
//! series, result by result), each `lengths[i]` long.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::request::{DataResult, ResultEnvelope};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BinaryHeader {
    pub results: Vec<ResultEnvelope>,
    /// Point count of each streams series, in order.
    pub lengths: Vec<u32>,
}

pub fn encode(results: Vec<ResultEnvelope>) -> Vec<u8> {
    let mut data: Vec<u8> = Vec::new();
    let mut lengths = Vec::new();
    let results: Vec<ResultEnvelope> = results
        .into_iter()
        .map(|mut r| {
            if let DataResult::Streams { series, .. } = &mut r.result {
                for s in series.iter_mut() {
                    lengths.push(s.x.len() as u32);
                    for v in s.x.iter().chain(&s.y) {
                        data.extend_from_slice(&v.to_le_bytes());
                    }
                    s.x.clear();
                    s.y.clear();
                }
            }
            r
        })
        .collect();
    let header = serde_json::to_vec(&BinaryHeader { results, lengths }).expect("results serialise");
    let mut out = Vec::with_capacity(4 + header.len() + 3 + data.len());
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out.extend_from_slice(&data);
    out
}

/// The inverse of [`encode`], for tests and Rust clients.
pub fn decode(bytes: &[u8]) -> Option<Vec<ResultEnvelope>> {
    let h = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?) as usize;
    let header: BinaryHeader = serde_json::from_slice(bytes.get(4..4 + h)?).ok()?;
    let mut offset = (4 + h).div_ceil(4) * 4;
    let mut lengths = header.lengths.into_iter();
    let mut read = |n: usize| -> Option<Vec<f32>> {
        let chunk = bytes.get(offset..offset + n * 4)?;
        offset += n * 4;
        Some(
            chunk
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect(),
        )
    };
    let mut results = header.results;
    for r in &mut results {
        if let DataResult::Streams { series, .. } = &mut r.result {
            for s in series.iter_mut() {
                let n = lengths.next()? as usize;
                s.x = read(n)?;
                s.y = read(n)?;
            }
        }
    }
    Some(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request::{Series, XAxis};
    use harrier_core::{Channel, StreamKey};

    #[test]
    fn round_trips_with_gaps() {
        let results = vec![
            ResultEnvelope {
                id: "a".into(),
                result: DataResult::Laps {
                    laps: vec![],
                    parts: vec![],
                },
            },
            ResultEnvelope {
                id: "b".into(),
                result: DataResult::Streams {
                    x_axis: XAxis::Time,
                    length: 3,
                    series: vec![
                        Series {
                            channel: Channel::Hr.into(),
                            unit: None,
                            x: vec![0.0, 1.0, 2.0],
                            y: vec![120.0, f32::NAN, 125.0],
                        },
                        Series {
                            channel: StreamKey::Field("Form Power".into()),
                            unit: Some("Watts".into()),
                            x: vec![0.0],
                            y: vec![200.0],
                        },
                    ],
                },
            },
        ];
        let bytes = encode(results.clone());
        let h = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
        assert_eq!((4 + h).div_ceil(4) * 4 + 4 * (3 + 3 + 1 + 1), bytes.len());
        let back = decode(&bytes).unwrap();
        assert_eq!(back[0], results[0]);
        let DataResult::Streams { series, .. } = &back[1].result else {
            panic!()
        };
        assert_eq!(series[0].x, vec![0.0, 1.0, 2.0]);
        assert!(series[0].y[1].is_nan());
        assert_eq!(series[1].y, vec![200.0]);
        assert_eq!(series[1].channel, StreamKey::Field("Form Power".into()));
        assert_eq!(series[1].unit.as_deref(), Some("Watts"));
    }
}
