//! Every text of the interface enters egui in its visual order (B.5 of the
//! étape 3 lot 3, R-AR-04): this test scans `src/ui` for a widget that
//! receives the result of `t()` directly — without going through
//! `rtl::t`, `rtl::v` or `rtl::tip` — and fails on the first one outside
//! the list of exceptions.
//!
//! The migration is made by `tools/rtl_migrate.py`; a new widget written
//! by hand is caught here.

use regex::Regex;
use std::path::Path;

/// Calls accepted as they are, with their reason.
const EXCEPTIONS: &[(&str, &str)] = &[
    // The modules that lay the texts out themselves.
    (
        "src/ui/bidi.rs",
        "the display order of the document texts (E-08)",
    ),
    ("src/ui/rtl.rs", "the entry point itself"),
];

#[test]
fn no_message_enters_egui_without_its_visual_order() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // A widget (method or constructor) whose text argument is `t(…)`,
    // `i18n.t…(…)` or `self.i18n.t…(…)`, perhaps behind `&`.
    let methods = "label|heading|strong|weak|small|colored_label|button|small_button|checkbox|\
                   radio_value|radio|selectable_value|selectable_label|toggle_value|menu_button|\
                   collapsing|on_hover_text|on_disabled_hover_text|hint_text|selected_text|\
                   shortcut_text";
    let message = r"&?(?:self\.)?(?:i18n\.t(?:_arg|_args|_num|_with_args)?|t)\(";
    let call = Regex::new(&format!(
        r"(?:\.(?:{methods})|(?:Button|Label|RichText|Checkbox|Window|CollapsingHeader)::(?:new|selectable))\s*\((?:[^(),]*,\s*)*{message}"
    ))
    .unwrap();
    let mut found = Vec::new();
    for e in std::fs::read_dir(root.join("src/ui")).unwrap().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "rs") {
            continue;
        }
        let rel = format!("src/ui/{}", p.file_name().unwrap().to_string_lossy());
        if EXCEPTIONS.iter().any(|(f, _)| *f == rel) {
            continue;
        }
        let src = std::fs::read_to_string(&p).unwrap();
        // The test modules are not the interface.
        let body = src.split("#[cfg(test)]").next().unwrap_or("");
        for (n, line) in body.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if call.is_match(line) {
                found.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "messages given to egui without rtl::t / rtl::v / rtl::tip (tools/rtl_migrate.py):\n{}",
        found.join("\n")
    );
}

#[test]
fn the_migration_tool_has_nothing_left() {
    // The same, by the tool, when Python is there (the developer's machine
    // and the CI): every entry of its list is converted.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<String> = std::fs::read_dir(root.join("src/ui"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        // The exceptions are not given to the tool (whatever the separator
        // of the paths: Windows writes `src/ui\bidi.rs`).
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            !EXCEPTIONS
                .iter()
                .any(|(f, _)| f.rsplit('/').next() == Some(name.as_ref()))
        })
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    files.sort();
    let Ok(o) = std::process::Command::new("python3")
        .arg(root.join("tools/rtl_migrate.py"))
        .arg("--check")
        .args(&files)
        .output()
    else {
        eprintln!("python3 not found: skipped");
        return;
    };
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "left to convert:\n{out}");
}
