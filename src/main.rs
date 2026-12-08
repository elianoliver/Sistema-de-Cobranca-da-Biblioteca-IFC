fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([900.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Sistema de Cobrança da Biblioteca IFC",
        options,
        Box::new(|_creation_context| {
            Ok(Box::new(sistema_cobranca_biblioteca_ifc::LibraryApp::new()))
        }),
    )
}
