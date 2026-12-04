//! Development sheet of the interface in Arabic (B.5 of the étape 3 lot 3,
//! T-AR-01): about thirty messages of the interface — words, values, paths,
//! numbers, shortcuts, names in Latin letters — shown by egui through
//! `rtl::t`, one per row, right-aligned. With `XIMOD_SHOT=<file.png>` a
//! screenshot is saved after a few frames, and with `XIMOD_ROWS=<file.json>`
//! the messages in logical order (with their isolation marks) are written,
//! for the same messages shown by a browser beside them
//! (`tools/rtl_sheet.py`).
//!
//! `XIMOD_LOCALE` chooses another language (default: `ara`).
use eframe::egui;
use ximod_translator::i18n::I18n;
use ximod_translator::ui::rtl;

/// The height of a row, in points.
pub const ROW: f32 = 32.0;
/// The size of the text.
pub const SIZE: f32 = 18.0;

/// The messages: key and values.
const ROWS: &[(&str, &[(&str, &str)])] = &[
    ("menu-file", &[]),
    ("menu-tools", &[]),
    ("menu-help", &[]),
    ("settings-title", &[]),
    ("export-title", &[]),
    ("menu-history", &[]),
    ("tool-esm", &[]),
    ("tool-bsa", &[]),
    ("menu-open-archive", &[]),
    ("fomod-menu", &[]),
    ("pack-menu", &[]),
    ("menu-translate-ui", &[]),
    ("dialog-sst", &[]),
    ("dialog-eet", &[]),
    ("status-export-needs-plugin", &[]),
    ("scan-exported", &[("path", "D:\\Mods\\SS2.esm")]),
    ("err-save", &[("error", "Access denied (os error 5)")]),
    ("undo-tip", &[("op", "Remplacer"), ("count", "12")]),
    ("redo-tip", &[("op", "Valider"), ("count", "3")]),
    (
        "export-count",
        &[("total", "1022"), ("validated", "812"), ("others", "210")],
    ),
    ("export-override-title", &[("game", "Starfield")]),
    ("toolbar-scope-doc", &[("file", "skyrim_dialogue.esp")]),
    (
        "edit-title",
        &[
            ("file", "SimSettlements2.esm"),
            ("n", "42"),
            ("total", "1 337"),
        ],
    ),
    ("edit-source", &[("lang", "English")]),
    ("ftr-progress", &[("done", "250"), ("total", "1000")]),
    (
        "ftr-package-done",
        &[("path", "C:\\Users\\Ali\\SS2_ar.zip"), ("num", "7")],
    ),
    ("variant-copied", &[("name", "Nora"), ("n", "18")]),
    ("tag-posed", &[("name", "Quêtes"), ("n", "5")]),
    ("perso-used", &[("n", "4")]),
    ("close-doc-unsaved", &[("file", "Dawnguard.esm")]),
    (
        "doc-reload-as-game",
        &[("file", "Update.esm"), ("game", "Fallout 4")],
    ),
];

struct App {
    texts: Vec<(String, String)>,
    frames: u32,
    shot: Option<String>,
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::WHITE))
            .show(root, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                for (_key, text) in &self.texts {
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), ROW),
                        egui::Sense::hover(),
                    );
                    let mut row = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(rect.shrink2(egui::vec2(8.0, 0.0)))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    row.label(
                        egui::RichText::new(rtl::t(text.as_str()))
                            .size(SIZE)
                            .color(egui::Color32::BLACK),
                    );
                }
            });
        self.frames += 1;
        if let Some(path) = &self.shot
            && self.frames == 6
        {
            let (path, ctx2) = (path.clone(), ctx.clone());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |img| {
                    let buf: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                    image::save_buffer(
                        &path,
                        &buf,
                        img.width() as u32,
                        img.height() as u32,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                    ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
                    ctx2.request_repaint();
                }),
            ));
        }
        ctx.request_repaint();
    }
}

fn main() -> eframe::Result<()> {
    let shot = std::env::var("XIMOD_SHOT").ok();
    let mut i18n = I18n::new();
    i18n.set_display_marks(true);
    i18n.set_locale(&std::env::var("XIMOD_LOCALE").unwrap_or_else(|_| "ara".into()));
    let texts: Vec<(String, String)> = ROWS
        .iter()
        .map(|(k, args)| (k.to_string(), i18n.t_args(k, args)))
        .collect();
    if let Ok(path) = std::env::var("XIMOD_ROWS") {
        let rows: Vec<serde_json::Value> = texts
            .iter()
            .map(|(k, t)| serde_json::json!({ "key": k, "text": t }))
            .collect();
        std::fs::write(&path, serde_json::to_string_pretty(&rows).unwrap()).unwrap();
    }
    let height = ROW * texts.len() as f32;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, height]),
        ..Default::default()
    };
    eframe::run_native(
        "rtl sheet",
        options,
        Box::new(move |cc| {
            let fonts = ximod_translator::data::LanguagesData::load().all_fonts();
            cc.egui_ctx.set_fonts(
                ximod_translator::fonts::build_font_definitions_with_preview(&fonts, None),
            );
            rtl::install(&cc.egui_ctx);
            Ok(Box::new(App {
                texts,
                frames: 0,
                shot,
            }))
        }),
    )
}
