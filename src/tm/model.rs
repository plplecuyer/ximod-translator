//! Common translation-memory model shared by every format.
//!
//! This is the Rust port of the unified entry/meta model used by the reference
//! `xmod_tm` utility: a single in-memory representation into which SST, EET,
//! DSD and the three XML dialects are all read, and from which they are all
//! written. Fields that only exist in one format are carried through so that a
//! round-trip in the *same* format is faithful.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The eight `sStrParam` status bits of an xTranslator SST record, in bit order.
pub const STATUS_BITS: [&str; 8] = [
    "translated",
    "lockedTrans",
    "incompleteTrans",
    "validated",
    "deprecated1",
    "deprecated2",
    "oldData",
    "pending",
];

/// One translatable string, in the tool's common representation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TmEntry {
    /// Original (source-language) text.
    #[serde(default)]
    pub source: String,
    /// Translated (target-language) text.
    #[serde(default)]
    pub trans: String,
    /// Record FormID (0 when unknown, e.g. xTranslator XML).
    #[serde(default)]
    pub formid: u32,
    /// Editor ID (empty when the format does not store it, e.g. binary SST).
    #[serde(default)]
    pub edid: String,
    /// Record signature, e.g. "MESG".
    #[serde(default)]
    pub rec_sig: String,
    /// Subrecord / field signature, e.g. "FULL".
    #[serde(default)]
    pub field_sig: String,
    /// Author comment (EET only).
    #[serde(default)]
    pub comment: String,
    /// 1-based instance index within an (EDID, field) group.
    #[serde(default = "default_index")]
    pub index: i32,
    /// EET string-table id (-1 when unused).
    #[serde(default = "minus_one")]
    pub idstexte: i32,
    /// EET icon id (-1 when unused).
    #[serde(default = "minus_one")]
    pub icon: i32,
    /// EET "PERSO" custom field.
    #[serde(default)]
    pub perso: String,
    /// SST list index (0 STRINGS / 1 DLSTRINGS / 2 ILSTRINGS).
    #[serde(default)]
    pub list_index: u8,
    /// SST max index within the group.
    #[serde(default)]
    pub index_max: u16,
    /// SST record hash (xTranslator's `rHash`).
    #[serde(default)]
    pub rhash: u32,
    /// SST collaboration id.
    #[serde(default)]
    pub colab_id: u8,
    /// SST string id.
    #[serde(default)]
    pub strid: i32,
    /// EET status code (99 = translated).
    #[serde(default = "minus_one_16")]
    pub status_eet: i16,
    /// SST status bit names (see [`STATUS_BITS`]).
    #[serde(default)]
    pub status_sst: Vec<String>,
    /// DSD source-plugin file name (owner of the FormID).
    #[serde(default)]
    pub plugin: String,
    /// DSD status string, if it came from a DSD file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsd_status: Option<String>,
    /// « Jamais affichée en jeu » (field mode `unused`, A-06): listed in red
    /// with the status Ignoré, hidden unless the filter bar shows them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unused: bool,
    /// Raw record bytes (hex) preserved from an EET source for byte-exact
    /// rewriting. `None` for every other source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eet_raw: Option<String>,
    /// Where the translation came from (B-09), coded ([`crate::provenance`]);
    /// empty without translation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prov: String,
    /// The reviewer's text (A-17); empty when the line was not reviewed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub review: String,
    /// The export variants of the line (B-27, format 5): name → text; a
    /// variant without text takes the common translation in its output.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub variants: BTreeMap<String, String>,
    /// The Perso variant ([`TmEntry::perso`]) goes to the game in place of
    /// the translation (B-26, D-127); the translation is never moved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub perso_on: bool,
    /// The variants to review: the translation changed after them (B-27,
    /// D-130).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants_stale: Vec<String>,
    /// The tags of the line (B-24); the reserved ones begin with « @ ».
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The user's note on the line (B-24): the question of « En attente de
    /// réponse », shown first in the Commentaire column.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

fn default_index() -> i32 {
    1
}
fn minus_one() -> i32 {
    -1
}
fn minus_one_16() -> i16 {
    -1
}

impl Default for TmEntry {
    fn default() -> Self {
        Self {
            source: String::new(),
            trans: String::new(),
            formid: 0,
            edid: String::new(),
            rec_sig: String::new(),
            field_sig: String::new(),
            comment: String::new(),
            index: 1,
            idstexte: -1,
            icon: -1,
            perso: String::new(),
            list_index: 0,
            index_max: 0,
            rhash: 0,
            colab_id: 0,
            strid: 0,
            status_eet: -1,
            status_sst: Vec::new(),
            plugin: String::new(),
            dsd_status: None,
            unused: false,
            eet_raw: None,
            prov: String::new(),
            review: String::new(),
            variants: BTreeMap::new(),
            perso_on: false,
            variants_stale: Vec::new(),
            tags: Vec::new(),
            note: String::new(),
        }
    }
}

impl TmEntry {
    /// True when the entry carries an effective translation (non-empty and
    /// different from the source) — the DSD inclusion rule.
    pub fn is_translated(&self) -> bool {
        !self.trans.is_empty() && self.trans != self.source
    }

    /// Fill the SST/EET status fields consistently from a "translated" flag.
    pub fn set_translated_flags(&mut self, translated: bool) {
        if translated {
            self.status_eet = 99;
            if self.status_sst.is_empty() {
                self.status_sst.push("translated".to_string());
            }
        } else {
            self.status_eet = -1;
            self.status_sst.clear();
        }
    }
}

/// What a line carries beside its translation since format 5 (D-98, D-126):
/// the Perso variant and its switch (B-26), the export variants and those
/// to review (B-27), the tags (B-24). Captured by the undo, stored in the
/// mod's own dictionary only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineData {
    pub perso: String,
    pub perso_on: bool,
    pub variants: BTreeMap<String, String>,
    pub stale: Vec<String>,
    pub tags: Vec<String>,
    /// The user's note (B-24).
    pub note: String,
}

impl LineData {
    pub fn of(e: &TmEntry) -> LineData {
        LineData {
            perso: e.perso.clone(),
            perso_on: e.perso_on,
            variants: e.variants.clone(),
            stale: e.variants_stale.clone(),
            tags: e.tags.clone(),
            note: e.note.clone(),
        }
    }

    pub fn put(&self, e: &mut TmEntry) {
        e.perso = self.perso.clone();
        e.perso_on = self.perso_on;
        e.variants = self.variants.clone();
        e.variants_stale = self.stale.clone();
        e.tags = self.tags.clone();
        e.note = self.note.clone();
    }

    pub fn is_empty(&self) -> bool {
        self.perso.is_empty()
            && !self.perso_on
            && self.variants.is_empty()
            && self.stale.is_empty()
            && self.tags.is_empty()
            && self.note.is_empty()
    }

    /// Approximate memory footprint (the undo stack's byte bound).
    pub fn bytes(&self) -> usize {
        self.perso.len()
            + self
                .variants
                .iter()
                .map(|(k, v)| k.len() + v.len() + 48)
                .sum::<usize>()
            + self.stale.iter().map(|s| s.len() + 24).sum::<usize>()
            + self.tags.iter().map(|s| s.len() + 24).sum::<usize>()
            + self.note.len()
    }
}

/// File-level metadata shared across formats.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TmMeta {
    /// EET game name ("Skyrim", "Starfield"…).
    #[serde(default)]
    pub game: String,
    /// Master plugins referenced by the translation.
    #[serde(default)]
    pub masters: Vec<String>,
    /// SST collaboration labels: `(id, label)`.
    #[serde(default)]
    pub colab_labels: Vec<(i32, String)>,
    /// Which format the data was originally read from.
    #[serde(default)]
    pub source_format: String,
    /// Raw EET header bytes (hex) for byte-exact rewriting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eet_header: Option<String>,
    /// EET header version field (default 1).
    #[serde(default = "one_i32")]
    pub eet_version: i32,
    /// EET header reserved field (default 3).
    #[serde(default = "three_i32")]
    pub eet_reserved: i32,
    /// xTranslator XML addon name (`<Params><Addon>`), also usable as plugin.
    #[serde(default)]
    pub addon: String,
    /// xTranslator XML source language (`<Params><Source>`).
    #[serde(default)]
    pub lang_source: String,
    /// xTranslator XML target language (`<Params><Dest>`).
    #[serde(default)]
    pub lang_dest: String,
    /// xTranslator XML version field (`<Params><Version>`), default 2.
    #[serde(default = "two_i32")]
    pub sstxml_version: i32,
    /// The mod's own plugin file name, if known (for DSD `form_id`).
    #[serde(default)]
    pub plugin_name: String,
    /// The text format a text document was read with (C-05).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_format: String,
    /// The pages of code forced for the file (D-09), WHATWG names; empty =
    /// automatic.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub enc_in: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub enc_out: String,
    /// « Traduire les chaînes VMAD de ce fichier » (C-08).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vmad: bool,
    /// The VMAD blocks the reading could not follow: `(record, reason)`;
    /// kept as they are at the writing (C-08). Not saved.
    #[serde(skip)]
    pub vmad_unread: Vec<(String, String)>,
    /// The exclusion rules learned on this mod (B-18, local ones).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<crate::exclusions::Rule>,
    /// The exclusion rules turned off for this document (B-18).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules_off: Vec<String>,
    /// The export variants declared for the document (B-27, format 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantDecl>,
    /// The name of the common translation (« Nate »), the folder of its
    /// output when the document has variants; empty = none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub common: String,
    /// The tags declared for the document, with their colour (B-24).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagDecl>,
}

/// An export variant declared for a document (B-27): its name and the
/// folder its output is written to (D-128).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantDecl {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dir: String,
}

/// A tag declared for a document (B-24): its name and its colour
/// (`#rrggbb`, empty = the default one).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagDecl {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
}

fn one_i32() -> i32 {
    1
}
fn two_i32() -> i32 {
    2
}
fn three_i32() -> i32 {
    3
}

/// A loaded translation memory: metadata plus its entries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TranslationMemory {
    pub meta: TmMeta,
    pub entries: Vec<TmEntry>,
    /// The history of the translations (A-18), carried by the pivot JSON
    /// and the autosave.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<crate::history::Entry>,
}

impl TranslationMemory {
    pub fn new(entries: Vec<TmEntry>, meta: TmMeta) -> Self {
        Self {
            meta,
            entries,
            history: Vec::new(),
        }
    }
}

/// Normalized "letters and digits only" form of a string (EET cache helper).
pub fn norm_strip(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Infer an EET game name from a master list (mirrors `xmod_tm._infer_game`).
pub fn infer_game(masters: &[String]) -> String {
    let joined = masters.join(" ").to_lowercase();
    for (key, name) in [
        ("starfield", "Starfield"),
        ("fallout4", "Fallout4"),
        ("fallout76", "Fallout76"),
        ("falloutnv", "FalloutNV"),
        ("fallout3", "Fallout3"),
        ("skyrim", "Skyrim"),
        ("oblivion", "Oblivion"),
        ("morrowind", "Morrowind"),
    ] {
        if joined.contains(key) {
            return name.to_string();
        }
    }
    "Skyrim".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_norm_strip() {
        assert_eq!(norm_strip("Cure Conditions!"), "CureConditions");
    }

    #[test]
    fn test_infer_game() {
        assert_eq!(infer_game(&["Starfield.esm".into()]), "Starfield");
        assert_eq!(infer_game(&[]), "Skyrim");
    }

    #[test]
    fn test_is_translated() {
        let mut e = TmEntry {
            source: "Leave".into(),
            trans: "Leave".into(),
            ..TmEntry::default()
        };
        assert!(!e.is_translated());
        e.trans = "Partir".into();
        assert!(e.is_translated());
    }

    /// T-F5-04: the pivot carries the variants, Perso used, the variants to
    /// review, the tags and the declarations; a pivot without them reads as
    /// before, and an entry without them writes none of their keys.
    #[test]
    fn the_pivot_carries_the_format_5_data() {
        let mut e = TmEntry {
            source: "I'm ready.".into(),
            trans: "Je suis prêt.".into(),
            perso: "Paré.".into(),
            perso_on: true,
            ..Default::default()
        };
        e.variants.insert("Nora".into(), "Je suis prête.".into());
        e.variants_stale.push("Nora".into());
        e.tags.push("lot 2".into());
        let meta = TmMeta {
            variants: vec![VariantDecl {
                name: "Nora".into(),
                dir: "Nora".into(),
            }],
            common: "Nate".into(),
            tags: vec![TagDecl {
                name: "lot 2".into(),
                color: String::new(),
            }],
            ..Default::default()
        };
        let tm = TranslationMemory::new(vec![e.clone()], meta);
        let j = serde_json::to_string(&tm).unwrap();
        let back: TranslationMemory = serde_json::from_str(&j).unwrap();
        assert_eq!(back.entries[0], e);
        assert_eq!(back.meta.common, "Nate");
        assert_eq!(back.meta.variants[0].name, "Nora");
        assert_eq!(back.meta.tags[0].name, "lot 2");
        let plain = serde_json::to_string(&TmEntry::default()).unwrap();
        for k in ["variants", "perso_on", "variants_stale", "tags"] {
            assert!(!plain.contains(k), "{plain}");
        }
        let old: TmEntry = serde_json::from_str(r#"{"source":"a","trans":"b"}"#).unwrap();
        assert!(LineData::of(&old).is_empty());
    }
}
