//! Core domain model, JSON storage, and runner logic for training sessions.
//!
//! Each training session is stored as a uniquely-named JSON file inside the
//! `training-sessions` folder of the active user profile:
//! `user-profiles/<profile>/training-sessions/<session-name>.json`.
//!
//! All session name uniqueness checks are case-insensitive.

mod model;
mod runner;
mod storage;

pub use model::{
    SessionExercise, SessionItem, TrainingSession, TrainingSessionError, format_duration,
    format_weight, validate_session, validate_session_name,
};
pub use runner::{
    ActiveSession, CompletedStep, DEFAULT_GRACE_PERIOD_SECS, ExerciseTimer, LoopProgress,
    SessionStep, StepAlteration, TimerPhase, flatten_session,
};
pub use storage::{SessionLoadWarning, TrainingSessionStore};
