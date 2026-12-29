use super::model::{SessionExercise, SessionItem, TrainingSession};

/// Default grace period (in seconds) before a timed exercise countdown begins.
pub const DEFAULT_GRACE_PERIOD_SECS: u32 = 5;

/// Describes the current loop position for a step belonging to a loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopProgress {
    /// 1-based current loop iteration.
    pub loop_index: u32,
    /// Total number of loop iterations.
    pub total_loops: u32,
    /// 0-based position of the exercise inside the loop.
    pub loop_item_index: usize,
    /// Number of exercise entries inside the loop.
    pub loop_item_count: usize,
}

/// A single flattened exercise set to execute during a live training session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionStep {
    /// 0-based index of this step in the expanded session timeline.
    pub step_index: usize,
    /// Planned exercise configuration for this step.
    pub exercise: SessionExercise,
    /// 1-based set number for this exercise.
    pub set_number: u32,
    /// Total number of sets for this exercise within the current block/loop round.
    pub total_sets: u32,
    /// Loop context if this step is part of a loop.
    pub loop_info: Option<LoopProgress>,
}

/// Optional user-recorded deviations from the planned exercise during a session.
///
/// Leaving fields `None` (or empty notes) indicates the exercise was performed as planned.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepAlteration {
    pub actual_repetitions: Option<u32>,
    pub actual_weight_kg: Option<f32>,
    pub actual_duration_secs: Option<u32>,
    pub notes: String,
}

impl StepAlteration {
    /// Returns `true` if any alteration field or note was entered.
    pub fn is_altered(&self) -> bool {
        self.actual_repetitions.is_some()
            || self.actual_weight_kg.is_some()
            || self.actual_duration_secs.is_some()
            || !self.notes.trim().is_empty()
    }
}

/// A step completed by the user along with any recorded alterations.
#[derive(Debug, Clone, PartialEq)]
pub struct CompletedStep {
    pub step: SessionStep,
    pub alteration: StepAlteration,
}

/// Current phase of an exercise's countdown timer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimerPhase {
    /// No timer active (either exercise has no duration or timer not started).
    Idle,
    /// Preparation grace period before the exercise duration counts down.
    GracePeriod {
        remaining_secs: f32,
        total_secs: f32,
    },
    /// Active exercise duration countdown.
    Running {
        remaining_secs: f32,
        total_secs: f32,
    },
    /// Exercise duration finished.
    Finished,
}

/// Countdown timer with an optional preparation grace period.
#[derive(Debug, Clone, PartialEq)]
pub struct ExerciseTimer {
    phase: TimerPhase,
    duration_secs: Option<u32>,
    grace_period_secs: u32,
    paused: bool,
}

impl ExerciseTimer {
    /// Creates an idle timer with the given grace period.
    pub fn new(grace_period_secs: u32) -> Self {
        Self {
            phase: TimerPhase::Idle,
            duration_secs: None,
            grace_period_secs,
            paused: false,
        }
    }

    /// Starts (or restarts) the timer for an exercise duration and grace period.
    pub fn start_for_duration(&mut self, duration_secs: u32, grace_period_secs: u32) {
        self.duration_secs = Some(duration_secs);
        self.grace_period_secs = grace_period_secs;
        self.paused = false;

        if grace_period_secs > 0 {
            self.phase = TimerPhase::GracePeriod {
                remaining_secs: grace_period_secs as f32,
                total_secs: grace_period_secs as f32,
            };
        } else if duration_secs > 0 {
            self.phase = TimerPhase::Running {
                remaining_secs: duration_secs as f32,
                total_secs: duration_secs as f32,
            };
        } else {
            self.phase = TimerPhase::Finished;
        }
    }

    /// Clears the timer back to idle (for exercises without a duration).
    pub fn clear(&mut self) {
        self.duration_secs = None;
        self.paused = false;
        self.phase = TimerPhase::Idle;
    }

    /// Restarts the current configured duration (if any) from the grace period.
    pub fn restart(&mut self) {
        if let Some(duration) = self.duration_secs {
            self.start_for_duration(duration, self.grace_period_secs);
        }
    }

    /// Advances the timer by `delta_secs` seconds if active and not paused.
    pub fn tick(&mut self, delta_secs: f32) {
        if self.paused || delta_secs <= 0.0 {
            return;
        }

        let mut remaining_delta = delta_secs;

        if let TimerPhase::GracePeriod { remaining_secs, .. } = self.phase {
            if remaining_delta < remaining_secs {
                self.phase = TimerPhase::GracePeriod {
                    remaining_secs: remaining_secs - remaining_delta,
                    total_secs: self.grace_period_secs as f32,
                };
                return;
            }
            remaining_delta -= remaining_secs;
            if let Some(duration) = self.duration_secs {
                if duration > 0 {
                    self.phase = TimerPhase::Running {
                        remaining_secs: duration as f32,
                        total_secs: duration as f32,
                    };
                } else {
                    self.phase = TimerPhase::Finished;
                    return;
                }
            } else {
                self.phase = TimerPhase::Finished;
                return;
            }
        }

        if let TimerPhase::Running {
            remaining_secs,
            total_secs,
        } = self.phase
        {
            if remaining_delta < remaining_secs {
                self.phase = TimerPhase::Running {
                    remaining_secs: remaining_secs - remaining_delta,
                    total_secs,
                };
            } else {
                self.phase = TimerPhase::Finished;
            }
        }
    }

    /// Skips directly from the grace period into the exercise countdown.
    pub fn skip_grace(&mut self) {
        if matches!(self.phase, TimerPhase::GracePeriod { .. }) {
            if let Some(duration) = self.duration_secs {
                if duration > 0 {
                    self.phase = TimerPhase::Running {
                        remaining_secs: duration as f32,
                        total_secs: duration as f32,
                    };
                } else {
                    self.phase = TimerPhase::Finished;
                }
            } else {
                self.phase = TimerPhase::Finished;
            }
        }
    }

    /// Pauses the timer countdown.
    pub fn pause(&mut self) {
        if matches!(
            self.phase,
            TimerPhase::GracePeriod { .. } | TimerPhase::Running { .. }
        ) {
            self.paused = true;
        }
    }

    /// Resumes a paused timer countdown.
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Toggles between paused and running states.
    pub fn toggle_pause(&mut self) {
        if self.paused {
            self.resume();
        } else {
            self.pause();
        }
    }

    pub fn phase(&self) -> TimerPhase {
        self.phase
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_counting(&self) -> bool {
        !self.paused
            && matches!(
                self.phase,
                TimerPhase::GracePeriod { .. } | TimerPhase::Running { .. }
            )
    }

    pub fn set_grace_period(&mut self, grace_period_secs: u32) {
        self.grace_period_secs = grace_period_secs;
    }

    pub fn grace_period_secs(&self) -> u32 {
        self.grace_period_secs
    }
}

/// Expands a [`TrainingSession`] (including loops and sets) into a flat timeline of steps.
///
/// For example, `(15x sit-ups, 1 set; 10x push-ups, 1 set; 10x superman, 1 set) in 3 loops;
/// 5x deadlift, 3 sets` expands to 12 ordered steps.
pub fn flatten_session(session: &TrainingSession) -> Vec<SessionStep> {
    let mut items = session.items.clone();
    items.sort_by_key(SessionItem::order);

    let mut steps = Vec::new();
    for item in items {
        match item {
            SessionItem::Exercise(ex) => {
                let total_sets = ex.sets.max(1);
                for set_number in 1..=total_sets {
                    steps.push(SessionStep {
                        step_index: steps.len(),
                        exercise: ex.clone(),
                        set_number,
                        total_sets,
                        loop_info: None,
                    });
                }
            }
            SessionItem::Loop {
                sets,
                mut exercises,
                ..
            } => {
                exercises.sort_by_key(|ex| ex.order);
                let total_loops = sets.max(1);
                let loop_item_count = exercises.len();
                for loop_index in 1..=total_loops {
                    for (loop_item_index, ex) in exercises.iter().enumerate() {
                        let total_sets = ex.sets.max(1);
                        for set_number in 1..=total_sets {
                            steps.push(SessionStep {
                                step_index: steps.len(),
                                exercise: ex.clone(),
                                set_number,
                                total_sets,
                                loop_info: Some(LoopProgress {
                                    loop_index,
                                    total_loops,
                                    loop_item_index,
                                    loop_item_count,
                                }),
                            });
                        }
                    }
                }
            }
        }
    }

    steps
}

/// Runtime state of an in-progress training session.
#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub session_name: String,
    pub steps: Vec<SessionStep>,
    pub current_index: usize,
    pub completed: Vec<CompletedStep>,
    pub current_alteration: StepAlteration,
    pub grace_period_secs: u32,
    pub timer: ExerciseTimer,
    pub finished: bool,
    pub ended_early: bool,
}

impl ActiveSession {
    /// Starts a new active session from a [`TrainingSession`] definition.
    pub fn new(session: &TrainingSession, grace_period_secs: u32) -> Self {
        let steps = flatten_session(session);
        let finished = steps.is_empty();
        let mut active = Self {
            session_name: session.name.clone(),
            steps,
            current_index: 0,
            completed: Vec::new(),
            current_alteration: StepAlteration::default(),
            grace_period_secs,
            timer: ExerciseTimer::new(grace_period_secs),
            finished,
            ended_early: false,
        };
        active.sync_timer_to_current_step();
        active
    }

    /// Returns the currently highlighted step, if the session has not finished.
    pub fn current_step(&self) -> Option<&SessionStep> {
        if self.finished {
            None
        } else {
            self.steps.get(self.current_index)
        }
    }

    /// Marks the current step as completed (recording any alterations) and advances.
    pub fn complete_current_and_next(&mut self) {
        if self.finished {
            return;
        }
        if let Some(step) = self.steps.get(self.current_index).cloned() {
            let mut alteration = std::mem::take(&mut self.current_alteration);
            alteration.notes = alteration.notes.trim().to_string();
            self.completed.push(CompletedStep { step, alteration });
            self.current_index += 1;

            if self.current_index >= self.steps.len() {
                self.finished = true;
                self.timer.clear();
            } else {
                self.sync_timer_to_current_step();
            }
        }
    }

    /// Ends the session before all remaining exercises are finished.
    ///
    /// Keeps all already-completed steps in `self.completed`.
    pub fn end_early(&mut self) {
        if !self.finished {
            self.finished = true;
            self.ended_early = true;
            self.timer.clear();
        }
    }

    /// Updates the configured grace period for upcoming timed exercises.
    pub fn set_grace_period(&mut self, grace_period_secs: u32) {
        self.grace_period_secs = grace_period_secs;
        self.timer.set_grace_period(grace_period_secs);
    }

    /// Returns the fraction of steps completed in `[0.0, 1.0]`.
    pub fn progress_fraction(&self) -> f32 {
        if self.steps.is_empty() {
            1.0
        } else {
            self.completed.len() as f32 / self.steps.len() as f32
        }
    }

    /// Returns the number of completed steps so far.
    pub fn completed_count(&self) -> usize {
        self.completed.len()
    }

    /// Returns the total number of steps in the session timeline.
    pub fn total_steps(&self) -> usize {
        self.steps.len()
    }

    fn sync_timer_to_current_step(&mut self) {
        match self
            .current_step()
            .and_then(|step| step.exercise.duration_secs)
        {
            Some(duration_secs) => {
                self.timer
                    .start_for_duration(duration_secs, self.grace_period_secs);
            }
            None => self.timer.clear(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(name: &str, reps: u32, sets: u32, duration_secs: Option<u32>, order: u32) -> SessionExercise {
        SessionExercise {
            exercise_name: name.into(),
            repetitions: reps,
            sets,
            weight_kg: None,
            duration_secs,
            order,
        }
    }

    #[test]
    fn flatten_session_expands_loops_and_sets_in_order() {
        let session = TrainingSession {
            name: "Spec Example".into(),
            description: String::new(),
            items: vec![
                SessionItem::Loop {
                    order: 0,
                    sets: 3,
                    exercises: vec![
                        ex("sit-ups", 15, 1, None, 0),
                        ex("push-ups", 10, 1, None, 1),
                        ex("superman", 10, 1, None, 2),
                    ],
                },
                SessionItem::Exercise(ex("deadlift", 5, 3, None, 1)),
            ],
        };

        let steps = flatten_session(&session);
        assert_eq!(steps.len(), 12);

        let names: Vec<&str> = steps.iter().map(|s| s.exercise.exercise_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "sit-ups", "push-ups", "superman",
                "sit-ups", "push-ups", "superman",
                "sit-ups", "push-ups", "superman",
                "deadlift", "deadlift", "deadlift",
            ]
        );
        assert_eq!(steps[0].loop_info.unwrap().loop_index, 1);
        assert_eq!(steps[6].loop_info.unwrap().loop_index, 3);
        assert!(steps[9].loop_info.is_none());
        assert_eq!(steps[9].set_number, 1);
        assert_eq!(steps[11].set_number, 3);
    }

    #[test]
    fn timer_transitions_through_grace_running_and_finished() {
        let mut timer = ExerciseTimer::new(5);
        timer.start_for_duration(10, 5);

        assert_eq!(
            timer.phase(),
            TimerPhase::GracePeriod {
                remaining_secs: 5.0,
                total_secs: 5.0,
            }
        );

        // Pausing stops progression.
        timer.pause();
        timer.tick(3.0);
        assert!(timer.is_paused());
        assert_eq!(
            timer.phase(),
            TimerPhase::GracePeriod {
                remaining_secs: 5.0,
                total_secs: 5.0,
            }
        );

        // Resuming and ticking across grace period boundary enters Running phase.
        timer.resume();
        timer.tick(7.0);
        assert_eq!(
            timer.phase(),
            TimerPhase::Running {
                remaining_secs: 8.0,
                total_secs: 10.0,
            }
        );

        // Ticking past remaining time finishes the timer.
        timer.tick(20.0);
        assert_eq!(timer.phase(), TimerPhase::Finished);
    }

    #[test]
    fn timer_skip_grace_enters_running_immediately() {
        let mut timer = ExerciseTimer::new(5);
        timer.start_for_duration(30, 5);
        timer.skip_grace();
        assert_eq!(
            timer.phase(),
            TimerPhase::Running {
                remaining_secs: 30.0,
                total_secs: 30.0,
            }
        );
    }

    #[test]
    fn active_session_records_alterations_and_handles_early_end() {
        let session = TrainingSession {
            name: "Timed Core".into(),
            description: String::new(),
            items: vec![
                SessionItem::Exercise(ex("plank", 1, 1, Some(30), 0)),
                SessionItem::Exercise(ex("push-ups", 10, 2, None, 1)),
            ],
        };

        let mut active = ActiveSession::new(&session, 5);
        assert_eq!(active.total_steps(), 3);
        assert!(matches!(
            active.timer.phase(),
            TimerPhase::GracePeriod { .. }
        ));

        active.current_alteration.actual_duration_secs = Some(25);
        active.current_alteration.notes = "  felt tired  ".into();
        active.complete_current_and_next();

        assert_eq!(active.completed_count(), 1);
        assert_eq!(active.completed[0].alteration.actual_duration_secs, Some(25));
        assert_eq!(active.completed[0].alteration.notes, "felt tired");
        assert!(active.completed[0].alteration.is_altered());
        assert_eq!(active.timer.phase(), TimerPhase::Idle);

        // Next step completed without alterations.
        active.complete_current_and_next();
        assert!(!active.completed[1].alteration.is_altered());

        // End early before last step.
        active.end_early();
        assert!(active.finished);
        assert!(active.ended_early);
        assert_eq!(active.completed_count(), 2);
        assert!(active.current_step().is_none());
    }
}
