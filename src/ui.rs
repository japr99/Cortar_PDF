//! UI de Cortar PDF 2027 (egui) — mismo diseño monocromo que ScaleTools:
//! título grande, secciones con cabeceras grises en MAYÚSCULAS, divisores
//! finos de 1px, controles de 52px, zona de resultado de altura fija (el
//! botón «Ejecutar» nunca se mueve) y pie de firma centrado.
//!
//! Tema: sigue el modo día/noche del sistema (modificable con el botón
//! "Tema: …"). El modo día usa una paleta monocroma de más contraste que la
//! standard de egui.
//!
//! Windows: tipografía y radios más grandes (módulo `font`): en PC el texto
//! calibrado en macOS queda pequeño para los controles de 52px. En macOS
//! todos los valores conservan sus originales (la apariencia de Mac no se
//! toca).

use crate::config::ThemeMode;
use crate::pdf::{self, CutMode};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

/// Altura de los controles (botones y campos), igual a ScaleTools.
const CONTROL_H: f32 = 52.0;
/// Tipografía y medidas de control SOLO en Windows: el diseño se calibró en
/// macOS Retina y en PC el texto queda pequeño para los controles de 52px.
/// En macOS el módulo conserva los valores originales de ScaleTools (la
/// apariencia de Mac no se toca).
#[cfg(target_os = "windows")]
mod font {
    pub const TITLE: f32 = 32.0;
    /// Tamaño de letra del cuerpo (botones, campos, checks, info y contador):
    /// igual al del botón «Tema:» (SMALL) que es el que se ve bien en PC.
    pub const BODY: f32 = 16.0;
    pub const SMALL: f32 = 16.0;
    pub const HEADER: f32 = 22.0;
    /// Texto de resultado tras procesar (mismo cuerpo que lo demás).
    pub const RESULT: f32 = 16.0;
    pub const RESULT_ERR: f32 = 16.0;
    /// Diámetro del círculo de los radios (egui `spacing.icon_width`).
    pub const RADIO_ICON: f32 = 18.0;
    /// Altura FIJA de la zona de resultado (contador + 3 líneas de RESULT).
    pub const RESULT_H: f32 = 96.0;
    /// Altura FIJA del bloque de info (3 líneas de BODY).
    pub const INFO_H: f32 = 76.0;
    /// Reserva bajo «Ejecutar» para el pie de firma.
    pub const FOOT_RESERVE: f32 = 30.0;
    /// Margen vertical del campo de solapamiento para centrar BODY en 52px.
    pub const FIELD_MARGIN_V: f32 = 14.0;
}
#[cfg(not(target_os = "windows"))]
mod font {
    pub const TITLE: f32 = 28.0;
    pub const BODY: f32 = 18.0;
    pub const SMALL: f32 = 12.0;
    pub const HEADER: f32 = 18.0;
    pub const RESULT: f32 = 24.0;
    pub const RESULT_ERR: f32 = 18.0;
    pub const RADIO_ICON: f32 = 14.0; // default de egui; no se aplica en Mac
    pub const RESULT_H: f32 = 124.0;
    pub const INFO_H: f32 = 84.0;
    pub const FOOT_RESERVE: f32 = 25.0;
    pub const FIELD_MARGIN_V: f32 = 14.0;
}
/// Altura FIJA de la zona de resultado: contador + 3 líneas
/// («Proceso finalizado» y «Guardado en: <ruta larga>» pueden ocupar 3
/// líneas con nombres enormes). El botón «Ejecutar» no se mueve.
const RESULT_H: f32 = font::RESULT_H;
/// Altura FIJA del bloque de info bajo «Seleccionar PDF» (3 líneas: nombre,
/// tamaño original y tamaño con solapamiento): cargar o no el PDF no mueve
/// nada debajo.
const INFO_H: f32 = font::INFO_H;
/// Gris de las cabeceras de sección (#8a8a8a de ScaleTools).
const HEADER_GRAY: egui::Color32 = egui::Color32::from_rgb(0x8a, 0x8a, 0x8a);
/// Gris del pie de firma (#888888 de ScaleTools).
const FOOT_GRAY: egui::Color32 = egui::Color32::from_rgb(0x88, 0x88, 0x88);
/// Color del divisor: 1px gris al 40% (#80808066 de ScaleTools).
fn divider_color() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(0x80, 0x80, 0x80, 0x66)
}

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
    pub fn new(cc: &eframe::CreationContext) -> Self {
        // Tipografía y formas, escala de ScaleTools (cuerpo/botones 18px y
        // pie 12px en macOS; en Windows cuerpo 16px = pie, ver `font`),
        // esquinas redondeadas 6px.
        // OJO: en egui 0.29 hay un estilo para el tema oscuro y otro para el
        // claro (`dark_style`/`light_style`); `style_mut` solo tocaba el del
        // tema activo al arrancar y, al detectar Windows el tema claro, la UI
        // se quedaba con los tamaños por defecto de egui (letra 14px).
        // `all_styles_mut` aplica los cambios a AMBOS.
        cc.egui_ctx.all_styles_mut(|style| {
            style.text_styles = vec![
                (
                    egui::TextStyle::Heading,
                    egui::FontId::new(font::TITLE, egui::FontFamily::Proportional),
                ),
                (
                    egui::TextStyle::Body,
                    egui::FontId::new(font::BODY, egui::FontFamily::Proportional),
                ),
                (
                    egui::TextStyle::Button,
                    egui::FontId::new(font::BODY, egui::FontFamily::Proportional),
                ),
                (
                    egui::TextStyle::Monospace,
                    egui::FontId::new(font::BODY, egui::FontFamily::Monospace),
                ),
                (
                    egui::TextStyle::Small,
                    egui::FontId::new(font::SMALL, egui::FontFamily::Proportional),
                ),
            ]
            .into_iter()
            .collect();
            style.spacing.item_spacing = egui::vec2(8.0, 5.0);
            // Diámetro del círculo de los radios (en Mac vale el default de
            // egui y no cambia nada).
            style.spacing.icon_width = font::RADIO_ICON;
            let rounding = egui::Rounding::same(6.0);
            style.visuals.widgets.inactive.rounding = rounding;
            style.visuals.widgets.hovered.rounding = rounding;
            style.visuals.widgets.active.rounding = rounding;
            style.visuals.widgets.noninteractive.rounding = rounding;
        });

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

/// Modo día monocromo (idioma visual de ScaleTools): fondo blanco, controles
/// blancos con borde gris definido y texto oscuro fuerte.
fn light_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::light();
    v.window_fill = egui::Color32::WHITE;
    v.extreme_bg_color = egui::Color32::WHITE;
    // Controles (botones, radios, campos): blancos con borde gris definido
    v.widgets.inactive.bg_fill = egui::Color32::WHITE;
    v.widgets.inactive.weak_bg_fill = egui::Color32::from_gray(248);
    v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(130));
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(20));
    v.widgets.hovered.bg_fill = egui::Color32::from_gray(236);
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(70));
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(10));
    v.widgets.active.bg_fill = egui::Color32::from_gray(222);
    v.widgets.active.bg_stroke = egui::Stroke::new(1.0f32, egui::Color32::from_gray(50));
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0f32, egui::Color32::BLACK);
    v
}

/// Cabecera de sección: semibold gris #8a8a8a (estilo ScaleTools); 18px en
/// macOS y 22px en Windows (`font::HEADER`).
fn section_header(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(
        egui::RichText::new(text.to_uppercase())
            .size(font::HEADER)
            .strong()
            .color(HEADER_GRAY),
    ));
}

/// Divisor de sección: línea 1px gris al 40% con 2px de aire a cada lado
/// (equivalente a los `Rectangle` de `app.slint` de ScaleTools).
fn divider(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, egui::Stroke::new(1.0_f32, divider_color()));
    ui.add_space(8.0);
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

        // Contenido: una sola columna (mismo esquema que `app.slint` de
        // ScaleTools: título, secciones con divisores, aire flexible antes
        // de la acción y pie centrado).
        let central_fill = if dark {
            egui::Visuals::dark().panel_fill
        } else {
            egui::Color32::WHITE
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .fill(central_fill)
                    .inner_margin(16.0),
            )
            .show(ctx, |ui| {
                // Columna única: los widgets directos se centran en X.
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    // Conmutador de tema: pequeño y discreto, arriba a la
                    // derecha (fuera del idioma visual, solo funcionalidad).
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = self.theme_mode.label();
                            // Chip con el estilo normal de botón (borde y
                            // relleno) para que se reconozca como botón.
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(label)
                                            .size(font::SMALL)
                                            .color(FOOT_GRAY),
                                    ),
                                )
                                .clicked()
                            {
                                self.theme_mode = self.theme_mode.next();
                            }
                        });
                    });

                    // ── Título ─────────────────────────────────────
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(
                        egui::RichText::new("Cortar PDF").size(font::TITLE).strong(),
                    ));
                    ui.add_space(10.0); // aire antes de la primera línea
                    divider(ui);

                    // ── Archivo ────────────────────────────────────
                    section_header(ui, "Archivo");
                    let w = ui.available_width();
                    if ui
                        .add_sized([w, CONTROL_H], egui::Button::new("Seleccionar PDF"))
                        .clicked()
                    {
                        self.pick_pdf();
                    }
                    // Bloque de info con altura FIJA (3 líneas reservadas):
                    // nombre del archivo, tamaño original y tamaño con
                    // solapamiento.
                    let archivo = self.archivo_label.clone();
                    let file_size = self.file_size_label.clone();
                    let tamano = self.tamano_con_solapamiento();
                    let frame = egui::Frame::none().show(ui, |ui| {
                        // Archivo cargado (centrado, con wrap)
                        ui.add(egui::Label::new(egui::RichText::new(&archivo).strong()).wrap());
                        // Tamaños: solo si hay datos (evita huecos fantasma)
                        if !file_size.is_empty() {
                            ui.label(&file_size);
                        }
                        if !tamano.is_empty() {
                            ui.label(&tamano);
                        }
                    });
                    let used = frame.response.rect.height();
                    if used < INFO_H {
                        ui.add_space(INFO_H - used);
                    }

                    divider(ui);

                    // ── Solapamiento ───────────────────────────────
                    section_header(ui, "Solapamiento");
                    // Campo más estrecho que la ventana: añadido DIRECTO a la
                    // columna, que lo centra (Align::Center). El truco
                    // previo de relleno simétrico (`add_space(pad)` dentro
                    // de un `horizontal`) hacía que egui expandiera el
                    // `max_rect` de la columna cuando la fila no encajaba
                    // exacto, desplazando a la derecha todo lo de debajo.
                    let field_w = 240.0_f32.min(ui.available_width());
                    let mut overlap = self.overlap_input.clone();
                    // Valor y hint centrados verticalmente dentro de los 52px
                    // (margen superior ≈ (52 - alto de línea)/2; por
                    // plataforma, ver `font::FIELD_MARGIN_V`).
                    let resp = ui.add_sized(
                        [field_w, CONTROL_H],
                        egui::TextEdit::singleline(&mut overlap)
                            .hint_text("Ingrese valor en mm")
                            .margin(egui::Margin::symmetric(8.0, font::FIELD_MARGIN_V)),
                    );
                    if resp.changed() {
                        // max_length=2 de Flet
                        if overlap.chars().count() > 2 {
                            overlap = overlap.chars().take(2).collect();
                        }
                        self.overlap_input = overlap;
                    }

                    // ── Modo de corte ──────────────────────────────
                    ui.add_space(8.0);
                    section_header(ui, "Modo de corte");
                    // Radios con el estilo Button (texto y círculo según
                    // `font`) centrados como bloque.
                    // OJO: NO usar ui.horizontal_centered: en egui 0.29 se
                    // come toda la altura restante y deja el resto del
                    // contenido (RESULTADO, Ejecutar, pie) fuera de pantalla.
                    // Se mide el ancho de ambos radios y se centra la fila
                    // con un rect explícito (`allocate_new_ui`).
                    let sp = ui.spacing();
                    let icon_extra = sp.icon_width + sp.icon_spacing;
                    let gal_a = egui::WidgetText::from("Cortar a lo ancho")
                        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
                    let gal_b = egui::WidgetText::from("Cortar a lo alto")
                        .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
                    let w_a = (icon_extra + gal_a.size().x).max(sp.interact_size.x);
                    let w_b = (icon_extra + gal_b.size().x).max(sp.interact_size.x);
                    let gap = 24.0;
                    let row_w = w_a + gap + w_b;
                    let row_h = gal_a
                        .size()
                        .y
                        .max(gal_b.size().y)
                        .max(sp.interact_size.y);
                    // La fila se centra con un rect explícito (misma idea
                    // que el Align::Center de la columna): se evita el truco
                    // de `add_space(pad)` dentro de un `horizontal`, que hacía
                    // que egui expandiera el `max_rect` y desplazara lo de
                    // debajo a la derecha.
                    let area = ui.available_rect_before_wrap();
                    let row_rect = egui::Rect::from_center_size(
                        egui::pos2(area.center().x, area.min.y + row_h / 2.0),
                        egui::vec2(row_w, row_h),
                    );
                    ui.allocate_new_ui(
                        egui::UiBuilder::new()
                            .max_rect(row_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| {
                            ui.radio_value(&mut self.cortar_ancho, true, "Cortar a lo ancho");
                            ui.add_space(gap);
                            ui.radio_value(&mut self.cortar_ancho, false, "Cortar a lo alto");
                        },
                    );

                    divider(ui);

                    // ── Resultado ──────────────────────────────────
                    // Altura FIJA: el área siempre ocupa 88 px (aunque esté
                    // vacía); así el botón «Ejecutar» no se mueve al procesar.
                    section_header(ui, "Resultado");
                    let proceso = self.proceso_label.clone();
                    let es_error = proceso.starts_with("Error");
                    let frame = egui::Frame::none().show(ui, |ui| {
                        ui.label(&self.contador_label);
                        if !proceso.is_empty() {
                            ui.add_space(4.0);
                            // Errores algo menores (caben siempre);
                            // resultados mayores (valores por plataforma).
                            let size = if es_error {
                                font::RESULT_ERR
                            } else {
                                font::RESULT
                            };
                            ui.add(
                                egui::Label::new(egui::RichText::new(&proceso).size(size)).wrap(),
                            );
                        }
                    });
                    let used_h = frame.response.rect.height();
                    if used_h < RESULT_H {
                        ui.add_space(RESULT_H - used_h);
                    }

                    // Aire antes de la acción (reparte lo que sobre). Se
                    // reserva el alto del botón «Ejecutar» + el pie para que
                    // el pie nunca quede recortado por la ventana.
                    let reserve = CONTROL_H + font::FOOT_RESERVE;
                    let aire = (ui.available_size().y - reserve).max(0.0);
                    ui.add_space(aire);

                    // ── Acción y pie ───────────────────────────────
                    // Se añade DIRECTO a la columna (mismo camino que
                    // «Seleccionar PDF», que sí centraba): `add_enabled_ui`
                    // creaba un `scope` con una UI hija que no heredaba el
                    // centrado de la columna y desplazaba el botón ~14px a la
                    // derecha. Mientras procesa: sin click y texto en gris.
                    let label_ejecutar = if self.processing {
                        egui::RichText::new("Ejecutar").color(egui::Color32::GRAY)
                    } else {
                        egui::RichText::new("Ejecutar")
                    };
                    let resp = ui.add_sized([w, CONTROL_H], egui::Button::new(label_ejecutar));
                    if !self.processing && resp.clicked() {
                        self.ejecutar();
                    }
                    ui.add(egui::Label::new(
                        egui::RichText::new("JAPR 2027 - Version 2.1")
                            .size(font::SMALL)
                            .color(FOOT_GRAY),
                    ));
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
