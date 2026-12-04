//! The interface in its visual order (B.5 of the étape 3 lot 3, D-132): the
//! single entry point through which a text of the interface enters egui.
//!
//! egui 0.37 lays a text out in logical order and shapes each run of a font
//! on its own, turning round only the letters of a right-to-left script: an
//! Arabic sentence would show its words from the left. A text given to a
//! widget therefore goes through [`t`] (one line per paragraph: buttons,
//! entries of a menu, boxes, titles), [`v`] (a label that wraps at the
//! place it is given) or [`tip`] (a tooltip, at the width of the
//! tooltips): cut in lines on its words, each line put in visual order by
//! [`crate::text::bidi`] — the words of the right-to-left script in their
//! logical order, the rest turned round and mirrored —, the isolation marks
//! of the inserted values (R-AR-02) consumed.
//!
//! A text without a right-to-left character goes through unchanged, with no
//! computing at all: the interface in the other languages does not change
//! (R-AR-03). The conversion is cached per text, width and direction.
//!
//! Only the display is concerned: `t()` of the messages, the journal, the
//! files, the clipboard and the titles of the system's windows keep the
//! logical order (R-AR-01).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;

use crate::text::bidi;

/// The context of the application: its fonts measure the words of a label
/// that wraps.
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// Give the module the context of the application (at its creation).
pub fn install(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
}

/// How a text is cut in lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    /// One line per paragraph.
    Line,
    /// Lines no wider than this many points.
    Width(f32),
}

/// The width of the tooltips (egui's `tooltip_width`).
const TIP_WIDTH: f32 = 500.0;

/// The conversions done: text, width in points (0: one line), direction.
type Key = (String, u32, bool);
static CACHE: Mutex<Option<HashMap<Key, Arc<str>>>> = Mutex::new(None);
/// Beyond this many texts the cache starts again (a list that scrolls).
const CACHE_MAX: usize = 8192;

/// The display order of `text` (logical order, as `t()` gives it), cut as
/// `fit` says: the lines joined by line feeds. Unchanged without a
/// right-to-left character, its isolation marks removed.
pub fn visual(text: &str, fit: Fit) -> Cow<'_, str> {
    if !bidi::has_rtl(text) {
        return crate::i18n::strip_isolates(text);
    }
    let base = crate::i18n::ui_is_rtl() || bidi::first_strong_is_rtl(text);
    let width = match fit {
        Fit::Width(w) if w.is_finite() && w > 1.0 => w,
        _ => 0.0,
    };
    let key: Key = (text.to_string(), width as u32, base);
    if let Ok(g) = CACHE.lock()
        && let Some(v) = g.as_ref().and_then(|m| m.get(&key))
    {
        return Cow::Owned(v.to_string());
    }
    let out = compute(text, width, base);
    if let Ok(mut g) = CACHE.lock() {
        let m = g.get_or_insert_with(HashMap::new);
        if m.len() >= CACHE_MAX {
            m.clear();
        }
        m.insert(key, Arc::from(out.as_str()));
    }
    Cow::Owned(out)
}

/// The lines of `text` in visual order.
fn compute(text: &str, width: f32, base: bool) -> String {
    let font = CTX
        .get()
        .map(|c| egui::TextStyle::Body.resolve(&c.global_style()))
        .unwrap_or_else(|| egui::FontId::proportional(14.0));
    let mut rows: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let para = para.strip_suffix('\r').unwrap_or(para);
        if para.is_empty() {
            rows.push(String::new());
            continue;
        }
        let lines: Vec<std::ops::Range<usize>> = match (width > 0.0, CTX.get()) {
            (true, Some(ctx)) => {
                ctx.fonts_mut(|f| crate::ui::bidi::cut_lines(f, para, &font, width))
            }
            _ => std::iter::once(0..para.len()).collect(),
        };
        // No isolate of the document texts here (their numbers would leave
        // « BA2 » cut in two): the values inserted by Fluent carry their own
        // marks (R-AR-02).
        for runs in bidi::visual_lines(para, base, &[], &lines) {
            let row: String = runs
                .iter()
                .flat_map(|r| bidi::pieces(para, r))
                .collect::<String>();
            rows.push(crate::i18n::strip_isolates(row.trim_end()).into_owned());
        }
    }
    rows.join("\n")
}

/// A text a widget receives, in its display order. Implemented for the
/// strings (which come out converted) and for what is already laid out or
/// styled (which goes through unchanged: its text was converted where it was
/// made, see [`egui::RichText`] in the migration).
pub trait Visual {
    type Out;
    fn visual(self, fit: Fit) -> Self::Out;
}

impl<'a> Visual for &'a str {
    type Out = Cow<'a, str>;
    fn visual(self, fit: Fit) -> Cow<'a, str> {
        visual(self, fit)
    }
}

impl<'a> Visual for &'a String {
    type Out = Cow<'a, str>;
    fn visual(self, fit: Fit) -> Cow<'a, str> {
        visual(self, fit)
    }
}

impl<'a> Visual for &'a mut String {
    type Out = Cow<'a, str>;
    fn visual(self, fit: Fit) -> Cow<'a, str> {
        visual(self, fit)
    }
}

impl<'a> Visual for &&'a str {
    type Out = Cow<'a, str>;
    fn visual(self, fit: Fit) -> Cow<'a, str> {
        visual(self, fit)
    }
}

impl Visual for String {
    type Out = String;
    fn visual(self, fit: Fit) -> String {
        match visual(&self, fit) {
            Cow::Borrowed(_) => self,
            Cow::Owned(s) => s,
        }
    }
}

impl<'a> Visual for Cow<'a, str> {
    type Out = Cow<'a, str>;
    fn visual(self, fit: Fit) -> Cow<'a, str> {
        match self {
            Cow::Borrowed(s) => visual(s, fit),
            Cow::Owned(s) => Cow::Owned(s.visual(fit)),
        }
    }
}

/// What goes through unchanged.
macro_rules! as_is {
    ($($t:ty),* $(,)?) => {
        $(impl Visual for $t {
            type Out = $t;
            fn visual(self, _fit: Fit) -> $t {
                self
            }
        })*
    };
}

impl Visual for egui::WidgetText {
    type Out = egui::WidgetText;
    /// A plain text is converted; a styled or laid-out one goes through.
    fn visual(self, fit: Fit) -> egui::WidgetText {
        match self {
            egui::WidgetText::Text(s) => egui::WidgetText::Text(s.visual(fit)),
            other => other,
        }
    }
}

as_is!(
    egui::RichText,
    egui::text::LayoutJob,
    Arc<egui::Galley>,
    Arc<egui::RichText>,
);

impl<'a> Visual for egui::Atoms<'a> {
    type Out = egui::Atoms<'a>;
    fn visual(self, _fit: Fit) -> egui::Atoms<'a> {
        self
    }
}

impl<'a> Visual for egui::Atom<'a> {
    type Out = egui::Atom<'a>;
    fn visual(self, _fit: Fit) -> egui::Atom<'a> {
        self
    }
}

impl<'a> Visual for egui::Image<'a> {
    type Out = egui::Image<'a>;
    fn visual(self, _fit: Fit) -> egui::Image<'a> {
        self
    }
}

impl<A: Visual, B: Visual> Visual for (A, B) {
    type Out = (A::Out, B::Out);
    fn visual(self, fit: Fit) -> Self::Out {
        (self.0.visual(fit), self.1.visual(fit))
    }
}

impl<A: Visual, B: Visual, C: Visual> Visual for (A, B, C) {
    type Out = (A::Out, B::Out, C::Out);
    fn visual(self, fit: Fit) -> Self::Out {
        (self.0.visual(fit), self.1.visual(fit), self.2.visual(fit))
    }
}

/// A text on one line per paragraph (a button, an entry of a menu, a box,
/// a title).
pub fn t<T: Visual>(text: T) -> T::Out {
    text.visual(Fit::Line)
}

/// A label that wraps at the width `ui` has left.
pub fn v<T: Visual>(ui: &egui::Ui, text: T) -> T::Out {
    text.visual(Fit::Width(ui.available_width()))
}

/// A tooltip, at the width of the tooltips.
pub fn tip<T: Visual>(text: T) -> T::Out {
    text.visual(Fit::Width(TIP_WIDTH))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_without_right_to_left_goes_through() {
        assert!(matches!(
            t("Fichier écrit : D:\\Mods\\SS2.esm"),
            Cow::Borrowed(_)
        ));
        let s = String::from("Exporter");
        assert_eq!(t(s), "Exporter");
        // The marks alone are removed.
        assert_eq!(t("Fichier : \u{2068}a.esp\u{2069}"), "Fichier : a.esp");
    }

    #[test]
    fn an_arabic_sentence_comes_in_visual_order() {
        // « ملف مكتوب: <path> » : the path stays whole, on the left; the
        // Arabic words keep their logical letters (egui turns them round),
        // from the right.
        let text = "ملف مكتوب: \u{2068}D:\\Mods\\SS2.esm\u{2069}";
        let shown = t(text);
        assert!(!shown.contains('\u{2068}') && !shown.contains('\u{2069}'));
        assert!(shown.contains("D:\\Mods\\SS2.esm"), "{shown}");
        assert!(shown.starts_with("D:\\Mods\\SS2.esm"), "{shown}");
        assert!(shown.ends_with("ملف"), "{shown}");
        // A name with a number stays whole.
        let shown = t("مستكشف BSA/BA2");
        assert!(shown.starts_with("BSA/BA2"), "{shown}");
        // Two lines stay two lines, each in its order.
        let two = t("ملف\nمكتوب");
        assert_eq!(two, "ملف\nمكتوب");
    }

    #[test]
    fn a_written_file_in_arabic_shows_its_path_whole_and_writes_no_mark() {
        // T-AR-03: « scan-exported » of the application, in Arabic.
        let mut i18n = crate::i18n::I18n::new();
        i18n.set_display_marks(true);
        i18n.set_locale("ara");
        let path = "D:\\Mods\\SS2.esm";
        let msg = i18n.t_arg("scan-exported", "path", path);
        // The message carries the isolation of its value…
        assert!(msg.contains(&format!("\u{2068}{path}\u{2069}")), "{msg:?}");
        // …the display shows the path whole, on the left of the sentence…
        let shown = t(msg.as_str());
        assert!(shown.starts_with(path), "{shown}");
        assert!(
            !shown
                .chars()
                .any(|c| ('\u{2066}'..='\u{2069}').contains(&c))
        );
        // …and what is written (journal log, file, clipboard) is the
        // logical text, without a mark.
        let written = crate::i18n::strip_isolates(&msg);
        assert_eq!(written, format!("تمت كتابة الملف: {path}"));
        let mut j = crate::journal::Journal::new().without_trace();
        j.push(
            crate::journal::Level::Info,
            crate::journal::Kind::Export,
            None,
            &msg,
        );
        let entry = j.entries().last().unwrap();
        assert_eq!(crate::i18n::strip_isolates(&entry.text), written);
        // The command line never isolates.
        let mut cli = crate::i18n::I18n::new();
        cli.set_locale("ara");
        let plain = cli.t_arg("scan-exported", "path", path);
        assert_eq!(plain, written);
    }
}
