//! Structured workouts for Harrier: steps and repeat blocks with targets,
//! an intervals.icu-style text format, target resolution on a date, and
//! load estimates for plans.

pub mod estimate;
pub mod fit;
pub mod library;
pub mod lifts;
pub mod model;
pub mod plan;
pub mod plan_text;
pub mod planned;
pub mod resolve;
pub mod scale;
pub mod taper;
pub mod templates;
pub mod text;

pub use estimate::{Estimate, PreviewStep, TargetLevel, TargetScale};
pub use library::{LibraryWorkout, builtin_workout, builtin_workouts};
pub use lifts::lifts;
pub use model::{
    StepIntensity, StepLength, StepTarget, TargetKind, ValueRange, Workout, WorkoutBlock,
    WorkoutItem, WorkoutStep,
};
pub use plan::{PhaseKind, PlanPhase, PlanSlot, PlanSpec, PlannedSlot};
pub use planned::{PlannedSource, PlannedStatus, PlannedWorkout};
pub use resolve::{Context, Measure, ResolvedTarget};
pub use scale::scale;
pub use templates::{PlanTemplate, builtin_template, builtin_templates};
pub use text::{ParseError, parse_steps, print_steps};
