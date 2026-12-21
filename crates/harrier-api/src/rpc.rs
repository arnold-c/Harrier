//! Commands called by name: their arguments and their replies.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{AppError, AppResult};

/// A command's answer: JSON, or raw bytes for the commands that send
/// streams in a binary layout.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

/// Raw bytes answering a command, sent as they are rather than as JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Raw(pub Vec<u8>);

/// What a command returns, as a [`Reply`].
pub trait IntoReply {
    fn into_reply(self) -> AppResult<Reply>;
}

impl<T: Serialize> IntoReply for T {
    fn into_reply(self) -> AppResult<Reply> {
        Ok(Reply::Json(serde_json::to_value(self)?))
    }
}

impl IntoReply for Raw {
    fn into_reply(self) -> AppResult<Reply> {
        Ok(Reply::Bytes(self.0))
    }
}

/// A command's arguments from the object sent with it. A command without
/// arguments may be sent `null`.
pub(crate) fn args<T: DeserializeOwned>(args: Value) -> AppResult<T> {
    let args = match args {
        Value::Null => Value::Object(Default::default()),
        args => args,
    };
    serde_json::from_value(args).map_err(|e| AppError {
        message: format!("invalid arguments: {e}"),
    })
}
