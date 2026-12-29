use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::path::Path;
use std::time::Duration;

use super::{TrainingTabView, show_badge};
use crate::exercise::Exercise;
use crate::training::{
    ActiveSession, ExerciseTimer, SessionStep, TimerPhase, TrainingSession, format_duration,
    format_weight,
};
use crate::ui::exercise_tab::show_image_box;

pub(super) struct SessionRunnerState {
    pub(super) active: ActiveSession,
    actual_reps_text: String,
    actual_weight_text: String,
    actual_duration_text: String,
    notes_text: String,
    grace_period_text: String,
    pub(super) saved_to_history: bool,
    error: Option<String>,
}

impl SessionRunnerState {
    pub(super) fn new(session: &TrainingSession, grace_period_secs: u32) -> Self {
        Self {
            active: ActiveSession::new(session, grace_period_secs),
            actual_reps_text: String::new(),
            actual_weight_text: String::new(),
            actual_duration_text: String::new(),
            notes_text: String::new(),
            grace_period_text: grace_period_secs.to_string(),
            saved_to_history: false,
            error: None,
        }
    }

    fn clear_alteration_inputs(&mut self) {
        self.actual_reps_text.clear();
        self.actual_weight_text.clear();
        self.actual_duration_text.clear();
        self.notes_text.clear();
        self.error = None;
    }

    fn apply_alteration_inputs(&mut self) -> Result<(), String> {
        let actual_repetitions = if self.actual_reps_text.trim().is_empty() {
            None
        } else {
            Some(
                self.actual_reps_text
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "Actual repetitions must be a non-negative integer.".to_string())?,
            )
        };
        let actual_weight_kg = if self.actual_weight_text.trim().is_empty() {
            None
        } else {
            let w = self
                .actual_weight_text
                .trim()
                .parse::<f32>()
                .map_err(|_| "Actual weight must be a number (kg).".to_string())?;
            if !w.is_finite() || w < 0.0 {
                return Err("Actual weight must be non-negative.".into());
            }
            Some(w)
        };
        let actual_duration_secs = if self.actual_duration_text.trim().is_empty() {
            None
        } else {
            Some(
                self.actual_duration_text
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| {
                        "Actual duration must be a positive integer (seconds).".to_string()
                    })?,
            )
        };

        self.active.current_alteration.actual_repetitions = actual_repetitions;
        self.active.current_alteration.actual_weight_kg = actual_weight_kg;
        self.active.current_alteration.actual_duration_secs = actual_duration_secs;
        self.active.current_alteration.notes = self.notes_text.clone();
        Ok(())
    }
}

pub(super) fn show_runner(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    runner: &mut SessionRunnerState,
    library_exercises: &[Exercise],
    next_view: &mut Option<TrainingTabView>,
) -> Option<u32> {
    let mut updated_grace = None;

    // Advance timer when counting, throttled to ~20 Hz to avoid busy-looping the UI thread.
    if runner.active.timer.is_counting() {
        let dt = ctx.input(|i| i.unstable_dt).min(0.25);
        runner.active.timer.tick(dt);
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    ui.horizontal(|ui| {
        ui.heading(format!("Session: {}", runner.active.session_name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !runner.active.finished {
                if ui
                    .button(RichText::new("End Session Early").color(Color32::from_rgb(210, 95, 75)))
                    .clicked()
                {
                    runner.active.end_early();
                }

                ui.add_space(8.0);
                ui.label("s");
                let changed = ui
                    .add(
                        egui::TextEdit::singleline(&mut runner.grace_period_text)
                            .desired_width(38.0),
                    )
                    .changed();
                if changed {
                    if let Ok(secs) = runner.grace_period_text.trim().parse::<u32>() {
                        runner.active.set_grace_period(secs);
                        updated_grace = Some(secs);
                    }
                }
                ui.label("Grace period:");
            }
        });
    });

    ui.add_space(4.0);
    let progress = runner.active.progress_fraction();
    ui.add(
        egui::ProgressBar::new(progress)
            .text(format!(
                "{} / {} completed",
                runner.active.completed_count(),
                runner.active.total_steps()
            ))
            .show_percentage(),
    );
    ui.separator();
    ui.add_space(8.0);

    if runner.active.finished {
        show_runner_summary(ui, runner, next_view);
        return updated_grace;
    }

    let Some(current) = runner.active.current_step().cloned() else {
        return updated_grace;
    };

    let image_path = library_exercises
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(&current.exercise.exercise_name))
        .map(|e| e.image_path.clone());

    let wide = ui.available_width() >= 760.0;
    if wide {
        ui.columns(2, |columns| {
            show_current_exercise_panel(
                &mut columns[0],
                runner,
                &current,
                image_path.as_deref(),
            );
            show_timeline_panel(&mut columns[1], &runner.active);
        });
    } else {
        egui::ScrollArea::vertical().show(ui, |ui| {
            show_current_exercise_panel(ui, runner, &current, image_path.as_deref());
            ui.add_space(12.0);
            show_timeline_panel(ui, &runner.active);
        });
    }

    updated_grace
}

fn show_current_exercise_panel(
    ui: &mut egui::Ui,
    runner: &mut SessionRunnerState,
    current: &SessionStep,
    image_path: Option<&Path>,
) {
    let highlight_stroke = ui.visuals().selection.stroke.color;
    egui::Frame::NONE
        .fill(ui.visuals().extreme_bg_color)
        .stroke(Stroke::new(2.0_f32, highlight_stroke))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Step {} of {}",
                        current.step_index + 1,
                        runner.active.total_steps()
                    ))
                    .small()
                    .weak(),
                );
                if let Some(loop_info) = current.loop_info {
                    show_badge(
                        ui,
                        &format!("Loop {}/{}", loop_info.loop_index, loop_info.total_loops),
                    );
                }
                show_badge(
                    ui,
                    &format!("Set {}/{}", current.set_number, current.total_sets),
                );
            });

            ui.add_space(6.0);
            ui.heading(&current.exercise.exercise_name);
            ui.add_space(6.0);

            if let Some(path) = image_path {
                show_image_box(ui, path, Vec2::new(280.0, 170.0));
                ui.add_space(8.0);
            }

            ui.horizontal_wrapped(|ui| {
                show_badge(ui, &format!("{} reps", current.exercise.repetitions));
                show_badge(ui, &format_weight(current.exercise.weight_kg));
                show_badge(ui, &format_duration(current.exercise.duration_secs));
            });

            if current.exercise.duration_secs.is_some() {
                ui.add_space(12.0);
                show_timer_box(ui, &mut runner.active.timer);
            }

            ui.add_space(14.0);
            ui.separator();
            ui.add_space(8.0);

            ui.label(RichText::new("Record Alterations (leave blank if as planned)").strong());
            if let Some(err) = &runner.error {
                ui.colored_label(Color32::from_rgb(210, 75, 75), err);
            }

            ui.horizontal_wrapped(|ui| {
                ui.label("Actual reps:");
                ui.add(
                    egui::TextEdit::singleline(&mut runner.actual_reps_text)
                        .hint_text(current.exercise.repetitions.to_string())
                        .desired_width(60.0),
                );
                ui.label("Actual weight (kg):");
                ui.add(
                    egui::TextEdit::singleline(&mut runner.actual_weight_text)
                        .hint_text(
                            current
                                .exercise
                                .weight_kg
                                .map(|w| w.to_string())
                                .unwrap_or_else(|| "none".into()),
                        )
                        .desired_width(70.0),
                );
                ui.label("Actual duration (s):");
                ui.add(
                    egui::TextEdit::singleline(&mut runner.actual_duration_text)
                        .hint_text(
                            current
                                .exercise
                                .duration_secs
                                .map(|d| d.to_string())
                                .unwrap_or_else(|| "none".into()),
                        )
                        .desired_width(70.0),
                );
            });
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut runner.notes_text)
                    .hint_text("Optional note for this set...")
                    .desired_width(ui.available_width()),
            );

            ui.add_space(14.0);
            let is_last = runner.active.current_index + 1 >= runner.active.total_steps();
            let button_label = if is_last {
                "Finish Session ✓"
            } else {
                "Next Exercise →"
            };
            if ui
                .button(RichText::new(button_label).strong().size(15.0))
                .clicked()
            {
                match runner.apply_alteration_inputs() {
                    Ok(()) => {
                        runner.active.complete_current_and_next();
                        runner.clear_alteration_inputs();
                    }
                    Err(msg) => runner.error = Some(msg),
                }
            }
        });
}

fn show_timer_box(ui: &mut egui::Ui, timer: &mut ExerciseTimer) {
    let (label, color, fraction) = match timer.phase() {
        TimerPhase::Idle => return,
        TimerPhase::GracePeriod {
            remaining_secs,
            total_secs,
        } => {
            let frac = if total_secs > 0.0 {
                (remaining_secs / total_secs).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (
                format!("Get Ready (Grace): {:.1}s", remaining_secs.max(0.0)),
                Color32::from_rgb(215, 160, 50),
                frac,
            )
        }
        TimerPhase::Running {
            remaining_secs,
            total_secs,
        } => {
            let frac = if total_secs > 0.0 {
                (remaining_secs / total_secs).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (
                format!("Exercise Timer: {:.1}s", remaining_secs.max(0.0)),
                Color32::from_rgb(65, 175, 110),
                frac,
            )
        }
        TimerPhase::Finished => ("Timer Finished!".into(), Color32::from_rgb(90, 150, 220), 0.0),
    };

    egui::Frame::NONE
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0_f32, color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.label(RichText::new(label).strong().size(16.0).color(color));
            ui.add_space(4.0);
            ui.add(egui::ProgressBar::new(fraction).animate(timer.is_counting()));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !matches!(timer.phase(), TimerPhase::Finished) {
                    let toggle_label = if timer.is_paused() { "Resume" } else { "Pause" };
                    if ui.small_button(toggle_label).clicked() {
                        timer.toggle_pause();
                    }
                }
                if matches!(timer.phase(), TimerPhase::GracePeriod { .. })
                    && ui.small_button("Skip Grace").clicked()
                {
                    timer.skip_grace();
                }
                if ui.small_button("Restart Timer").clicked() {
                    timer.restart();
                }
            });
        });
}

fn show_timeline_panel(ui: &mut egui::Ui, active: &ActiveSession) {
    ui.label(RichText::new("Session Timeline").strong());
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt("session_timeline")
        .max_height(460.0)
        .show(ui, |ui| {
            for step in &active.steps {
                let is_completed = step.step_index < active.completed.len();
                let is_current = !active.finished && step.step_index == active.current_index;
                let was_altered = active
                    .completed
                    .get(step.step_index)
                    .is_some_and(|c| c.alteration.is_altered());

                let (bg, border, marker) = if is_current {
                    (
                        ui.visuals().selection.bg_fill.gamma_multiply(0.45),
                        ui.visuals().selection.stroke.color,
                        "▶",
                    )
                } else if is_completed {
                    (
                        Color32::from_rgb(60, 150, 90).gamma_multiply(0.14),
                        Color32::from_rgb(60, 150, 90).gamma_multiply(0.6),
                        "✓",
                    )
                } else {
                    (
                        ui.visuals().faint_bg_color,
                        ui.visuals().widgets.inactive.bg_stroke.color,
                        "•",
                    )
                };

                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, border))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(marker).strong());
                            ui.label(
                                RichText::new(&step.exercise.exercise_name)
                                    .strong()
                                    .color(if is_current {
                                        ui.visuals().strong_text_color()
                                    } else if is_completed {
                                        ui.visuals().weak_text_color()
                                    } else {
                                        ui.visuals().text_color()
                                    }),
                            );
                            let mut meta = format!(
                                "{}x · set {}/{}",
                                step.exercise.repetitions, step.set_number, step.total_sets
                            );
                            if let Some(loop_info) = step.loop_info {
                                meta.push_str(&format!(
                                    " · loop {}/{}",
                                    loop_info.loop_index, loop_info.total_loops
                                ));
                            }
                            if let Some(duration) = step.exercise.duration_secs {
                                meta.push_str(&format!(" · {}", format_duration(Some(duration))));
                            }
                            if was_altered {
                                meta.push_str(" · altered");
                            }
                            ui.label(RichText::new(meta).small().weak());
                        });
                    });
                ui.add_space(4.0);
            }
        });
}

fn show_runner_summary(
    ui: &mut egui::Ui,
    runner: &SessionRunnerState,
    next_view: &mut Option<TrainingTabView>,
) {
    let heading = if runner.active.ended_early {
        "Session Ended Early"
    } else {
        "Session Complete!"
    };

    ui.vertical_centered(|ui| {
        ui.add_space(16.0);
        ui.heading(heading);
        ui.add_space(6.0);
        ui.label(format!(
            "Completed {} of {} step(s).",
            runner.active.completed_count(),
            runner.active.total_steps()
        ));
        ui.add_space(4.0);
        let history_note = if runner.saved_to_history {
            "Completed exercises have been saved to training history."
        } else if runner.active.completed.is_empty() {
            "No exercises were completed, so nothing was saved to training history."
        } else {
            "Unable to confirm training history save."
        };
        ui.label(RichText::new(history_note).small().weak());
    });

    ui.add_space(14.0);
    if !runner.active.completed.is_empty() {
        ui.label(RichText::new("Completed Steps").strong());
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for item in &runner.active.completed {
                    let mut text = format!(
                        "• {} (set {}/{})",
                        item.step.exercise.exercise_name,
                        item.step.set_number,
                        item.step.total_sets
                    );
                    if item.alteration.is_altered() {
                        let mut parts = Vec::new();
                        if let Some(r) = item.alteration.actual_repetitions {
                            parts.push(format!("{r} reps"));
                        }
                        if let Some(w) = item.alteration.actual_weight_kg {
                            parts.push(format_weight(Some(w)));
                        }
                        if let Some(d) = item.alteration.actual_duration_secs {
                            parts.push(format_duration(Some(d)));
                        }
                        if !item.alteration.notes.is_empty() {
                            parts.push(item.alteration.notes.clone());
                        }
                        text.push_str(&format!(" — altered: {}", parts.join(", ")));
                    }
                    ui.label(text);
                }
            });
    }

    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if ui.button("Back to Session").clicked() {
            *next_view = Some(TrainingTabView::Detail(runner.active.session_name.clone()));
        }
        if ui.button("Back to All Sessions").clicked() {
            *next_view = Some(TrainingTabView::Grid);
        }
    });
}
