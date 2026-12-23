use eframe::egui;
use std::path::PathBuf;

use super::exercise_tab::ExerciseTab;
use crate::exercise::ExerciseLibrary;
use crate::profile::{ProfileStore, UserProfile};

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
    profile_store: ProfileStore,
    profile: Option<UserProfile>,
    profiles: Vec<UserProfile>,
    exercise_tab: Option<ExerciseTab>,
    profile_name_input: String,
    profile_error: Option<String>,
}

impl TrainingManagerApp {
    /// Creates the app rooted at the given `user-profiles` folder path.
    pub fn new(user_profiles_root: PathBuf) -> Self {
        let profile_store = ProfileStore::new(user_profiles_root);
        let profiles = profile_store.list().unwrap_or_default();
        let profile = (profiles.len() == 1).then(|| profiles[0].clone());
        let exercise_tab = profile.as_ref().map(|p| Self::exercise_tab_for(p));
        Self {
            active_tab: MainTab::ExerciseLibrary,
            profile_store,
            profiles,
            profile,
            exercise_tab,
            profile_name_input: String::new(),
            profile_error: None,
        }
    }

    fn exercise_tab_for(profile: &UserProfile) -> ExerciseTab {
        ExerciseTab::new(ExerciseLibrary::new(
            profile.folder_path.join(ExerciseLibrary::DEFAULT_DIR_NAME),
        ))
    }

    fn choose_profile(&mut self, profile: UserProfile) {
        self.exercise_tab = Some(Self::exercise_tab_for(&profile));
        self.profile = Some(profile);
        self.profile_error = None;
    }

    fn show_greeting(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(100.0);
            ui.heading("Welcome to Training Manager");
            ui.add_space(12.0);
            if self.profiles.is_empty() {
                ui.label("Create a profile to get started.");
            } else {
                ui.label("Choose a profile to continue.");
                for profile in self.profiles.clone() {
                    if ui.button(&profile.name).clicked() {
                        self.choose_profile(profile);
                    }
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.label("Profile name");
                ui.text_edit_singleline(&mut self.profile_name_input);
                if ui.button("Create Profile").clicked() {
                    match self.profile_store.create(&self.profile_name_input) {
                        Ok(profile) => {
                            self.profiles.push(profile.clone());
                            self.choose_profile(profile);
                        }
                        Err(error) => self.profile_error = Some(error.to_string()),
                    }
                }
            });
            if let Some(error) = &self.profile_error {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            }
        });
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
        if self.profile.is_none() {
            egui::CentralPanel::default().show(ctx, |ui| self.show_greeting(ui));
            return;
        }
        self.show_top_bar(ctx);

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            MainTab::ExerciseLibrary => self
                .exercise_tab
                .as_mut()
                .expect("selected profile has exercise tab")
                .show(ui, ctx),
            MainTab::TrainingSessions => {
                Self::show_placeholder(ui, "Training Sessions", "Planned for roadmap step 3.")
            }
            MainTab::TrainingHistory => {
                Self::show_placeholder(ui, "Training History", "Planned for roadmap step 4.")
            }
            MainTab::Settings => Self::show_placeholder(
                ui,
                "Settings",
                "User profile settings will be added in an upcoming step.",
            ),
        });
    }
}
