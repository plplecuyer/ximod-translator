//! B-27 recette on Sim Settlements 2 (T-B27-01, 02, 05), run by hand:
//! `XIMOD_RECETTE_B27=<folder> cargo test --release --test recette_b27 --
//! --ignored --nocapture`, the folder holding the English `SS2.esm` and
//! the two published French translations, `nate/SS2.esm` and
//! `nora/SS2.esm` (3.8.1a).
//!
//! The translator's work is made first, as the interface would have left
//! it: the mod's dictionary of the English plugin with the Nate
//! translation, every line Validé (a translation equal to the source left
//! aside). Then the command line alone: the variant « Nora » declared and
//! loaded from its plugin, the dictionary written; both outputs exported;
//! each compared with its published plugin, field by field.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ximod_translator::status::{self, Status};
use ximod_translator::tm::TmEntry;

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

fn plugin(p: &Path) -> ximod_translator::tm::TranslationMemory {
    ximod_translator::plugin::read_file_as(p, Some(ximod_translator::games::Game::Fallout4))
        .unwrap()
}

type Key = (String, String, u32, i32);

fn key(e: &TmEntry) -> Key {
    (
        e.rec_sig.clone(),
        e.field_sig.clone(),
        e.formid & 0x00FF_FFFF,
        e.index,
    )
}

/// The divergent lines of a comparison of two plugins, from its CSV.
fn divergent(cfg: &Path, a: &Path, b: &Path, report: &Path) -> usize {
    let o = cli(
        cfg,
        &[
            "compare",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--mode",
            "record",
            "--report",
            report.to_str().unwrap(),
        ],
    );
    assert!(o.status.success() || o.status.code() == Some(1));
    std::fs::read_to_string(report)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("diff;") || l.starts_with("only_"))
        .count()
}

#[test]
#[ignore]
fn ss2_nate_and_nora_in_one_document() {
    let Ok(root) = std::env::var("XIMOD_RECETTE_B27") else {
        eprintln!("XIMOD_RECETTE_B27 not set: skipped");
        return;
    };
    let root = PathBuf::from(root);
    let en = root.join("SS2.esm");
    let nate = root.join("nate").join("SS2.esm");
    let nora = root.join("nora").join("SS2.esm");
    let work = std::env::temp_dir().join(format!("ximod-b27-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let cfg = work.join("cfg");
    let mods = cfg.join("data/bases/mods/Fallout4");
    std::fs::create_dir_all(&mods).unwrap();
    let doc_dir = work.join("mod");
    std::fs::create_dir_all(&doc_dir).unwrap();
    let doc = doc_dir.join("SS2.esm");
    std::fs::copy(&en, &doc).unwrap();

    // The Nate translation as the interface would have left it.
    let fr: HashMap<Key, String> = plugin(&nate)
        .entries
        .into_iter()
        .map(|e| (key(&e), e.source))
        .collect();
    let mut tm = plugin(&doc);
    let mut validated = 0;
    for e in tm.entries.iter_mut() {
        if let Some(t) = fr.get(&key(e))
            && !t.trim().is_empty()
            && *t != e.source
        {
            e.trans = t.clone();
            status::set(e, Status::Validated);
            validated += 1;
        }
    }
    let ident = ximod_translator::plugin_id::of_file(&doc).unwrap();
    ximod_translator::mod_dict::write(&ximod_translator::mod_dict::Write {
        entries: &tm.entries,
        rules: Vec::new(),
        rules_off: Vec::new(),
        enc_in: None,
        enc_out: None,
        lang: "fra",
        out: &mods.join("SS2_ENG-FRA.ximdb"),
        ident: Some(&ident),
        backup_copies: 0,
        old_months: 0,
        variants: Vec::new(),
        common: String::new(),
        tags: Vec::new(),
    })
    .unwrap();
    eprintln!("Nate: {validated} lines Validé of {}", tm.entries.len());

    let common = ["--game", "Fallout4", "--from", "eng", "--to", "fra"];
    // T-B27-01: Nora declared and loaded from its plugin.
    let mut args = vec!["--json", "apply", doc.to_str().unwrap()];
    args.extend(common);
    args.extend([
        "--variant",
        "Nora",
        "--load",
        nora.to_str().unwrap(),
        "--write-dict",
    ]);
    let o = cli(&cfg, &args);
    assert!(o.status.success(), "apply");
    let j: serde_json::Value = String::from_utf8_lossy(&o.stdout)
        .lines()
        .find_map(|l| serde_json::from_str(l).ok())
        .unwrap();
    let loaded = j["variant"]["loaded"].as_u64().unwrap();
    eprintln!("Nora: {loaded} lines loaded");
    assert_eq!(loaded, 569, "the 569 lines that differ");

    // Both outputs, a full plugin each.
    let out = work.join("out");
    let mut args = vec!["export", doc.to_str().unwrap()];
    args.extend(common);
    args.extend([
        "--output",
        "full",
        "--variants",
        "all",
        "-o",
        out.to_str().unwrap(),
    ]);
    let o = cli(&cfg, &args);
    assert!(o.status.success(), "export");
    let out_nate = out.join("SS2.esm");
    let out_nora = out.join("Nora").join("SS2.esm");
    assert!(out_nate.is_file() && out_nora.is_file());

    // Each output against its published plugin, field by field (record,
    // field, FormID, rank). Two differences are by design: the names of
    // the editor-only object templates, never shown in game, keep their
    // source (unused lines); the line endings of a translation follow
    // those of its source (\r\n in SS2, \n in the published texts).
    let unused: std::collections::HashSet<Key> = plugin(&doc)
        .entries
        .iter()
        .filter(|e| e.unused)
        .map(key)
        .collect();
    let fields = |p: &Path| -> HashMap<Key, String> {
        plugin(p)
            .entries
            .into_iter()
            .map(|e| (key(&e), e.source))
            .collect()
    };
    for (mine, theirs, name) in [(&out_nate, &nate, "Nate"), (&out_nora, &nora, "Nora")] {
        let (a, b) = (fields(mine), fields(theirs));
        assert_eq!(a.len(), b.len(), "{name}: the same lines");
        let differ: Vec<&Key> = a.keys().filter(|k| a.get(*k) != b.get(*k)).collect();
        let eol = differ
            .iter()
            .filter(|k| {
                !unused.contains(**k)
                    && a[**k].replace("\r\n", "\n") == b[**k].replace("\r\n", "\n")
            })
            .count();
        let left: Vec<_> = differ
            .iter()
            .filter(|k| {
                !unused.contains(**k)
                    && a[**k].replace("\r\n", "\n") != b[**k].replace("\r\n", "\n")
            })
            .collect();
        eprintln!(
            "{name}: {} fields, {} differ: {} unused template names, {eol} line endings, {} other",
            a.len(),
            differ.len(),
            differ.len() - eol - left.len(),
            left.len()
        );
        for k in left.iter().take(5) {
            eprintln!("  {k:?}: {:?} / {:?}", a.get(**k), b.get(**k));
        }
        assert!(left.is_empty(), "{name}: no other difference");
    }
    // The comparison of the command line, by record, for the report.
    let d_nate = divergent(&cfg, &out_nate, &nate, &work.join("nate.csv"));
    let d_nora = divergent(&cfg, &out_nora, &nora, &work.join("nora.csv"));
    eprintln!("compare --mode record: divergent Nate {d_nate}, Nora {d_nora}");

    // T-B27-02: the RNAM line untranslated in Nate, translated in Nora.
    let (a, b) = (fields(&out_nate), fields(&out_nora));
    let sory = a
        .iter()
        .find(|(_, t)| t.as_str() == "I'm sory")
        .map(|(k, _)| k.clone())
        .expect("the RNAM line");
    assert_eq!(b[&sory], "Je suis désolée.");
    // The dictionary keeps the variant, 569 rows with it.
    let text = std::fs::read_to_string(mods.join("SS2_ENG-FRA.ximdb")).unwrap();
    assert!(text.contains(r#""variants":[{"name":"Nora","dir":"Nora"}]"#));
    assert_eq!(text.matches(r#""v":{"Nora":"#).count(), 569);
    eprintln!(
        "dictionary: {} bytes, {} rows with the variant",
        text.len(),
        text.matches(r#""v":{"Nora":"#).count()
    );
    let _ = std::fs::remove_dir_all(&work);
}
