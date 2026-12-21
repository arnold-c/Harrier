use serde::Serialize;
use specta::Type;

/// The error every command returns. The UI shows `message`.
#[derive(Debug, Clone, Serialize, Type)]
pub struct AppError {
    pub message: String,
}

impl<E: std::fmt::Display> From<E> for AppError {
    fn from(e: E) -> Self {
        Self {
            message: e.to_string(),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
