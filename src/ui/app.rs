use eframe::egui;
use std::path::PathBuf;

use super::exercise_tab::ExerciseTab;
use crate::exercise::ExerciseLibrary;

/// Top-level navigation tabs in the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    ExerciseLibrary,
    TrainingSessions,
    TrainingHistory,
    Settings,
}

impl MainTab {
    const ALL: [Self; 4] = [
        Self::ExerciseLibrary,
        Self::TrainingSessions,
        Self::TrainingHistory,
        Self::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::ExerciseLibrary => "Exercise Library",
            Self::TrainingSessions => "Training Sessions",
            Self::TrainingHistory => "Training History",
            Self::Settings => "Settings",
        }
    }
}

/// Root `eframe` application holding navigation state and tab views.
pub struct TrainingManagerApp {
    active_tab: MainTab,
    exercise_tab: ExerciseTab,
}

impl TrainingManagerApp {
    /// Creates the app rooted at the given `exercise-library` folder path.
    pub fn new(exercise_library_root: PathBuf) -> Self {
        let library = ExerciseLibrary::new(exercise_library_root);
        let exercise_tab = ExerciseTab::new(library);
        Self {
            active_tab: MainTab::ExerciseLibrary,
            exercise_tab,
        }
    }

    fn show_top_bar(&mut self, ctx: &egui::Context) {
        let is_fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));

        egui::TopBottomPanel::top("main_top_bar")
            .exact_height(46.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.heading("Training Manager");
                    ui.separator();

                    for tab in MainTab::ALL {
                        let selected = self.active_tab == tab;
                        if ui.selectable_label(selected, tab.label()).clicked() {
                            self.active_tab = tab;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("Exit")
                            .on_hover_text("Close application")
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }

                        let fs_label = if is_fullscreen {
                            "Exit Fullscreen"
                        } else {
                            "Fullscreen"
                        };
                        if ui
                            .button(fs_label)
                            .on_hover_text("Toggle fullscreen")
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!is_fullscreen));
                        }

                        if ui
                            .button("Minimize")
                            .on_hover_text("Minimize window")
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });
    }

    fn show_placeholder(ui: &mut egui::Ui, title: &str, roadmap_note: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space(120.0);
            ui.heading(title);
            ui.add_space(8.0);
            ui.label(roadmap_note);
        });
    }
}

impl eframe::App for TrainingManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.show_top_bar(ctx);

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            MainTab::ExerciseLibrary => self.exercise_tab.show(ui, ctx),
            MainTab::TrainingSessions => Self::show_placeholder(
                ui,
                "Training Sessions",
                "Planned for roadmap step 3.",
            ),
            MainTab::TrainingHistory => Self::show_placeholder(
                ui,
                "Training History",
                "Planned for roadmap step 4.",
            ),
            MainTab::Settings => Self::show_placeholder(
                ui,
                "Settings",
                "User profile settings will be added in an upcoming step.",
            ),
        });
    }
}
