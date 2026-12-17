//! Structured workouts for Harrier: steps and repeat blocks with targets,
//! an intervals.icu-style text format, target resolution on a date, and
//! load estimates for plans.

pub mod estimate;
pub mod library;
pub mod model;
pub mod planned;
pub mod resolve;
pub mod scale;
pub mod text;

pub use estimate::{Estimate, PreviewStep};
pub use library::{LibraryWorkout, builtin_workout, builtin_workouts};
pub use model::{
    StepIntensity, StepLength, StepTarget, TargetKind, ValueRange, Workout, WorkoutBlock,
    WorkoutItem, WorkoutStep,
};
pub use planned::{PlannedSource, PlannedStatus, PlannedWorkout};
pub use resolve::{Context, Measure, ResolvedTarget};
pub use scale::scale;
pub use text::{ParseError, parse_steps, print_steps};
