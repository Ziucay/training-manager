use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::path::{Path, PathBuf};

use super::image_cache::{ImageCache, ImageLoadState, compute_fit_size};
use crate::exercise::{
    ALLOWED_IMAGE_EXTENSIONS, Exercise, ExerciseInput, ExerciseLibrary, LoadWarning, parse_tags,
};

const CARD_MIN_WIDTH: f32 = 230.0;
const CARD_IMAGE_HEIGHT: f32 = 150.0;
const CARD_SPACING: f32 = 14.0;
const CARD_MAX_TAGS: usize = 4;
const CARD_MAX_DESC_CHARS: usize = 96;

enum ExerciseTabView {
    Grid,
    Detail(String),
    Form(ExerciseFormState),
}

struct ExerciseFormState {
    /// Original folder name when editing an existing exercise; `None` when creating.
    editing_original_name: Option<String>,
    name: String,
    tags_text: String,
    description: String,
    selected_image: Option<PathBuf>,
    current_image: Option<PathBuf>,
    error: Option<String>,
}

impl ExerciseFormState {
    fn new_create() -> Self {
        Self {
            editing_original_name: None,
            name: String::new(),
            tags_text: String::new(),
            description: String::new(),
            selected_image: None,
            current_image: None,
            error: None,
        }
    }

    fn new_edit(exercise: &Exercise) -> Self {
        Self {
            editing_original_name: Some(exercise.name.clone()),
            name: exercise.name.clone(),
            tags_text: exercise.tags.join(" "),
            description: exercise.description.clone(),
            selected_image: None,
            current_image: Some(exercise.image_path.clone()),
            error: None,
        }
    }
}

struct StatusMessage {
    text: String,
    is_error: bool,
}

/// Interactive Exercise Library tab with responsive card grid, detail view, and CRUD forms.
pub struct ExerciseTab {
    library: ExerciseLibrary,
    exercises: Vec<Exercise>,
    warnings: Vec<LoadWarning>,
    search_query: String,
    view: ExerciseTabView,
    pending_delete: Option<String>,
    status: Option<StatusMessage>,
}

impl ExerciseTab {
    pub fn new(library: ExerciseLibrary) -> Self {
        let mut tab = Self {
            library,
            exercises: Vec::new(),
            warnings: Vec::new(),
            search_query: String::new(),
            view: ExerciseTabView::Grid,
            pending_delete: None,
            status: None,
        };
        tab.reload();
        tab
    }

    /// Returns the currently loaded exercises from the library.
    pub fn exercises(&self) -> &[Exercise] {
        &self.exercises
    }

    /// Reloads all exercises from disk.
    pub fn reload(&mut self) {
        if let Err(err) = self.library.ensure_root_exists() {
            self.status = Some(StatusMessage {
                text: err.to_string(),
                is_error: true,
            });
        }
        let (exercises, warnings) = self.library.load_all();
        self.exercises = exercises;
        self.warnings = warnings;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, image_cache: &mut ImageCache) {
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

        // Handle transition actions outside borrowed match arms.
        let mut next_view: Option<ExerciseTabView> = None;
        let mut reload_after = false;

        match &mut self.view {
            ExerciseTabView::Grid => {
                self.show_grid(ui, ctx, image_cache, &mut next_view, &mut reload_after);
            }
            ExerciseTabView::Detail(name) => {
                let target_name = name.clone();
                self.show_detail(ui, ctx, image_cache, &target_name, &mut next_view);
            }
            ExerciseTabView::Form(form) => {
                show_form(
                    ui,
                    ctx,
                    &self.library,
                    image_cache,
                    form,
                    &mut next_view,
                    &mut reload_after,
                    &mut self.status,
                );
            }
        }

        if let Some(target_name) = self.pending_delete.clone() {
            self.show_delete_confirmation(ctx, &target_name, &mut next_view, &mut reload_after);
        }

        if let Some(view) = next_view {
            self.view = view;
        }
        if reload_after {
            image_cache.clear();
            self.reload();
        }
    }

    fn show_grid(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        image_cache: &mut ImageCache,
        next_view: &mut Option<ExerciseTabView>,
        reload_after: &mut bool,
    ) {
        ui.horizontal(|ui| {
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Filter by name, tag, or description")
                    .desired_width((ui.available_width() - 250.0).clamp(140.0, 380.0)),
            );

            if !self.search_query.is_empty() && ui.button("Clear").clicked() {
                self.search_query.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("+ New Exercise").clicked() {
                    *next_view = Some(ExerciseTabView::Form(ExerciseFormState::new_create()));
                }
                if ui.button("Refresh").clicked() {
                    *reload_after = true;
                }
            });
        });

        ui.add_space(6.0);

        if !self.warnings.is_empty() {
            egui::CollapsingHeader::new(format!(
                "{} skipped folder(s) with issues",
                self.warnings.len()
            ))
            .default_open(false)
            .show(ui, |ui| {
                for warning in &self.warnings {
                    ui.label(
                        RichText::new(format!("• {}: {}", warning.folder_name, warning.message))
                            .small(),
                    );
                }
            });
            ui.add_space(6.0);
        }

        ui.separator();
        ui.add_space(6.0);

        let filtered = filter_exercises(&self.exercises, &self.search_query);
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                if self.exercises.is_empty() {
                    ui.heading("No exercises yet");
                    ui.add_space(6.0);
                    ui.label(format!(
                        "Add your first exercise to '{}'.",
                        self.library.root().display()
                    ));
                    ui.add_space(10.0);
                    if ui.button("+ Create First Exercise").clicked() {
                        *next_view = Some(ExerciseTabView::Form(ExerciseFormState::new_create()));
                    }
                } else {
                    ui.heading("No matching exercises");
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
                .max(180.0);

            for row in filtered.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = CARD_SPACING;
                    for exercise in row {
                        if show_exercise_card(ui, ctx, image_cache, exercise, card_width)
                        {
                            *next_view = Some(ExerciseTabView::Detail(exercise.name.clone()));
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
        ctx: &egui::Context,
        image_cache: &mut ImageCache,
        target_name: &str,
        next_view: &mut Option<ExerciseTabView>,
    ) {
        let Some(exercise) = self
            .exercises
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(target_name))
            .cloned()
        else {
            *next_view = Some(ExerciseTabView::Grid);
            return;
        };

        ui.horizontal(|ui| {
            if ui.button("← Back").clicked() {
                *next_view = Some(ExerciseTabView::Grid);
            }
            ui.add_space(8.0);
            ui.heading(&exercise.name);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete").clicked() {
                    self.pending_delete = Some(exercise.name.clone());
                }
                if ui.button("Edit").clicked() {
                    *next_view = Some(ExerciseTabView::Form(ExerciseFormState::new_edit(
                        &exercise,
                    )));
                }
            });
        });

        ui.separator();
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            let max_img_width = ui.available_width().min(720.0);
            let max_img_height = 380.0;
            show_image_box(
                ui,
                ctx,
                image_cache,
                &exercise.image_path,
                Vec2::new(max_img_width, max_img_height),
            );

            ui.add_space(14.0);
            ui.label(RichText::new("Tags").strong());
            ui.add_space(4.0);
            if exercise.tags.is_empty() {
                ui.label(RichText::new("No tags").italics().weak());
            } else {
                ui.horizontal_wrapped(|ui| {
                    for tag in &exercise.tags {
                        show_tag_pill(ui, tag);
                    }
                });
            }

            ui.add_space(14.0);
            ui.label(RichText::new("Description").strong());
            ui.add_space(4.0);
            if exercise.description.is_empty() {
                ui.label(RichText::new("No description provided.").italics().weak());
            } else {
                ui.label(&exercise.description);
            }

            ui.add_space(18.0);
            ui.label(
                RichText::new(format!("Folder: {}", exercise.folder_path.display()))
                    .small()
                    .weak(),
            );
        });
    }

    fn show_delete_confirmation(
        &mut self,
        ctx: &egui::Context,
        exercise_name: &str,
        next_view: &mut Option<ExerciseTabView>,
        reload_after: &mut bool,
    ) {
        let mut close_dialog = false;
        egui::Window::new("Delete Exercise")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!(
                    "Delete '{exercise_name}' and remove its folder from the exercise library?"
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
                        match self.library.delete(exercise_name) {
                            Ok(()) => {
                                self.status = Some(StatusMessage {
                                    text: format!("Deleted exercise '{exercise_name}'."),
                                    is_error: false,
                                });
                                *next_view = Some(ExerciseTabView::Grid);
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

#[allow(clippy::too_many_arguments)]
fn show_form(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    library: &ExerciseLibrary,
    image_cache: &mut ImageCache,
    form: &mut ExerciseFormState,
    next_view: &mut Option<ExerciseTabView>,
    reload_after: &mut bool,
    status: &mut Option<StatusMessage>,
) {
    let is_editing = form.editing_original_name.is_some();
    let title = if is_editing {
        "Edit Exercise"
    } else {
        "New Exercise"
    };

    ui.horizontal(|ui| {
        if ui.button("Cancel").clicked() {
            if let Some(orig) = &form.editing_original_name {
                *next_view = Some(ExerciseTabView::Detail(orig.clone()));
            } else {
                *next_view = Some(ExerciseTabView::Grid);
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

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new("Name (unique folder name)").strong());
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .hint_text("e.g. Push-Ups")
                .desired_width(420.0),
        );
        ui.add_space(10.0);

        ui.label(RichText::new("Tags (space-separated words)").strong());
        ui.add(
            egui::TextEdit::singleline(&mut form.tags_text)
                .hint_text("e.g. hands chest easy bodyweight")
                .desired_width(420.0),
        );
        ui.add_space(10.0);

        ui.label(RichText::new("Description").strong());
        ui.add(
            egui::TextEdit::multiline(&mut form.description)
                .desired_rows(6)
                .desired_width(ui.available_width().min(620.0))
                .hint_text("Describe form, cues, and variations..."),
        );
        ui.add_space(10.0);

        ui.label(RichText::new("Image (JPG, JPEG, PNG, or GIF)").strong());
        ui.horizontal(|ui| {
            if ui.button("Choose Image...").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Images", ALLOWED_IMAGE_EXTENSIONS)
                    .pick_file()
                {
                    form.selected_image = Some(path);
                    form.error = None;
                }
            }

            let display_path = form
                .selected_image
                .as_deref()
                .or(form.current_image.as_deref());
            if let Some(path) = display_path {
                ui.label(path.display().to_string());
            } else {
                ui.label(RichText::new("No image selected").italics().weak());
            }
        });

        let preview_path = form
            .selected_image
            .as_deref()
            .or(form.current_image.as_deref());
        if let Some(path) = preview_path {
            ui.add_space(8.0);
            show_image_box(ui, ctx, image_cache, path, Vec2::new(320.0, 200.0));
        }

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if ui.button("Save Exercise").clicked() {
                let input = ExerciseInput {
                    name: form.name.clone(),
                    description: form.description.clone(),
                    tags: parse_tags(&form.tags_text),
                    image_source: form.selected_image.clone(),
                };

                let result = match &form.editing_original_name {
                    Some(original) => library.update(original, &input),
                    None => library.create(&input),
                };

                match result {
                    Ok(saved) => {
                        if let Some(old_img) = &form.current_image {
                            image_cache.invalidate(old_img);
                        }
                        image_cache.invalidate(&saved.image_path);
                        *status = Some(StatusMessage {
                            text: if is_editing {
                                format!("Updated exercise '{}'.", saved.name)
                            } else {
                                format!("Created exercise '{}'.", saved.name)
                            },
                            is_error: false,
                        });
                        *next_view = Some(ExerciseTabView::Detail(saved.name));
                        *reload_after = true;
                    }
                    Err(err) => {
                        form.error = Some(err.to_string());
                    }
                }
            }

            if ui.button("Cancel").clicked() {
                if let Some(orig) = &form.editing_original_name {
                    *next_view = Some(ExerciseTabView::Detail(orig.clone()));
                } else {
                    *next_view = Some(ExerciseTabView::Grid);
                }
            }
        });
    });
}

fn show_exercise_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    image_cache: &mut ImageCache,
    exercise: &Exercise,
    width: f32,
) -> bool {
    let card_bg = ui.visuals().extreme_bg_color;
    let border_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let inner = egui::Frame::NONE
        .fill(card_bg)
        .stroke(Stroke::new(1.0_f32, border_color))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(120.0));
            ui.vertical_centered(|ui| {
                ui.set_min_height(CARD_IMAGE_HEIGHT + 115.0);

                show_image_box(
                    ui,
                    ctx,
                    image_cache,
                    &exercise.image_path,
                    Vec2::new(ui.available_width(), CARD_IMAGE_HEIGHT),
                );

                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(RichText::new(&exercise.name).strong().size(15.0)).truncate(),
                );
                ui.add_space(4.0);

                let (visible_tags, hidden_count) =
                    split_visible_tags(&exercise.tags, CARD_MAX_TAGS);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    if visible_tags.is_empty() {
                        ui.label(RichText::new("No tags").small().italics().weak());
                    } else {
                        for tag in visible_tags {
                            show_tag_pill(ui, tag);
                        }
                        if hidden_count > 0 {
                            ui.label(RichText::new(format!("+{hidden_count}")).small().weak());
                        }
                    }
                });

                ui.add_space(6.0);
                let snippet = truncate_text(&exercise.description, CARD_MAX_DESC_CHARS);
                ui.label(RichText::new(snippet).small().weak());
            })
        });

    let response = ui.interact(
        inner.response.rect,
        ui.make_persistent_id(("exercise_card", &exercise.name)),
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

fn show_tag_pill(ui: &mut egui::Ui, tag: &str) {
    let fill = ui.visuals().widgets.inactive.bg_fill;
    let stroke = ui.visuals().widgets.inactive.bg_stroke.color;
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(tag).small());
        });
}

fn show_image_box(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    image_cache: &mut ImageCache,
    path: &Path,
    bounds: Vec2,
) {
    let (rect, _response) = ui.allocate_exact_size(bounds, egui::Sense::hover());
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

/// Filters exercises by case-insensitive substring match against name, tags, or description.
pub fn filter_exercises<'a>(exercises: &'a [Exercise], query: &str) -> Vec<&'a Exercise> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return exercises.iter().collect();
    }

    exercises
        .iter()
        .filter(|e| {
            e.name.to_lowercase().contains(&q)
                || e.description.to_lowercase().contains(&q)
                || e.tags.iter().any(|t| t.to_lowercase().contains(&q))
        })
        .collect()
}

/// Splits tags into the visible prefix and count of remaining hidden tags.
pub fn split_visible_tags(tags: &[String], max_visible: usize) -> (&[String], usize) {
    if tags.len() <= max_visible {
        (tags, 0)
    } else {
        (&tags[..max_visible], tags.len() - max_visible)
    }
}

/// Truncates `text` to at most `max_chars` characters, appending `...` if shortened.
pub fn truncate_text(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}...", prefix.trim_end())
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_exercise(name: &str, tags: &[&str], desc: &str) -> Exercise {
        Exercise {
            name: name.into(),
            folder_path: PathBuf::from(format!("exercise-library/{name}")),
            image_path: PathBuf::from(format!("exercise-library/{name}/Image.png")),
            description: desc.into(),
            tags: tags.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn filter_exercises_matches_case_insensitively() {
        let items = vec![
            sample_exercise("Push-Ups", &["hands", "chest"], "Upper body press"),
            sample_exercise("Squats", &["legs", "hard"], "Lower body strength"),
        ];

        assert_eq!(filter_exercises(&items, "").len(), 2);
        assert_eq!(filter_exercises(&items, "PUSH").len(), 1);
        assert_eq!(filter_exercises(&items, "LeGs").len(), 1);
        assert_eq!(filter_exercises(&items, "strength").len(), 1);
        assert!(filter_exercises(&items, "cardio").is_empty());
    }

    #[test]
    fn split_visible_tags_reports_overflow() {
        let tags: Vec<String> = ["a", "b", "c", "d", "e"]
            .into_iter()
            .map(String::from)
            .collect();
        let (shown, hidden) = split_visible_tags(&tags, 3);
        assert_eq!(shown.len(), 3);
        assert_eq!(hidden, 2);
    }

    #[test]
    fn truncate_text_collapses_whitespace_and_adds_ellipsis() {
        assert_eq!(truncate_text("Short\n  text", 40), "Short text");
        assert_eq!(
            truncate_text("One two three four five", 10),
            "One two th..."
        );
    }
}
