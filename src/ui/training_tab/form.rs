use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

use super::{StatusMessage, TrainingTabView};
use crate::exercise::Exercise;
use crate::training::{SessionExercise, SessionItem, TrainingSession, TrainingSessionStore};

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
                .map_err(|_| {
                    format!("{location}: duration must be a positive integer (seconds).")
                })?;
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

pub(super) struct SessionFormState {
    editing_original_name: Option<String>,
    name: String,
    description: String,
    items: Vec<SessionFormItem>,
    error: Option<String>,
}

impl SessionFormState {
    pub(super) fn new_create() -> Self {
        Self {
            editing_original_name: None,
            name: String::new(),
            description: String::new(),
            items: Vec::new(),
            error: None,
        }
    }

    pub(super) fn new_edit(session: &TrainingSession) -> Self {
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

#[allow(clippy::too_many_arguments)]
pub(super) fn show_form(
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
                .show(ui, |ui| match item {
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
                            ui.add(egui::TextEdit::singleline(sets_text).desired_width(48.0));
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
