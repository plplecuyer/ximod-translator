//! The translation grid: a virtualized table of translation-memory entries.
//!
//! Rows are colored by status across every column, the source/translation cells
//! wrap long text (so the translation column can never be pushed off-screen),
//! and the EDID / Source / Traduction columns grow and shrink with the window
//! width. Virtualization is preserved via `heterogeneous_rows`, which renders
//! only the visible rows even though each row has its own (wrapped) height.

use crate::ui::rtl;
use eframe::egui::{self, Color32};
use egui_extras::{Column, TableBuilder};

use crate::status::{self, Status};
use crate::tm::TmEntry;
use crate::undo::EntryState;

/// The pastel colors used per status, indexed by [`Status::index`].
pub type StatusColors = [(u8, u8, u8); status::COUNT];

/// The color for an entry given the configured (customizable) palette.
pub fn status_color(e: &TmEntry, colors: &StatusColors) -> Color32 {
    let (r, g, b) = colors[status::derive(e).index()];
    Color32::from_rgb(r, g, b)
}

/// The Ignoré colour (lines never shown in game, whatever their status).
fn ignored_color(colors: &StatusColors) -> Color32 {
    let (r, g, b) = colors[Status::Ignored.index()];
    Color32::from_rgb(r, g, b)
}

/// A readable text/glyph color for a pastel background (dark, theme-independent).
fn on_pastel() -> Color32 {
    Color32::from_rgb(35, 35, 35)
}

/// Fixed column widths (status / status buttons / GRUP / Champ), in points.
const ST_W: f32 = 40.0;
/// Four small buttons and their gaps (A-04).
const BTN_W: f32 = 96.0;
const GRUP_W: f32 = 66.0;
const CHAMP_W: f32 = 64.0;

/// The optional columns of the grid (Options ▸ Colonnes, D-42).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OptColumns {
    /// The four status buttons right of St (A-04).
    pub status_buttons: bool,
    pub review: bool,
    /// The Perso column (B-26).
    pub perso: bool,
    /// The columns of the variants (B-27).
    pub variants: usize,
    /// The Étiquettes column (B-24).
    pub tags: bool,
    pub provenance: bool,
    pub comment: bool,
    /// The Fichier column of the « Tous les mods » tab (B-25).
    pub file: bool,
}

/// Width of the Fichier column (B-25).
pub const FILE_W: f32 = 150.0;

/// Widths of the flexible columns, in points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Widths {
    edid: f32,
    src: f32,
    tgt: f32,
    review: f32,
    perso: f32,
    /// Each variant column.
    var: f32,
    /// The Étiquettes column (B-24).
    tags: f32,
    prov: f32,
    com: f32,
}

/// Compute the flexible column widths (EDID, Source, Traduction, and the
/// optional Provenance and Commentaire columns, B-09 and C-03) from the
/// available width, so they grow/shrink with the window.
fn flex_widths(avail: f32, gap: f32, opt: OptColumns) -> Widths {
    let cols = 6.0
        + opt.review as u8 as f32
        + opt.perso as u8 as f32
        + opt.variants as f32
        + opt.tags as u8 as f32
        + opt.provenance as u8 as f32
        + opt.comment as u8 as f32;
    let buttons = if opt.status_buttons { BTN_W + gap } else { 0.0 };
    let file = if opt.file { FILE_W + gap } else { 0.0 };
    let fixed = ST_W + buttons + file + GRUP_W + CHAMP_W + gap * cols + 16.0;
    let flex = (avail - fixed).max(280.0);
    let edid = (flex * 0.20).clamp(80.0, 220.0);
    let com = if opt.comment {
        (flex * 0.22).clamp(120.0, 360.0)
    } else {
        0.0
    };
    let prov = if opt.provenance {
        (flex * 0.17).clamp(120.0, 240.0)
    } else {
        0.0
    };
    let tags = if opt.tags {
        (flex * 0.14).clamp(110.0, 220.0)
    } else {
        0.0
    };
    let rest = (flex - edid - com - prov - tags).max(180.0);
    // The review and Perso share the text width with the source and the
    // translation.
    let parts = 2.0 + opt.review as u8 as f32 + opt.perso as u8 as f32 + opt.variants as f32;
    let src = (rest / parts).floor();
    let review = if opt.review { src } else { 0.0 };
    let perso = if opt.perso { src } else { 0.0 };
    let var = if opt.variants > 0 { src } else { 0.0 };
    let tgt = (rest - src - review - perso - var * opt.variants as f32).floor();
    Widths {
        edid,
        src,
        tgt,
        review,
        perso,
        var,
        tags,
        prov,
        com,
    }
}

/// Index of the Relecture, Provenance and Commentaire titles in
/// [`GridLabels::headers`].
pub const H_REVIEW: usize = 6;
pub const H_PROV: usize = 7;
pub const H_COMMENT: usize = 8;
/// The Fichier title (B-25).
pub const H_FILE: usize = 9;
/// The Perso title (B-26).
pub const H_PERSO: usize = 10;
/// The Étiquettes title (B-24).
pub const H_TAGS: usize = 11;

/// What the Étiquettes column shows (B-24): the colour of each tag and the
/// shown name of a reserved one.
pub struct TagsView {
    pub colors: std::collections::HashMap<String, Color32>,
    /// « En attente de réponse », in the language of the interface.
    pub pending: String,
}

impl TagsView {
    pub fn label<'a>(&'a self, name: &'a str) -> &'a str {
        if name == crate::line_tags::PENDING {
            &self.pending
        } else {
            name
        }
    }

    pub fn color(&self, name: &str) -> Color32 {
        self.colors
            .get(name)
            .copied()
            .unwrap_or(Color32::from_rgb(0xcf, 0xe3, 0xf7))
    }
}

/// A tag as a pill of its colour (the grid, the edit window); the click
/// on it.
pub fn tag_pill(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::from_gray(30));
    let size = galley.size() + egui::vec2(12.0, 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(7),
        color,
        egui::Stroke::new(1.0, Color32::from_black_alpha(60)),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.min + egui::vec2(6.0, 2.0),
        galley,
        Color32::from_gray(30),
    );
    resp
}

/// The four buttons of the status column (A-04), in their order: Validé,
/// En attente, Personnalisé, Ignoré.
pub const STATUS_BUTTONS: [Status; 4] = [
    Status::Validated,
    Status::Pending,
    Status::Custom,
    Status::Ignored,
];

/// The texts of the status buttons column (A-04).
#[derive(Debug, Clone, Default)]
pub struct StatusButtonLabels {
    /// « Valider — F5 »… per button of [`STATUS_BUTTONS`].
    pub tips: [String; 4],
    /// Why a greyed button is greyed (« Une ligne sans traduction ne peut
    /// pas être Validé. »), per button.
    pub needs_trans: [String; 4],
}

/// The filter row under the headers (A-10), while it shows: the texts
/// being typed, the errors of the applied ones, and the ≠ of the Relecture
/// cell.
pub struct FilterRow<'a> {
    pub filters: &'a mut crate::filter::ColumnFilters,
    /// The localized error of each applied field, for the red text and
    /// its tooltip.
    pub errors: &'a [Option<String>; crate::filter::N_COLS],
    /// « Seulement les lignes dont la relecture diffère » (A-17), in the
    /// Relecture cell.
    pub review_diff: &'a mut bool,
    pub review_diff_tip: &'a str,
    /// The eraser, left of the row.
    pub clear_tip: &'a str,
}

/// The lines a status button of line `idx` works on (R-A04-02/04): the
/// selection when the line is in it, the line alone otherwise.
pub fn button_targets(selection: &Selection, idx: usize) -> Vec<usize> {
    if selection.rows.contains(&idx) {
        selection.targets()
    } else {
        vec![idx]
    }
}

/// The review text in its cell: a dark blue when it differs from the
/// translation, grey when it is the same (R-A17-01) — readable on every
/// status pastel.
fn review_color(differs: bool) -> Color32 {
    if differs {
        Color32::from_rgb(20, 60, 170)
    } else {
        Color32::from_rgb(115, 115, 115)
    }
}

/// A word-wrap on the glyph advances of a font, for the height of a text
/// at a width without laying it out: the advance of each character is
/// read once (an array for ASCII, a map for the rest).
struct Measurer<'a, 'f> {
    fonts: &'a mut egui::epaint::text::FontsView<'f>,
    font: &'a egui::FontId,
    row: f32,
    ascii: [f32; 128],
    other: std::collections::HashMap<char, f32>,
}

impl<'a, 'f> Measurer<'a, 'f> {
    fn new(fonts: &'a mut egui::epaint::text::FontsView<'f>, font: &'a egui::FontId) -> Self {
        let row = fonts.row_height(font);
        Measurer {
            fonts,
            font,
            row,
            ascii: [-1.0; 128],
            other: std::collections::HashMap::new(),
        }
    }

    fn advance(&mut self, c: char) -> f32 {
        if (c as u32) < 128 {
            let i = c as usize;
            if self.ascii[i] < 0.0 {
                self.ascii[i] = self.fonts.glyph_width(self.font, c);
            }
            self.ascii[i]
        } else {
            if let Some(w) = self.other.get(&c) {
                return *w;
            }
            let w = self.fonts.glyph_width(self.font, c);
            self.other.insert(c, w);
            w
        }
    }

    /// The number of rows a text takes when wrapped at `width`: a break
    /// at the last space of the row, inside a word that is wider than
    /// the row (egui's rule).
    fn rows(&mut self, text: &str, width: f32) -> usize {
        let width = width.max(1.0);
        let mut rows = 1usize;
        let mut x = 0.0f32; // the row so far
        let mut word = 0.0f32; // the current word, part of `x`
        for c in text.chars() {
            if c == '\n' {
                rows += 1;
                x = 0.0;
                word = 0.0;
                continue;
            }
            let a = self.advance(c);
            if x + a > width && x > 0.0 {
                rows += 1;
                if c.is_whitespace() {
                    // With egui 0.37 (D-103) the space after a word must fit on
                    // its row too: the word moves to the next row with it.
                    if word > 0.0 && word < x {
                        x = word + a;
                    } else {
                        x = 0.0;
                    }
                    word = 0.0;
                    continue;
                } else if word > 0.0 && word < x {
                    // The word moves to the next row.
                    x = word;
                } else {
                    x = 0.0;
                    word = 0.0;
                }
            }
            x += a;
            if c.is_whitespace() {
                word = 0.0;
            } else {
                word += a;
            }
        }
        rows
    }

    /// The height of the pills of `labels` flowing at `width` (the
    /// Étiquettes column, B-24): a pill is its text in the small font
    /// (about 0.85 of the body), 12 points of margin and 4 of spacing.
    fn pills_height(&mut self, labels: &[&str], width: f32) -> f32 {
        let mut rows = 1usize;
        let mut x = 0.0f32;
        for l in labels {
            let w: f32 = l.chars().map(|c| self.advance(c)).sum::<f32>() * 0.85 + 16.0;
            if x > 0.0 && x + w > width {
                rows += 1;
                x = 0.0;
            }
            x += w;
        }
        rows as f32 * (self.font.size * 0.85 + 10.0)
    }

    /// The height of a text wrapped at `width` (what a galley would give).
    fn height(&mut self, text: &str, width: f32) -> f32 {
        if text.is_empty() {
            return self.font.size + 4.0;
        }
        self.rows(text, width) as f32 * self.row
    }
}

/// The row heights of the grid, kept from one frame to the next: laying
/// out the source, the translation and the review of every visible line
/// is the cost of a frame on a large file (50 ms a frame with 50 000
/// lines, 800 ms when the column widths change). The heights are
/// recomputed when the document, the view, the widths or the font change;
/// when only the content moved (a cell typed in, an operation), only the
/// lines whose text changed are laid out again.
#[derive(Default)]
pub struct HeightCache {
    key: Option<u64>,
    revision: u64,
    /// Per visible row: a hash of its texts and its height.
    sigs: Vec<u64>,
    heights: Vec<f32>,
}

impl HeightCache {
    /// The heights of `visible`, from the cache or recomputed.
    #[allow(clippy::too_many_arguments)]
    fn heights(
        &mut self,
        ui: &egui::Ui,
        entries: &[TmEntry],
        visible: &[usize],
        doc: (u64, u64),
        w: &Widths,
        review: bool,
        perso: bool,
        variants: &[String],
        tags: Option<&str>,
        font: &egui::FontId,
        pad: f32,
    ) -> Vec<f32> {
        use std::hash::{Hash, Hasher};
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            doc.0.hash(&mut h);
            visible.hash(&mut h);
            w.src.to_bits().hash(&mut h);
            w.tgt.to_bits().hash(&mut h);
            w.review.to_bits().hash(&mut h);
            review.hash(&mut h);
            w.perso.to_bits().hash(&mut h);
            perso.hash(&mut h);
            w.var.to_bits().hash(&mut h);
            variants.hash(&mut h);
            w.tags.to_bits().hash(&mut h);
            tags.hash(&mut h);
            font.hash(&mut h);
            h.finish()
        };
        let sig = |e: &TmEntry| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            e.source.hash(&mut h);
            e.trans.hash(&mut h);
            e.review.hash(&mut h);
            e.perso.hash(&mut h);
            e.variants.hash(&mut h);
            e.tags.hash(&mut h);
            h.finish()
        };
        let full = self.key != Some(key) || self.heights.len() != visible.len();
        let moved = self.revision != doc.1;
        if !full && !moved {
            return self.heights.clone();
        }
        let started = std::time::Instant::now();
        // The heights come from a word-wrap on the glyph advances (the
        // measure egui lays the text out with), without building a galley:
        // ten times cheaper than a layout, exact enough for a row height.
        ui.fonts_mut(|f| {
            let mut m = Measurer::new(f, font);
            let height = |m: &mut Measurer<'_, '_>, e: &TmEntry| {
                let hs = m.height(&e.source, w.src);
                // The editors wrap inside their margin (4 points a side, 2
                // above and below): their text is measured at that width.
                let ht = m.height(&e.trans, w.tgt - 8.0) + 4.0;
                let hr = if review {
                    m.height(&e.review, w.review - 8.0) + 4.0
                } else {
                    0.0
                };
                // The P badge of a Perso used takes 20 points on the right.
                let hp = if perso {
                    m.height(&e.perso, w.perso - 28.0) + 4.0
                } else {
                    0.0
                };
                // The ⚠ of a variant to review takes 20 points too.
                let hv = variants
                    .iter()
                    .filter_map(|n| e.variants.get(n))
                    .map(|t| m.height(t, w.var - 28.0) + 4.0)
                    .fold(0.0, f32::max);
                // The pills of the tags wrap in their column (R-B24-01).
                let hg = match tags {
                    Some(pending) if !e.tags.is_empty() => {
                        let labels: Vec<&str> = e
                            .tags
                            .iter()
                            .map(|t| {
                                if t == crate::line_tags::PENDING {
                                    pending
                                } else {
                                    t.as_str()
                                }
                            })
                            .collect();
                        m.pills_height(&labels, w.tags - 10.0) + 4.0
                    }
                    _ => 0.0,
                };
                hs.max(ht).max(hr).max(hp).max(hv).max(hg).max(font.size) + pad
            };
            if full {
                self.key = Some(key);
                self.revision = doc.1;
                self.sigs = visible.iter().map(|&i| sig(&entries[i])).collect();
                self.heights = visible
                    .iter()
                    .map(|&i| height(&mut m, &entries[i]))
                    .collect();
                tracing::debug!(
                    "grid heights: {} rows in {} ms",
                    visible.len(),
                    started.elapsed().as_millis()
                );
            } else {
                self.revision = doc.1;
                for (n, &i) in visible.iter().enumerate() {
                    let s = sig(&entries[i]);
                    if self.sigs[n] != s {
                        self.sigs[n] = s;
                        self.heights[n] = height(&mut m, &entries[i]);
                    }
                }
            }
        });
        self.heights.clone()
    }
}

/// Height of a text laid out (wrapped) at `width`, cached by egui's galley cache.
pub fn wrapped_height(ui: &egui::Ui, text: &str, width: f32, font: &egui::FontId) -> f32 {
    if text.is_empty() {
        return font.size + 4.0;
    }
    let galley = ui.fonts_mut(|f| {
        f.layout(
            text.to_owned(),
            font.clone(),
            Color32::BLACK,
            width.max(1.0),
        )
    });
    galley.size().y
}

/// Draw the grid. `visible` is the list of indices into `entries` to display
/// (already filtered by the caller). `colors` is the status palette.
///
/// Returns `Some(idx)` — the index (into `entries`) of the row whose translation
/// was edited this frame — so the caller can propagate that translation to the
/// hidden duplicates in the unique-lines view.
/// Translated labels the grid needs: status legends (context menu), the book
/// preview entry and the six column headers (engine-dependent, S-05).
/// Texts of the row context menu (M-01), built once per frame by the
/// application from the i18n bundle.
#[derive(Debug, Default, Clone)]
pub struct MenuLabels {
    pub edit: String,
    pub copy_source: String,
    pub copy_trans: String,
    pub paste_one: String,
    /// « Coller dans les { $n } lignes sélectionnées » — `{n}` replaced here.
    pub paste_many: String,
    pub paste_disabled: String,
    pub trans_eq_source: String,
    pub status_one: String,
    pub status_many: String,
    pub validate_next: String,
    /// « Filtrer sur cet enregistrement ({formid}) ».
    pub filter_record: String,
    pub filter_source: String,
    pub filter_speaker: String,
    pub book: String,
    pub book_disabled: String,
    /// Dictionnaires (lot 3).
    pub add_personal: String,
    pub key_personal: String,
    pub apply_dicts: String,
    pub propagate: String,
    pub key_propagate: String,
    /// Traduire en ligne (D-01).
    pub online: String,
    pub key_online: String,
    /// The Relecture sub-menu (A-17) and its shortcut (Ctrl+Maj+R).
    pub review: String,
    pub review_accept: String,
    pub review_from_trans: String,
    pub review_clear: String,
    pub key_review: String,
    /// The Perso sub-menu (B-26).
    pub perso: String,
    pub perso_use: String,
    pub perso_cancel: String,
    pub perso_from_trans: String,
    pub perso_clear: String,
    /// The Variante sub-menu (B-27): its title, then per declared variant
    /// its three entries (copy the translation, clear, mark up to date).
    pub variant: String,
    pub variant_items: Vec<[String; 3]>,
    /// The Étiquettes sub-menu (B-24): its title, each tag of the document
    /// (shown name, state on the lines the menu acts on: all, none or
    /// some), « En attente de réponse » and its state, then Nouvelle
    /// étiquette… and Gérer les étiquettes….
    pub tags: String,
    pub tag_items: Vec<(String, Option<bool>)>,
    pub tag_pending: (String, Option<bool>),
    pub tag_new: String,
    pub tag_manage: String,
    /// The Historique sub-menu (A-18) and its shortcut (Ctrl+Alt+Z).
    pub history: String,
    pub history_previous: String,
    pub history_show: String,
    pub key_history: String,
    /// Appliquer aux fichiers ouverts (B-25), offered with two files open.
    pub propagate_files: Option<String>,
    /// Transformer ▸ (A-13): the sub-menu, then each command with its
    /// shortcut (empty when it has none), in [`Command::ALL`] order.
    ///
    /// [`Command::ALL`]: crate::text::transform::Command::ALL
    pub transform: String,
    pub transform_items: Vec<(String, String)>,
    /// The target is Chinese: the conversion applies (E-08); otherwise the
    /// tooltip of the greyed entry.
    pub zh_ok: bool,
    pub zh_tip: String,
    /// Concordance… (A-20) and its shortcut (Ctrl+K).
    pub concord: String,
    pub key_concord: String,
    /// Shortcut texts shown at the right of the entries.
    pub key_edit: String,
    pub key_copy: String,
    pub key_paste: String,
    pub key_eq: String,
    pub key_status: [String; 4],
    pub key_validate_next: String,
    /// Text of the clipboard, if any (read once per frame when a menu is open).
    pub clipboard: Option<String>,
}

/// What a menu entry asks the application to do (M-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Edit,
    CopySource,
    CopyTrans,
    PasteOne,
    PasteMany,
    TransEqSource,
    Status(Status),
    ValidateNext,
    FilterRecord,
    FilterSource,
    Book,
    /// Ajouter à mon dictionnaire personnel (B-04).
    AddPersonal,
    /// Appliquer les dictionnaires à la sélection (B-06).
    ApplyDicts,
    /// Appliquer à toutes les lignes de même source… (A-12).
    Propagate,
    /// Filtrer sur ce PNJ (C-02).
    FilterSpeaker,
    /// Traduire en ligne (D-01).
    Online,
    /// Relecture ▸ Traduction = Relecture, Relecture = Traduction,
    /// Effacer la relecture (A-17).
    ReviewAccept,
    ReviewFromTrans,
    ReviewClear,
    /// Perso ▸ Utiliser la colonne Perso, Annuler la colonne Perso, Copier
    /// la traduction dans Perso, Effacer Perso (B-26).
    PersoUse,
    PersoCancel,
    PersoFromTrans,
    PersoClear,
    /// Variante ▸ (B-27), for the variant of that index.
    VariantCopy(u8),
    VariantClear(u8),
    VariantCurrent(u8),
    /// Étiquettes ▸ (B-24): pose (`true`) or take off the tag of that index
    /// in [`MenuLabels::tag_items`], « En attente de réponse », a new tag,
    /// the management window.
    Tag(u16, bool),
    TagPending(bool),
    TagNew,
    TagManage,
    /// Historique ▸ Revenir à la traduction précédente, Afficher
    /// l'historique de la ligne (A-18).
    HistoryPrevious,
    HistoryShow,
    /// Concordance… (A-20).
    Concordance,
    /// Appliquer aux fichiers ouverts (B-25).
    PropagateFiles,
    /// Transformer ▸ (A-13).
    Transform(crate::text::transform::Command),
}

pub struct GridLabels<'a> {
    /// Game of the document: field limits and encoding of the counter (A-05).
    pub game: crate::games::Game,
    /// The page of code the document is written in (D-09): the bytes of
    /// the length badges.
    pub page: crate::codepage::Page,
    /// The bytes unit of the length badge (« o », « B », E-07).
    pub bytes_unit: &'a str,
    /// The texts of the marks, natures and rich tooltips (A-16).
    pub tips: &'a MarkTexts<'a>,
    /// Rich tooltips on Source and Traduction (A-16, `[Columns]
    /// RichTooltips`); the full text alone otherwise.
    pub rich_tooltips: bool,
    /// The words the spell checker flagged per line at its last scan of
    /// this document (A-16): the violet margin.
    pub spelling: &'a std::collections::HashMap<usize, Vec<String>>,
    /// The same for the source (D-11).
    pub spelling_source: &'a std::collections::HashMap<usize, Vec<String>>,
    /// How the document's languages write their numbers (B.6).
    pub numbers: crate::numstyle::NumPair,
    /// Special characters shown as glyphs (A-11, R-A11-07).
    pub show_special: bool,
    /// The source and the target are written from right to left (E-08):
    /// their cells in visual order, on the right.
    pub rtl: (bool, bool),
    /// Lines in anomaly after the last check (D-05): the tooltip per line.
    pub anomalies: &'a std::collections::HashMap<usize, String>,
    /// « Statut — provenance » of a line (B-09), for the status cell.
    pub prov_tip: &'a dyn Fn(&TmEntry) -> Option<String>,
    /// The Provenance column (B-09): the short label of a line; `None`
    /// hides the column.
    pub prov_short: Option<&'a dyn Fn(&TmEntry) -> String>,
    pub menu: &'a MenuLabels,
    pub legends: &'a [String; status::COUNT],
    pub book_label: &'a str,
    /// The column titles: the six fixed ones, then Relecture
    /// ([`H_REVIEW`]), Provenance ([`H_PROV`]) and Commentaire
    /// ([`H_COMMENT`]).
    pub headers: &'a [String; 12],
    /// The Fichier column (« Tous les mods », B-25).
    pub file_col: bool,
    /// The Relecture column (A-17).
    pub review: bool,
    /// The Perso column (B-26) and the tooltip of a Perso used, with
    /// `{perso}` and `{trans}` to fill.
    pub perso: bool,
    pub perso_tip: &'a str,
    /// The columns of the variants (B-27), by name, and the tooltip of a
    /// variant to review.
    pub variants: &'a [String],
    pub stale_tip: &'a str,
    /// The Étiquettes column (B-24); `None` hides it.
    pub tags: Option<&'a TagsView>,
    /// The status buttons column (A-04); `None` hides it.
    pub status_buttons: Option<&'a StatusButtonLabels>,
    /// Shown in the empty body when filters leave no line (R-A10-06).
    pub empty_msg: Option<&'a str>,
    /// The entries of Options ▸ Colonnes (title, shown), offered again on
    /// a right-click of the header (D-42).
    pub col_menu: &'a [(String, bool)],
    /// The sort of the view (A-14): its column shows ▴ / ▾ in the accent
    /// colour; « Ordre du fichier » ends the header's menu.
    pub sort: Option<(crate::sort::SortCol, crate::sort::SortDir)>,
    pub sort_tip: &'a str,
    pub file_order_label: &'a str,
    /// Annuler / Rétablir entries of the context menu (A-01) and whether
    /// they are available.
    pub undo_label: &'a str,
    pub redo_label: &'a str,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Tooltip of a line « never shown in game » (field mode unused).
    pub unused_tip: &'a str,
    /// Tooltip of a line held by its file's VMAD switch (C-08).
    pub vmad_off_tip: &'a str,
    /// Tooltip of the Champ cell: the script and the property of a VMAD
    /// line (C-08).
    pub field_tip: &'a dyn Fn(&TmEntry) -> Option<String>,
    /// The Commentaire column (C-03): the text of a line, generated and
    /// cached by the application; `None` hides the column.
    pub comment: Option<&'a CommentFn<'a>>,
}

/// The texts the marks need (A-16), localized by the application: a mark,
/// the nature of a line, the identity and length lines of the rich tooltip,
/// the title of the marks (`n`).
pub struct MarkTexts<'a> {
    pub mark: &'a dyn Fn(&crate::marks::Mark) -> String,
    pub nature: &'a dyn Fn(crate::marks::Nature) -> String,
    pub identity: &'a dyn Fn(&TmEntry) -> String,
    pub length: &'a dyn Fn(usize, Option<u32>) -> String,
    pub marks_title: &'a dyn Fn(usize) -> String,
}

/// The colour of a mark's gravity (A-16): the theme's error and warning
/// colours, violet for the spelling.
pub fn severity_color(v: &egui::Visuals, s: crate::marks::Severity) -> Color32 {
    use crate::marks::Severity;
    match s {
        Severity::Error => v.error_fg_color,
        Severity::Warning => v.warn_fg_color,
        Severity::Spelling => crate::ui::theme::spelling_color(v),
    }
}

/// The icon of a line's nature (A-16, R-A16-02).
pub fn nature_icon(n: crate::marks::Nature) -> &'static str {
    use crate::marks::Nature;
    match n {
        Nature::Dialogue => crate::icons::QUOTES,
        Nature::Book => crate::icons::BOOK_OPEN_TEXT,
        Nature::Script => crate::icons::GEAR,
        Nature::Message => crate::icons::ENVELOPE_SIMPLE,
    }
}

/// The rich tooltip of a Source or Traduction cell (A-16, R-A16-04): the
/// identity, the whole text (40 lines at most), the marks, the length,
/// « Statut — provenance ».
#[allow(clippy::too_many_arguments)]
pub fn rich_tip(
    ui: &mut egui::Ui,
    e: &TmEntry,
    text: &str,
    marks: &[crate::marks::Mark],
    length: Option<(usize, Option<u32>)>,
    origin: Option<&str>,
    tips: &MarkTexts<'_>,
    rtl: bool,
) {
    ui.set_max_width(480.0);
    ui.label(
        egui::RichText::new(rtl::v(ui, (tips.identity)(e)))
            .monospace()
            .weak(),
    );
    if !text.is_empty() {
        ui.add_space(2.0);
        let lines: Vec<&str> = text.lines().collect();
        let shown = if lines.len() > 40 {
            format!("{}\n…", lines[..40].join("\n"))
        } else {
            text.to_string()
        };
        crate::ui::bidi::doc_label(ui, &shown, rtl);
    }
    if !marks.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new(rtl::v(ui, (tips.marks_title)(marks.len()))).strong());
        for m in marks {
            let c = severity_color(ui.visuals(), m.severity);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(crate::icons::WARNING_CIRCLE).color(c));
                ui.label(egui::RichText::new(rtl::v(ui, (tips.mark)(m))).color(c));
            });
        }
    }
    if length.is_some() || origin.is_some() {
        ui.separator();
    }
    if let Some((n, max)) = length {
        ui.label(rtl::v(ui, (tips.length)(n, max)));
    }
    if let Some(o) = origin {
        ui.label(rtl::v(ui, o));
    }
}

/// The comment of a line (index, entry) → text, C-03.
pub type CommentFn<'a> = dyn Fn(usize, &TmEntry) -> std::sync::Arc<str> + 'a;

/// What happened in the grid this frame (A-01): the application turns it
/// into undoable operations rather than the grid acting silently.
#[derive(Debug, Default)]
pub struct GridOutput {
    /// The translation cell whose text changed this frame.
    pub edited: Option<usize>,
    /// A row was clicked (entry index) with the modifiers held: the
    /// application updates the selection (A-03).
    pub row_clicked: Option<(usize, egui::Modifiers)>,
    /// A row was right-clicked: it joins the selection if it is not in it.
    pub row_right_clicked: Option<usize>,
    /// A row was double-clicked outside its translation cell: the edit
    /// window opens on it (R-A02-01).
    pub row_double_clicked: Option<usize>,
    /// A context-menu entry was chosen, on this row.
    pub menu_action: Option<(usize, MenuAction)>,
    /// The focus request was honoured (the row was drawn and focused).
    pub focus_applied: bool,
    /// The translation cell that gained / lost keyboard focus.
    pub focus_gained: Option<usize>,
    pub focus_lost: Option<usize>,
    /// A status chosen from the context menu: the line, its state before,
    /// and the new status (already applied).
    pub status_set: Option<(usize, EntryState, Status)>,
    pub undo_requested: bool,
    pub redo_requested: bool,
    /// An entry of the header's column menu was toggled (its index in
    /// [`GridLabels::col_menu`]).
    pub column_toggled: Option<usize>,
    /// The review cell (A-17) that changed, gained or lost the focus.
    pub review_edited: Option<usize>,
    pub review_focus_gained: Option<usize>,
    pub review_focus_lost: Option<usize>,
    /// The Perso cell (B-26) that changed, gained or lost the focus.
    pub perso_edited: Option<usize>,
    pub perso_focus_gained: Option<usize>,
    pub perso_focus_lost: Option<usize>,
    /// The variant cell (B-27) that changed, gained or lost the focus.
    pub variant_edited: Option<usize>,
    pub variant_focus_gained: Option<(usize, String)>,
    pub variant_focus_lost: Option<(usize, String)>,
    /// A status button of the column (A-04) was clicked: the line and the
    /// status asked; the application applies it to the line or its
    /// selection.
    pub status_button: Option<(usize, Status)>,
    /// A field of the filter row (A-10) changed this frame / Entrée was
    /// pressed in one / the eraser or the ≠ toggle was used.
    pub filter_typed: bool,
    pub filter_enter: bool,
    pub filter_now: bool,
    /// A sortable title was clicked (A-14) / « Ordre du fichier » was
    /// chosen in the header's menu.
    pub header_clicked: Option<crate::sort::SortCol>,
    pub file_order: bool,
}

/// The lines selected in the grid (entry indices) and the current line.
#[derive(Debug, Default, Clone)]
pub struct Selection {
    pub rows: std::collections::BTreeSet<usize>,
    /// The line the keyboard works on (also the end of a Shift range).
    pub cursor: Option<usize>,
    /// Start of a Shift range.
    pub anchor: Option<usize>,
}

impl Selection {
    pub fn set_single(&mut self, idx: usize) {
        self.rows.clear();
        self.rows.insert(idx);
        self.cursor = Some(idx);
        self.anchor = Some(idx);
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.cursor = None;
        self.anchor = None;
    }

    /// Apply a click with modifiers, in the order of `visible`.
    pub fn click(&mut self, idx: usize, mods: egui::Modifiers, visible: &[usize]) {
        if mods.shift {
            let anchor = self.anchor.unwrap_or(idx);
            let (a, b) = (
                visible.iter().position(|v| *v == anchor),
                visible.iter().position(|v| *v == idx),
            );
            if let (Some(a), Some(b)) = (a, b) {
                if !mods.command {
                    self.rows.clear();
                }
                for &v in &visible[a.min(b)..=a.max(b)] {
                    self.rows.insert(v);
                }
                self.cursor = Some(idx);
                return;
            }
        }
        if mods.command {
            if !self.rows.remove(&idx) {
                self.rows.insert(idx);
            }
            self.cursor = Some(idx);
            self.anchor = Some(idx);
            return;
        }
        self.set_single(idx);
    }

    /// The selected lines, or the cursor line alone.
    pub fn targets(&self) -> Vec<usize> {
        if self.rows.is_empty() {
            self.cursor.into_iter().collect()
        } else {
            self.rows.iter().copied().collect()
        }
    }
}

/// The line after the last target (dir > 0) or before the first (dir < 0)
/// in the order of `visible`; `None` at the edge of the view.
pub fn next_in_view(visible: &[usize], targets: &[usize], dir: i32) -> Option<usize> {
    let edge = if dir > 0 {
        targets.iter().max().copied()
    } else {
        targets.iter().min().copied()
    }?;
    let pos = visible.iter().position(|v| *v == edge)?;
    let next = if dir > 0 {
        pos + 1
    } else {
        pos.checked_sub(1)?
    };
    visible.get(next).copied()
}

/// A selected row: its colour pulled toward the selection colour.
/// A navigation key of the grid (F-04), active while no field has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

impl NavKey {
    /// Consume the navigation key pressed this frame, if any.
    pub fn consume(i: &mut egui::InputState) -> Option<NavKey> {
        use egui::{Key, Modifiers};
        let pairs = [
            (Key::ArrowUp, NavKey::Up),
            (Key::ArrowDown, NavKey::Down),
            (Key::PageUp, NavKey::PageUp),
            (Key::PageDown, NavKey::PageDown),
            (Key::Home, NavKey::Home),
            (Key::End, NavKey::End),
        ];
        pairs
            .iter()
            .find(|(k, _)| i.consume_key(Modifiers::NONE, *k))
            .map(|(_, n)| *n)
    }
}

/// The line a navigation key leads to, in the view order: the entry index
/// of the new line, `None` when the view is empty. Without a current line,
/// Down / PageDown / End land on the first / last line, Up / PageUp / Home
/// on the first.
pub fn nav_target(
    visible: &[usize],
    current: Option<usize>,
    key: NavKey,
    page: usize,
) -> Option<usize> {
    if visible.is_empty() {
        return None;
    }
    let last = visible.len() - 1;
    let page = page.max(1);
    let pos = current.and_then(|c| visible.iter().position(|&v| v == c));
    let new = match (key, pos) {
        (NavKey::Home, _) | (NavKey::Up, None) | (NavKey::PageUp, None) => 0,
        (NavKey::End, _) => last,
        (NavKey::Down, None) | (NavKey::PageDown, None) => 0,
        (NavKey::Up, Some(p)) => p.saturating_sub(1),
        (NavKey::Down, Some(p)) => (p + 1).min(last),
        (NavKey::PageUp, Some(p)) => p.saturating_sub(page),
        (NavKey::PageDown, Some(p)) => (p + page).min(last),
    };
    Some(visible[new])
}

/// Navigation keys of any table (F-04, shared with Architect): the new row
/// position among `n`, or `None` when nothing moved. Silent while a text
/// field is being typed in (`editing`).
pub fn table_nav_keys(
    ctx: &egui::Context,
    pos: Option<usize>,
    n: usize,
    page: usize,
    editing: bool,
) -> Option<usize> {
    if n == 0 || editing {
        return None;
    }
    let key = ctx.input_mut(NavKey::consume)?;
    let visible: Vec<usize> = (0..n).collect();
    nav_target(&visible, pos, key, page).filter(|&p| pos != Some(p))
}

fn selected_tint(base: Color32, sel: Color32) -> Color32 {
    let t = 0.35;
    let mix = |a: u8, b: u8| (a as f32 * (1.0 - t) + b as f32 * t).round() as u8;
    Color32::from_rgb(
        mix(base.r(), sel.r()),
        mix(base.g(), sel.g()),
        mix(base.b(), sel.b()),
    )
}

/// What the row menu needs to know about its line (M-01).
#[derive(Debug, Clone, Copy)]
pub struct MenuRow {
    pub idx: usize,
    pub cur: Status,
    pub unused: bool,
    pub formid: u32,
    pub has_trans: bool,
    /// The line has a review (A-17).
    pub has_review: bool,
    /// The line has a Perso (B-26), and uses it.
    pub has_perso: bool,
    pub perso_on: bool,
    pub is_book: bool,
    /// Lines the menu acts on (1 when the line is outside the selection).
    pub sel_count: usize,
    /// A dialogue reply (INFO): « Filtrer sur ce PNJ » applies.
    pub is_info: bool,
}

/// The row context menu (M-01), on a grid cell or on the Translation area
/// of the edit window (A-02). `full` carries the Annuler / Rétablir labels
/// and availability; `None` restricts the menu to the Édition and Statut
/// groups (R-A02-07). The chosen entry lands in `out`.
pub fn row_menu(
    ui: &mut egui::Ui,
    out: &mut GridOutput,
    row: &MenuRow,
    menu: &MenuLabels,
    legends: &[String; status::COUNT],
    colors: &StatusColors,
    full: Option<(&str, &str, bool, bool)>,
) {
    let MenuRow {
        idx,
        cur,
        unused,
        formid,
        has_trans,
        has_review,
        has_perso,
        perso_on,
        is_book,
        sel_count,
        is_info,
    } = *row;
    let clip_ok = menu.clipboard.as_deref().is_some_and(|t| !t.is_empty());
    let key = |ui: &mut egui::Ui, label: &str, k: &str, enabled: bool, tip: &str| -> bool {
        let resp = ui.add_enabled(
            enabled,
            egui::Button::new(rtl::t(label)).shortcut_text(rtl::t(k)),
        );
        let resp = if enabled || tip.is_empty() {
            resp
        } else {
            resp.on_disabled_hover_text(rtl::tip(tip))
        };
        resp.clicked()
    };
    let mut pick: Option<MenuAction> = None;
    // Édition
    if key(ui, &menu.edit, &menu.key_edit, !unused, "") {
        pick = Some(MenuAction::Edit);
    }
    if key(ui, &menu.copy_source, "", true, "") {
        pick = Some(MenuAction::CopySource);
    }
    if key(ui, &menu.copy_trans, &menu.key_copy, has_trans, "") {
        pick = Some(MenuAction::CopyTrans);
    }
    if sel_count > 1 {
        let label = menu.paste_many.replace("{n}", &sel_count.to_string());
        if key(
            ui,
            &label,
            &menu.key_paste,
            clip_ok && !unused,
            &menu.paste_disabled,
        ) {
            pick = Some(MenuAction::PasteMany);
        }
    } else if key(
        ui,
        &menu.paste_one,
        &menu.key_paste,
        clip_ok && !unused,
        &menu.paste_disabled,
    ) {
        pick = Some(MenuAction::PasteOne);
    }
    if key(ui, &menu.trans_eq_source, &menu.key_eq, !unused, "") {
        pick = Some(MenuAction::TransEqSource);
    }
    // Relecture (A-17): on the line or the selection.
    // Sub-menus of their own (menus.rs): closed when another entry is
    // hovered, on the left of the menu when the right lacks room.
    crate::ui::menus::submenu(ui, !unused, &menu.review, |ui| {
        if key(ui, &menu.review_accept, &menu.key_review, has_review, "") {
            pick = Some(MenuAction::ReviewAccept);
        }
        if key(ui, &menu.review_from_trans, "", has_trans, "") {
            pick = Some(MenuAction::ReviewFromTrans);
        }
        if key(ui, &menu.review_clear, "", has_review, "") {
            pick = Some(MenuAction::ReviewClear);
        }
    });
    // Perso (B-26): on the line or the selection.
    let many = sel_count > 1;
    crate::ui::menus::submenu(ui, !unused, &menu.perso, |ui| {
        if key(
            ui,
            &menu.perso_use,
            "",
            many || (has_perso && !perso_on),
            "",
        ) {
            pick = Some(MenuAction::PersoUse);
        }
        if key(ui, &menu.perso_cancel, "", many || perso_on, "") {
            pick = Some(MenuAction::PersoCancel);
        }
        if key(ui, &menu.perso_from_trans, "", many || has_trans, "") {
            pick = Some(MenuAction::PersoFromTrans);
        }
        if key(ui, &menu.perso_clear, "", many || has_perso, "") {
            pick = Some(MenuAction::PersoClear);
        }
    });
    // Variante (B-27): per declared variant.
    if !menu.variant_items.is_empty() {
        crate::ui::menus::submenu(ui, !unused, &menu.variant, |ui| {
            for (i, [copy, clear, current]) in menu.variant_items.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                let i = i as u8;
                if key(ui, copy, "", true, "") {
                    pick = Some(MenuAction::VariantCopy(i));
                }
                if key(ui, clear, "", true, "") {
                    pick = Some(MenuAction::VariantClear(i));
                }
                if key(ui, current, "", true, "") {
                    pick = Some(MenuAction::VariantCurrent(i));
                }
            }
        });
    }
    // Étiquettes (B-24): a box per tag of the document, the reserved one,
    // a new tag, the management window.
    crate::ui::menus::submenu(ui, true, &menu.tags, |ui| {
        let tick = |ui: &mut egui::Ui, label: &str, state: Option<bool>| -> bool {
            let mut on = state == Some(true);
            ui.add(egui::Checkbox::new(&mut on, rtl::t(label)).indeterminate(state.is_none()))
                .clicked()
        };
        for (i, (label, state)) in menu.tag_items.iter().enumerate() {
            if tick(ui, label, *state) {
                pick = Some(MenuAction::Tag(i as u16, *state != Some(true)));
            }
        }
        if !menu.tag_items.is_empty() {
            ui.separator();
        }
        let (label, state) = &menu.tag_pending;
        if tick(ui, label, *state) {
            pick = Some(MenuAction::TagPending(*state != Some(true)));
        }
        ui.separator();
        if key(ui, &menu.tag_new, "", true, "") {
            pick = Some(MenuAction::TagNew);
        }
        if key(ui, &menu.tag_manage, "", true, "") {
            pick = Some(MenuAction::TagManage);
        }
    });
    // Historique (A-18).
    crate::ui::menus::submenu(ui, !unused, &menu.history, |ui| {
        if key(ui, &menu.history_previous, &menu.key_history, true, "") {
            pick = Some(MenuAction::HistoryPrevious);
        }
        if key(ui, &menu.history_show, "", true, "") {
            pick = Some(MenuAction::HistoryShow);
        }
    });
    // Transformer (A-13): on the translation of the line or the selection.
    crate::ui::menus::submenu(ui, !unused, &menu.transform, |ui| {
        for (cmd, (label, k)) in crate::text::transform::Command::ALL
            .iter()
            .zip(menu.transform_items.iter())
        {
            if cmd.starts_group() {
                ui.separator();
            }
            let zh = *cmd == crate::text::transform::Command::Chinese;
            let enabled = (has_trans || sel_count > 1) && (!zh || menu.zh_ok);
            if key(ui, label, k, enabled, if zh { &menu.zh_tip } else { "" }) {
                pick = Some(MenuAction::Transform(*cmd));
            }
        }
    });
    ui.separator();
    // Statut
    let head = if sel_count > 1 {
        menu.status_many.replace("{n}", &sel_count.to_string())
    } else {
        menu.status_one.clone()
    };
    ui.label(egui::RichText::new(rtl::v(ui, head)).weak().small());
    for (k, st) in [
        Status::Validated,
        Status::Pending,
        Status::Custom,
        Status::Ignored,
    ]
    .iter()
    .enumerate()
    {
        let (r, g, b) = colors[st.index()];
        let mark = if *st == cur {
            format!("{} ", crate::icons::DOT)
        } else {
            "   ".to_string()
        };
        // The legend on its pastel, dark text: readable whatever the theme.
        let text = egui::RichText::new(rtl::t(format!(" {mark}{} ", legends[st.index()])))
            .background_color(Color32::from_rgb(r, g, b))
            .color(on_pastel());
        let resp = ui.add_enabled(
            !unused,
            egui::Button::new(rtl::t(text)).shortcut_text(rtl::t(&menu.key_status[k])),
        );
        if resp.clicked() {
            pick = Some(MenuAction::Status(*st));
        }
    }
    if key(
        ui,
        &menu.validate_next,
        &menu.key_validate_next,
        !unused,
        "",
    ) {
        pick = Some(MenuAction::ValidateNext);
    }
    // Dictionnaires (lot 3): on the grid and in the edit window.
    ui.separator();
    if full.is_some() && key(ui, &menu.apply_dicts, "", !unused, "") {
        pick = Some(MenuAction::ApplyDicts);
    }
    if key(
        ui,
        &menu.add_personal,
        &menu.key_personal,
        !unused && has_trans,
        "",
    ) {
        pick = Some(MenuAction::AddPersonal);
    }
    if key(
        ui,
        &menu.propagate,
        &menu.key_propagate,
        !unused && has_trans,
        "",
    ) {
        pick = Some(MenuAction::Propagate);
    }
    if let Some(label) = &menu.propagate_files
        && key(ui, label, "", !unused && has_trans, "")
    {
        pick = Some(MenuAction::PropagateFiles);
    }
    if key(ui, &menu.online, &menu.key_online, !unused, "") {
        pick = Some(MenuAction::Online);
    }
    if key(ui, &menu.concord, &menu.key_concord, true, "") {
        pick = Some(MenuAction::Concordance);
    }
    if let Some((undo_label, redo_label, can_undo, can_redo)) = full {
        ui.separator();
        // Navigation
        let fr = menu
            .filter_record
            .replace("{formid}", &format!("{formid:08X}"));
        if key(ui, &fr, "", formid != 0, "") {
            pick = Some(MenuAction::FilterRecord);
        }
        if key(ui, &menu.filter_source, "", true, "") {
            pick = Some(MenuAction::FilterSource);
        }
        if key(ui, &menu.filter_speaker, "", is_info, "") {
            pick = Some(MenuAction::FilterSpeaker);
        }
        ui.separator();
        // Outils de la ligne
        if key(ui, &menu.book, "", is_book, &menu.book_disabled) {
            pick = Some(MenuAction::Book);
        }
        ui.separator();
        if ui
            .add_enabled(can_undo, egui::Button::new(rtl::t(undo_label)))
            .clicked()
        {
            out.undo_requested = true;
            pick = None;
            ui.close();
        }
        if ui
            .add_enabled(can_redo, egui::Button::new(rtl::t(redo_label)))
            .clicked()
        {
            out.redo_requested = true;
            pick = None;
            ui.close();
        }
    }
    if let Some(a) = pick {
        out.menu_action = Some((idx, a));
        ui.close();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut egui::Ui,
    entries: &mut [TmEntry],
    visible: &[usize],
    colors: &StatusColors,
    labels: &GridLabels<'_>,
    scroll_to: Option<usize>,
    selection: &Selection,
    focus_request: Option<usize>,
    cache: &mut HeightCache,
    doc: (u64, u64),
    mut filter_row: Option<&mut FilterRow<'_>>,
) -> GridOutput {
    let GridLabels {
        game,
        page,
        bytes_unit,
        tips,
        rich_tooltips,
        spelling,
        spelling_source,
        numbers,
        show_special,
        rtl,
        anomalies,
        prov_tip,
        prov_short,
        menu,
        legends,
        book_label,
        headers,
        undo_label,
        redo_label,
        can_undo,
        can_redo,
        unused_tip,
        vmad_off_tip,
        field_tip,
        comment,
        col_menu,
        review,
        perso,
        perso_tip,
        variants,
        stale_tip,
        tags,
        status_buttons,
        empty_msg,
        file_col,
        sort,
        sort_tip,
        file_order_label,
    } = *labels;
    let muted = crate::ui::special::muted(ui.visuals());
    let _ = book_label;
    let mut out = GridOutput::default();
    let gap = ui.spacing().item_spacing.x;
    let opt = OptColumns {
        status_buttons: status_buttons.is_some(),
        review,
        perso,
        variants: variants.len(),
        tags: tags.is_some(),
        provenance: prov_short.is_some(),
        comment: comment.is_some(),
        file: file_col,
    };
    let w = flex_widths(ui.available_width(), gap, opt);
    let (edid_w, src_w, tgt_w, com_w) = (w.edid, w.src, w.tgt, w.com);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let title_h = font.size + 10.0;
    // The filter row (A-10) lives in the header, under the titles.
    let filter_h = if filter_row.is_some() {
        font.size + 14.0
    } else {
        0.0
    };
    let header_h = title_h + filter_h;
    let dark = on_pastel();
    let sel_color = ui.visuals().selection.bg_fill;
    let accent = ui.visuals().selection.stroke.color;

    // Per-row heights: the tallest of the wrapped source, the wrapped
    // translation and the review, and one text line — plus a little
    // vertical padding; kept between frames (the cache).
    let pad = 8.0;
    let heights = cache.heights(
        ui,
        entries,
        visible,
        doc,
        &w,
        review,
        perso,
        variants,
        tags.map(|t| t.pending.as_str()),
        &font,
        pad,
    );

    let body_top = ui.cursor().top() + header_h;
    let body_left = ui.cursor().left();
    let mut table = TableBuilder::new(ui)
        .striped(false)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::TOP));
    // After undo / redo: bring the first touched line into view (R-A01-04).
    if let Some(pos) = scroll_to.and_then(|idx| visible.iter().position(|v| *v == idx)) {
        table = table.scroll_to_row(pos, Some(egui::Align::Center));
    }
    table = table.column(Column::exact(ST_W));
    if opt.status_buttons {
        table = table.column(Column::exact(BTN_W));
    }
    if opt.file {
        table = table.column(Column::exact(FILE_W));
    }
    table = table
        .column(Column::exact(GRUP_W))
        .column(Column::exact(CHAMP_W))
        .column(Column::exact(edid_w))
        .column(Column::exact(src_w))
        .column(Column::exact(tgt_w));
    if opt.perso {
        table = table.column(Column::exact(w.perso));
    }
    for _ in 0..opt.variants {
        table = table.column(Column::exact(w.var));
    }
    if opt.tags {
        table = table.column(Column::exact(w.tags));
    }
    if opt.review {
        table = table.column(Column::exact(w.review));
    }
    if opt.provenance {
        table = table.column(Column::exact(w.prov));
    }
    if opt.comment {
        table = table.column(Column::exact(com_w));
    }
    use crate::filter::FilterCol as FC;
    use crate::sort::{SortCol as SC, SortDir};
    // The titles and, per column, the field of the filter row (A-10):
    // none under St and the status buttons (R-A10-01); the column a click
    // sorts (A-14), none for the buttons.
    let mut shown: Vec<(&str, Option<FC>, Option<SC>)> = vec![
        (&headers[0], None, Some(SC::Status)),
        (&headers[1], Some(FC::Record), Some(SC::Record)),
        (&headers[2], Some(FC::Field), Some(SC::Field)),
        (&headers[3], Some(FC::Edid), Some(SC::Edid)),
        (&headers[4], Some(FC::Source), Some(SC::Source)),
        (&headers[5], Some(FC::Trans), Some(SC::Trans)),
    ];
    if opt.status_buttons {
        // The buttons speak for themselves: no title.
        shown.insert(1, ("", None, None));
    }
    if opt.file {
        // Second after St and the buttons (R-B25-04).
        let at = if opt.status_buttons { 2 } else { 1 };
        shown.insert(at, (&headers[H_FILE], Some(FC::File), Some(SC::File)));
    }
    if opt.perso {
        shown.push((&headers[H_PERSO], None, None));
    }
    for name in variants {
        shown.push((name.as_str(), None, None));
    }
    if opt.tags {
        shown.push((&headers[H_TAGS], None, None));
    }
    if opt.review {
        shown.push((&headers[H_REVIEW], Some(FC::Review), Some(SC::Review)));
    }
    if opt.provenance {
        shown.push((&headers[H_PROV], Some(FC::Prov), Some(SC::Prov)));
    }
    if opt.comment {
        shown.push((&headers[H_COMMENT], Some(FC::Comment), Some(SC::Comment)));
    }
    let mut toggled: Option<usize> = None;
    table
        .header(header_h, |mut header| {
            for (n, (title, fcol, scol)) in shown.iter().enumerate() {
                header.col(|ui| {
                    let cell = ui.max_rect();
                    let sorted = sort.filter(|(c, _)| Some(*c) == *scol).map(|(_, d)| d);
                    ui.vertical(|ui| {
                        match sorted {
                            // The sorted column: its arrow, in the accent colour.
                            Some(d) => {
                                let arrow = match d {
                                    SortDir::Asc => crate::icons::CARET_UP,
                                    SortDir::Desc => crate::icons::CARET_DOWN,
                                };
                                ui.label(
                                    egui::RichText::new(rtl::v(ui, format!("{title} {arrow}")))
                                        .strong()
                                        .color(accent),
                                );
                            }
                            None => {
                                ui.strong(rtl::v(ui, *title));
                            }
                        }
                        let Some(fr) = filter_row.as_deref_mut() else {
                            return;
                        };
                        ui.add_space(2.0);
                        ui.spacing_mut().item_spacing.x = 2.0;
                        match fcol {
                            Some(c) => {
                                let err = &fr.errors[c.index()];
                                let has_review_btn = *c == FC::Review;
                                let btn_w = if has_review_btn { 26.0 } else { 0.0 };
                                ui.horizontal(|ui| {
                                    let id = ui.scope_id().with(("ximod-col-filter", c.index()));
                                    let mut edit =
                                        egui::TextEdit::singleline(fr.filters.get_mut(*c))
                                            .id(id)
                                            .desired_width((cell.width() - 6.0 - btn_w).max(20.0));
                                    if err.is_some() {
                                        edit = edit.text_color(ui.visuals().error_fg_color);
                                    }
                                    let focused = ui.memory(|m| m.has_focus(id));
                                    // Entrée applies at once; Échap empties
                                    // the field (R-A10-04) — egui drops the
                                    // focus on Échap before the frame, so it
                                    // shows as a focus lost with the key down.
                                    let enter = focused
                                        && ui.input_mut(|i| {
                                            i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                                        });
                                    let esc_down = ui.input(|i| i.key_pressed(egui::Key::Escape));
                                    let resp = ui.add(edit);
                                    let esc = esc_down && resp.lost_focus();
                                    let resp = match err {
                                        Some(e) => resp.on_hover_text(rtl::tip(e)),
                                        None => resp,
                                    };
                                    if resp.changed() {
                                        out.filter_typed = true;
                                    }
                                    if esc && !fr.filters.get(*c).is_empty() {
                                        fr.filters.get_mut(*c).clear();
                                        out.filter_now = true;
                                    }
                                    if enter {
                                        out.filter_enter = true;
                                    }
                                    if has_review_btn
                                        && ui
                                            .selectable_label(*fr.review_diff, "≠")
                                            .on_hover_text(rtl::tip(fr.review_diff_tip))
                                            .clicked()
                                    {
                                        *fr.review_diff = !*fr.review_diff;
                                        out.filter_now = true;
                                    }
                                });
                            }
                            None if n == 0 => {
                                // The eraser, left of the row (R-A10-05).
                                let active = !fr.filters.is_empty() || *fr.review_diff;
                                if ui
                                    .add_enabled(
                                        active,
                                        egui::Button::new(crate::icons::BACKSPACE).small(),
                                    )
                                    .on_hover_text(rtl::tip(fr.clear_tip))
                                    .clicked()
                                {
                                    fr.filters.clear();
                                    *fr.review_diff = false;
                                    out.filter_now = true;
                                }
                            }
                            None => {}
                        }
                    });
                    // The columns menu on a right-click of the title (D-42);
                    // the filter field below keeps its own clicks.
                    let title_rect =
                        egui::Rect::from_min_size(cell.min, egui::vec2(cell.width(), title_h));
                    let resp = ui.interact(
                        title_rect,
                        ui.scope_id().with(("ximod-grid-header", n)),
                        egui::Sense::click(),
                    );
                    // A left click sorts (A-14, R-A14-02).
                    let resp = match scol {
                        Some(c) => {
                            let resp = resp.on_hover_text(rtl::tip(sort_tip));
                            if resp.clicked() {
                                out.header_clicked = Some(*c);
                            }
                            resp
                        }
                        None => resp,
                    };
                    crate::ui::menus::context_menu(&resp, |ui| {
                        for (i, (label, on)) in col_menu.iter().enumerate() {
                            let mut v = *on;
                            if ui.checkbox(&mut v, rtl::t(label)).changed() {
                                toggled = Some(i);
                                ui.close();
                            }
                        }
                        ui.separator();
                        if ui
                            .add_enabled(
                                sort.is_some(),
                                egui::Button::new(rtl::t(file_order_label)),
                            )
                            .clicked()
                        {
                            out.file_order = true;
                            ui.close();
                        }
                    });
                });
            }
        })
        .body(|body| {
            body.heterogeneous_rows(heights.into_iter(), |mut row| {
                let idx = visible[row.index()];
                let (cur, color, is_book, unused, frozen) = {
                    let e = &entries[idx];
                    let is_book = e.rec_sig == "BOOK"
                        || crate::book::has_markup(&e.source)
                        || crate::book::has_markup(&e.trans);
                    // A line never shown in game is red (the Ignoré colour)
                    // whatever its status, and cannot be edited.
                    let color = if e.unused {
                        ignored_color(colors)
                    } else {
                        status_color(e, colors)
                    };
                    // Held by the file's VMAD switch (C-08): not editable
                    // line by line either.
                    let frozen = e.unused || crate::vmad_lock::is_file_locked(e);
                    (status::derive(e), color, is_book, e.unused, frozen)
                };
                let frozen_tip = if unused { unused_tip } else { vmad_off_tip };
                let is_selected = selection.rows.contains(&idx) || selection.cursor == Some(idx);
                let color = if is_selected {
                    selected_tint(color, sel_color)
                } else {
                    color
                };

                // Selection as the menu will see it: a right-click on a line
                // outside the selection selects it alone (R-M01-01).
                let in_sel = selection.rows.contains(&idx);
                let sel_count = if in_sel {
                    selection.rows.len().max(1)
                } else {
                    1
                };
                let formid = entries[idx].formid;
                let has_trans = !entries[idx].trans.is_empty();
                let has_review = !entries[idx].review.is_empty();
                let has_perso = !entries[idx].perso.is_empty();
                let perso_on = entries[idx].perso_on;
                // The row context menu (M-01): one menu, the same on every cell.
                let menu_row = MenuRow {
                    idx,
                    cur,
                    unused,
                    formid,
                    has_trans,
                    has_review,
                    has_perso,
                    perso_on,
                    is_book,
                    sel_count,
                    is_info: entries[idx].rec_sig == "INFO",
                };
                let menu_ui = |ui: &mut egui::Ui, out: &mut GridOutput| {
                    row_menu(
                        ui,
                        out,
                        &menu_row,
                        menu,
                        legends,
                        colors,
                        Some((undo_label, redo_label, can_undo, can_redo)),
                    );
                };

                // The marks of the line (A-16): one computation for the
                // margin bar and the rich tooltips.
                let quality = anomalies.get(&idx).map(String::as_str);
                let words = spelling.get(&idx).map(Vec::as_slice).unwrap_or(&[]);
                let words_src = spelling_source.get(&idx).map(Vec::as_slice).unwrap_or(&[]);
                let marks = crate::marks::of(
                    &entries[idx],
                    &crate::marks::Context {
                        game,
                        page,
                        quality,
                        spelling: words,
                        spelling_source: words_src,
                        numbers,
                    },
                );
                let worst = crate::marks::worst(&marks);
                let nature = crate::marks::nature(&entries[idx]);

                // --- Status cell: colored swatch + glyph. ---
                row.col(|ui| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, color);
                    // The margin bar, at the row's left edge (R-A16-03).
                    if let Some(w) = worst {
                        let bar = egui::Rect::from_min_size(
                            rect.left_top(),
                            egui::vec2(3.0, rect.height()),
                        );
                        ui.painter()
                            .rect_filled(bar, 0.0, severity_color(ui.visuals(), w));
                    }
                    ui.painter().text(
                        rect.center_top() + egui::vec2(0.0, font.size * 0.7),
                        egui::Align2::CENTER_CENTER,
                        rtl::t(cur.glyph()),
                        egui::FontId::proportional(12.0),
                        dark,
                    );
                    // « ≠ » under the glyph for an ambiguous line (B-08).
                    if crate::ambiguity::is_marked(&entries[idx]) {
                        ui.painter().text(
                            egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0),
                            egui::Align2::RIGHT_BOTTOM,
                            "≠",
                            egui::FontId::proportional(11.0),
                            dark,
                        );
                    }
                    // The icon of the line's nature (A-16), grey, at the right
                    // of the swatch.
                    if let Some(n) = nature {
                        ui.painter().text(
                            egui::pos2(rect.right() - 3.0, rect.top() + 2.0),
                            egui::Align2::RIGHT_TOP,
                            rtl::t(nature_icon(n)),
                            egui::FontId::proportional(11.0),
                            Color32::from_gray(95),
                        );
                    }
                    let resp =
                        ui.interact(rect, ui.scope_id().with(("st", idx)), egui::Sense::click());
                    // The nature, then « Statut — provenance » (B-09, R-B09-04).
                    let origin = prov_tip(&entries[idx]);
                    let resp = if nature.is_some() || origin.is_some() {
                        resp.on_hover_ui(|ui| {
                            if let Some(n) = nature {
                                ui.label(rtl::v(
                                    ui,
                                    format!("{} {}", nature_icon(n), (tips.nature)(n)),
                                ));
                            }
                            if let Some(o) = &origin {
                                ui.label(rtl::v(ui, o));
                            }
                        })
                    } else {
                        resp
                    };
                    if resp.clicked() {
                        // The status cell takes the click before the row does.
                        out.row_clicked = Some((idx, resp.ctx.input(|i| i.modifiers)));
                    }
                    if resp.secondary_clicked() {
                        out.row_right_clicked = Some(idx);
                    }
                    if resp.double_clicked() {
                        out.row_double_clicked = Some(idx);
                    }
                    let resp = if frozen {
                        resp.on_hover_text(rtl::tip(frozen_tip))
                    } else {
                        resp
                    };
                    crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                });

                // --- Status buttons (A-04): four small buttons on their
                //     pastel, the current one pressed, an impossible one
                //     greyed with the reason; none on a line never shown. ---
                if let Some(btn) = status_buttons {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        if frozen {
                            return;
                        }
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
                        let e = &entries[idx];
                        for (k, st) in STATUS_BUTTONS.iter().enumerate() {
                            let (r, g, b) = colors[st.index()];
                            let text = egui::RichText::new(rtl::t(st.glyph()))
                                .color(dark)
                                .size(12.0);
                            let button = egui::Button::new(rtl::t(text))
                                .fill(Color32::from_rgb(r, g, b))
                                .selected(*st == cur)
                                .min_size(egui::vec2(20.0, font.size + 4.0));
                            let enabled = st.applicable_to(e);
                            let resp = ui
                                .add_enabled(enabled, button)
                                .on_hover_text(rtl::tip(&btn.tips[k]))
                                .on_disabled_hover_text(rtl::tip(&btn.needs_trans[k]));
                            if resp.clicked() {
                                out.status_button = Some((idx, *st));
                            }
                        }
                    });
                }

                // Helper: paint the cell background then show a (dark) label.
                let paint_label = |ui: &mut egui::Ui, text: &str, wrap: bool| {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                    let mode = if wrap {
                        egui::TextWrapMode::Wrap
                    } else {
                        egui::TextWrapMode::Truncate
                    };
                    // Not selectable: the click goes to the row (A-03), the
                    // text is copied from the menu or the edit window.
                    ui.add(
                        egui::Label::new(egui::RichText::new(rtl::t(text)).color(dark))
                            .wrap_mode(mode)
                            .selectable(false),
                    );
                };

                if opt.file {
                    row.col(|ui| paint_label(ui, &entries[idx].plugin, false));
                }
                row.col(|ui| paint_label(ui, &entries[idx].rec_sig, false));
                row.col(|ui| {
                    paint_label(ui, &entries[idx].field_sig, false);
                    if let Some(tip) = field_tip(&entries[idx]) {
                        ui.interact(
                            ui.max_rect(),
                            ui.scope_id().with(("fld", idx)),
                            egui::Sense::hover(),
                        )
                        .on_hover_text(rtl::tip(tip));
                    }
                });
                // A truncated label already shows its full text on hover: no
                // explicit tooltip, or it would appear twice.
                row.col(|ui| paint_label(ui, &entries[idx].edid, false));
                row.col(|ui| {
                    // The source is read-only but its text can be selected
                    // and copied (Ctrl+C) — recette du 30 novembre 2026; a
                    // click without a drag still selects the row.
                    let mut text_resp: Option<egui::Response> = None;
                    if show_special && crate::replace::has_special(&entries[idx].source) {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        let job = crate::ui::special::job(
                            &entries[idx].source,
                            font.clone(),
                            dark,
                            muted,
                            src_w,
                            false,
                        );
                        text_resp = Some(ui.add(egui::Label::new(job).wrap().selectable(true)));
                    } else if crate::text::bidi::needed(&entries[idx].source, rtl.0) {
                        // E-08: the source in visual order.
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        let area = ui.available_rect_before_wrap();
                        let laid = crate::ui::bidi::layout(
                            ui,
                            &entries[idx].source,
                            rtl.0,
                            &font,
                            dark,
                            area.width(),
                        );
                        crate::ui::bidi::paint(ui, &laid, area, dark);
                    } else {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        text_resp = Some(
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(rtl::v(ui, &entries[idx].source))
                                        .color(dark),
                                )
                                .wrap()
                                .selectable(true),
                            ),
                        );
                    }
                    if let Some(resp) = &text_resp {
                        if resp.clicked() {
                            out.row_clicked = Some((idx, resp.ctx.input(|i| i.modifiers)));
                        }
                        if resp.secondary_clicked() {
                            out.row_right_clicked = Some(idx);
                        }
                        if resp.double_clicked() {
                            out.row_double_clicked = Some(idx);
                        }
                        crate::ui::menus::context_menu(resp, |ui| menu_ui(ui, &mut out));
                    }
                    // The rich tooltip (A-16), or the whole text.
                    let hover = ui.interact(
                        ui.max_rect(),
                        ui.scope_id().with(("src", idx)),
                        egui::Sense::hover(),
                    );
                    let e = &entries[idx];
                    if rich_tooltips {
                        let origin = prov_tip(e);
                        hover.on_hover_ui(|ui| {
                            rich_tip(
                                ui,
                                e,
                                &e.source,
                                &marks,
                                None,
                                origin.as_deref(),
                                tips,
                                rtl.0,
                            )
                        });
                    } else if crate::text::bidi::needed(&e.source, rtl.0) {
                        hover.on_hover_ui(|ui| {
                            ui.set_max_width(480.0);
                            crate::ui::bidi::doc_label(ui, &e.source, rtl.0);
                        });
                    } else {
                        hover.on_hover_text(rtl::tip(&e.source));
                    }
                });

                // --- Translation: editable, frameless (so the row color shows),
                //     multiline so long text wraps instead of overflowing. ---
                row.col(|ui| {
                    ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                    if frozen {
                        // Not translatable: the translation kept under the
                        // VMAD switch, else the source, greyed, no editor.
                        let e = &entries[idx];
                        let shown = if unused || e.trans.is_empty() {
                            &e.source
                        } else {
                            &e.trans
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(rtl::v(ui, shown)).color(dark).weak(),
                            )
                            .wrap()
                            .selectable(false),
                        )
                        .on_hover_text(rtl::tip(frozen_tip));
                        return;
                    }
                    // A line that gives its Perso to the game (B-26): its
                    // translation, the shared one, greyed.
                    let text_color = if crate::perso::uses(&entries[idx]) {
                        dark.gamma_multiply(0.45)
                    } else {
                        dark
                    };
                    ui.visuals_mut().override_text_color = Some(text_color);
                    // The editor fills the cell: a click anywhere in a tall
                    // row (long source) starts the edit, not only its first line.
                    let cell_h = ui.max_rect().height();
                    let mut edit = egui::TextEdit::multiline(&mut entries[idx].trans)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::symmetric(4, 2))
                        .desired_rows(1)
                        .min_size(egui::vec2(tgt_w, cell_h))
                        .desired_width(tgt_w);
                    if rtl.1 {
                        edit = edit.align(egui::Align2::RIGHT_TOP);
                    }
                    let mut layouter =
                        crate::ui::special::layouter(font.clone(), text_color, muted);
                    if show_special {
                        edit = edit.layouter(&mut layouter);
                    }
                    let output = edit.show(ui);
                    if show_special {
                        let right = ui.max_rect().right();
                        crate::ui::special::paint_pilcrows(
                            ui,
                            &output.galley,
                            output.galley_pos,
                            &font,
                            muted,
                            right,
                        );
                    }
                    let resp = output.response.response;
                    // E-08: out of the editor, the translation in visual
                    // order over the logical one (the editor keeps the
                    // logical order, egui placing its cursor there).
                    if !resp.has_focus() && crate::text::bidi::needed(&entries[idx].trans, rtl.1) {
                        let cell = resp.rect;
                        ui.painter().rect_filled(cell, 0.0, color);
                        let area = cell.shrink2(egui::vec2(4.0, 2.0));
                        let laid = crate::ui::bidi::layout(
                            ui,
                            &entries[idx].trans,
                            rtl.1,
                            &font,
                            text_color,
                            area.width(),
                        );
                        crate::ui::bidi::paint(ui, &laid, area, text_color);
                    }
                    if focus_request == Some(idx) {
                        resp.request_focus();
                        out.focus_applied = true;
                    }
                    if resp.gained_focus() {
                        out.focus_gained = Some(idx);
                    }
                    if resp.lost_focus() {
                        out.focus_lost = Some(idx);
                    }
                    if resp.changed() {
                        out.edited = Some(idx);
                    }
                    if resp.secondary_clicked() {
                        out.row_right_clicked = Some(idx);
                    }
                    // The length badge (A-05, R-A05-03): nothing while the
                    // translation fits, « 34 / 32 » in red when over a limit.
                    // The other findings are in the margin bar and the rich
                    // tooltip (A-16).
                    let e = &entries[idx];
                    let report = crate::length::Report::of_page(e, game, page);
                    if report.over() {
                        let cell = ui.max_rect();
                        let small = egui::FontId::proportional((font.size * 0.85).max(9.0));
                        ui.painter().text(
                            egui::pos2(cell.right() - 4.0, cell.top() + 2.0),
                            egui::Align2::RIGHT_TOP,
                            rtl::t(report.badge(bytes_unit)),
                            small,
                            ui.visuals().error_fg_color,
                        );
                    }
                    let resp = if rich_tooltips {
                        let max = report.limits.max_chars.or(report.limits.max_bytes);
                        let n = if report.limits.max_chars.is_none() && max.is_some() {
                            report.bytes
                        } else {
                            report.chars
                        };
                        let origin = prov_tip(e);
                        resp.on_hover_ui(|ui| {
                            rich_tip(
                                ui,
                                e,
                                &e.trans,
                                &marks,
                                Some((n, max)),
                                origin.as_deref(),
                                tips,
                                rtl.1,
                            )
                        })
                    } else if e.trans.is_empty() {
                        resp
                    } else if crate::text::bidi::needed(&e.trans, rtl.1) {
                        resp.on_hover_ui(|ui| {
                            ui.set_max_width(480.0);
                            crate::ui::bidi::doc_label(ui, &e.trans, rtl.1);
                        })
                    } else {
                        resp.on_hover_text(rtl::tip(&e.trans))
                    };
                    crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                });
                // --- Perso (B-26): editable like the translation; a P badge
                //     on the right when the line gives it to the game.
                if perso {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        if frozen {
                            return;
                        }
                        ui.visuals_mut().override_text_color = Some(dark);
                        let used = crate::perso::uses(&entries[idx]);
                        let cell = ui.max_rect();
                        let cell_h = cell.height();
                        let width = (w.perso - 20.0).max(20.0);
                        let mut edit = egui::TextEdit::multiline(&mut entries[idx].perso)
                            .id(ui.scope_id().with(("ximod-perso", idx)))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(4, 2))
                            .desired_rows(1)
                            .min_size(egui::vec2(width, cell_h))
                            .desired_width(width);
                        if rtl.1 {
                            edit = edit.align(egui::Align2::RIGHT_TOP);
                        }
                        let output = edit.show(ui);
                        let resp = output.response.response;
                        if !resp.has_focus()
                            && crate::text::bidi::needed(&entries[idx].perso, rtl.1)
                        {
                            let r = resp.rect;
                            ui.painter().rect_filled(r, 0.0, color);
                            let area = r.shrink2(egui::vec2(4.0, 2.0));
                            let laid = crate::ui::bidi::layout(
                                ui,
                                &entries[idx].perso,
                                rtl.1,
                                &font,
                                dark,
                                area.width(),
                            );
                            crate::ui::bidi::paint(ui, &laid, area, dark);
                        }
                        if used {
                            let badge = egui::Rect::from_min_size(
                                egui::pos2(cell.right() - 18.0, cell.top() + 3.0),
                                egui::vec2(15.0, 15.0),
                            );
                            ui.painter()
                                .rect_filled(badge, 3.0, Color32::from_rgb(232, 222, 245));
                            let small = egui::FontId::proportional((font.size * 0.8).max(9.0));
                            ui.painter().text(
                                badge.center(),
                                egui::Align2::CENTER_CENTER,
                                "P",
                                small,
                                dark,
                            );
                        }
                        if resp.gained_focus() {
                            out.perso_focus_gained = Some(idx);
                        }
                        if resp.lost_focus() {
                            out.perso_focus_lost = Some(idx);
                        }
                        if resp.changed() {
                            out.perso_edited = Some(idx);
                        }
                        if resp.secondary_clicked() {
                            out.row_right_clicked = Some(idx);
                        }
                        let resp = if used {
                            let e = &entries[idx];
                            resp.on_hover_text(rtl::tip(
                                perso_tip
                                    .replace("{perso}", &e.perso)
                                    .replace("{trans}", &e.trans),
                            ))
                        } else {
                            resp
                        };
                        crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                    });
                }
                // --- The variants (B-27): editable like the translation; ⚠
                //     when the translation changed after them.
                for name in variants {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        if frozen {
                            return;
                        }
                        ui.visuals_mut().override_text_color = Some(dark);
                        let cell = ui.max_rect();
                        let width = (w.var - 20.0).max(20.0);
                        let mut buf = entries[idx].variants.get(name).cloned().unwrap_or_default();
                        let mut edit = egui::TextEdit::multiline(&mut buf)
                            .id(ui.scope_id().with(("ximod-variant", name.as_str(), idx)))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(4, 2))
                            .desired_rows(1)
                            .min_size(egui::vec2(width, cell.height()))
                            .desired_width(width);
                        if rtl.1 {
                            edit = edit.align(egui::Align2::RIGHT_TOP);
                        }
                        let output = edit.show(ui);
                        let resp = output.response.response;
                        if resp.changed() {
                            if buf.is_empty() {
                                entries[idx].variants.remove(name);
                            } else {
                                entries[idx].variants.insert(name.clone(), buf.clone());
                            }
                            out.variant_edited = Some(idx);
                        }
                        if !resp.has_focus() && crate::text::bidi::needed(&buf, rtl.1) {
                            let r = resp.rect;
                            ui.painter().rect_filled(r, 0.0, color);
                            let area = r.shrink2(egui::vec2(4.0, 2.0));
                            let laid =
                                crate::ui::bidi::layout(ui, &buf, rtl.1, &font, dark, area.width());
                            crate::ui::bidi::paint(ui, &laid, area, dark);
                        }
                        let stale = crate::variants::is_stale(&entries[idx], name);
                        if stale {
                            let small = egui::FontId::proportional((font.size * 0.9).max(9.0));
                            ui.painter().text(
                                egui::pos2(cell.right() - 4.0, cell.top() + 2.0),
                                egui::Align2::RIGHT_TOP,
                                crate::icons::WARNING,
                                small,
                                ui.visuals().warn_fg_color,
                            );
                        }
                        if resp.gained_focus() {
                            out.variant_focus_gained = Some((idx, name.clone()));
                        }
                        if resp.lost_focus() {
                            out.variant_focus_lost = Some((idx, name.clone()));
                        }
                        if resp.secondary_clicked() {
                            out.row_right_clicked = Some(idx);
                        }
                        let resp = if stale {
                            resp.on_hover_text(rtl::tip(stale_tip))
                        } else {
                            resp
                        };
                        crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                    });
                }
                // --- Étiquettes (B-24): the pills of the line's tags.
                if let Some(view) = tags {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        if frozen {
                            return;
                        }
                        let width = (w.tags - 8.0).max(20.0);
                        let resp = ui
                            .allocate_ui(egui::vec2(width, ui.max_rect().height()), |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                    ui.add_space(2.0);
                                    for t in &entries[idx].tags {
                                        tag_pill(ui, view.label(t), view.color(t));
                                    }
                                });
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.secondary_clicked() {
                            out.row_right_clicked = Some(idx);
                        }
                        crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                    });
                }
                // --- Relecture (A-17): editable like the translation, in
                //     blue when it differs from it, grey when it is the same.
                if review {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        if frozen {
                            return;
                        }
                        let differs = crate::review::differs(&entries[idx]);
                        ui.visuals_mut().override_text_color = Some(review_color(differs));
                        let cell_h = ui.max_rect().height();
                        let output = egui::TextEdit::multiline(&mut entries[idx].review)
                            .id(ui.scope_id().with(("ximod-review", idx)))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(4, 2))
                            .desired_rows(1)
                            .min_size(egui::vec2(w.review, cell_h))
                            .desired_width(w.review)
                            .show(ui);
                        let resp = output.response.response;
                        if resp.gained_focus() {
                            out.review_focus_gained = Some(idx);
                        }
                        if resp.lost_focus() {
                            out.review_focus_lost = Some(idx);
                        }
                        if resp.changed() {
                            out.review_edited = Some(idx);
                        }
                        if resp.secondary_clicked() {
                            out.row_right_clicked = Some(idx);
                        }
                        crate::ui::menus::context_menu(&resp, |ui| menu_ui(ui, &mut out));
                    });
                }
                // --- Provenance (B-09): the short label, the whole one on hover.
                if let Some(short_of) = prov_short {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        let text = short_of(&entries[idx]);
                        let resp = ui.add(
                            egui::Label::new(egui::RichText::new(rtl::v(ui, &text)).color(dark))
                                .wrap_mode(egui::TextWrapMode::Truncate)
                                .selectable(false),
                        );
                        if let Some(full) = prov_tip(&entries[idx]) {
                            resp.on_hover_text(rtl::tip(full));
                        }
                    });
                }
                // --- Commentaire (C-03): generated on first display, cut at
                //     200 characters with the whole text on hover. ---
                if let Some(comment_of) = comment {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, color);
                        let text = comment_of(idx, &entries[idx]);
                        let shown = crate::comments::shown(&text);
                        let label = egui::Label::new(
                            egui::RichText::new(rtl::t(shown.as_deref().unwrap_or(&text)))
                                .color(dark),
                        )
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .selectable(false);
                        let resp = ui.add(label);
                        if shown.is_some() {
                            resp.on_hover_text(rtl::tip(text.to_string()));
                        }
                    });
                }
                // A click anywhere else on the row selects it (A-03); a
                // right-click opens the same menu (M-01).
                let rr = row.response();
                if rr.clicked() {
                    let mods = rr.ctx.input(|i| i.modifiers);
                    out.row_clicked = Some((idx, mods));
                }
                if rr.secondary_clicked() {
                    out.row_right_clicked = Some(idx);
                }
                if rr.double_clicked() {
                    out.row_double_clicked = Some(idx);
                }
                crate::ui::menus::context_menu(&rr, |ui| menu_ui(ui, &mut out));
            });
        });
    out.column_toggled = toggled;
    // No line left: the active filters, in the empty body (R-A10-06).
    if visible.is_empty()
        && let Some(msg) = empty_msg
    {
        ui.painter().text(
            egui::pos2(body_left + 12.0, body_top + 12.0),
            egui::Align2::LEFT_TOP,
            rtl::t(msg),
            font.clone(),
            ui.visuals().weak_text_color(),
        );
    }
    out
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn clicks_build_single_toggle_and_range_selections() {
        let visible = vec![10, 11, 12, 13, 14];
        let mut s = Selection::default();
        s.click(11, egui::Modifiers::NONE, &visible);
        assert_eq!(s.targets(), vec![11]);
        s.click(13, egui::Modifiers::COMMAND, &visible);
        assert_eq!(s.targets(), vec![11, 13]);
        s.click(13, egui::Modifiers::COMMAND, &visible);
        assert_eq!(s.targets(), vec![11], "toggle off");
        s.click(14, egui::Modifiers::SHIFT, &visible);
        assert_eq!(
            s.targets(),
            vec![13, 14],
            "range from the anchor (the last Ctrl-click)"
        );
        s.click(11, egui::Modifiers::NONE, &visible);
        s.click(14, egui::Modifiers::SHIFT, &visible);
        assert_eq!(
            s.targets(),
            vec![11, 12, 13, 14],
            "range from a plain click"
        );
        s.click(10, egui::Modifiers::NONE, &visible);
        assert_eq!(s.targets(), vec![10]);
        let empty = Selection {
            cursor: Some(12),
            ..Default::default()
        };
        assert_eq!(empty.targets(), vec![12], "cursor alone");
    }

    #[test]
    fn navigation_keys_follow_the_view_order() {
        let v = [10usize, 20, 30, 40, 50];
        assert_eq!(nav_target(&v, Some(30), NavKey::Up, 2), Some(20));
        assert_eq!(nav_target(&v, Some(30), NavKey::Down, 2), Some(40));
        assert_eq!(nav_target(&v, Some(30), NavKey::PageUp, 2), Some(10));
        assert_eq!(nav_target(&v, Some(30), NavKey::PageDown, 10), Some(50));
        assert_eq!(nav_target(&v, Some(10), NavKey::Up, 2), Some(10));
        assert_eq!(nav_target(&v, Some(50), NavKey::Down, 2), Some(50));
        assert_eq!(nav_target(&v, Some(30), NavKey::Home, 2), Some(10));
        assert_eq!(nav_target(&v, Some(30), NavKey::End, 2), Some(50));
        // No current line (or one outside the view): a landing line.
        assert_eq!(nav_target(&v, None, NavKey::Down, 2), Some(10));
        assert_eq!(nav_target(&v, Some(99), NavKey::End, 2), Some(50));
        assert_eq!(nav_target(&[], Some(1), NavKey::Down, 2), None);
    }

    #[test]
    fn next_line_follows_the_view_order() {
        let visible = vec![3, 7, 9, 20];
        assert_eq!(next_in_view(&visible, &[7], 1), Some(9));
        assert_eq!(
            next_in_view(&visible, &[3, 9], 1),
            Some(20),
            "after the last of the selection"
        );
        assert_eq!(
            next_in_view(&visible, &[3, 9], -1),
            None,
            "before the first: edge"
        );
        assert_eq!(next_in_view(&visible, &[20], 1), None);
        assert_eq!(next_in_view(&visible, &[9], -1), Some(7));
        assert_eq!(next_in_view(&visible, &[], 1), None);
    }

    /// A status button works on the selection when its line is in it, on
    /// its line alone otherwise (R-A04-02, R-A04-04); the column takes its
    /// width from the text columns and gives it back when hidden
    /// (R-A04-01, T-A04-02).
    #[test]
    fn status_buttons_targets_and_width() {
        let mut s = Selection::default();
        let visible: Vec<usize> = (0..20).collect();
        for i in 0..12 {
            s.click(i, egui::Modifiers::COMMAND, &visible);
        }
        assert_eq!(button_targets(&s, 5), (0..12).collect::<Vec<_>>());
        assert_eq!(button_targets(&s, 15), vec![15], "a line outside");
        let off = flex_widths(1200.0, 4.0, OptColumns::default());
        let on = flex_widths(
            1200.0,
            4.0,
            OptColumns {
                status_buttons: true,
                ..Default::default()
            },
        );
        let total = |w: &Widths| w.edid + w.src + w.tgt;
        assert!((total(&off) - total(&on) - BTN_W - 4.0).abs() < 2.0);
        assert_eq!(
            flex_widths(1200.0, 4.0, OptColumns::default()),
            off,
            "hidden again: the same widths"
        );
    }
}

#[cfg(test)]
mod height_tests {
    use super::*;

    /// The word-wrap estimate of the row heights gives the rows egui's
    /// layout gives, on short, long, broken and unbreakable texts.
    #[test]
    fn measurer_follows_the_layout() {
        let mut owner = egui::text::Fonts::new(
            egui::epaint::text::TextOptions::default(),
            egui::FontDefinitions::default(),
        );
        let mut fonts = owner.with_pixels_per_point(1.0);
        let font = egui::FontId::proportional(14.0);
        let mut layouts = egui::text::Fonts::new(
            egui::epaint::text::TextOptions::default(),
            egui::FontDefinitions::default(),
        );
        let mut layout = layouts.with_pixels_per_point(1.0);
        let mut m = Measurer::new(&mut fonts, &font);
        let texts = [
            "Iron Sword",
            "A long sentence that will certainly wrap on several rows at a narrow width.",
            "Two\nlines",
            "Averyveryveryverylongwordwithoutanyspaceinsideit",
            "  leading spaces and trailing   ",
            "Ancient journey north cloak ancient says ancient journey whiterun",
        ];
        let (mut exact, mut total) = (0, 0);
        for width in [60.0, 120.0, 200.0, 400.0] {
            for t in texts {
                let galley = layout.layout(t.to_owned(), font.clone(), Color32::BLACK, width);
                let rows = galley.rows.len();
                let est = m.rows(t, width);
                // Never below (a row would be cut), at most one row above.
                assert!(
                    est == rows || est == rows + 1,
                    "{t:?} at {width}: egui {rows} rows, estimate {est}"
                );
                exact += (est == rows) as usize;
                total += 1;
            }
        }
        assert!(exact * 10 >= total * 8, "{exact} exact of {total}");
    }
}
