//! The commands, by area. Each module defines its commands with
//! [`commands!`]; this module finds them by name.

use serde_json::Value;

use crate::rpc::Reply;
use crate::{AppResult, Host, Session};

/// Defines a module's commands, each a function of the [`Session`] and
/// its arguments returning an [`AppResult`](crate::AppResult), and
/// alongside them:
///
/// - `SIGNATURES`, the commands' names with their arguments' names;
/// - `dispatch`, which calls one by name with its arguments as a JSON
///   object keyed in camelCase (as Tauri sends them);
/// - `specta_functions`, their types for the TypeScript bindings. With
///   `raw;` first, the commands answer in raw bytes and are left out of
///   the bindings.
///
/// Doc comments on a command go into the bindings.
macro_rules! commands {
    (@items $kind:ident $(
        $(#[$meta:meta])*
        fn $name:ident($state:ident: &Session $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty $body:block
    )*) => {
        $(
            $(#[$meta])*
            #[specta::specta]
            fn $name($state: &Session $(, $arg: $ty)*) -> $ret $body
        )*

        pub(crate) const SIGNATURES: &[(&str, &[&str])] =
            &[$((stringify!($name), &[$(stringify!($arg)),*])),*];

        pub(crate) fn dispatch(
            host: &$crate::Session,
            name: &str,
            args: serde_json::Value,
        ) -> Option<$crate::AppResult<$crate::rpc::Reply>> {
            match name {
                $(stringify!($name) => Some({
                    #[derive(serde::Deserialize)]
                    #[serde(rename_all = "camelCase")]
                    struct Args {
                        $($arg: $ty,)*
                    }
                    $crate::rpc::args::<Args>(args).and_then(|Args { $($arg,)* }| {
                        $crate::rpc::IntoReply::into_reply($name(host $(, $arg)*)?)
                    })
                }),)*
                _ => None,
            }
        }

        commands!(@specta $kind [$($name),*]);
    };
    (@specta typed [$($name:ident),*]) => {
        pub(crate) fn specta_functions(
            types: &mut specta::Types,
        ) -> Vec<specta::datatype::Function> {
            specta::function::collect_functions![$($name),*](types)
        }
    };
    (@specta raw [$($name:ident),*]) => {
        pub(crate) fn specta_functions(_: &mut specta::Types) -> Vec<specta::datatype::Function> {
            Vec::new()
        }
    };
    (raw; $($commands:tt)*) => {
        commands!(@items raw $($commands)*);
    };
    ($($commands:tt)*) => {
        commands!(@items typed $($commands)*);
    };
}

pub mod activity;
pub mod bike_link;
pub mod calendar;
pub mod equipment;
pub mod garmin;
pub mod groups;
pub mod layout;
pub mod library;
pub mod merge;
pub mod metrics;
pub mod planner;
pub mod profile;
pub mod raw;
pub mod review;
pub mod scripts;
pub mod segments;
pub mod training;

type Signatures = &'static [(&'static str, &'static [&'static str])];
type Dispatch = fn(&Session, &str, Value) -> Option<AppResult<Reply>>;
type SpectaFunctions = fn(&mut specta::Types) -> Vec<specta::datatype::Function>;

/// A module's commands.
struct Module {
    signatures: Signatures,
    dispatch: Dispatch,
    specta_functions: SpectaFunctions,
}

macro_rules! modules {
    ($($module:ident),* $(,)?) => {
        &[$(Module {
            signatures: $module::SIGNATURES,
            dispatch: $module::dispatch,
            specta_functions: $module::specta_functions,
        }),*]
    };
}

/// Every module's commands, in the order the bindings list them.
const MODULES: &[Module] = modules![
    activity, library, garmin, equipment, bike_link, calendar, review, merge, groups, profile,
    metrics, segments, layout, scripts, planner, training, raw,
];

/// Every command's name, with its arguments' names as Rust spells them
/// (snake_case; they are sent in camelCase).
pub fn signatures() -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
    MODULES.iter().flat_map(|m| m.signatures.iter().copied())
}

/// Whether `name` is a command defined here.
pub fn is_command(name: &str) -> bool {
    signatures().any(|(n, _)| n == name)
}

/// Runs the command `name` with `args`, a JSON object keyed in camelCase
/// (or `null` for none). `None` when there is no such command.
pub fn dispatch(host: &Host, name: &str, args: Value) -> Option<AppResult<Reply>> {
    let module = MODULES
        .iter()
        .find(|m| m.signatures.iter().any(|(n, _)| *n == name))?;
    (module.dispatch)(&host.session(), name, args)
}

/// The typed commands' signatures and docs, for the TypeScript bindings.
pub fn specta_functions(types: &mut specta::Types) -> Vec<specta::datatype::Function> {
    MODULES
        .iter()
        .flat_map(|m| (m.specta_functions)(types))
        .collect()
}
