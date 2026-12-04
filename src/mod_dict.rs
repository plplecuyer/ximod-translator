//! Writing the mod's own dictionary (B-03, D-02) — the interface after a
//! save, an export or on request, and the command line (D-06) on
//! `--write-dict`: the same rows, the same old data, the same header.

use std::path::Path;

use crate::basedb::{BaseRow, HeaderExtra};
use crate::plugin_id::Ident;
use crate::tm::TmEntry;

/// The rows of the working dictionary: every line that is not « À
/// traduire » — translated, whatever its status, or Ignoré — with its
/// status; the lines never shown in game are left out. A line still to
/// translate is kept, without translation, when it has a Perso, a variant
/// or a tag (format 5: the Nora line of a line left untranslated, B-27).
pub fn rows(entries: &[TmEntry]) -> Vec<BaseRow> {
    use crate::status::Status;
    entries
        .iter()
        // The VMAD lines as they are under the file's switch (C-08):
        // the dictionary keeps the work, the header the switch.
        .map(crate::vmad_lock::without_file_lock)
        .filter_map(|e| {
            if e.unused {
                return None;
            }
            let todo = crate::status::derive(&e) == Status::ToTranslate;
            let data = crate::tm::LineData::of(&e);
            if todo && data.is_empty() {
                return None;
            }
            let mut r = BaseRow::from_entry(&e, true);
            if todo {
                r.trans.clear();
                r.prov.clear();
                r.status = Some(Status::ToTranslate.key().to_string());
            }
            Some(r)
        })
        .collect()
}

/// Before the first write of a dictionary in format 5 over a file of
/// format 4 or older (D-98, R-F5-04): a copy of that file in `backups/`,
/// `<stem>.f4-<date-time>.ximdb`, once per file; its path when made.
pub fn keep_format4(path: &Path) -> std::io::Result<Option<std::path::PathBuf>> {
    if !path.is_file() {
        return Ok(None);
    }
    match crate::basedb::peek_format(path) {
        Some(v) if v < 5 => {}
        _ => return Ok(None),
    }
    let dir = path.parent().unwrap_or(Path::new(".")).join("backups");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let prefix = format!("{stem}.f4-");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let done = rd.flatten().any(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix))
        });
        if done {
            return Ok(None);
        }
    }
    std::fs::create_dir_all(&dir)?;
    let copy = dir.join(format!(
        "{prefix}{}.ximdb",
        crate::backup::stamp(crate::backup::now_secs())
    ));
    std::fs::copy(path, &copy)?;
    Ok(Some(copy))
}

/// What a write needs besides the lines.
pub struct Write<'a> {
    pub entries: &'a [TmEntry],
    /// The rules learned on the mod and those off (B-18).
    pub rules: Vec<crate::exclusions::Rule>,
    pub rules_off: Vec<String>,
    /// Forced pages of reading and writing (D-09).
    pub enc_in: Option<String>,
    pub enc_out: Option<String>,
    /// The target language.
    pub lang: &'a str,
    pub out: &'a Path,
    /// The identity of the plugin as opened (R-B12-01).
    pub ident: Option<&'a Ident>,
    /// Timestamped copies kept (B-11).
    pub backup_copies: usize,
    /// Old data kept that many months (0: forever, B-07).
    pub old_months: u32,
    /// The variants declared, the common translation's name (B-27) and the
    /// tags declared (B-24): the header of format 5.
    pub variants: Vec<crate::tm::VariantDecl>,
    pub common: String,
    pub tags: Vec<crate::tm::TagDecl>,
}

/// What a write did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    pub rows: usize,
    /// The copy of the file of format 4 made before its first rewrite
    /// (D-98).
    pub kept_f4: Option<std::path::PathBuf>,
}

/// Write the dictionary; the number of rows written. The old data
/// (B-07): what the previous file had and the document no longer has,
/// dated today.
pub fn write(w: &Write) -> Result<usize, String> {
    write_report(w).map(|x| x.rows)
}

/// [`write`], telling also whether the file of format 4 was copied.
pub fn write_report(w: &Write) -> Result<Written, String> {
    let kept_f4 = keep_format4(w.out).map_err(|e| crate::l10n!("err-backup-copy", error = e))?;
    let rows = rows(w.entries);
    let extra = HeaderExtra {
        enc_in: w.enc_in.clone(),
        enc_out: w.enc_out.clone(),
        vmad: crate::vmad_lock::state(w.entries).or(crate::basedb::peek_extra(w.out).vmad),
        rules: Some(w.rules.clone()),
        rules_off: Some(w.rules_off.clone()),
        variants: Some(w.variants.clone()),
        common: Some(w.common.clone()),
        tags: Some(w.tags.clone()),
    };
    if let Some(parent) = w.out.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let old = match crate::slow_io("mod dictionary read", || {
        crate::basedb::read_rows_and_old(w.out)
    }) {
        Ok((_, prev_rows, prev_old)) => crate::basedb::roll_old_data(
            &prev_rows,
            prev_old,
            &rows,
            &crate::backup::today(),
            w.old_months,
        ),
        Err(_) => Vec::new(),
    };
    let n = crate::slow_io("mod dictionary write", || match w.ident {
        Some(id) => {
            let id = Ident {
                written: crate::backup::now_secs(),
                ..id.clone()
            };
            crate::basedb::write_ximdb_with(
                rows,
                old,
                w.lang,
                w.out,
                w.backup_copies,
                Some(&id),
                &extra,
            )
        }
        None => crate::basedb::write_ximdb_with(
            rows,
            old,
            w.lang,
            w.out,
            w.backup_copies,
            crate::basedb::peek_ident(w.out).as_ref(),
            &extra,
        ),
    })?;
    Ok(Written { rows: n, kept_f4 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{self, Status};

    fn line(fid: u32, src: &str, tr: &str) -> TmEntry {
        let mut e = TmEntry {
            rec_sig: "INFO".into(),
            field_sig: "RNAM".into(),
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

    fn write_at<'a>(entries: &'a [TmEntry], out: &'a Path) -> Write<'a> {
        Write {
            entries,
            rules: Vec::new(),
            rules_off: Vec::new(),
            enc_in: None,
            enc_out: None,
            lang: "fra",
            out,
            ident: None,
            backup_copies: 3,
            old_months: 0,
            variants: vec![crate::tm::VariantDecl {
                name: "Nora".into(),
                dir: "Nora".into(),
            }],
            common: "Nate".into(),
            tags: Vec::new(),
        }
    }

    /// A line still to translate is kept, without translation, when it has
    /// a variant (the RNAM line of SS2 translated in Nora only, A.3), and
    /// comes back with it; without one it is left out as before.
    #[test]
    fn a_line_to_translate_is_kept_for_its_variant() {
        let mut nora = line(1, "I'm sory", "");
        nora.variants
            .insert("Nora".into(), "Je suis désolée.".into());
        let plain = line(2, "Hello", "");
        let done = line(3, "Bye", "Au revoir");
        let rs = rows(&[nora.clone(), plain, done]);
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].trans, "");
        assert_eq!(rs[0].status.as_deref(), Some("to_translate"));
        let dir = std::env::temp_dir().join(format!("ximod-moddict-v5-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("SS2_ENG-FRA.ximdb");
        let entries = vec![nora];
        assert_eq!(write(&write_at(&entries, &out)).unwrap(), 1);
        let db = crate::basedb::BaseDb::from_file(&out).unwrap();
        let mut e = line(1, "I'm sory", "");
        let mut v = vec![e.clone()];
        db.auto_translate_entries(&mut v);
        e = v.remove(0);
        assert_eq!(e.trans, "");
        assert_eq!(status::derive(&e), Status::ToTranslate);
        assert_eq!(e.variants["Nora"], "Je suis désolée.");
        // The header keeps the declarations.
        assert_eq!(
            crate::basedb::peek_extra(&out).common.as_deref(),
            Some("Nate")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-F5-03 (D-98, R-F5-04): the first rewrite of a dictionary of
    /// format 4 keeps a copy of it in `backups/`, once.
    #[test]
    fn the_first_rewrite_of_a_format_4_keeps_a_copy() {
        let dir = std::env::temp_dir().join(format!("ximod-moddict-f4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("RFM_ENG-FRA.ximdb");
        let v4 =
            r#"{"v":4,"lang":"fra","e":[["INFO","RNAM",3,"E3","Bye","Au revoir","validated"]]}"#;
        std::fs::write(&out, v4).unwrap();
        let entries = vec![line(3, "Bye", "Au revoir")];
        let w = write_report(&write_at(&entries, &out)).unwrap();
        let copy = w.kept_f4.expect("a copy of the format 4");
        assert!(copy.starts_with(dir.join("backups")));
        let name = copy.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            name.starts_with("RFM_ENG-FRA.f4-") && name.ends_with(".ximdb"),
            "{name}"
        );
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), v4);
        assert_eq!(
            crate::basedb::peek_format(&out),
            Some(crate::basedb::XIMDB_FORMAT)
        );
        // The second rewrite: no other copy.
        assert_eq!(
            write_report(&write_at(&entries, &out)).unwrap().kept_f4,
            None
        );
        // Even when the file is of format 4 again (written by a 0.5).
        std::fs::write(&out, v4).unwrap();
        assert_eq!(
            write_report(&write_at(&entries, &out)).unwrap().kept_f4,
            None
        );
        let f4 = std::fs::read_dir(dir.join("backups"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".f4-"))
            .count();
        assert_eq!(f4, 1);
        // The copy is not taken for a rotated one (B-11).
        let _ = std::fs::remove_dir_all(&dir);
    }
}
