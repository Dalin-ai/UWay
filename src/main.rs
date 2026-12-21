mod app;
mod geometry;
mod layout;
mod model;
mod rendering;
mod routing;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("UWay")
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/uway.png")).unwrap())
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([760.0, 500.0]),
        ..Default::default()
    };

    eframe::run_native(
        "UWay",
        options,
        Box::new(|cc| Ok(Box::new(app::UWayApp::new(cc)))),
    )
}

