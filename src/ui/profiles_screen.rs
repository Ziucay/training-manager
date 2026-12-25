use eframe::egui::{self};

use crate::profile::{ProfileStore, UserProfile};

pub struct ProfilesScreen {
    profile_store: ProfileStore,
    profile_name_input: String,
    profile_error: Option<String>,
    profiles: Vec<UserProfile>,
    pub profile: Option<UserProfile>,
}

impl ProfilesScreen {
    pub fn new(profile_store: ProfileStore) -> Self {
        let profiles = profile_store.list().unwrap_or_default();

        Self {
            profile_store,
            profile_name_input: String::new(),
            profile_error: None,
            profile: (profiles.len() == 1).then(|| profiles[0].clone()),
            profiles,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        self.show_greeting(ui);
    }

    fn choose_profile(&mut self, profile: UserProfile) {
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
                ui.label("Choose a profile to continue.");//TODO: does a clone here make sense? maybe we can just pass a reference to the profile instead of cloning it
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

    
}