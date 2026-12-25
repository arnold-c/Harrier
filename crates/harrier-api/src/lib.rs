//! The commands the Harrier desktop app and `harrier-server` answer, and
//! the [`Host`] they run in.
//!
//! Each command is defined once, in [`commands`], as a function of the
//! host and its arguments. The app's IPC and the server's HTTP both call
//! it by name through [`commands::dispatch`], with the arguments as a JSON
//! object keyed in camelCase, as Tauri sends them. The same definitions
//! give the app its typed TypeScript bindings
//! ([`commands::specta_functions`]).

pub mod commands;
mod connect;
mod error;
mod host;
mod lock;
mod origin;
pub mod rpc;
mod session;

pub use connect::{Closing, check_server, tell_server_closing};
pub use error::{AppError, AppResult};
pub use host::{Events, Host};
pub use lock::LOCK_FILE;
pub use origin::{origin_from_input, parse_origin};
pub use session::Session;
