//! B-24 recette on Apocalypse (T-B24-01 to 06), run by hand:
//! `XIMOD_RECETTE_B24=<Apocalypse - Magic of Skyrim.esp> cargo test --test
//! recette_b24 -- --ignored --nocapture`.
//!
//! The translator's work is made first, as the interface would have left
//! it: every line Validé (« [fr] » + its source), « à relire » on 12 lines,
//! « lot 2 » on 40, 5 in common, the mod's dictionary written. Then the
//! command line: the export by tag in three formats and one file per tag,
//! the return of a part modified elsewhere, the plugin exported with and
//! without tags. The filter, the reserved tag and the renaming with its
//! undo are checked on the library.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ximod_translator::i18n::I18n;
use ximod_translator::line_tags::{self, PENDING, TagFilter, Tri};
use ximod_translator::status::{self, Status};
use ximod_translator::tm::{TmEntry, TranslationMemory};
use ximod_translator::undo::{Decls, EntryState, OpKind, UndoStack, op_from_before};

const CLI: &str = env!("CARGO_BIN_EXE_ximod-cli");

fn cli(cfg: &Path, args: &[&str]) -> Output {
    let o = Command::new(CLI)
        .arg("--config")
        .arg(cfg)
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    eprintln!(
        "$ ximod-cli {}\n{}{}",
        args.join(" "),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o
}

fn json(o: &Output) -> serde_json::Value {
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .find_map(|l| serde_json::from_str(l).ok())
        .unwrap()
}

fn write_dict(tm: &TranslationMemory, ident: &ximod_translator::plugin_id::Ident, out: &Path) {
    ximod_translator::mod_dict::write(&ximod_translator::mod_dict::Write {
        entries: &tm.entries,
        rules: Vec::new(),
        rules_off: Vec::new(),
        enc_in: None,
        enc_out: None,
        lang: "fra",
        out,
        ident: Some(ident),
        backup_copies: 0,
        old_months: 0,
        variants: tm.meta.variants.clone(),
        common: String::new(),
        tags: tm.meta.tags.clone(),
    })
    .unwrap();
}

fn lines_of(p: &Path) -> Vec<TmEntry> {
    if p.extension().is_some_and(|e| e == "ximdb") {
        ximod_translator::basedb::ximdb_to_tm(p).unwrap().entries
    } else {
        ximod_translator::tm::load(p).unwrap().entries
    }
}

#[test]
#[ignore]
fn apocalypse_tags_export_return_and_filter() {
    let Ok(src) = std::env::var("XIMOD_RECETTE_B24") else {
        eprintln!("XIMOD_RECETTE_B24 not set: skipped");
        return;
    };
    let src = PathBuf::from(src);
    let work = std::env::temp_dir().join(format!("ximod-b24-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let cfg = work.join("cfg");
    let mods = cfg.join("data/bases/mods/SkyrimSE");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::create_dir_all(work.join("mod")).unwrap();
    let doc = work.join("mod").join(src.file_name().unwrap());
    std::fs::copy(&src, &doc).unwrap();
    let stem = doc.file_stem().unwrap().to_str().unwrap().to_string();
    let dict = mods.join(format!("{stem}_ENG-FRA.ximdb"));

    // The work: every line shown in game Validé, the tags posed.
    let mut tm =
        ximod_translator::plugin::read_file_as(&doc, Some(ximod_translator::games::Game::SkyrimSE))
            .unwrap();
    let shown: Vec<usize> = tm
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.unused && status::derive(e) != Status::Ignored)
        .map(|(i, _)| i)
        .collect();
    assert!(shown.len() >= 60, "{} lines", shown.len());
    for &i in &shown {
        let e = &mut tm.entries[i];
        e.trans = format!("[fr] {}", e.source);
        status::set(e, Status::Validated);
    }
    line_tags::declare(&mut tm.meta, "à relire", "").unwrap();
    line_tags::declare(&mut tm.meta, "lot 2", "").unwrap();
    let relire: Vec<usize> = shown[0..12].to_vec();
    let lot2: Vec<usize> = shown[7..47].to_vec();
    line_tags::set(&mut tm.entries, &relire, "à relire", true);
    line_tags::set(&mut tm.entries, &lot2, "lot 2", true);
    let ident = ximod_translator::plugin_id::of_file(&doc).unwrap();
    write_dict(&tm, &ident, &dict);
    eprintln!(
        "Apocalypse: {} lines shown, dictionary written",
        shown.len()
    );

    // T-B24-01: the export by « à relire », in three formats: 12 lines.
    let d = dict.to_str().unwrap();
    for ext in ["ximdb", "eet", "xml"] {
        let out = work.join(format!("relire.{ext}"));
        let o = cli(
            &cfg,
            &[
                "--json",
                "convert",
                d,
                "--tag",
                "à relire",
                "-o",
                out.to_str().unwrap(),
            ],
        );
        assert!(o.status.success(), "convert {ext}");
        let got = lines_of(&out);
        assert_eq!(got.len(), 12, "{ext}");
        // The tags stay in ximdb only.
        let tagged = got.iter().filter(|e| !e.tags.is_empty()).count();
        assert_eq!(tagged, if ext == "ximdb" { 12 } else { 0 }, "{ext}");
    }
    // One file per tag: 12 and 40.
    let split = work.join("split");
    let o = cli(
        &cfg,
        &[
            "--json",
            "convert",
            d,
            "--tag",
            "à relire,lot 2",
            "--split",
            "-o",
            split.to_str().unwrap(),
        ],
    );
    assert!(o.status.success(), "split");
    let a = lines_of(&split.join(format!("{stem}_ENG-FRA_à relire.ximdb")));
    let b = lines_of(&split.join(format!("{stem}_ENG-FRA_lot 2.ximdb")));
    assert_eq!((a.len(), b.len()), (12, 40));
    eprintln!("T-B24-01: 12 lines in ximdb, EET, XML; split 12 + 40");

    // T-B24-02: the filter.
    let n = |f: &TagFilter| tm.entries.iter().filter(|e| f.matches(e)).count();
    let mut f = TagFilter::default();
    f.set("à relire", Tri::Include);
    f.set("lot 2", Tri::Exclude);
    assert_eq!(n(&f), 7);
    let mut f = TagFilter::default();
    f.set("à relire", Tri::Include);
    f.set("lot 2", Tri::Include);
    f.all = true;
    assert_eq!(n(&f), 5);
    let mut f = TagFilter::default();
    f.set(line_tags::UNTAGGED, Tri::Include);
    assert_eq!(n(&f), tm.entries.len() - 47);
    eprintln!("T-B24-02: 7, 5, {}", tm.entries.len() - 47);

    // T-B24-03: the part of 12 lines modified elsewhere (translations, one
    // tag taken off), taken back.
    let part = work.join("relire.ximdb");
    let mut back = ximod_translator::basedb::ximdb_to_tm(&part).unwrap();
    ximod_translator::basedb::peek_extra(&part).declared_into(&mut back.meta);
    for e in back.entries.iter_mut() {
        e.trans = format!("[relu] {}", e.source);
    }
    back.entries[0].tags.clear();
    let all: Vec<usize> = (0..back.entries.len()).collect();
    let returned = work.join("relire-retour.ximdb");
    line_tags::write_part(
        &back,
        &all,
        line_tags::PartFormat::Ximdb,
        &returned,
        "fra",
        Some(&ident),
    )
    .unwrap();
    let key = |e: &TmEntry| {
        (
            e.rec_sig.clone(),
            e.field_sig.clone(),
            e.formid,
            e.source.clone(),
        )
    };
    let prev: std::collections::HashMap<_, String> = ximod_translator::basedb::ximdb_to_tm(&dict)
        .unwrap()
        .entries
        .iter()
        .map(|e| (key(e), e.trans.clone()))
        .collect();
    let mut args = vec!["--json", "apply", doc.to_str().unwrap()];
    args.extend([
        "--game",
        "SkyrimSE",
        "--from",
        "eng",
        "--to",
        "fra",
        "--return",
        returned.to_str().unwrap(),
        "--write-dict",
    ]);
    let o = cli(&cfg, &args);
    assert!(o.status.success(), "apply --return");
    assert_eq!(json(&o)["returned"].as_u64(), Some(12));
    let now = ximod_translator::basedb::ximdb_to_tm(&dict).unwrap();
    let relu = now
        .entries
        .iter()
        .filter(|e| e.trans.starts_with("[relu] "))
        .count();
    // The other lines of the dictionary are intact (the rows it gains, the
    // VMAD lines the command line writes, are not lines changed).
    let moved: Vec<&TmEntry> = now
        .entries
        .iter()
        .filter(|e| prev.get(&key(e)).is_some_and(|t| *t != e.trans))
        .collect();
    assert_eq!(relu, 12);
    assert_eq!(moved.len(), 12);
    assert!(moved.iter().all(|e| e.trans.starts_with("[relu] ")));
    let with = |n: &str| now.entries.iter().filter(|e| line_tags::has(e, n)).count();
    assert_eq!((with("à relire"), with("lot 2")), (11, 40));
    eprintln!("T-B24-03: 12 lines taken back, one tag off, the others intact");

    // T-B24-04: the plugin exported with and without tags, identical.
    let export = |name: &str| -> Vec<u8> {
        let out = work.join(name);
        let mut args = vec!["export", doc.to_str().unwrap()];
        args.extend([
            "--game",
            "SkyrimSE",
            "--from",
            "eng",
            "--to",
            "fra",
            "--output",
            "full",
            "-o",
            out.to_str().unwrap(),
        ]);
        let o = cli(&cfg, &args);
        assert!(o.status.success(), "export {name}");
        std::fs::read(out.join(doc.file_name().unwrap())).unwrap()
    };
    let with_tags = export("out-tags");
    // The same lines as the dictionary, without any tag.
    let mut plain =
        ximod_translator::plugin::read_file_as(&doc, Some(ximod_translator::games::Game::SkyrimSE))
            .unwrap();
    for e in plain.entries.iter_mut() {
        if let Some(d) = now.entries.iter().find(|d| {
            d.formid == e.formid
                && d.rec_sig == e.rec_sig
                && d.field_sig == e.field_sig
                && d.source == e.source
        }) {
            e.trans = d.trans.clone();
            status::set(e, status::derive(d));
        }
    }
    plain.meta.tags.clear();
    write_dict(&plain, &ident, &dict);
    let without = export("out-plain");
    assert!(!with_tags.is_empty());
    assert_eq!(with_tags, without, "the tags never reach the game");
    eprintln!(
        "T-B24-04: plugin with and without tags identical ({} bytes)",
        with_tags.len()
    );

    // T-B24-05: the reserved tag, stored « @pending », shown in the language
    // of the interface.
    let mut i18n = I18n::new();
    let mut shown_as = Vec::new();
    for lang in ["fra", "eng", "jpn"] {
        i18n.set_locale(lang);
        shown_as.push(i18n.t("tag-pending"));
    }
    assert_eq!(
        shown_as,
        ["En attente de réponse", "Awaiting answer", "回答待ち"]
    );
    line_tags::set(&mut tm.entries, &shown[50..51], PENDING, true);
    write_dict(&tm, &ident, &dict);
    let text = std::fs::read_to_string(&dict).unwrap();
    assert!(text.contains(r#""t":["@pending"]"#));
    eprintln!("T-B24-05: {shown_as:?}, stored @pending");

    // T-B24-06: « lot 2 » renamed « lot 3 », the 40 lines follow; Ctrl+Z
    // gives « lot 2 » back, the declaration with it.
    let mut undo = UndoStack::new(50);
    let decls = Decls::of(&tm.meta);
    let before: Vec<(usize, EntryState)> = lot2
        .iter()
        .map(|&i| (i, EntryState::capture(&tm.entries[i])))
        .collect();
    let changed = line_tags::rename(&mut tm.meta, &mut tm.entries, "lot 2", "lot 3").unwrap();
    assert_eq!(changed.len(), 40);
    let op = op_from_before(OpKind::TagDecls, &before, &mut tm.entries)
        .with_decls(decls, Decls::of(&tm.meta));
    undo.push(op);
    assert_eq!(line_tags::count(&tm.entries, "lot 3"), 40);
    let r = undo.undo(&mut tm.entries).unwrap();
    r.decls.unwrap().put(&mut tm.meta);
    assert_eq!(line_tags::count(&tm.entries, "lot 2"), 40);
    assert!(tm.meta.tags.iter().any(|d| d.name == "lot 2"));
    assert!(!tm.meta.tags.iter().any(|d| d.name == "lot 3"));
    eprintln!("T-B24-06: renamed, 40 lines followed, undone");
    let _ = std::fs::remove_dir_all(&work);
}
