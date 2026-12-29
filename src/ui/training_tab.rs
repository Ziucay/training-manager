use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::path::Path;
use std::time::Duration;

use super::exercise_tab::truncate_text;
use super::image_cache::{ImageCache, ImageLoadState, compute_fit_size};
use crate::exercise::Exercise;
use crate::training::{
    ActiveSession, DEFAULT_GRACE_PERIOD_SECS, SessionExercise, SessionItem, SessionLoadWarning,
    TimerPhase, TrainingSession, TrainingSessionStore, format_duration, format_weight,
};

const CARD_MIN_WIDTH: f32 = 260.0;
const CARD_SPACING: f32 = 14.0;
const CARD_MAX_SUMMARY_CHARS: usize = 120;
const CARD_MAX_DESC_CHARS: usize = 96;

enum TrainingTabView {
    Grid,
    Detail(String),
    Form(SessionFormState),
    Running(SessionRunnerState),
}

struct ExerciseFormEntry {
    exercise_name: String,
    repetitions_text: String,
    sets_text: String,
    use_weight: bool,
    weight_text: String,
    use_duration: bool,
    duration_text: String,
}

impl ExerciseFormEntry {
    fn new_default(default_name: String) -> Self {
        Self {
            exercise_name: default_name,
            repetitions_text: "10".into(),
            sets_text: "1".into(),
            use_weight: false,
            weight_text: String::new(),
            use_duration: false,
            duration_text: String::new(),
        }
    }

    fn from_model(entry: &SessionExercise) -> Self {
        Self {
            exercise_name: entry.exercise_name.clone(),
            repetitions_text: entry.repetitions.to_string(),
            sets_text: entry.sets.to_string(),
            use_weight: entry.weight_kg.is_some(),
            weight_text: entry
                .weight_kg
                .map(|w| {
                    if (w.fract()).abs() < f32::EPSILON {
                        format!("{w:.0}")
                    } else {
                        format!("{w:.1}")
                    }
                })
                .unwrap_or_default(),
            use_duration: entry.duration_secs.is_some(),
            duration_text: entry
                .duration_secs
                .map(|d| d.to_string())
                .unwrap_or_default(),
        }
    }

    fn to_model(&self, order: u32, location: &str) -> Result<SessionExercise, String> {
        let exercise_name = self.exercise_name.trim().to_string();
        if exercise_name.is_empty() {
            return Err(format!("{location}: please enter or select an exercise name."));
        }
        let repetitions = self
            .repetitions_text
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("{location}: repetitions must be a non-negative integer."))?;
        let sets = self
            .sets_text
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("{location}: sets must be a positive integer."))?;
        if sets == 0 {
            return Err(format!("{location}: sets must be at least 1."));
        }
        let weight_kg = if self.use_weight {
            let w = self
                .weight_text
                .trim()
                .parse::<f32>()
                .map_err(|_| format!("{location}: weight must be a number (kg)."))?;
            if !w.is_finite() || w < 0.0 {
                return Err(format!("{location}: weight must be non-negative."));
            }
            Some(w)
        } else {
            None
        };
        let duration_secs = if self.use_duration {
            let d = self
                .duration_text
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("{location}: duration must be a positive integer (seconds)."))?;
            if d == 0 {
                return Err(format!("{location}: duration must be at least 1 second."));
            }
            Some(d)
        } else {
            None
        };

        Ok(SessionExercise {
            exercise_name,
            repetitions,
            sets,
            weight_kg,
            duration_secs,
            order,
        })
    }
}

enum SessionFormItem {
    Exercise(ExerciseFormEntry),
    Loop {
        sets_text: String,
        exercises: Vec<ExerciseFormEntry>,
    },
}

struct SessionFormState {
    editing_original_name: Option<String>,
    name: String,
    description: String,
    items: Vec<SessionFormItem>,
    error: Option<String>,
}

impl SessionFormState {
    fn new_create() -> Self {
        Self {
            editing_original_name: None,
            name: String::new(),
            description: String::new(),
            items: Vec::new(),
            error: None,
        }
    }

    fn new_edit(session: &TrainingSession) -> Self {
        let items = session
            .items
            .iter()
            .map(|item| match item {
                SessionItem::Exercise(entry) => {
                    SessionFormItem::Exercise(ExerciseFormEntry::from_model(entry))
                }
                SessionItem::Loop {
                    sets, exercises, ..
                } => SessionFormItem::Loop {
                    sets_text: sets.to_string(),
                    exercises: exercises.iter().map(ExerciseFormEntry::from_model).collect(),
                },
            })
            .collect();

        Self {
            editing_original_name: Some(session.name.clone()),
            name: session.name.clone(),
            description: session.description.clone(),
            items,
            error: None,
        }
    }

    fn build_session(&self) -> Result<TrainingSession, String> {
        let mut built_items = Vec::with_capacity(self.items.len());
        for (idx, item) in self.items.iter().enumerate() {
            match item {
                SessionFormItem::Exercise(entry) => {
                    let model = entry.to_model(idx as u32, &format!("Item {}", idx + 1))?;
                    built_items.push(SessionItem::Exercise(model));
                }
                SessionFormItem::Loop {
                    sets_text,
                    exercises,
                } => {
                    let sets = sets_text.trim().parse::<u32>().map_err(|_| {
                        format!("Loop {}: number of loops must be a positive integer.", idx + 1)
                    })?;
                    if sets == 0 {
                        return Err(format!(
                            "Loop {}: number of loops must be at least 1.",
                            idx + 1
                        ));
                    }
                    let mut built_exercises = Vec::with_capacity(exercises.len());
                    for (ex_idx, ex) in exercises.iter().enumerate() {
                        let model = ex.to_model(
                            ex_idx as u32,
                            &format!("Loop {}, exercise {}", idx + 1, ex_idx + 1),
                        )?;
                        built_exercises.push(model);
                    }
                    built_items.push(SessionItem::Loop {
                        order: idx as u32,
                        sets,
                        exercises: built_exercises,
                    });
                }
            }
        }

        Ok(TrainingSession {
            name: self.name.clone(),
            description: self.description.clone(),
            items: built_items,
        })
    }
}

struct SessionRunnerState {
    active: ActiveSession,
    actual_reps_text: String,
    actual_weight_text: String,
    actual_duration_text: String,
    notes_text: String,
    grace_period_text: String,
    error: Option<String>,
}

impl SessionRunnerState {
    fn new(session: &TrainingSession, grace_period_secs: u32) -> Self {
        Self {
            active: ActiveSession::new(session, grace_period_secs),
            actual_reps_text: String::new(),
            actual_weight_text: String::new(),
            actual_duration_text: String::new(),
            notes_text: String::new(),
            grace_period_text: grace_period_secs.to_string(),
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
                    .map_err(|_| "Actual duration must be a positive integer (seconds).".to_string())?,
            )
        };

        self.active.current_alteration.actual_repetitions = actual_repetitions;
        self.active.current_alteration.actual_weight_kg = actual_weight_kg;
        self.active.current_alteration.actual_duration_secs = actual_duration_secs;
        self.active.current_alteration.notes = self.notes_text.clone();
        Ok(())
    }
}

struct StatusMessage {
    text: String,
    is_error: bool,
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

    /// Renders the Training Sessions tab using the current list of library exercises
    /// and the shared [`ImageCache`].
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        library_exercises: &[Exercise],
        image_cache: &mut ImageCache,
    ) {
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
                    image_cache,
                    &mut next_view,
                );
                if let Some(secs) = updated_grace {
                    self.default_grace_period_secs = secs;
                }
            }
        }

        if let Some(target_name) = self.pending_delete.clone() {
            self.show_delete_confirmation(ctx, &target_name, &mut next_view, &mut reload_after);
        }

        if let Some(view) = next_view {
            self.view = view;
        }
        if reload_after {
            self.reload();
        }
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
                            .stroke(Stroke::new(1.0_f32, ui.visuals().widgets.inactive.bg_stroke.color))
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

#[allow(clippy::too_many_arguments)]
fn show_form(
    ui: &mut egui::Ui,
    store: &TrainingSessionStore,
    library_exercises: &[Exercise],
    form: &mut SessionFormState,
    next_view: &mut Option<TrainingTabView>,
    reload_after: &mut bool,
    status: &mut Option<StatusMessage>,
) {
    let is_editing = form.editing_original_name.is_some();
    let title = if is_editing {
        "Edit Training Session"
    } else {
        "New Training Session"
    };

    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            if let Some(orig) = &form.editing_original_name {
                *next_view = Some(TrainingTabView::Detail(orig.clone()));
            } else {
                *next_view = Some(TrainingTabView::Grid);
            }
        }
        ui.add_space(8.0);
        ui.heading(title);
    });
    ui.separator();
    ui.add_space(8.0);

    if let Some(err) = &form.error {
        ui.colored_label(Color32::from_rgb(210, 75, 75), err);
        ui.add_space(8.0);
    }

    let default_exercise_name = library_exercises
        .first()
        .map(|e| e.name.clone())
        .unwrap_or_default();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Session Name (unique JSON filename)").strong());
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .hint_text("e.g. Full Body Workout")
                .desired_width(420.0),
        );
        ui.add_space(10.0);

        ui.label(RichText::new("Description (optional)").strong());
        ui.add(
            egui::TextEdit::multiline(&mut form.description)
                .desired_rows(2)
                .desired_width(ui.available_width().min(620.0))
                .hint_text("Goals, notes, or warm-up cues..."),
        );
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Exercises & Loops").strong());
            if ui.button("+ Add Exercise").clicked() {
                form.items.push(SessionFormItem::Exercise(
                    ExerciseFormEntry::new_default(default_exercise_name.clone()),
                ));
            }
            if ui.button("+ Add Loop").clicked() {
                form.items.push(SessionFormItem::Loop {
                    sets_text: "3".into(),
                    exercises: vec![ExerciseFormEntry::new_default(default_exercise_name.clone())],
                });
            }
        });
        ui.add_space(6.0);

        if form.items.is_empty() {
            ui.label(
                RichText::new("No items added yet. Use '+ Add Exercise' or '+ Add Loop' above.")
                    .italics()
                    .weak(),
            );
        }

        let mut remove_idx: Option<usize> = None;
        let mut move_up_idx: Option<usize> = None;
        let mut move_down_idx: Option<usize> = None;
        let item_count = form.items.len();

        for (idx, item) in form.items.iter_mut().enumerate() {
            egui::Frame::NONE
                .fill(ui.visuals().faint_bg_color)
                .stroke(Stroke::new(
                    1.0_f32,
                    ui.visuals().widgets.inactive.bg_stroke.color,
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    match item {
                        SessionFormItem::Exercise(entry) => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}. Exercise", idx + 1)).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Remove").clicked() {
                                            remove_idx = Some(idx);
                                        }
                                        if idx + 1 < item_count && ui.small_button("↓").clicked() {
                                            move_down_idx = Some(idx);
                                        }
                                        if idx > 0 && ui.small_button("↑").clicked() {
                                            move_up_idx = Some(idx);
                                        }
                                    },
                                );
                            });
                            show_exercise_form_fields(
                                ui,
                                format!("item_{idx}"),
                                entry,
                                library_exercises,
                            );
                        }
                        SessionFormItem::Loop {
                            sets_text,
                            exercises,
                        } => {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}. Loop", idx + 1)).strong());
                                ui.label("Repeat:");
                                ui.add(
                                    egui::TextEdit::singleline(sets_text).desired_width(48.0),
                                );
                                ui.label("time(s)");
                                if ui.small_button("+ Exercise in Loop").clicked() {
                                    exercises.push(ExerciseFormEntry::new_default(
                                        default_exercise_name.clone(),
                                    ));
                                }

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Remove Loop").clicked() {
                                            remove_idx = Some(idx);
                                        }
                                        if idx + 1 < item_count && ui.small_button("↓").clicked() {
                                            move_down_idx = Some(idx);
                                        }
                                        if idx > 0 && ui.small_button("↑").clicked() {
                                            move_up_idx = Some(idx);
                                        }
                                    },
                                );
                            });

                            let mut remove_ex_idx: Option<usize> = None;
                            let mut ex_up_idx: Option<usize> = None;
                            let mut ex_down_idx: Option<usize> = None;
                            let ex_count = exercises.len();

                            for (ex_idx, ex) in exercises.iter_mut().enumerate() {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("  {}.", ex_idx + 1)).small().weak(),
                                    );
                                    if ex_idx > 0 && ui.small_button("↑").clicked() {
                                        ex_up_idx = Some(ex_idx);
                                    }
                                    if ex_idx + 1 < ex_count && ui.small_button("↓").clicked() {
                                        ex_down_idx = Some(ex_idx);
                                    }
                                    if ui.small_button("×").clicked() {
                                        remove_ex_idx = Some(ex_idx);
                                    }
                                });
                                ui.indent(format!("loop_{idx}_ex_{ex_idx}"), |ui| {
                                    show_exercise_form_fields(
                                        ui,
                                        format!("loop_{idx}_{ex_idx}"),
                                        ex,
                                        library_exercises,
                                    );
                                });
                            }

                            if let Some(i) = ex_up_idx {
                                exercises.swap(i, i - 1);
                            }
                            if let Some(i) = ex_down_idx {
                                exercises.swap(i, i + 1);
                            }
                            if let Some(i) = remove_ex_idx {
                                exercises.remove(i);
                            }
                        }
                    }
                });
            ui.add_space(8.0);
        }

        if let Some(i) = move_up_idx {
            form.items.swap(i, i - 1);
        }
        if let Some(i) = move_down_idx {
            form.items.swap(i, i + 1);
        }
        if let Some(i) = remove_idx {
            form.items.remove(i);
        }

        // Live preview when valid.
        if let Ok(preview) = form.build_session() {
            if !preview.items.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Preview:").strong());
                ui.label(RichText::new(preview.format_summary()).weak());
            }
        }

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if ui.button("Save Session").clicked() {
                match form.build_session() {
                    Ok(session) => {
                        let result = match &form.editing_original_name {
                            Some(original) => store.update(original, &session),
                            None => store.create(&session),
                        };
                        match result {
                            Ok(saved) => {
                                *status = Some(StatusMessage {
                                    text: if is_editing {
                                        format!("Updated training session '{}'.", saved.name)
                                    } else {
                                        format!("Created training session '{}'.", saved.name)
                                    },
                                    is_error: false,
                                });
                                *next_view = Some(TrainingTabView::Detail(saved.name));
                                *reload_after = true;
                            }
                            Err(err) => form.error = Some(err.to_string()),
                        }
                    }
                    Err(msg) => form.error = Some(msg),
                }
            }

            if ui.button("Cancel").clicked() {
                if let Some(orig) = &form.editing_original_name {
                    *next_view = Some(TrainingTabView::Detail(orig.clone()));
                } else {
                    *next_view = Some(TrainingTabView::Grid);
                }
            }
        });
    });
}

fn show_exercise_form_fields(
    ui: &mut egui::Ui,
    id_prefix: String,
    entry: &mut ExerciseFormEntry,
    library_exercises: &[Exercise],
) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Exercise:");
        ui.add(
            egui::TextEdit::singleline(&mut entry.exercise_name)
                .hint_text("Exercise name")
                .desired_width(150.0),
        );

        if !library_exercises.is_empty() {
            egui::ComboBox::from_id_salt(format!("{id_prefix}_picker"))
                .selected_text("Pick...")
                .width(120.0)
                .show_ui(ui, |ui| {
                    for ex in library_exercises {
                        ui.selectable_value(&mut entry.exercise_name, ex.name.clone(), &ex.name);
                    }
                });
        }

        ui.label("Reps:");
        ui.add(egui::TextEdit::singleline(&mut entry.repetitions_text).desired_width(48.0));

        ui.label("Sets:");
        ui.add(egui::TextEdit::singleline(&mut entry.sets_text).desired_width(40.0));
    });

    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut entry.use_weight, "Weight (kg)");
        if entry.use_weight {
            ui.add(
                egui::TextEdit::singleline(&mut entry.weight_text)
                    .hint_text("e.g. 20")
                    .desired_width(60.0),
            );
        }

        ui.add_space(10.0);
        ui.checkbox(&mut entry.use_duration, "Duration (s)");
        if entry.use_duration {
            ui.add(
                egui::TextEdit::singleline(&mut entry.duration_text)
                    .hint_text("e.g. 60")
                    .desired_width(60.0),
            );
        }
    });
}

fn show_runner(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    runner: &mut SessionRunnerState,
    library_exercises: &[Exercise],
    image_cache: &mut ImageCache,
    next_view: &mut Option<TrainingTabView>,
) -> Option<u32> {
    let mut updated_grace = None;

    // Advance timer when counting, throttled to ~20 Hz to avoid busy-looping the UI thread.
    if runner.active.timer.is_counting() {
        let dt = ctx.input(|i| i.unstable_dt).min(0.25);
        runner.active.timer.tick(dt);
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    // Header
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
                ctx,
                runner,
                &current,
                image_path.as_deref(),
                image_cache,
            );
            show_timeline_panel(&mut columns[1], &runner.active);
        });
    } else {
        egui::ScrollArea::vertical().show(ui, |ui| {
            show_current_exercise_panel(
                ui,
                ctx,
                runner,
                &current,
                image_path.as_deref(),
                image_cache,
            );
            ui.add_space(12.0);
            show_timeline_panel(ui, &runner.active);
        });
    }

    updated_grace
}

fn show_current_exercise_panel(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    runner: &mut SessionRunnerState,
    current: &crate::training::SessionStep,
    image_path: Option<&Path>,
    image_cache: &mut ImageCache,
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
                show_exercise_preview_image(ui, ctx, image_cache, path, Vec2::new(280.0, 170.0));
                ui.add_space(8.0);
            }

            ui.horizontal_wrapped(|ui| {
                show_badge(ui, &format!("{} reps", current.exercise.repetitions));
                show_badge(ui, &format_weight(current.exercise.weight_kg));
                show_badge(ui, &format_duration(current.exercise.duration_secs));
            });

            // Timer panel for timed exercises.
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

fn show_timer_box(ui: &mut egui::Ui, timer: &mut crate::training::ExerciseTimer) {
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
        ui.label(
            RichText::new("Saving completed exercises to training history is planned for roadmap step 4.")
                .small()
                .weak(),
        );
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

fn show_exercise_preview_image(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    image_cache: &mut ImageCache,
    path: &Path,
    bounds: Vec2,
) {
    let (rect, _) = ui.allocate_exact_size(bounds, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), ui.visuals().faint_bg_color);
    match image_cache.get(ctx, path) {
        ImageLoadState::Ready(loaded) => {
            let draw_size = compute_fit_size(loaded.natural_size, bounds);
            let img_rect = egui::Rect::from_center_size(rect.center(), draw_size);
            egui::Image::new((loaded.texture_id, draw_size)).paint_at(ui, img_rect);
        }
        ImageLoadState::Loading => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading...",
                egui::FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
        }
        ImageLoadState::Failed(err) => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                truncate_text(&err, 42),
                egui::FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
        }
    }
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
