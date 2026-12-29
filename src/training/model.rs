use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt;

/// A single exercise entry within a training session or loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionExercise {
    /// Name of the exercise (typically matches a folder in `exercise-library`).
    pub exercise_name: String,
    /// Number of repetitions per set.
    pub repetitions: u32,
    /// Number of sets to perform.
    pub sets: u32,
    /// Optional weight in kilograms (`None` indicates no weights / bodyweight).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f32>,
    /// Optional duration per set in seconds (`None` indicates no specified duration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<u32>,
    /// 0-based display and execution order within the session or loop.
    pub order: u32,
}

impl SessionExercise {
    /// Formats a concise human-readable description of this exercise entry.
    pub fn format_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.repetitions > 0 {
            parts.push(format!("{}x {}", self.repetitions, self.exercise_name));
        } else {
            parts.push(self.exercise_name.clone());
        }

        let sets_label = if self.sets == 1 { "set" } else { "sets" };
        parts.push(format!("{} {}", self.sets, sets_label));

        if let Some(weight) = self.weight_kg {
            parts.push(format_weight(Some(weight)));
        }
        if let Some(duration) = self.duration_secs {
            parts.push(format_duration(Some(duration)));
        }

        parts.join(", ")
    }
}

/// An ordered element inside a training session: either a standalone exercise or a loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionItem {
    Exercise(SessionExercise),
    Loop {
        /// 0-based display and execution order within the session.
        order: u32,
        /// Number of times to repeat all exercises in this loop.
        sets: u32,
        /// Ordered exercises performed in sequence during each loop iteration.
        exercises: Vec<SessionExercise>,
    },
}

impl SessionItem {
    /// Returns the `order` field of this item.
    pub fn order(&self) -> u32 {
        match self {
            Self::Exercise(entry) => entry.order,
            Self::Loop { order, .. } => *order,
        }
    }

    /// Sets the `order` field of this item.
    pub fn set_order(&mut self, new_order: u32) {
        match self {
            Self::Exercise(entry) => entry.order = new_order,
            Self::Loop { order, .. } => *order = new_order,
        }
    }

    /// Formats a concise human-readable summary of this item.
    pub fn format_summary(&self) -> String {
        match self {
            Self::Exercise(entry) => entry.format_summary(),
            Self::Loop {
                sets, exercises, ..
            } => {
                let inner = exercises
                    .iter()
                    .map(SessionExercise::format_summary)
                    .collect::<Vec<_>>()
                    .join("; ");
                let loops_label = if *sets == 1 { "loop" } else { "loops" };
                format!("({inner}) in {sets} {loops_label}")
            }
        }
    }
}

/// A saved training session definition belonging to a user profile.
///
/// # Example
///
/// ```
/// use training_manager::training::{SessionExercise, SessionItem, TrainingSession};
///
/// let session = TrainingSession {
///     name: "Core and Strength".into(),
///     description: "Quick circuit followed by deadlifts.".into(),
///     items: vec![
///         SessionItem::Loop {
///             order: 0,
///             sets: 3,
///             exercises: vec![
///                 SessionExercise {
///                     exercise_name: "sit-ups".into(),
///                     repetitions: 15,
///                     sets: 1,
///                     weight_kg: None,
///                     duration_secs: None,
///                     order: 0,
///                 },
///                 SessionExercise {
///                     exercise_name: "push-ups".into(),
///                     repetitions: 10,
///                     sets: 1,
///                     weight_kg: None,
///                     duration_secs: None,
///                     order: 1,
///                 },
///             ],
///         },
///         SessionItem::Exercise(SessionExercise {
///             exercise_name: "deadlift".into(),
///             repetitions: 5,
///             sets: 3,
///             weight_kg: Some(60.0),
///             duration_secs: None,
///             order: 1,
///         }),
///     ],
/// };
/// assert_eq!(session.total_steps(), 9);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrainingSession {
    /// Unique name of the session (used as `<name>.json` filename).
    pub name: String,
    /// Optional description or notes for the session.
    #[serde(default)]
    pub description: String,
    /// Ordered list of exercises and loops.
    pub items: Vec<SessionItem>,
}

impl TrainingSession {
    /// Produces a compact plain-text representation matching the spec format.
    pub fn format_summary(&self) -> String {
        self.items
            .iter()
            .map(SessionItem::format_summary)
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Counts the total number of individual exercise sets when loops are expanded.
    pub fn total_steps(&self) -> usize {
        self.items
            .iter()
            .map(|item| match item {
                SessionItem::Exercise(ex) => ex.sets as usize,
                SessionItem::Loop {
                    sets, exercises, ..
                } => {
                    let per_loop: usize = exercises.iter().map(|ex| ex.sets as usize).sum();
                    per_loop * (*sets as usize)
                }
            })
            .sum()
    }

    /// Counts the number of exercise entries (not expanded by sets or loops).
    pub fn exercise_count(&self) -> usize {
        self.items
            .iter()
            .map(|item| match item {
                SessionItem::Exercise(_) => 1,
                SessionItem::Loop { exercises, .. } => exercises.len(),
            })
            .sum()
    }

    /// Sorts items and loop exercises by their `order` values and reindexes sequentially from 0.
    pub fn normalize_order(&mut self) {
        self.items.sort_by_key(SessionItem::order);
        for (idx, item) in self.items.iter_mut().enumerate() {
            item.set_order(idx as u32);
            if let SessionItem::Loop { exercises, .. } = item {
                exercises.sort_by_key(|ex| ex.order);
                for (ex_idx, ex) in exercises.iter_mut().enumerate() {
                    ex.order = ex_idx as u32;
                }
            }
        }
    }
}

/// Errors produced when validating or persisting training sessions.
#[derive(Debug)]
pub enum TrainingSessionError {
    /// The session name is empty or contains invalid filename characters.
    InvalidName(String),
    /// Another session already uses the same name (case-insensitive).
    DuplicateName(String),
    /// The requested session JSON file does not exist.
    NotFound(String),
    /// The session contents failed domain validation.
    InvalidSession(String),
    /// Failed to serialize or deserialize session JSON.
    Serialization {
        context: String,
        source: serde_json::Error,
    },
    /// Underlying filesystem error.
    Io {
        context: String,
        source: std::io::Error,
    },
}

impl fmt::Display for TrainingSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(reason) => write!(f, "Invalid session name: {reason}"),
            Self::DuplicateName(name) => {
                write!(f, "A training session named '{name}' already exists.")
            }
            Self::NotFound(name) => write!(f, "Training session '{name}' was not found."),
            Self::InvalidSession(reason) => write!(f, "Invalid training session: {reason}"),
            Self::Serialization { context, source } => write!(f, "{context}: {source}"),
            Self::Io { context, source } => write!(f, "{context}: {source}"),
        }
    }
}

impl Error for TrainingSessionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Serialization { source, .. } => Some(source),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Validates and trims a training session name for safe use as `<name>.json`.
pub fn validate_session_name(raw_name: &str) -> Result<String, TrainingSessionError> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err(TrainingSessionError::InvalidName(
            "name cannot be empty.".into(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(TrainingSessionError::InvalidName(
            "name cannot be '.' or '..'.".into(),
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains('\0') {
        return Err(TrainingSessionError::InvalidName(
            "name cannot contain path separators or null characters.".into(),
        ));
    }
    if trimmed.to_ascii_lowercase().ends_with(".json") {
        return Err(TrainingSessionError::InvalidName(
            "do not include the '.json' extension in the session name.".into(),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_exercise_entry(
    entry: &SessionExercise,
    location: &str,
) -> Result<SessionExercise, TrainingSessionError> {
    let name = entry.exercise_name.trim();
    if name.is_empty() {
        return Err(TrainingSessionError::InvalidSession(format!(
            "{location}: exercise name cannot be empty."
        )));
    }
    if entry.sets == 0 {
        return Err(TrainingSessionError::InvalidSession(format!(
            "{location} ('{name}'): sets must be at least 1."
        )));
    }
    if let Some(weight) = entry.weight_kg {
        if !weight.is_finite() || weight < 0.0 {
            return Err(TrainingSessionError::InvalidSession(format!(
                "{location} ('{name}'): weight must be a non-negative number."
            )));
        }
    }
    if let Some(duration) = entry.duration_secs {
        if duration == 0 {
            return Err(TrainingSessionError::InvalidSession(format!(
                "{location} ('{name}'): duration must be at least 1 second."
            )));
        }
    }

    Ok(SessionExercise {
        exercise_name: name.to_string(),
        repetitions: entry.repetitions,
        sets: entry.sets,
        weight_kg: entry.weight_kg,
        duration_secs: entry.duration_secs,
        order: entry.order,
    })
}

/// Validates and normalizes a [`TrainingSession`], returning a cleaned copy ready for storage.
pub fn validate_session(
    session: &TrainingSession,
) -> Result<TrainingSession, TrainingSessionError> {
    let name = validate_session_name(&session.name)?;
    if session.items.is_empty() {
        return Err(TrainingSessionError::InvalidSession(
            "add at least one exercise or loop.".into(),
        ));
    }

    let mut items = Vec::with_capacity(session.items.len());
    for (idx, item) in session.items.iter().enumerate() {
        match item {
            SessionItem::Exercise(entry) => {
                let valid = validate_exercise_entry(entry, &format!("Item {}", idx + 1))?;
                items.push(SessionItem::Exercise(valid));
            }
            SessionItem::Loop {
                order,
                sets,
                exercises,
            } => {
                if *sets == 0 {
                    return Err(TrainingSessionError::InvalidSession(format!(
                        "Loop {}: number of loops must be at least 1.",
                        idx + 1
                    )));
                }
                if exercises.is_empty() {
                    return Err(TrainingSessionError::InvalidSession(format!(
                        "Loop {}: add at least one exercise to the loop.",
                        idx + 1
                    )));
                }
                let mut valid_exercises = Vec::with_capacity(exercises.len());
                for (ex_idx, ex) in exercises.iter().enumerate() {
                    let valid = validate_exercise_entry(
                        ex,
                        &format!("Loop {}, exercise {}", idx + 1, ex_idx + 1),
                    )?;
                    valid_exercises.push(valid);
                }
                items.push(SessionItem::Loop {
                    order: *order,
                    sets: *sets,
                    exercises: valid_exercises,
                });
            }
        }
    }

    let mut cleaned = TrainingSession {
        name,
        description: session.description.trim().to_string(),
        items,
    };
    cleaned.normalize_order();
    Ok(cleaned)
}

/// Formats an optional weight in kilograms for display.
pub fn format_weight(weight_kg: Option<f32>) -> String {
    match weight_kg {
        None => "No weight".to_string(),
        Some(w) if (w.fract()).abs() < f32::EPSILON => format!("{w:.0} kg"),
        Some(w) => format!("{w:.1} kg"),
    }
}

/// Formats an optional duration in seconds for display.
pub fn format_duration(duration_secs: Option<u32>) -> String {
    match duration_secs {
        None => "No timer".to_string(),
        Some(secs) if secs < 60 => format!("{secs}s"),
        Some(secs) => {
            let mins = secs / 60;
            let rem = secs % 60;
            if rem == 0 {
                format!("{mins}m")
            } else {
                format!("{mins}m {rem}s")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(name: &str, reps: u32, sets: u32, order: u32) -> SessionExercise {
        SessionExercise {
            exercise_name: name.into(),
            repetitions: reps,
            sets,
            weight_kg: None,
            duration_secs: None,
            order,
        }
    }

    #[test]
    fn formats_example_session_summary() {
        let session = TrainingSession {
            name: "Full Body".into(),
            description: "Example from spec".into(),
            items: vec![
                SessionItem::Loop {
                    order: 0,
                    sets: 3,
                    exercises: vec![
                        ex("sit-ups", 15, 1, 0),
                        ex("push-ups", 10, 1, 1),
                        ex("superman", 10, 1, 2),
                    ],
                },
                SessionItem::Exercise(ex("deadlift", 5, 3, 1)),
            ],
        };

        assert_eq!(
            session.format_summary(),
            "(15x sit-ups, 1 set; 10x push-ups, 1 set; 10x superman, 1 set) in 3 loops; 5x deadlift, 3 sets"
        );
        assert_eq!(session.total_steps(), 12);
        assert_eq!(session.exercise_count(), 4);
    }

    #[test]
    fn validates_and_normalizes_order() {
        let session = TrainingSession {
            name: "  Morning Routine  ".into(),
            description: "  Wake up  ".into(),
            items: vec![
                SessionItem::Exercise(ex("deadlift", 5, 3, 10)),
                SessionItem::Loop {
                    order: 2,
                    sets: 2,
                    exercises: vec![ex("push-ups", 10, 1, 5), ex("sit-ups", 15, 1, 1)],
                },
            ],
        };

        let valid = validate_session(&session).unwrap();
        assert_eq!(valid.name, "Morning Routine");
        assert_eq!(valid.description, "Wake up");
        assert_eq!(valid.items[0].order(), 0);
        assert_eq!(valid.items[1].order(), 1);
        if let SessionItem::Loop { exercises, .. } = &valid.items[0] {
            assert_eq!(exercises[0].exercise_name, "sit-ups");
            assert_eq!(exercises[0].order, 0);
            assert_eq!(exercises[1].exercise_name, "push-ups");
            assert_eq!(exercises[1].order, 1);
        } else {
            panic!("expected loop first after sorting");
        }
    }

    #[test]
    fn rejects_invalid_session_inputs() {
        assert!(validate_session_name("").is_err());
        assert!(validate_session_name("a/b").is_err());
        assert!(validate_session_name("session.JSON").is_err());

        let empty = TrainingSession {
            name: "Empty".into(),
            description: String::new(),
            items: vec![],
        };
        assert!(validate_session(&empty).is_err());

        let bad_weight = TrainingSession {
            name: "Bad Weight".into(),
            description: String::new(),
            items: vec![SessionItem::Exercise(SessionExercise {
                weight_kg: Some(-5.0),
                ..ex("squat", 10, 3, 0)
            })],
        };
        assert!(validate_session(&bad_weight).is_err());

        let zero_loop = TrainingSession {
            name: "Zero Loop".into(),
            description: String::new(),
            items: vec![SessionItem::Loop {
                order: 0,
                sets: 0,
                exercises: vec![ex("plank", 1, 1, 0)],
            }],
        };
        assert!(validate_session(&zero_loop).is_err());
    }

    #[test]
    fn json_round_trip_preserves_structure() {
        let session = TrainingSession {
            name: "Circuit".into(),
            description: "With weight and timer".into(),
            items: vec![SessionItem::Exercise(SessionExercise {
                exercise_name: "plank".into(),
                repetitions: 1,
                sets: 2,
                weight_kg: Some(10.5),
                duration_secs: Some(60),
                order: 0,
            })],
        };

        let json = serde_json::to_string_pretty(&session).unwrap();
        let parsed: TrainingSession = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, session);
    }

    #[test]
    fn formats_weight_and_duration() {
        assert_eq!(format_weight(None), "No weight");
        assert_eq!(format_weight(Some(20.0)), "20 kg");
        assert_eq!(format_weight(Some(12.5)), "12.5 kg");

        assert_eq!(format_duration(None), "No timer");
        assert_eq!(format_duration(Some(45)), "45s");
        assert_eq!(format_duration(Some(120)), "2m");
        assert_eq!(format_duration(Some(95)), "1m 35s");
    }
}
