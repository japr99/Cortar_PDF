//! UI de Cortar PDF 2027 (egui), replicando la app Flet original:
//! selección de PDF, tamaño original, solapamiento en mm, radios de modo,
//! ejecución con contador de páginas y resultado.
//!
//! Tema: sigue el modo día/noche del sistema (modificable con el botón
//! "Tema: …"). El modo día usa una paleta de más contraste que la
//! standard de egui.

use crate::config::ThemeMode;
use crate::pdf::{self, CutMode};
use eframe::egui::{self, Widget};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

enum UiEvent {
    Progress(usize, usize),
    Done(Result<String, String>),
}

pub struct CortarPdfApp {
    file_path: Option<PathBuf>,
    num_pages: usize,
    mediabox: Option<[f64; 4]>,
    overlap_input: String,
    cortar_ancho: bool,
    theme_mode: ThemeMode,
    /// Último valor de la apariencia del sistema (para modo Auto).
    system_dark: bool,
    /// Throttle de la detección del sistema (cada 500 ms).
    last_theme_check: Instant,
    processing: bool,
    rx: Option<Receiver<UiEvent>>,
    archivo_label: String,
    file_size_label: String,
    contador_label: String,
    proceso_label: String,
}

impl CortarPdfApp {
    pub fn new(_cc: &eframe::CreationContext) -> Self {
        Self {
            file_path: None,
            num_pages: 0,
            mediabox: None,
            overlap_input: "0".to_string(),
            cortar_ancho: true,
            // Siempre arranca en "Tema: sistema"; el botón solo cambia la
            // selección durante la sesión (no se persiste).
            theme_mode: ThemeMode::Auto,
            system_dark: system_is_dark(),
            last_theme_check: Instant::now(),
            processing: false,
            rx: None,
            archivo_label: "No se ha seleccionado ningún archivo".to_string(),
            file_size_label: String::new(),
            contador_label: "Procesando página: 0".to_string(),
            proceso_label: String::new(),
        }
    }

    /// Tema efectivo: modo forzado o el del sistema (sondeado cada 500 ms).
    fn effective_dark(&mut self) -> bool {
        match self.theme_mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::Auto => {
                if self.last_theme_check.elapsed().as_millis() >= 500 {
                    self.system_dark = system_is_dark();
                    self.last_theme_check = Instant::now();
                }
                self.system_dark
            }
        }
    }

    /// "Seleccionar PDF": diálogo nativo + carga estructural del PDF.
    fn pick_pdf(&mut self) {
        // Reset tal cual la app original (pick_pdf)
        self.file_path = None;
        self.num_pages = 0;
        self.mediabox = None;
        self.archivo_label = "No se ha seleccionado ningún archivo".to_string();
        self.contador_label = "Procesando página: 0".to_string();
        self.proceso_label = String::new();
        self.overlap_input = "0".to_string();

        let picked = rfd::FileDialog::new()
            .set_title("Selecciona el PDF")
            .add_filter("PDF", &["pdf"])
            .pick_file();
        let Some(path) = picked else { return };

        match pdf::load_document(&path) {
            Ok(doc) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                self.archivo_label = format!("Archivo cargado: {}", name);
                self.num_pages = doc.pages.len();
                self.mediabox = doc.pages.first().map(|p| p.mediabox);
                self.file_size_label = match self.mediabox {
                    Some([l, b, r, t]) => {
                        // La app original usa mediabox.width/height (r-l, t-b)
                        let ancho_mm = round2((r - l) * 0.352778);
                        let alto_mm = round2((t - b) * 0.352778);
                        format!(
                            "Tamaño Original: {} x {} mm",
                            fmt_py_float(ancho_mm),
                            fmt_py_float(alto_mm)
                        )
                    }
                    None => "Tamaño: Desconocido".to_string(),
                };
                self.contador_label = format!("Total de páginas: {}", self.num_pages);
                self.file_path = Some(path);
            }
            Err(e) => {
                self.proceso_label = format!("Error al cargar el PDF: {}", e);
            }
        }
    }

    /// "Ejecutar": lanza el corte en un hilo secundario.
    fn ejecutar(&mut self) {
        if self.processing {
            return;
        }
        let Some(path) = self.file_path.clone() else {
            return;
        };
        if self.num_pages == 0 {
            return;
        }

        // Solapamiento: Decimal(value) de Python; inválido -> 0
        let overlap: f64 = self.overlap_input.trim().parse().unwrap_or(0.0);
        let mode = if self.cortar_ancho {
            CutMode::Ancho
        } else {
            CutMode::Alto
        };

        // Salida: <Escritorio>/<nombre> cortado.pdf (mismo replace que Python)
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let new_name = name.replace(".pdf", " cortado.pdf");
        let output = desktop_dir().join(new_name);

        self.contador_label = format!("Procesando página: 0/{}", self.num_pages);
        self.proceso_label = String::new();
        self.processing = true;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = pdf::cut_pdf(&path, &output, mode, overlap, |done, total| {
                let _ = tx.send(UiEvent::Progress(done, total));
            });
            let _ = tx.send(UiEvent::Done(res.map_err(|e| e.msg)));
        });
        self.rx = Some(rx);
    }

    /// "Tamaño con Solapamiento" (se recalcula en vivo, como el original).
    fn tamano_con_solapamiento(&self) -> String {
        let Some([l, b, r, t]) = self.mediabox else {
            return String::new();
        };
        let ancho_mm = round2((r - l) * 0.352778);
        let alto_mm = round2((t - b) * 0.352778);
        let solapamiento: f64 = self.overlap_input.trim().parse().unwrap_or(0.0);
        let (nw, nh) = if self.cortar_ancho {
            (ancho_mm / 2.0 + solapamiento, alto_mm)
        } else {
            (ancho_mm, alto_mm / 2.0 + solapamiento)
        };
        format!(
            "Tamaño con Solapamiento: {} x {} mm",
            fmt_py_float(nw),
            fmt_py_float(nh)
        )
    }
}

/// Modo día con más contraste que el default de egui: paneles grises,
/// área central blanca, controles blancos con borde definido y texto
/// oscuro fuerte.
fn light_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    v.panel_fill = egui::Color32::from_gray(228);
    v.window_fill = egui::Color32::from_gray(248);
    v.extreme_bg_color = egui::Color32::from_gray(252);
    // Controles (botones, radios, campos): blancos con borde gris definido
    v.widgets.inactive.bg_fill = egui::Color32::WHITE;
    v.widgets.inactive.weak_bg_fill = egui::Color32::from_gray(240);
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(130));
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(20));
    v.widgets.hovered.bg_fill = egui::Color32::from_gray(215);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(70));
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(10));
    v.widgets.active.bg_fill = egui::Color32::from_gray(198);
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(50));
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::BLACK);
    v
}

impl eframe::App for CortarPdfApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Tema día/noche (del sistema o forzado)
        let dark = self.effective_dark();
        ctx.set_visuals(if dark {
            egui::Visuals::dark()
        } else {
            light_visuals()
        });
        // En modo Auto, repintar pronto por si el sistema cambió de tema
        if self.theme_mode == ThemeMode::Auto {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }

        // Drenar eventos del hilo de corte (sacar el receiver para no pelear
        // con el borrow de self dentro del bucle)
        if let Some(rx) = self.rx.take() {
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    UiEvent::Progress(done, total) => {
                        self.contador_label = format!("Procesando página: {}/{}", done, total);
                    }
                    UiEvent::Done(res) => {
                        self.processing = false;
                        finished = true;
                        self.proceso_label = match res {
                            Ok(path) => format!("Proceso finalizado\nGuardado en: {}", path),
                            Err(e) => format!("Error: {}", e),
                        };
                    }
                }
            }
            if !finished {
                self.rx = Some(rx);
            }
            if self.processing {
                ctx.request_repaint();
            }
        }

        // Panel superior: conmutador de tema (a la derecha)
        egui::TopBottomPanel::top("top_panel").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(self.theme_mode.label()).clicked() {
                        self.theme_mode = self.theme_mode.next();
                    }
                });
            });
        });

        // Panel inferior: firma abajo a la izquierda y versión abajo a la
        // derecha.
        egui::TopBottomPanel::bottom("bottom_panel").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("JAPR - 2027").small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("v2.0").small());
                });
            });
        });

        // Contenido central (fondo blanco en modo día, como el original)
        let central_fill = if dark {
            egui::Visuals::dark().panel_fill
        } else {
            egui::Color32::from_gray(250)
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .fill(central_fill)
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                // Columna única centrada (OJO: nada de horizontal_centered,
                // que reserva TODA la altura restante y rompe el espaciado).
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    ui.add_space(6.0);

                    if ui.button("Seleccionar PDF").clicked() {
                        self.pick_pdf();
                    }
                    ui.add_space(8.0);

                    // Archivo cargado (centrado, con wrap)
                    let archivo = self.archivo_label.clone();
                    ui.add(egui::Label::new(egui::RichText::new(archivo).strong()).wrap());

                    // Sizes: solo si hay datos (evita huecos fantasma)
                    if !self.file_size_label.is_empty() {
                        ui.add_space(4.0);
                        ui.label(&self.file_size_label);
                    }
                    let tamano = self.tamano_con_solapamiento();
                    if !tamano.is_empty() {
                        ui.add_space(4.0);
                        ui.label(&tamano);
                    }
                    ui.add_space(12.0);

                    // Campo de solapamiento (máximo 2 caracteres, como el original)
                    ui.label("Solapamiento en mm");
                    let mut overlap = self.overlap_input.clone();
                    let resp = egui::TextEdit::singleline(&mut overlap)
                        .hint_text("Ingrese valor en mm")
                        .desired_width(150.0)
                        .ui(ui);
                    if resp.changed() {
                        // max_length=2 de Flet
                        if overlap.chars().count() > 2 {
                            overlap = overlap.chars().take(2).collect();
                        }
                        self.overlap_input = overlap;
                    }
                    ui.add_space(12.0);

                    // Radios de modo de corte, centrados.
                    // egui 0.29 NO centra las filas ui.horizontal dentro de
                    // una columna top_down(Align::Center) (se pegan a la
                    // izquierda; solo los widgets directos se centran). La
                    // fila horizontal sin scope sí se encoge a su contenido,
                    // así que medimos el ancho de ambos botones (mismo texto
                    // y estilo que usa RadioButton) y añadimos relleno
                    // simétrico: el contenido queda centrado.
                    let sp = ui.spacing();
                    let icon_extra = sp.icon_width + sp.icon_spacing;
                    let gal_a = egui::WidgetText::from("Cortar a lo ancho")
                        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
                    let gal_b = egui::WidgetText::from("Cortar a lo alto")
                        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
                    let w_a = (icon_extra + gal_a.size().x).max(sp.interact_size.x);
                    let w_b = (icon_extra + gal_b.size().x).max(sp.interact_size.x);
                    let gap = 16.0;
                    let row_w = w_a + gap + w_b;
                    let pad = ((ui.available_width() - row_w) / 2.0).max(0.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.radio_value(&mut self.cortar_ancho, true, "Cortar a lo ancho");
                        ui.add_space(gap);
                        ui.radio_value(&mut self.cortar_ancho, false, "Cortar a lo alto");
                        ui.add_space(pad);
                    });
                    ui.add_space(12.0);

                    let ejecutar =
                        ui.add_enabled(!self.processing, egui::Button::new("Ejecutar"));
                    if ejecutar.clicked() {
                        self.ejecutar();
                    }
                    ui.add_space(4.0);

                    ui.label(&self.contador_label);

                    // Resultado: tarjeta con la ruta COMPLETA (wrap, sin
                    // truncar). Solo cuando hay mensaje, para no ocupar espacio.
                    // Tarjeta de resultado: ancho fijo medido (galley con
                    // wrap) + relleno simétrico. El Frame de egui dentro de
                    // la columna centrada se desplazaba 12 px (margen del
                    // panel) y desalineaba los márgenes izq/der.
                    if !self.proceso_label.is_empty() {
                        ui.add_space(4.0);
                        let proceso = self.proceso_label.clone();
                        let avail = ui.available_width();
                        let gal = egui::WidgetText::from(proceso.as_str()).into_galley(
                            ui,
                            Some(egui::TextWrapMode::Wrap),
                            (avail - 48.0).min(640.0),
                            egui::TextStyle::Body,
                        );
                        let card_inner_w = gal.size().x;
                        let card_w = card_inner_w + 18.0; // inner margin 8*2 + stroke
                        let pad = ((avail - card_w) / 2.0).max(0.0);
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            egui::Frame::group(ui.style())
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    ui.set_width(card_inner_w);
                                    ui.add(egui::Label::new(egui::RichText::new(&proceso)).wrap());
                                });
                            ui.add_space(pad);
                        });
                    }
                });
            });
    }
}

/// Carpeta "Escritorio" del usuario en cada plataforma.
/// - macOS: $HOME/Desktop
/// - Windows: %USERPROFILE%\Desktop (HOME no existe en una app GUI de
///   Windows; en disco la carpeta se llama "Desktop" en cualquier idioma)
fn desktop_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let home_key = "USERPROFILE";
    #[cfg(not(target_os = "windows"))]
    let home_key = "HOME";
    let home = std::env::var_os(home_key)
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Desktop")
}

/// ¿El sistema está en modo noche?
fn system_is_dark() -> bool {
    matches!(dark_light::detect(), dark_light::Mode::Dark)
}

/// round(x, 2) de Python (aquí con redondeo comercial; la diferencia es
/// invisible: 0.005 mm).
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Formatea como lo haría str() de Python sobre un float:
/// 330.0 -> "330.0", 449.99 -> "449.99".
fn fmt_py_float(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{:.1}", v)
    } else {
        format!("{}", v)
    }
}
