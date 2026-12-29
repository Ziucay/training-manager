//! Interactive Training Sessions tab split into focused submodules:
//! - `form`: create/edit builder for exercises and loops
//! - `runner`: live guided workout runner with timer and timeline

mod form;
mod runner;

use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use super::exercise_tab::truncate_text;
use crate::exercise::Exercise;
use crate::history::HistoryStore;
use crate::training::{
    DEFAULT_GRACE_PERIOD_SECS, SessionExercise, SessionItem, SessionLoadWarning, TrainingSession,
    TrainingSessionStore, format_duration, format_weight,
};
use form::{SessionFormState, show_form};
use runner::{SessionRunnerState, show_runner};

const CARD_MIN_WIDTH: f32 = 260.0;
const CARD_SPACING: f32 = 14.0;
const CARD_MAX_SUMMARY_CHARS: usize = 200;
const CARD_MAX_DESC_CHARS: usize = 200;

enum TrainingTabView {
    Grid,
    Detail(String),
    Form(SessionFormState),
    Running(SessionRunnerState),
}

struct StatusMessage {
    pub text: String,
    pub is_error: bool,
}

/// Interactive Training Sessions tab with responsive card grid, builder forms,
/// and live guided training session runner.
pub struct TrainingTab {
    store: TrainingSessionStore,
    sessions: Vec<TrainingSession>,
    warnings: Vec<SessionLoadWarning>,
    search_query: String,
    view: TrainingTabView,
    pending_delete: Option<String>,
    status: Option<StatusMessage>,
    default_grace_period_secs: u32,
}

impl TrainingTab {
    /// Creates a new Training Sessions tab backed by the given profile's session store.
    pub fn new(store: TrainingSessionStore) -> Self {
        let mut tab = Self {
            store,
            sessions: Vec::new(),
            warnings: Vec::new(),
            search_query: String::new(),
            view: TrainingTabView::Grid,
            pending_delete: None,
            status: None,
            default_grace_period_secs: DEFAULT_GRACE_PERIOD_SECS,
        };
        tab.reload();
        tab
    }

    /// Reloads all training sessions from disk.
    pub fn reload(&mut self) {
        if let Err(err) = self.store.ensure_root_exists() {
            self.status = Some(StatusMessage {
                text: err.to_string(),
                is_error: true,
            });
        }
        let (sessions, warnings) = self.store.load_all();
        self.sessions = sessions;
        self.warnings = warnings;
    }

    /// Saves any completed steps from an active session to `history_store` if not yet saved.
    ///
    /// Returns `true` if a new history record was written.
    pub fn save_active_if_needed(&mut self, history_store: &HistoryStore) -> bool {
        let TrainingTabView::Running(runner) = &mut self.view else {
            return false;
        };
        if runner.saved_to_history || runner.active.completed.is_empty() {
            return false;
        }
        match history_store.record_completed(&runner.active) {
            Ok(Some(_)) => {
                runner.saved_to_history = true;
                self.status = Some(StatusMessage {
                    text: format!(
                        "Saved '{}' ({} completed step(s)) to training history.",
                        runner.active.session_name,
                        runner.active.completed_count()
                    ),
                    is_error: false,
                });
                true
            }
            Ok(None) => false,
            Err(err) => {
                self.status = Some(StatusMessage {
                    text: format!("Failed to save training history: {err}"),
                    is_error: true,
                });
                false
            }
        }
    }

    /// Renders the Training Sessions tab using the current list of library exercises.
    ///
    /// Returns `true` when a training session was saved to `history_store`.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        library_exercises: &[Exercise],
        history_store: &HistoryStore,
    ) -> bool {
        if let Some(msg) = &self.status {
            let color = if msg.is_error {
                Color32::from_rgb(200, 70, 70)
            } else {
                Color32::from_rgb(60, 150, 90)
            };
            let mut dismiss = false;
            egui::Frame::NONE
                .fill(color.gamma_multiply(0.15))
                .stroke(Stroke::new(1.0_f32, color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(color, &msg.text);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Dismiss").clicked() {
                                dismiss = true;
                            }
                        });
                    });
                });
            ui.add_space(6.0);
            if dismiss {
                self.status = None;
            }
        }

        let mut next_view: Option<TrainingTabView> = None;
        let mut reload_after = false;
        let mut should_save_history = false;

        match &mut self.view {
            TrainingTabView::Grid => {
                self.show_grid(ui, ctx, &mut next_view, &mut reload_after);
            }
            TrainingTabView::Detail(name) => {
                let target_name = name.clone();
                self.show_detail(ui, &target_name, &mut next_view);
            }
            TrainingTabView::Form(form) => {
                show_form(
                    ui,
                    &self.store,
                    library_exercises,
                    form,
                    &mut next_view,
                    &mut reload_after,
                    &mut self.status,
                );
            }
            TrainingTabView::Running(runner) => {
                let updated_grace = show_runner(
                    ui,
                    ctx,
                    runner,
                    library_exercises,
                    &mut next_view,
                );
                if let Some(secs) = updated_grace {
                    self.default_grace_period_secs = secs;
                }
                if runner.active.finished && !runner.saved_to_history {
                    should_save_history = true;
                }
            }
        }

        let history_updated = if should_save_history {
            self.save_active_if_needed(history_store)
        } else {
            false
        };

        if let Some(target_name) = self.pending_delete.clone() {
            self.show_delete_confirmation(ctx, &target_name, &mut next_view, &mut reload_after);
        }

        if let Some(view) = next_view {
            self.view = view;
        }
        if reload_after {
            self.reload();
        }
        history_updated
    }

    fn show_grid(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        next_view: &mut Option<TrainingTabView>,
        reload_after: &mut bool,
    ) {
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Filter by session name, description, or exercise")
                    .desired_width((ui.available_width() - 250.0).clamp(140.0, 380.0)),
            );

            if !self.search_query.is_empty() && ui.button("Clear").clicked() {
                self.search_query.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("+ New Session").clicked() {
                    *next_view = Some(TrainingTabView::Form(SessionFormState::new_create()));
                }
                if ui.button("Refresh").clicked() {
                    *reload_after = true;
                }
            });
        });

        ui.add_space(6.0);

        if !self.warnings.is_empty() {
            egui::CollapsingHeader::new(format!(
                "{} skipped file(s) with issues",
                self.warnings.len()
            ))
            .default_open(false)
            .show(ui, |ui| {
                for warning in &self.warnings {
                    ui.label(
                        RichText::new(format!("• {}: {}", warning.file_name, warning.message))
                            .small(),
                    );
                }
            });
            ui.add_space(6.0);
        }

        ui.separator();
        ui.add_space(6.0);

        let filtered = filter_sessions(&self.sessions, &self.search_query);
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                if self.sessions.is_empty() {
                    ui.heading("No training sessions yet");
                    ui.add_space(6.0);
                    ui.label(format!(
                        "Create your first session in '{}'.",
                        self.store.root().display()
                    ));
                    ui.add_space(10.0);
                    if ui.button("+ Create First Session").clicked() {
                        *next_view = Some(TrainingTabView::Form(SessionFormState::new_create()));
                    }
                } else {
                    ui.heading("No matching training sessions");
                    ui.add_space(6.0);
                    ui.label("Try a different search query.");
                }
            });
            return;
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            let available_width = ui.available_width().max(CARD_MIN_WIDTH);
            let cols =
                (((available_width + CARD_SPACING) / (CARD_MIN_WIDTH + CARD_SPACING)).floor()
                    as usize)
                    .max(1);
            let card_width = ((available_width - CARD_SPACING * (cols.saturating_sub(1) as f32))
                / cols as f32)
                .max(200.0);

            for row in filtered.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = CARD_SPACING;
                    for session in row {
                        if show_session_card(ui, ctx, session, card_width) {
                            *next_view = Some(TrainingTabView::Detail(session.name.clone()));
                        }
                    }
                });
                ui.add_space(CARD_SPACING);
            }
        });
    }

    fn show_detail(
        &mut self,
        ui: &mut egui::Ui,
        target_name: &str,
        next_view: &mut Option<TrainingTabView>,
    ) {
        let Some(session) = self
            .sessions
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(target_name))
            .cloned()
        else {
            *next_view = Some(TrainingTabView::Grid);
            return;
        };

        ui.horizontal(|ui| {
            if ui.button("← Back").clicked() {
                *next_view = Some(TrainingTabView::Grid);
            }
            ui.add_space(8.0);
            ui.heading(&session.name);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete").clicked() {
                    self.pending_delete = Some(session.name.clone());
                }
                if ui.button("Edit").clicked() {
                    *next_view = Some(TrainingTabView::Form(SessionFormState::new_edit(&session)));
                }
                if ui
                    .button(
                        RichText::new("▶ Start Session")
                            .strong()
                            .color(Color32::from_rgb(55, 170, 95)),
                    )
                    .clicked()
                {
                    *next_view = Some(TrainingTabView::Running(SessionRunnerState::new(
                        &session,
                        self.default_grace_period_secs,
                    )));
                }
            });
        });

        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                show_badge(ui, &format!("{} exercise(s)", session.exercise_count()));
                show_badge(ui, &format!("{} total step(s)", session.total_steps()));
            });

            if !session.description.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("Description").strong());
                ui.label(&session.description);
            }

            ui.add_space(12.0);
            ui.label(RichText::new("Plan Overview").strong());
            ui.add_space(4.0);
            ui.label(RichText::new(session.format_summary()).weak());

            ui.add_space(14.0);
            ui.label(RichText::new("Exercises & Loops").strong());
            ui.add_space(6.0);

            for (idx, item) in session.items.iter().enumerate() {
                match item {
                    SessionItem::Exercise(entry) => {
                        show_exercise_detail_row(ui, &format!("{}.", idx + 1), entry);
                    }
                    SessionItem::Loop {
                        sets, exercises, ..
                    } => {
                        let loops_label = if *sets == 1 { "loop" } else { "loops" };
                        egui::Frame::NONE
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(Stroke::new(
                                1.0_f32,
                                ui.visuals().widgets.inactive.bg_stroke.color,
                            ))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{}. Loop ({sets} {loops_label})",
                                        idx + 1
                                    ))
                                    .strong(),
                                );
                                ui.add_space(4.0);
                                for (ex_idx, ex) in exercises.iter().enumerate() {
                                    show_exercise_detail_row(
                                        ui,
                                        &format!("   • {}.", ex_idx + 1),
                                        ex,
                                    );
                                }
                            });
                    }
                }
                ui.add_space(6.0);
            }

            ui.add_space(14.0);
            ui.label(
                RichText::new(format!(
                    "File: {}",
                    self.store.root().join(format!("{}.json", session.name)).display()
                ))
                .small()
                .weak(),
            );
        });
    }

    fn show_delete_confirmation(
        &mut self,
        ctx: &egui::Context,
        session_name: &str,
        next_view: &mut Option<TrainingTabView>,
        reload_after: &mut bool,
    ) {
        let mut close_dialog = false;
        egui::Window::new("Delete Training Session")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Delete training session '{session_name}' and remove its JSON file?"
                ));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        close_dialog = true;
                    }
                    if ui
                        .button(RichText::new("Delete").color(Color32::from_rgb(210, 75, 75)))
                        .clicked()
                    {
                        match self.store.delete(session_name) {
                            Ok(()) => {
                                self.status = Some(StatusMessage {
                                    text: format!("Deleted training session '{session_name}'."),
                                    is_error: false,
                                });
                                *next_view = Some(TrainingTabView::Grid);
                                *reload_after = true;
                            }
                            Err(err) => {
                                self.status = Some(StatusMessage {
                                    text: err.to_string(),
                                    is_error: true,
                                });
                            }
                        }
                        close_dialog = true;
                    }
                });
            });

        if close_dialog {
            self.pending_delete = None;
        }
    }
}

fn show_session_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    session: &TrainingSession,
    width: f32,
) -> bool {
    let card_bg = ui.visuals().extreme_bg_color;
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let inner = egui::Frame::NONE
        .fill(card_bg)
        .stroke(Stroke::new(1.0_f32, border_color))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(160.0));
            ui.set_min_height(130.0);

            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(&session.name).strong().size(15.5)).truncate(),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    show_badge(ui, &format!("{} ex", session.exercise_count()));
                    show_badge(ui, &format!("{} steps", session.total_steps()));
                });

                ui.add_space(8.0);
                let summary = truncate_text(&session.format_summary(), CARD_MAX_SUMMARY_CHARS);
                ui.label(RichText::new(summary).small());

                if !session.description.is_empty() {
                    ui.add_space(6.0);
                    let desc = truncate_text(&session.description, CARD_MAX_DESC_CHARS);
                    ui.label(RichText::new(desc).small().weak());
                }
            })
        });

    let response = ui.interact(
        inner.response.rect,
        ui.make_persistent_id(("session_card", &session.name)),
        egui::Sense::click(),
    );
    if response.hovered() {
        ui.painter().rect_stroke(
            inner.response.rect,
            CornerRadius::same(8),
            Stroke::new(1.5_f32, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

fn show_exercise_detail_row(ui: &mut egui::Ui, prefix: &str, entry: &SessionExercise) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(prefix).weak());
        ui.label(RichText::new(&entry.exercise_name).strong());
        ui.label(format!("— {} reps", entry.repetitions));
        let sets_label = if entry.sets == 1 { "set" } else { "sets" };
        ui.label(format!("· {} {sets_label}", entry.sets));
        ui.label(format!("· {}", format_weight(entry.weight_kg)));
        ui.label(format!("· {}", format_duration(entry.duration_secs)));
    });
}

fn show_badge(ui: &mut egui::Ui, text: &str) {
    let fill = ui.visuals().widgets.inactive.bg_fill;
    let stroke = ui.visuals().widgets.inactive.bg_stroke.color;
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small());
        });
}

/// Filters training sessions by case-insensitive substring match against name,
/// description, or any contained exercise name.
pub fn filter_sessions<'a>(
    sessions: &'a [TrainingSession],
    query: &str,
) -> Vec<&'a TrainingSession> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return sessions.iter().collect();
    }

    sessions
        .iter()
        .filter(|s| {
            s.name.to_lowercase().contains(&q)
                || s.description.to_lowercase().contains(&q)
                || s.items.iter().any(|item| match item {
                    SessionItem::Exercise(ex) => ex.exercise_name.to_lowercase().contains(&q),
                    SessionItem::Loop { exercises, .. } => exercises
                        .iter()
                        .any(|ex| ex.exercise_name.to_lowercase().contains(&q)),
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, desc: &str, exercise: &str) -> TrainingSession {
        TrainingSession {
            name: name.into(),
            description: desc.into(),
            items: vec![SessionItem::Exercise(SessionExercise {
                exercise_name: exercise.into(),
                repetitions: 10,
                sets: 2,
                weight_kg: None,
                duration_secs: None,
                order: 0,
            })],
        }
    }

    #[test]
    fn filter_sessions_matches_name_description_and_exercises() {
        let sessions = vec![
            sample("Morning Core", "Quick warmup", "sit-ups"),
            sample("Heavy Legs", "Strength focus", "deadlift"),
        ];

        assert_eq!(filter_sessions(&sessions, "").len(), 2);
        assert_eq!(filter_sessions(&sessions, "core").len(), 1);
        assert_eq!(filter_sessions(&sessions, "WARMUP").len(), 1);
        assert_eq!(filter_sessions(&sessions, "deadlift").len(), 1);
        assert!(filter_sessions(&sessions, "swimming").is_empty());
    }
}
