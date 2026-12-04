//! The tags of the lines (B-24, D-131): free names in clear, declared in
//! the document with their colour, any number per line, and the reserved
//! tag « En attente de réponse » (`@pending`), which is not a status. Pure
//! library: the names, posing and taking off, the declarations, the filter,
//! the criterion of an export by tag, the part written for a collaborator
//! and its return; the interface makes the changes undoable operations.
//!
//! (Not to be mixed with [`crate::tags`], the markup of the texts.)

use std::collections::BTreeMap;

use crate::basedb::BaseDb;
use crate::status::{self, Status};
use crate::tm::{LineData, TagDecl, TmEntry, TmMeta};

/// The reserved tag « En attente de réponse » (R-B24-02).
pub const PENDING: &str = "@pending";
/// The pseudo-tag « Sans étiquette » of the filter.
pub const UNTAGGED: &str = "@none";
/// The longest name of a tag, in characters (R-B24-01).
pub const NAME_MAX: usize = 40;

/// The colours given in turn to new tags: the pastels of the statuses
/// (R-B24-01).
pub const PALETTE: [&str; 8] = [
    "#cfe3f7", "#d4edc9", "#fde2b8", "#e6d5f2", "#f7d0d6", "#cdeee9", "#f4ecb4", "#dcdcdc",
];

/// The colour of the reserved tag.
pub const PENDING_COLOR: &str = "#fbd3a6";

/// Why a name of tag is refused (R-B24-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    /// « @ » first: the reserved names.
    Reserved,
    /// Another tag has it (case ignored).
    Taken,
    /// A line break, a control character or « ; ».
    Forbidden,
}

impl NameError {
    pub fn i18n_key(self) -> &'static str {
        match self {
            NameError::Empty => "tag-name-empty",
            NameError::TooLong => "tag-name-long",
            NameError::Reserved => "tag-name-reserved",
            NameError::Taken => "tag-name-taken",
            NameError::Forbidden => "tag-name-forbidden",
        }
    }
}

/// Whether `name` may name a new tag (or `old` renamed) among `decl`.
pub fn check_name(decl: &[TagDecl], name: &str, old: Option<&str>) -> Result<(), NameError> {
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
    if n.chars().any(|c| c.is_control() || c == ';') {
        return Err(NameError::Forbidden);
    }
    let taken = decl.iter().any(|d| {
        d.name.to_lowercase() == n.to_lowercase()
            && old.is_none_or(|o| o.to_lowercase() != d.name.to_lowercase())
    });
    if taken {
        return Err(NameError::Taken);
    }
    Ok(())
}

/// The declared tag of that name, the case ignored.
pub fn find<'a>(decl: &'a [TagDecl], name: &str) -> Option<&'a TagDecl> {
    let n = name.trim().to_lowercase();
    decl.iter().find(|d| d.name.to_lowercase() == n)
}

/// The colour of the next tag: the first of the palette the fewest tags
/// have.
pub fn next_color(decl: &[TagDecl]) -> String {
    PALETTE
        .iter()
        .min_by_key(|c| {
            decl.iter()
                .filter(|d| d.color.eq_ignore_ascii_case(c))
                .count()
        })
        .map(|c| c.to_string())
        .unwrap_or_default()
}

/// The colour of a tag (`#rrggbb`): declared, else the reserved one's, else
/// the first of the palette.
pub fn color_of(meta: &TmMeta, name: &str) -> String {
    if name == PENDING {
        return PENDING_COLOR.to_string();
    }
    find(&meta.tags, name)
        .map(|d| d.color.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| PALETTE[0].to_string())
}

/// `#rrggbb` → its three components.
pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}

/// Three components → `#rrggbb`.
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Declare a tag (R-B24-01); its colour in turn when `color` is empty.
/// Returns the name kept (trimmed).
pub fn declare(meta: &mut TmMeta, name: &str, color: &str) -> Result<String, NameError> {
    check_name(&meta.tags, name, None)?;
    let name = name.trim().to_string();
    let color = if color.trim().is_empty() {
        next_color(&meta.tags)
    } else {
        color.trim().to_string()
    };
    meta.tags.push(TagDecl {
        name: name.clone(),
        color,
    });
    Ok(name)
}

/// The name to pose for `typed`: the declared tag of that name (case
/// ignored), else a new declaration. `Ok` carries the name.
pub fn resolve(meta: &mut TmMeta, typed: &str) -> Result<String, NameError> {
    if typed.trim() == PENDING {
        return Ok(PENDING.to_string());
    }
    match find(&meta.tags, typed) {
        Some(d) => Ok(d.name.clone()),
        None => declare(meta, typed, ""),
    }
}

/// Rename a tag: the declaration and the lines follow (T-B24-06). Returns
/// the lines changed.
pub fn rename(
    meta: &mut TmMeta,
    entries: &mut [TmEntry],
    old: &str,
    new: &str,
) -> Result<Vec<usize>, NameError> {
    check_name(&meta.tags, new, Some(old))?;
    let new = new.trim().to_string();
    for d in meta.tags.iter_mut().filter(|d| d.name == old) {
        d.name = new.clone();
    }
    let mut changed = Vec::new();
    for (i, e) in entries.iter_mut().enumerate() {
        let mut hit = false;
        for t in e.tags.iter_mut().filter(|t| t.as_str() == old) {
            *t = new.clone();
            hit = true;
        }
        if hit {
            dedup(&mut e.tags);
            changed.push(i);
        }
    }
    Ok(changed)
}

/// Remove a tag: its declaration and its place on every line. Returns the
/// lines changed.
pub fn remove(meta: &mut TmMeta, entries: &mut [TmEntry], name: &str) -> Vec<usize> {
    meta.tags.retain(|d| d.name != name);
    take_off_all(entries, name)
}

/// Take a tag off every line. Returns the lines changed.
pub fn take_off_all(entries: &mut [TmEntry], name: &str) -> Vec<usize> {
    let mut changed = Vec::new();
    for (i, e) in entries.iter_mut().enumerate() {
        let n = e.tags.len();
        e.tags.retain(|t| t != name);
        if e.tags.len() != n {
            changed.push(i);
        }
    }
    changed
}

/// Give a tag another colour.
pub fn set_color(meta: &mut TmMeta, name: &str, color: &str) {
    for d in meta.tags.iter_mut().filter(|d| d.name == name) {
        d.color = color.to_string();
    }
}

fn dedup(tags: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    tags.retain(|t| {
        if seen.contains(t) {
            false
        } else {
            seen.push(t.clone());
            true
        }
    });
}

/// Whether the line has the tag.
pub fn has(e: &TmEntry, name: &str) -> bool {
    e.tags.iter().any(|t| t == name)
}

/// Pose (`on`) or take off a tag on `lines` (R-B24-03). Returns the lines
/// changed.
pub fn set(entries: &mut [TmEntry], lines: &[usize], name: &str, on: bool) -> Vec<usize> {
    let mut changed = Vec::new();
    for &i in lines {
        let Some(e) = entries.get_mut(i) else {
            continue;
        };
        if has(e, name) == on {
            continue;
        }
        if on {
            e.tags.push(name.to_string());
        } else {
            e.tags.retain(|t| t != name);
        }
        changed.push(i);
    }
    changed
}

/// Whether every line of `lines` has the tag (`Some(true)`), none
/// (`Some(false)`) or some of them (`None`).
pub fn state(entries: &[TmEntry], lines: &[usize], name: &str) -> Option<bool> {
    let mut with = 0;
    let mut n = 0;
    for &i in lines {
        if let Some(e) = entries.get(i) {
            n += 1;
            if has(e, name) {
                with += 1;
            }
        }
    }
    match with {
        0 => Some(false),
        w if w == n => Some(true),
        _ => None,
    }
}

/// The number of lines with the tag.
pub fn count(entries: &[TmEntry], name: &str) -> usize {
    entries.iter().filter(|e| has(e, name)).count()
}

/// Every line count, by tag (the status bar, the management window).
pub fn counts(entries: &[TmEntry]) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for e in entries {
        for t in &e.tags {
            *m.entry(t.clone()).or_insert(0) += 1;
        }
    }
    m
}

/// Declare the tags the lines have and the document does not (a returned
/// dictionary, a pivot from elsewhere): each in turn of the palette.
/// Whether something was declared.
pub fn sync_decls(meta: &mut TmMeta, entries: &[TmEntry]) -> bool {
    let mut added = false;
    for e in entries {
        for t in &e.tags {
            if t.starts_with('@') || find(&meta.tags, t).is_some() {
                continue;
            }
            let color = next_color(&meta.tags);
            meta.tags.push(TagDecl {
                name: t.clone(),
                color,
            });
            added = true;
        }
    }
    added
}

/// The tags a menu proposes: those of the document, then those of the
/// other open documents (R-B24-01), each once.
pub fn proposed(meta: &TmMeta, others: &[&TmMeta]) -> Vec<TagDecl> {
    let mut v: Vec<TagDecl> = meta.tags.clone();
    for m in others {
        for d in &m.tags {
            if find(&v, &d.name).is_none() {
                v.push(d.clone());
            }
        }
    }
    v
}

/// One tag in the filter: indifferent, included or excluded (R-B24-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tri {
    #[default]
    Any,
    Include,
    Exclude,
}

impl Tri {
    /// The next state of a click: indifferent → included → excluded.
    pub fn next(self) -> Tri {
        match self {
            Tri::Any => Tri::Include,
            Tri::Include => Tri::Exclude,
            Tri::Exclude => Tri::Any,
        }
    }
}

/// The filter of the tags (R-B24-04): a line passes when it has at least
/// one (or, `all`, every) included tag and no excluded one; « Sans
/// étiquette » is the pseudo-tag [`UNTAGGED`], which a line without tag has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFilter {
    pub states: BTreeMap<String, Tri>,
    pub all: bool,
}

impl TagFilter {
    pub fn get(&self, name: &str) -> Tri {
        self.states.get(name).copied().unwrap_or_default()
    }

    pub fn set(&mut self, name: &str, t: Tri) {
        if t == Tri::Any {
            self.states.remove(name);
        } else {
            self.states.insert(name.to_string(), t);
        }
    }

    pub fn is_active(&self) -> bool {
        self.states.values().any(|t| *t != Tri::Any)
    }

    pub fn included(&self) -> Vec<&str> {
        self.of(Tri::Include)
    }

    pub fn excluded(&self) -> Vec<&str> {
        self.of(Tri::Exclude)
    }

    fn of(&self, t: Tri) -> Vec<&str> {
        self.states
            .iter()
            .filter(|(_, s)| **s == t)
            .map(|(n, _)| n.as_str())
            .collect()
    }

    pub fn matches(&self, e: &TmEntry) -> bool {
        let has = |n: &str| {
            if n == UNTAGGED {
                e.tags.is_empty()
            } else {
                has(e, n)
            }
        };
        let inc = self.included();
        let ok = inc.is_empty()
            || if self.all {
                inc.iter().all(|n| has(n))
            } else {
                inc.iter().any(|n| has(n))
            };
        ok && !self.excluded().iter().any(|n| has(n))
    }

    /// Forget the tags no longer there (renamed or removed).
    pub fn retain_known(&mut self, known: &[String]) {
        self.states
            .retain(|n, _| n == UNTAGGED || n == PENDING || known.contains(n));
    }
}

/// The lines of an export by tag (R-B24-05): those with at least one of
/// `names`, in document order.
pub fn lines_with(entries: &[TmEntry], names: &[String]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| names.iter().any(|n| has(e, n)))
        .map(|(i, _)| i)
        .collect()
}

/// The lines of an export by tag, as written (R-B24-05): in a mod's
/// dictionary (`keep`), the tags, the variants and the note stay, so a
/// collaborator returning it gives them back; Perso never leaves the
/// document (D-127). The other formats carry none of them.
pub fn part(entries: &[TmEntry], lines: &[usize], keep: bool) -> Vec<TmEntry> {
    lines
        .iter()
        .filter_map(|&i| entries.get(i))
        .map(|e| {
            let mut e = e.clone();
            e.perso.clear();
            e.perso_on = false;
            if !keep {
                e.variants.clear();
                e.variants_stale.clear();
                e.tags.clear();
                e.note.clear();
            }
            e
        })
        .collect()
}

/// The declarations a part keeps: the tags its lines have, the variants.
pub fn part_meta(meta: &TmMeta, lines: &[TmEntry]) -> TmMeta {
    let mut m = meta.clone();
    m.tags.retain(|d| lines.iter().any(|e| has(e, &d.name)));
    m
}

/// A file name for the part of one tag: the characters a file name cannot
/// hold replaced by « _ ».
pub fn file_part(name: &str) -> String {
    crate::variants::default_dir(name)
}

/// One line a returned dictionary changes (R-B24-06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Returned {
    pub idx: usize,
    pub trans: String,
    pub status: Status,
    pub prov: String,
    pub review: String,
    pub data: LineData,
}

/// What a dictionary returned by a collaborator (a part of this mod's
/// dictionary, R-B24-06) gives back: for each line it knows exactly, its
/// translation, status, provenance, review, variants, tags and note — the
/// rules of the mod's own dictionary, whatever the line had; the Perso of
/// the document stays. The lines it does not know are left alone.
pub fn returned(entries: &[TmEntry], db: &BaseDb) -> Vec<Returned> {
    let mut out = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        if e.unused {
            continue;
        }
        let Some((trans, st)) = db.lookup_row(e) else {
            continue;
        };
        let extra = db.lookup_extra(e).cloned().unwrap_or_default();
        // Validé and Personnalisé need a translation (A-03).
        let st = match st {
            Some(Status::Validated | Status::Custom) | None if trans.is_empty() => {
                Status::ToTranslate
            }
            Some(st) => st,
            None => Status::Validated,
        };
        let mut data = extra.data.clone();
        data.perso = e.perso.clone();
        data.perso_on = e.perso_on;
        let now = LineData::of(e);
        let changed = e.trans != trans
            || status::derive(e) != st
            || e.prov != extra.prov
            || (!extra.review.is_empty() && e.review != extra.review)
            || now != data;
        if changed {
            out.push(Returned {
                idx,
                trans,
                status: st,
                prov: extra.prov,
                review: extra.review,
                data,
            });
        }
    }
    out
}

/// Write what [`returned`] found. Returns the lines changed.
pub fn commit_returned(entries: &mut [TmEntry], plan: &[Returned]) -> Vec<usize> {
    let mut v = Vec::with_capacity(plan.len());
    for r in plan {
        let Some(e) = entries.get_mut(r.idx) else {
            continue;
        };
        e.trans = r.trans.clone();
        e.set_translated_flags(!e.trans.is_empty());
        status::set(e, r.status);
        e.prov = r.prov.clone();
        if !r.review.is_empty() {
            e.review = r.review.clone();
        }
        r.data.put(e);
        v.push(r.idx);
    }
    v
}

/// The formats of an export by tag (R-B24-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PartFormat {
    /// A part of the mod's dictionary: the tags, variants and note stay.
    #[default]
    Ximdb,
    Eet,
    Sst,
    /// XIMOD XML.
    Xml,
    /// The pivot JSON.
    Json,
}

impl PartFormat {
    pub const ALL: [PartFormat; 5] = [
        PartFormat::Ximdb,
        PartFormat::Eet,
        PartFormat::Sst,
        PartFormat::Xml,
        PartFormat::Json,
    ];

    pub fn ext(self) -> &'static str {
        match self {
            PartFormat::Ximdb => "ximdb",
            PartFormat::Eet => "eet",
            PartFormat::Sst => "sst",
            PartFormat::Xml => "xml",
            PartFormat::Json => "json",
        }
    }

    pub fn from_id(id: &str) -> Option<PartFormat> {
        let id = id.trim().trim_start_matches('.').to_ascii_lowercase();
        PartFormat::ALL.into_iter().find(|f| f.ext() == id)
    }

    /// The format a file name asks for.
    pub fn of_path(path: &std::path::Path) -> Option<PartFormat> {
        PartFormat::from_id(path.extension()?.to_str()?)
    }
}

/// Write the lines `lines` of `tm` as a dictionary of format `fmt` (R-B24-05):
/// a part of the mod's dictionary (with its identity, so that its return is
/// recognized, and the tags and variants it uses), or a file of another
/// format without any of them. Returns the number of lines written.
pub fn write_part(
    tm: &crate::tm::TranslationMemory,
    lines: &[usize],
    fmt: PartFormat,
    path: &std::path::Path,
    lang: &str,
    ident: Option<&crate::plugin_id::Ident>,
) -> Result<usize, String> {
    let keep = fmt == PartFormat::Ximdb;
    let entries = part(&tm.entries, lines, keep);
    let meta = part_meta(&tm.meta, &entries);
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    match fmt {
        PartFormat::Ximdb => {
            let rows = crate::mod_dict::rows(&entries);
            let extra = crate::basedb::HeaderExtra {
                variants: Some(meta.variants.clone()),
                common: Some(meta.common.clone()),
                tags: Some(meta.tags.clone()),
                ..Default::default()
            };
            crate::basedb::write_ximdb_with(rows, Vec::new(), lang, path, 0, ident, &extra)
        }
        _ => {
            let mut meta = meta;
            meta.variants.clear();
            meta.tags.clear();
            meta.common.clear();
            let part = crate::tm::TranslationMemory {
                meta,
                entries,
                history: Vec::new(),
            };
            let n = part.entries.len();
            crate::tm::save(&part, path).map_err(|e| e.to_string())?;
            Ok(n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(i: u32) -> TmEntry {
        TmEntry {
            rec_sig: "INFO".into(),
            field_sig: "NAM1".into(),
            formid: 0x100 + i,
            source: format!("Line {i}"),
            ..Default::default()
        }
    }

    #[test]
    fn names_and_colours() {
        let mut m = TmMeta::default();
        assert_eq!(declare(&mut m, " à relire ", ""), Ok("à relire".into()));
        assert_eq!(check_name(&m.tags, "À RELIRE", None), Err(NameError::Taken));
        assert_eq!(check_name(&m.tags, "a;b", None), Err(NameError::Forbidden));
        assert_eq!(check_name(&m.tags, "@x", None), Err(NameError::Reserved));
        assert_eq!(
            check_name(&m.tags, &"x".repeat(41), None),
            Err(NameError::TooLong)
        );
        assert_eq!(check_name(&m.tags, "à relire", Some("à relire")), Ok(()));
        declare(&mut m, "lot 2", "").unwrap();
        assert_ne!(m.tags[0].color, m.tags[1].color);
        assert_eq!(resolve(&mut m, "LOT 2"), Ok("lot 2".into()));
        assert_eq!(resolve(&mut m, PENDING), Ok(PENDING.into()));
        assert_eq!(m.tags.len(), 2);
        assert_eq!(rgb("#cfe3f7"), Some([0xcf, 0xe3, 0xf7]));
        assert_eq!(hex([0xcf, 0xe3, 0xf7]), "#cfe3f7");
    }

    #[test]
    fn the_filter_of_the_acceptance_test() {
        // T-B24-02: 12 « à relire », 40 « lot 2 », 5 in common, 100 lines.
        let mut es: Vec<TmEntry> = (0..100).map(line).collect();
        let all: Vec<usize> = (0..100).collect();
        set(&mut es, &all[0..12], "à relire", true);
        set(&mut es, &all[7..47], "lot 2", true);
        let n = |f: &TagFilter| es.iter().filter(|e| f.matches(e)).count();
        let mut f = TagFilter::default();
        f.set("à relire", Tri::Include);
        f.set("lot 2", Tri::Exclude);
        assert_eq!(n(&f), 7);
        f.set("lot 2", Tri::Include);
        f.all = true;
        assert_eq!(n(&f), 5);
        f.all = false;
        assert_eq!(n(&f), 47);
        let mut f = TagFilter::default();
        f.set(UNTAGGED, Tri::Include);
        assert_eq!(n(&f), 53);
        assert_eq!(state(&es, &all[10..14], "à relire"), None);
        assert_eq!(state(&es, &all[0..3], "à relire"), Some(true));
        assert_eq!(lines_with(&es, &["à relire".into()]).len(), 12);
        assert_eq!(counts(&es)["lot 2"], 40);
    }

    #[test]
    fn rename_and_remove_follow_the_lines() {
        let mut m = TmMeta::default();
        declare(&mut m, "lot 2", "").unwrap();
        let mut es: Vec<TmEntry> = (0..4).map(line).collect();
        set(&mut es, &[1, 2], "lot 2", true);
        assert_eq!(rename(&mut m, &mut es, "lot 2", "lot 3"), Ok(vec![1, 2]));
        assert_eq!(m.tags[0].name, "lot 3");
        assert!(has(&es[1], "lot 3") && !has(&es[1], "lot 2"));
        assert_eq!(remove(&mut m, &mut es, "lot 3"), vec![1, 2]);
        assert!(m.tags.is_empty() && es.iter().all(|e| e.tags.is_empty()));
        es[0].tags = vec!["venu d'ailleurs".into(), PENDING.into()];
        assert!(sync_decls(&mut m, &es));
        assert_eq!(m.tags.len(), 1);
    }

    #[test]
    fn a_part_keeps_its_data_in_ximdb_only_and_never_perso() {
        let mut es: Vec<TmEntry> = (0..3).map(line).collect();
        es[1].tags = vec!["à relire".into()];
        es[1].perso = "Perso".into();
        es[1].variants.insert("Nora".into(), "Prête".into());
        let p = part(&es, &[1], true);
        assert_eq!(p[0].tags, ["à relire"]);
        assert!(p[0].perso.is_empty() && p[0].variants.len() == 1);
        let p = part(&es, &[1], false);
        assert!(p[0].tags.is_empty() && p[0].variants.is_empty());
    }
}
