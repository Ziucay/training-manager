use eframe::egui;
use std::path::PathBuf;
use training_manager::ui::TrainingManagerApp;

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        vsync: false,
        viewport: egui::ViewportBuilder::default()
            .with_title("Training Manager")
            .with_inner_size([1160.0, 740.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Training Manager",
        native_options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(TrainingManagerApp::new(PathBuf::from("."))))
        }),
    )
}