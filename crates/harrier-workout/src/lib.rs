//! Structured workouts for Harrier: steps and repeat blocks with targets,
//! an intervals.icu-style text format, and the tools plans are built from.

pub mod model;
pub mod text;

pub use model::{
    StepIntensity, StepLength, StepTarget, TargetKind, ValueRange, Workout, WorkoutBlock,
    WorkoutItem, WorkoutStep,
};
pub use text::{ParseError, parse_steps, print_steps};
