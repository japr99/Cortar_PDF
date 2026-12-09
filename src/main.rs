#![cfg_attr(windows, windows_subsystem = "windows")]
//! En Windows esto evita la ventana de consola negra al abrir la app
//! (cargo compila por defecto como aplicación de consola). En macOS no
//! tiene efecto (cfg_attr solo actúa al compilar para Windows).

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([700.0, 420.0])
            .with_resizable(false), // La ventana original no era redimensionable
            ..Default::default()
    };
    eframe::run_native(
        "Corta PDF",
        options,
        Box::new(|cc| Ok(Box::new(cortar_pdf_2027::ui::CortarPdfApp::new(cc)))),
    )
}
