//! Variants by character (B-27, D-97, D-128 to D-130): a second, optional
//! translation of a line per declared variant (« Nora »), written in its
//! own output, the lines without one taking the common translation. Pure
//! library: the names, the texts of the lines, the variants to review, the
//! loading from a translated file, the filter and the folders of the
//! outputs; the interface makes the changes undoable operations.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::review::Match;
use crate::status::{self, Status};
use crate::tm::{TmEntry, TmMeta, TranslationMemory, VariantDecl};

/// At most this many variants per document (D-128).
pub const MAX: usize = 8;
/// The longest name of a variant, in characters.
pub const NAME_MAX: usize = 32;

/// Why a name of variant is refused (R-B27-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// « @ » first: the reserved names.
    Reserved,
    /// Another variant has it (case ignored).
    Taken,
    /// A line break or a control character.
    Control,
    /// Eight variants already.
    TooMany,
}

impl NameError {
    pub fn i18n_key(self) -> &'static str {
        match self {
            NameError::Empty => "variant-name-empty",
            NameError::TooLong => "variant-name-long",
            NameError::Reserved => "variant-name-reserved",
            NameError::Taken => "variant-name-taken",
            NameError::Control => "variant-name-control",
            NameError::TooMany => "variant-too-many",
        }
    }
}

/// Whether `name` may name a new variant (or `old` renamed) among `decl`.
pub fn check_name(decl: &[VariantDecl], name: &str, old: Option<&str>) -> Result<(), NameError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(NameError::Empty);
    }
    if n.chars().count() > NAME_MAX {
        return Err(NameError::TooLong);
    }
    if n.starts_with('@') {
        return Err(NameError::Reserved);
    }
    if n.chars().any(char::is_control) {
        return Err(NameError::Control);
    }
    let taken = decl.iter().any(|d| {
        d.name.to_lowercase() == n.to_lowercase()
            && old.is_none_or(|o| !o.eq_ignore_ascii_case(&d.name))
    });
    if taken {
        return Err(NameError::Taken);
    }
    if old.is_none() && decl.len() >= MAX {
        return Err(NameError::TooMany);
    }
    Ok(())
}

/// The folder of a variant's output by default: its name, the characters
/// a file name cannot hold replaced by « _ » (R-B27-01).
pub fn default_dir(name: &str) -> String {
    let d: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let d = d.trim_end_matches(['.', ' ']).to_string();
    if d.is_empty() { "_".into() } else { d }
}

/// Declare a variant (R-B27-01); its folder by default when `dir` is empty.
pub fn declare(meta: &mut TmMeta, name: &str, dir: &str) -> Result<(), NameError> {
    check_name(&meta.variants, name, None)?;
    let name = name.trim().to_string();
    let dir = if dir.trim().is_empty() {
        default_dir(&name)
    } else {
        default_dir(dir)
    };
    meta.variants.push(VariantDecl { name, dir });
    Ok(())
}

/// Rename a variant: the declaration and the texts of the lines follow.
pub fn rename(
    meta: &mut TmMeta,
    entries: &mut [TmEntry],
    old: &str,
    new: &str,
) -> Result<(), NameError> {
    check_name(&meta.variants, new, Some(old))?;
    let new = new.trim().to_string();
    for d in meta.variants.iter_mut().filter(|d| d.name == old) {
        if d.dir == default_dir(old) {
            d.dir = default_dir(&new);
        }
        d.name = new.clone();
    }
    for e in entries.iter_mut() {
        if let Some(t) = e.variants.remove(old) {
            e.variants.insert(new.clone(), t);
        }
        for s in e.variants_stale.iter_mut().filter(|s| *s == old) {
            *s = new.clone();
        }
    }
    Ok(())
}

/// Remove a variant and its texts; the lines that had one.
pub fn remove(meta: &mut TmMeta, entries: &mut [TmEntry], name: &str) -> Vec<usize> {
    meta.variants.retain(|d| d.name != name);
    let mut out = Vec::new();
    for (i, e) in entries.iter_mut().enumerate() {
        let had = e.variants.remove(name).is_some();
        let before = e.variants_stale.len();
        e.variants_stale.retain(|s| s != name);
        if had || before != e.variants_stale.len() {
            out.push(i);
        }
    }
    out
}

/// The text of a line in a variant.
pub fn text<'a>(e: &'a TmEntry, name: &str) -> Option<&'a str> {
    e.variants
        .get(name)
        .map(String::as_str)
        .filter(|t| !t.is_empty())
}

/// Whether the variant of a line is to review (R-B27-04, D-130).
pub fn is_stale(e: &TmEntry, name: &str) -> bool {
    e.variants_stale.iter().any(|s| s == name)
}

/// What the common output writes for a line by default: its translation
/// when it is exported (Validé), its source otherwise.
pub fn common_text(e: &TmEntry) -> &str {
    if e.is_translated() && status::derive(e).is_exported() {
        &e.trans
    } else {
        &e.source
    }
}

/// Set the text of a line in a variant (R-B27-02): empty, or equal to what
/// the common output writes (it would bring nothing), it is removed; the
/// variant is no longer to review.
pub fn set(e: &mut TmEntry, name: &str, text: &str) {
    if text.is_empty() || text == common_text(e) {
        e.variants.remove(name);
    } else {
        e.variants.insert(name.to_string(), text.to_string());
    }
    e.variants_stale.retain(|s| s != name);
}

/// Whether a line can take part in a variant command: shown in game and
/// not deliberately ignored.
fn workable(e: &TmEntry) -> bool {
    !e.unused && status::derive(e) != Status::Ignored
}

/// « Copier la traduction dans <variante> »: the translation, to retouch.
/// A text equal to the translation is kept here (the cell clears it only
/// when it is left so).
pub fn copy_from_trans(entries: &mut [TmEntry], lines: &[usize], name: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && workable(e)
            && !e.trans.is_empty()
            && text(e, name) != Some(e.trans.as_str())
        {
            e.variants.insert(name.to_string(), e.trans.clone());
            e.variants_stale.retain(|s| s != name);
            out.push(i);
        }
    }
    out
}

/// « Effacer <variante> ».
pub fn clear(entries: &mut [TmEntry], lines: &[usize], name: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i) {
            let had = e.variants.remove(name).is_some();
            let n = e.variants_stale.len();
            e.variants_stale.retain(|s| s != name);
            if had || n != e.variants_stale.len() {
                out.push(i);
            }
        }
    }
    out
}

/// « Marquer à jour » (R-B27-04): the variant is no longer to review.
pub fn mark_current(entries: &mut [TmEntry], lines: &[usize], name: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && is_stale(e, name)
        {
            e.variants_stale.retain(|s| s != name);
            out.push(i);
        }
    }
    out
}

/// After an operation (R-B27-04, D-130): when the translation of a line
/// changed, its variants left as they were are to review — the same
/// correction may be missing there.
pub fn settle(e: &mut TmEntry, before_trans: &str, before: &crate::tm::LineData) {
    if e.trans == before_trans || e.variants.is_empty() {
        return;
    }
    let names: Vec<String> = e
        .variants
        .iter()
        .filter(|(n, t)| before.variants.get(*n) == Some(*t))
        .map(|(n, _)| n.clone())
        .collect();
    for n in names {
        if !e.variants_stale.contains(&n) {
            e.variants_stale.push(n);
        }
    }
}

/// The lines with a text in the variant, and those to review.
pub fn count(entries: &[TmEntry], name: &str) -> (usize, usize) {
    entries.iter().fold((0, 0), |(n, s), e| {
        (
            n + usize::from(text(e, name).is_some()),
            s + usize::from(is_stale(e, name)),
        )
    })
}

/// « Variante : » of the filter bar (R-B27, figure B.1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum VariantFilter {
    #[default]
    All,
    With(String),
    Without(String),
    /// A variant to review, whichever.
    Stale,
}

impl VariantFilter {
    pub fn matches(&self, e: &TmEntry) -> bool {
        match self {
            VariantFilter::All => true,
            VariantFilter::With(n) => text(e, n).is_some(),
            VariantFilter::Without(n) => text(e, n).is_none(),
            VariantFilter::Stale => !e.variants_stale.is_empty(),
        }
    }
}

// ------------------------------------------------------------- loading

/// The options of « Charger dans une variante » (R-B27-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadOptions {
    pub matching: Match,
    /// Fill only the lines whose text differs from the translation.
    pub only_diff: bool,
    /// Replace a variant already there.
    pub overwrite: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions {
            matching: Match::Record,
            only_diff: true,
            overwrite: false,
        }
    }
}

/// What loading a translated file into a variant would do: the counts of
/// the preview and the texts to write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadPlan {
    /// Texts of the file.
    pub total: usize,
    pub matched: usize,
    pub unmatched: usize,
    /// Lines whose incoming text differs from the translation.
    pub diff: usize,
    /// Lines that already have another text in the variant.
    pub existing: usize,
    pub changes: Vec<(usize, String)>,
}

/// The identifier of a record across files: its FormID without the load
/// index, else its EDID.
fn ident(e: &TmEntry) -> String {
    if e.formid != 0 {
        format!("{:06X}", e.formid & 0x00FF_FFFF)
    } else {
        e.edid.to_lowercase()
    }
}

/// Compute what loading `copy` into the variant `name` would change. A
/// file of texts only (a translated plugin, STRINGS of the target
/// language) pairs on the record — record, field, identifier and rank —
/// whatever the matching asked; a translation file pairs as the review
/// does (A-17).
pub fn plan(
    entries: &[TmEntry],
    copy: &TranslationMemory,
    name: &str,
    opts: LoadOptions,
) -> LoadPlan {
    let texts_only = !copy.entries.iter().any(|e| !e.trans.trim().is_empty());
    let strings = copy.meta.source_format == "strings";
    let mut taken: HashMap<usize, String> = HashMap::new();
    let mut p = LoadPlan::default();
    if texts_only && !strings {
        let mut by_key: HashMap<(&str, &str, String, i32), Vec<usize>> = HashMap::new();
        for (i, e) in entries.iter().enumerate() {
            if workable(e) {
                by_key
                    .entry((e.rec_sig.as_str(), e.field_sig.as_str(), ident(e), e.index))
                    .or_default()
                    .push(i);
            }
        }
        for c in &copy.entries {
            if c.unused || c.source.is_empty() {
                continue;
            }
            p.total += 1;
            match by_key.get(&(c.rec_sig.as_str(), c.field_sig.as_str(), ident(c), c.index)) {
                Some(hits) => {
                    p.matched += 1;
                    for &i in hits {
                        taken.entry(i).or_insert_with(|| c.source.clone());
                    }
                }
                None => p.unmatched += 1,
            }
        }
    } else {
        // A translation file: the review's pairing, the texts read from it.
        let r = crate::review::plan(
            &entries
                .iter()
                .map(|e| TmEntry {
                    review: String::new(),
                    ..e.clone()
                })
                .collect::<Vec<_>>(),
            copy,
            crate::review::LoadOptions {
                matching: opts.matching,
                only_diff: false,
                overwrite: true,
            },
        );
        p.total = r.total;
        p.matched = r.matched;
        p.unmatched = r.unmatched;
        taken.extend(r.changes);
    }
    let mut lines: Vec<usize> = taken.keys().copied().collect();
    lines.sort_unstable();
    for i in lines {
        let incoming = taken.remove(&i).unwrap_or_default();
        let e = &entries[i];
        let different = incoming != common_text(e);
        if different {
            p.diff += 1;
        }
        let cur = text(e, name);
        let has_other = cur.is_some_and(|c| c != incoming);
        if has_other {
            p.existing += 1;
        }
        if cur == Some(incoming.as_str())
            || !different
            || (opts.only_diff && !different)
            || (has_other && !opts.overwrite)
        {
            continue;
        }
        p.changes.push((i, incoming));
    }
    p
}

/// Write the texts of a plan into the variant. Returns the lines changed.
pub fn commit(entries: &mut [TmEntry], plan: &LoadPlan, name: &str) -> Vec<usize> {
    let mut out = Vec::with_capacity(plan.changes.len());
    for (i, t) in &plan.changes {
        if let Some(e) = entries.get_mut(*i) {
            set(e, name, t);
            out.push(*i);
        }
    }
    out
}

/// Read a translated file for a variant: a dictionary, a translation base,
/// a plugin (its texts, STRINGS resolved in `target`) or STRINGS.
pub fn read_copy(path: &Path, target: &str) -> Result<TranslationMemory, String> {
    crate::compare::read_side(path, target)
}

// ------------------------------------------------------------- outputs

/// The folder of an output (R-B27-07, D-128): `base` for the common
/// translation without name, `base/<name of the common>` with one,
/// `base/<folder of the variant>` for a variant; the file names do not
/// change.
pub fn output_dir(base: &Path, meta: &TmMeta, variant: Option<&str>) -> PathBuf {
    match variant {
        None if meta.common.trim().is_empty() => base.to_path_buf(),
        None => base.join(default_dir(&meta.common)),
        Some(v) => {
            let dir = meta
                .variants
                .iter()
                .find(|d| d.name == v)
                .map(|d| d.dir.clone())
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| default_dir(v));
            base.join(dir)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(fid: u32, src: &str, tr: &str) -> TmEntry {
        let mut e = TmEntry {
            rec_sig: "INFO".into(),
            field_sig: "NAM1".into(),
            formid: fid,
            edid: format!("E{fid}"),
            source: src.into(),
            trans: tr.into(),
            ..Default::default()
        };
        if !tr.is_empty() {
            status::set(&mut e, Status::Validated);
        }
        e
    }

    /// R-B27-01: the names and the folders.
    #[test]
    fn names_and_folders() {
        let mut m = TmMeta::default();
        assert_eq!(declare(&mut m, "Nora", ""), Ok(()));
        assert_eq!(m.variants[0].dir, "Nora");
        assert_eq!(declare(&mut m, "nora", ""), Err(NameError::Taken));
        assert_eq!(declare(&mut m, "@perso", ""), Err(NameError::Reserved));
        assert_eq!(declare(&mut m, " ", ""), Err(NameError::Empty));
        assert_eq!(
            declare(&mut m, &"x".repeat(33), ""),
            Err(NameError::TooLong)
        );
        assert_eq!(default_dir("Nora: F/H?"), "Nora_ F_H_");
        for i in 1..MAX {
            declare(&mut m, &format!("V{i}"), "").unwrap();
        }
        assert_eq!(declare(&mut m, "V9", ""), Err(NameError::TooMany));
        let base = Path::new("/out");
        assert_eq!(output_dir(base, &m, None), PathBuf::from("/out"));
        m.common = "Nate".into();
        assert_eq!(output_dir(base, &m, None), PathBuf::from("/out/Nate"));
        assert_eq!(
            output_dir(base, &m, Some("Nora")),
            PathBuf::from("/out/Nora")
        );
    }

    /// R-B27-02 / 04: a text equal to the translation is no variant; a
    /// translation changed marks the variants left as they were.
    #[test]
    fn set_rename_remove_and_stale() {
        let mut m = TmMeta::default();
        declare(&mut m, "Nora", "").unwrap();
        let mut es = vec![line(1, "I'm ready.", "Je suis prêt.")];
        set(&mut es[0], "Nora", "Je suis prêt.");
        assert!(es[0].variants.is_empty());
        set(&mut es[0], "Nora", "Je suis prête.");
        assert_eq!(text(&es[0], "Nora"), Some("Je suis prête."));
        let before = crate::tm::LineData::of(&es[0]);
        es[0].trans = "Prêt.".into();
        settle(&mut es[0], "Je suis prêt.", &before);
        assert!(is_stale(&es[0], "Nora"));
        assert_eq!(count(&es, "Nora"), (1, 1));
        assert!(VariantFilter::Stale.matches(&es[0]));
        assert_eq!(mark_current(&mut es, &[0], "Nora"), [0]);
        assert!(!is_stale(&es[0], "Nora"));
        rename(&mut m, &mut es, "Nora", "Femme").unwrap();
        assert_eq!(m.variants[0].dir, "Femme");
        assert_eq!(text(&es[0], "Femme"), Some("Je suis prête."));
        assert!(VariantFilter::With("Femme".into()).matches(&es[0]));
        assert_eq!(remove(&mut m, &mut es, "Femme"), [0]);
        assert!(m.variants.is_empty() && es[0].variants.is_empty());
    }

    /// R-B27-05: a translated plugin (texts only) pairs on the record,
    /// whatever its text; only the lines that differ are filled; a line
    /// untranslated in the common translation takes its variant.
    #[test]
    fn a_translated_plugin_loads_on_the_record() {
        let es = vec![
            line(0x0100_0001, "I'm ready.", "Je suis prêt."),
            line(0x0100_0002, "Alright.", "D'accord."),
            line(0x0100_0003, "I'm sory", ""),
        ];
        let mut copy = TranslationMemory::default();
        for (fid, t) in [
            (0x0200_0001, "Je suis prête."),
            (0x0200_0002, "D'accord."),
            (0x0200_0003, "Je suis désolée."),
            (0x0200_0009, "Ailleurs"),
        ] {
            let mut e = line(fid, t, "");
            e.trans.clear();
            copy.entries.push(e);
        }
        let p = plan(&es, &copy, "Nora", LoadOptions::default());
        assert_eq!((p.total, p.matched, p.unmatched, p.diff), (4, 3, 1, 2));
        assert_eq!(
            p.changes,
            vec![
                (0, "Je suis prête.".to_string()),
                (2, "Je suis désolée.".to_string())
            ]
        );
        let mut es = es;
        assert_eq!(commit(&mut es, &p, "Nora"), [0, 2]);
        assert_eq!(text(&es[2], "Nora"), Some("Je suis désolée."));
        // Loaded again: nothing to change.
        assert!(
            plan(&es, &copy, "Nora", LoadOptions::default())
                .changes
                .is_empty()
        );
    }
}
