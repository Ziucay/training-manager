use eframe::egui;
use std::path::PathBuf;
use training_manager::profile::ProfileStore;
use training_manager::ui::TrainingManagerApp;

fn main() -> eframe::Result<()> {
    let profiles_root = PathBuf::from(ProfileStore::DEFAULT_DIR_NAME);
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Training Manager")
            .with_inner_size([1160.0, 740.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Training Manager",
        native_options,
        Box::new(move |_cc| Ok(Box::new(TrainingManagerApp::new(profiles_root)))),
    )
}
