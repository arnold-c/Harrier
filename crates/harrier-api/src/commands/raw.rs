//! Commands answered in raw bytes, for streams. They are not in the typed
//! bindings; the UI calls them in `api/client.ts` and decodes them in
//! `api/raw.ts`.

use harrier_core::{ActivityId, Channel};
use harrier_query::RequestEnvelope;

use crate::rpc::Raw;
use crate::{AppResult, Session};

commands! {
    raw;

    /// Full-resolution channels as raw bytes: `u32` sample count, `u32` channel
    /// count, then per channel a `u32` name length, the UTF-8 name, padding to
    /// 4 bytes and `count` little-endian `f32`s.
    fn get_streams(state: &Session, id: ActivityId, channels: Vec<Channel>) -> AppResult<Raw> {
        let s = state.lib.streams(id, &channels)?;
        let cols: Vec<(Channel, &[f32])> = s.channels().collect();
        let mut out = Vec::new();
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(&(cols.len() as u32).to_le_bytes());
        for (c, v) in cols {
            let name = c.as_str().as_bytes();
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.extend_from_slice(name);
            while out.len() % 4 != 0 {
                out.push(0);
            }
            for x in v {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
        Ok(Raw(out))
    }

    /// Resolves chart data requests in the binary envelope (stream arrays as
    /// raw `f32`).
    fn resolve_requests_raw(state: &Session, requests: Vec<RequestEnvelope>) -> AppResult<Raw> {
        Ok(Raw(harrier_query::binary::encode(
            harrier_query::resolve_all(&state.lib, &requests),
        )))
    }
}
