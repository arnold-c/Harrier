//! Stream codec: little-endian `f32` arrays compressed with zstd.

use crate::{Result, StoreError};

/// Name stored in `stream.codec` for this encoding.
pub const F32_ZSTD: &str = "f32le-zstd";

const LEVEL: i32 = 3;

pub fn encode(values: &[f32]) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    zstd::encode_all(bytes.as_slice(), LEVEL).map_err(|e| StoreError::Codec(e.to_string()))
}

pub fn decode(codec: &str, data: &[u8]) -> Result<Vec<f32>> {
    if codec != F32_ZSTD {
        return Err(StoreError::Codec(format!("unknown codec {codec}")));
    }
    let bytes = zstd::decode_all(data).map_err(|e| StoreError::Codec(e.to_string()))?;
    if bytes.len() % 4 != 0 {
        return Err(StoreError::Codec("length is not a multiple of 4".into()));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn round_trips(values in proptest::collection::vec(any::<f32>(), 0..2000)) {
            let back = decode(F32_ZSTD, &encode(&values).unwrap()).unwrap();
            prop_assert_eq!(
                back.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                values.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn rejects_unknown_codec() {
        assert!(decode("raw", &[]).is_err());
    }
}
