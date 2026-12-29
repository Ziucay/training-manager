use eframe::egui;
use std::path::PathBuf;

use super::exercise_tab::ExerciseTab;
use super::history_tab::HistoryTab;
use super::profiles_screen::ProfilesScreen;
use super::training_tab::TrainingTab;
use crate::exercise::ExerciseLibrary;
use crate::history::HistoryStore;
use crate::profile::{ProfileStore, UserProfile};
use crate::training::TrainingSessionStore;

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
    profile: Option<UserProfile>,
    profile_screen: ProfilesScreen,
    exercise_tab: ExerciseTab,
    training_tab: Option<TrainingTab>,
    history_store: Option<HistoryStore>,
    history_tab: Option<HistoryTab>,
}

impl TrainingManagerApp {
    /// Creates the app rooted at the given application data directory.
    pub fn new(app_root: PathBuf) -> Self {

        let library = ExerciseLibrary::new(&app_root);
        let exercise_tab = ExerciseTab::new(library);

        let profile_store = ProfileStore::new(&app_root);
        let profile_screen = ProfilesScreen::new(profile_store);
        
        Self {
            active_tab: MainTab::ExerciseLibrary,
            profile_screen,
            profile: None,
            exercise_tab,
            training_tab: None,
            history_store: None,
            history_tab: None,
        }
    }

    fn save_active_session_to_history(&mut self) {
        if let (Some(training_tab), Some(history_store)) =
            (&mut self.training_tab, &self.history_store)
        {
            if training_tab.save_active_if_needed(history_store) {
                if let Some(history_tab) = &mut self.history_tab {
                    history_tab.reload();
                }
            }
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
                            self.save_active_session_to_history();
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
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                                !is_fullscreen,
                            ));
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
        if self.profile.is_none() && self.profile_screen.profile.is_none() {

            egui::CentralPanel::default().show(ctx, |ui| self.profile_screen.show(ui, ctx));
            return;
        }
        else if self.profile.is_none() {
            if let Some(profile) = self.profile_screen.profile.take() {
                let session_store = TrainingSessionStore::new(&profile.folder_path);
                let history_store = HistoryStore::new(&profile.folder_path);
                self.training_tab = Some(TrainingTab::new(session_store));
                self.history_tab = Some(HistoryTab::new(history_store.clone()));
                self.history_store = Some(history_store);
                self.profile = Some(profile);
            }
        }
        self.show_top_bar(ctx);

        let mut history_updated = false;
        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            MainTab::ExerciseLibrary => self
                .exercise_tab
                .show(ui, ctx),
            MainTab::TrainingSessions => {
                if let (Some(training_tab), Some(history_store)) =
                    (&mut self.training_tab, &self.history_store)
                {
                    history_updated = training_tab.show(
                        ui,
                        ctx,
                        self.exercise_tab.exercises(),
                        history_store,
                    );
                } else {
                    Self::show_placeholder( // TODO: this should never happen, but we need to handle the case where the training tab is not initialized yet.
                        ui,
                        "Training Sessions",
                        "Select a user profile to manage training sessions.",
                    );
                }
            }
            MainTab::TrainingHistory => {
                if let Some(history_tab) = &mut self.history_tab {
                    history_tab.show(ui, ctx);
                } else {
                    Self::show_placeholder(
                        ui,
                        "Training History",
                        "Select a user profile to view training history.",
                    );
                }
            }
            MainTab::Settings => Self::show_placeholder(
                ui,
                "Settings",
                "User profile settings will be added in an upcoming step.",
            ),
        });

        if history_updated {
            if let Some(history_tab) = &mut self.history_tab {
                history_tab.reload();
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_active_session_to_history();
    }
}
