//! The variants by character in the application (B-27, D-128 to D-130):
//! Outils › Variantes du document…, Dictionnaires › Charger dans une
//! variante…, the commands of the row menu, the edit session of a variant
//! cell, and the export of one output per variant.

use crate::ui::rtl;
use std::path::PathBuf;

use eframe::egui;

use super::XimodApp;
use crate::journal::{Kind, Level};
use crate::review::Match;
use crate::tm::{TmMeta, TranslationMemory};
use crate::undo::{EntryState, OpKind, op_from_before};
use crate::variants::{self, LoadOptions, LoadPlan};

/// The files of an output: name and bytes.
type Files = Vec<(String, Vec<u8>)>;

/// Outils › Variantes du document… while it is open (figure B.2).
#[derive(Default)]
pub(crate) struct VariantsWin {
    pub doc_serial: u64,
    /// The name typed for a new variant.
    pub new_name: String,
    /// The variant being renamed and its new name.
    pub rename: Option<(String, String)>,
    /// The variant whose removal waits for its confirmation.
    pub confirm_remove: Option<String>,
    pub error: Option<String>,
}

/// Dictionnaires › Charger dans une variante… while it is open (figure B.3).
#[derive(Default)]
pub(crate) struct VariantLoad {
    pub doc_serial: u64,
    pub path: String,
    pub variant: String,
    pub opts: LoadOptions,
    pub copy: Option<(PathBuf, Result<TranslationMemory, String>)>,
    pub plan: Option<((String, LoadOptions), LoadPlan)>,
}

/// The commands of the Variante sub-menu of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VariantCmd {
    CopyTrans,
    Clear,
    Current,
}

impl XimodApp {
    /// The names of the variants declared for a document, in their order.
    pub(crate) fn variant_names(meta: &TmMeta) -> Vec<String> {
        meta.variants.iter().map(|d| d.name.clone()).collect()
    }

    /// After an undo or a redo: a variant whose texts came back is declared
    /// again (a safety net: the operations that change the declarations
    /// keep them).
    pub(crate) fn sync_variants(&mut self, idx: usize) {
        let Some(doc) = self.docs.get_mut(idx) else {
            return;
        };
        let mut missing: Vec<String> = Vec::new();
        for e in &doc.tm.entries {
            for n in e.variants.keys() {
                if !doc.tm.meta.variants.iter().any(|d| &d.name == n) && !missing.contains(n) {
                    missing.push(n.clone());
                }
            }
        }
        for n in missing {
            let dir = variants::default_dir(&n);
            doc.tm
                .meta
                .variants
                .push(crate::tm::VariantDecl { name: n, dir });
        }
    }

    /// A command of the Variante sub-menu on `lines` for the variant `vi`.
    pub(crate) fn variant_command(&mut self, cmd: VariantCmd, vi: usize, lines: &[usize]) {
        self.close_edit_session();
        let active = self.active;
        let Some(doc) = self.docs.get_mut(active) else {
            return;
        };
        let Some(name) = doc.tm.meta.variants.get(vi).map(|d| d.name.clone()) else {
            return;
        };
        let before: Vec<(usize, EntryState)> = lines
            .iter()
            .filter_map(|&i| doc.tm.entries.get(i).map(|e| (i, EntryState::capture(e))))
            .collect();
        let es = &mut doc.tm.entries;
        let changed = match cmd {
            VariantCmd::CopyTrans => variants::copy_from_trans(es, lines, &name),
            VariantCmd::Clear => variants::clear(es, lines, &name),
            VariantCmd::Current => variants::mark_current(es, lines, &name),
        };
        let mut op = op_from_before(OpKind::Variant, &before, &mut doc.tm.entries);
        op.label_arg = Some(name.clone());
        if !op.changes.is_empty() {
            doc.undo.push(op);
            self.pinned_rows.extend(changed.iter().copied());
        }
        let n = crate::ui::export_dialog::fmt_count(&self.i18n, changed.len());
        let key = match cmd {
            VariantCmd::CopyTrans => "variant-copied",
            VariantCmd::Clear => "variant-cleared",
            VariantCmd::Current => "variant-marked-current",
        };
        self.status = self.i18n.t_args(key, &[("name", &name), ("n", &n)]);
    }

    /// Open a variant edit session on line `idx`: one operation named by
    /// the variant when it closes.
    pub(crate) fn open_variant_session(&mut self, idx: usize, name: &str) {
        self.close_edit_session();
        let active = self.active;
        if let Some(e) = self.docs.get(active).and_then(|d| d.tm.entries.get(idx)) {
            self.edit_session = Some(super::EditSession {
                doc: active,
                before: vec![(idx, EntryState::capture(e))],
                review: false,
                perso: false,
                variant: Some(name.to_string()),
            });
        }
    }

    /// The focus of a variant cell or field: a session opened at the gain,
    /// closed at the loss.
    pub(crate) fn variant_session_events(
        &mut self,
        gained: Option<(usize, String)>,
        lost: Option<(usize, String)>,
    ) {
        let active = self.active;
        if let Some((idx, name)) = lost
            && self.edit_session.as_ref().is_some_and(|s| {
                s.doc == active
                    && s.variant.as_deref() == Some(name.as_str())
                    && s.before.first().map(|b| b.0) == Some(idx)
            })
        {
            self.close_edit_session();
        }
        if let Some((idx, name)) = gained {
            self.open_variant_session(idx, &name);
        }
    }

    // ------------------------------------------------ Variantes du document

    pub(crate) fn open_variants_window(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        self.variants_win = Some(VariantsWin {
            doc_serial: doc.serial,
            ..Default::default()
        });
    }

    pub(crate) fn variants_window(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.variants_win.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == win.doc_serial) else {
            return;
        };
        let t = |k: &str| self.i18n.t(k);
        let title = self
            .i18n
            .t_arg("variants-title", "doc", &self.docs[idx].file_name());
        let rows: Vec<(String, String, usize, usize)> = self.docs[idx]
            .tm
            .meta
            .variants
            .iter()
            .map(|d| {
                let (n, s) = variants::count(&self.docs[idx].tm.entries, &d.name);
                (d.name.clone(), d.dir.clone(), n, s)
            })
            .collect();
        let mut common = self.docs[idx].tm.meta.common.clone();
        let mut dirs: Vec<String> = rows.iter().map(|r| r.1.clone()).collect();
        let (intro, common_l, common_tip) = (
            t("variants-intro"),
            t("variants-common"),
            t("variants-common-tip"),
        );
        let heads = [
            t("ctx-variant"),
            t("variants-col-dir"),
            t("variants-col-lines"),
            t("variants-col-stale"),
        ];
        let (add_l, rename_l, remove_l, ok_l, cancel_l, close_l) = (
            t("variants-add"),
            t("variants-rename"),
            t("variants-remove"),
            t("btn-ok"),
            t("btn-cancel"),
            t("btn-close"),
        );
        let (show_l, note_l) = (t("variants-show-columns"), t("variants-same-name"));
        let mut show = self.config.show_variants;
        let mut add = false;
        let mut do_rename: Option<(String, String)> = None;
        let mut ask_remove: Option<String> = None;
        let mut do_remove: Option<String> = None;
        let mut close = false;
        let confirm_text = win.confirm_remove.as_ref().map(|n| {
            let lines = rows.iter().find(|r| &r.0 == n).map(|r| r.2).unwrap_or(0);
            self.i18n.t_args(
                "variants-remove-confirm",
                &[("name", n), ("n", &lines.to_string())],
            )
        });
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(egui::RichText::new(rtl::v(ui, &intro)).weak());
                ui.horizontal(|ui| {
                    ui.label(rtl::v(ui, &common_l));
                    ui.add(egui::TextEdit::singleline(&mut common).desired_width(200.0))
                        .on_hover_text(rtl::tip(&common_tip));
                });
                ui.add_space(6.0);
                egui::Grid::new("ximod-variants")
                    .num_columns(5)
                    .striped(true)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for h in &heads {
                            ui.label(egui::RichText::new(rtl::v(ui, h)).strong());
                        }
                        ui.label("");
                        ui.end_row();
                        for (i, (name, _, n, s)) in rows.iter().enumerate() {
                            match &mut win.rename {
                                Some((old, new)) if old == name => {
                                    let r = ui
                                        .add(egui::TextEdit::singleline(new).desired_width(140.0));
                                    if r.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        do_rename = Some((old.clone(), new.clone()));
                                    }
                                }
                                _ => {
                                    ui.label(rtl::v(ui, name));
                                }
                            }
                            ui.add(egui::TextEdit::singleline(&mut dirs[i]).desired_width(160.0));
                            ui.label(rtl::v(ui, n.to_string()));
                            ui.label(rtl::v(ui, s.to_string()));
                            ui.horizontal(|ui| {
                                if ui.small_button(rtl::t(&rename_l)).clicked() {
                                    match &win.rename {
                                        Some((old, new)) if old == name => {
                                            do_rename = Some((old.clone(), new.clone()));
                                        }
                                        _ => win.rename = Some((name.clone(), name.clone())),
                                    }
                                }
                                if ui.small_button(rtl::t(&remove_l)).clicked() {
                                    ask_remove = Some(name.clone());
                                }
                            });
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut win.new_name)
                            .hint_text(rtl::t(t("variants-new-hint")))
                            .desired_width(200.0),
                    );
                    if ui.button(rtl::t(&add_l)).clicked() {
                        add = true;
                    }
                });
                if let Some(e) = &win.error {
                    ui.colored_label(ui.visuals().error_fg_color, rtl::v(ui, e));
                }
                if let Some(c) = &confirm_text {
                    ui.add_space(4.0);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.colored_label(ui.visuals().warn_fg_color, rtl::v(ui, c));
                        ui.horizontal(|ui| {
                            if ui.button(rtl::t(&ok_l)).clicked() {
                                do_remove = win.confirm_remove.clone();
                            }
                            if ui.button(rtl::t(&cancel_l)).clicked() {
                                win.confirm_remove = None;
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                ui.checkbox(&mut show, rtl::t(&show_l));
                ui.label(egui::RichText::new(rtl::v(ui, &note_l)).weak().small());
                ui.add_space(6.0);
                if ui.button(rtl::t(&close_l)).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
            });
        if show != self.config.show_variants {
            self.close_edit_session();
            self.config.show_variants = show;
            let _ = self.config.save();
        }
        // The common name and the folders, as typed.
        {
            let meta = &mut self.docs[idx].tm.meta;
            if meta.common != common.trim() {
                meta.common = common.trim().to_string();
                self.docs[idx].undo.touch();
            }
            let meta = &mut self.docs[idx].tm.meta;
            let mut moved = false;
            for (d, dir) in meta.variants.iter_mut().zip(&dirs) {
                if &d.dir != dir {
                    d.dir = dir.clone();
                    moved = true;
                }
            }
            if moved {
                self.docs[idx].undo.touch();
            }
        }
        if add {
            let name = win.new_name.trim().to_string();
            let before = crate::undo::Decls::of(&self.docs[idx].tm.meta);
            match variants::declare(&mut self.docs[idx].tm.meta, &name, "") {
                Ok(()) => {
                    win.new_name.clear();
                    win.error = None;
                    // Undoable with its declaration (B-24 brought it).
                    let doc = &mut self.docs[idx];
                    let op = crate::undo::Op::new(OpKind::Variants, Some(name.clone()), Vec::new())
                        .with_decls(before, crate::undo::Decls::of(&doc.tm.meta));
                    doc.undo.push(op);
                    self.config.show_variants = true;
                    let _ = self.config.save();
                    let msg = self.i18n.t_arg("variant-declared", "name", &name);
                    self.journal_for(
                        Level::Info,
                        Kind::Edit,
                        Some(&self.docs[idx].file_name()),
                        &msg,
                    );
                }
                Err(e) => win.error = Some(self.i18n.t(e.i18n_key())),
            }
        }
        if let Some((old, new)) = do_rename {
            self.close_edit_session();
            let doc = &mut self.docs[idx];
            let decls = crate::undo::Decls::of(&doc.tm.meta);
            let before: Vec<(usize, EntryState)> = doc
                .tm
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.variants.contains_key(&old) || variants::is_stale(e, &old))
                .map(|(i, e)| (i, EntryState::capture(e)))
                .collect();
            match variants::rename(&mut doc.tm.meta, &mut doc.tm.entries, &old, &new) {
                Ok(()) => {
                    let mut op = op_from_before(OpKind::Variants, &before, &mut doc.tm.entries)
                        .with_decls(decls, crate::undo::Decls::of(&doc.tm.meta));
                    op.label_arg = Some(new.trim().to_string());
                    doc.undo.push(op);
                    doc.undo.touch();
                    win.rename = None;
                    win.error = None;
                }
                Err(e) => win.error = Some(self.i18n.t(e.i18n_key())),
            }
        }
        if ask_remove.is_some() {
            win.confirm_remove = ask_remove;
        }
        if let Some(name) = do_remove {
            self.close_edit_session();
            let doc = &mut self.docs[idx];
            let decls = crate::undo::Decls::of(&doc.tm.meta);
            let before: Vec<(usize, EntryState)> = doc
                .tm
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.variants.contains_key(&name) || variants::is_stale(e, &name))
                .map(|(i, e)| (i, EntryState::capture(e)))
                .collect();
            variants::remove(&mut doc.tm.meta, &mut doc.tm.entries, &name);
            let mut op = op_from_before(OpKind::Variants, &before, &mut doc.tm.entries)
                .with_decls(decls, crate::undo::Decls::of(&doc.tm.meta));
            op.label_arg = Some(name.clone());
            doc.undo.push(op);
            doc.undo.touch();
            win.confirm_remove = None;
            let msg = self.i18n.t_arg("variant-removed", "name", &name);
            self.journal_for(
                Level::Info,
                Kind::Edit,
                Some(&self.docs[idx].file_name()),
                &msg,
            );
        }
        if !close {
            self.variants_win = Some(win);
        }
    }

    // ------------------------------------------- Charger dans une variante

    pub(crate) fn open_variant_load(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        let serial = doc.serial;
        let first = doc.tm.meta.variants.first().map(|d| d.name.clone());
        let Some(first) = first else {
            // A variant first.
            self.status = self.i18n.t("variant-load-none");
            self.open_variants_window();
            return;
        };
        let keep = self
            .variant_load
            .take()
            .filter(|d| d.doc_serial == serial)
            .map(|d| (d.path, d.variant, d.opts));
        let (path, variant, opts) = keep.unwrap_or((String::new(), first, LoadOptions::default()));
        self.variant_load = Some(VariantLoad {
            doc_serial: serial,
            path,
            variant,
            opts,
            ..Default::default()
        });
    }

    pub(crate) fn variant_load_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.variant_load.take() else {
            return;
        };
        let Some(doc_idx) = self.docs.iter().position(|d| d.serial == dlg.doc_serial) else {
            return;
        };
        let names = Self::variant_names(&self.docs[doc_idx].tm.meta);
        if !names.contains(&dlg.variant) {
            match names.first() {
                Some(n) => dlg.variant = n.clone(),
                None => return,
            }
        }
        let path = PathBuf::from(dlg.path.trim());
        let path_ok = !dlg.path.trim().is_empty() && path.is_file();
        if path_ok && dlg.copy.as_ref().is_none_or(|(p, _)| p != &path) {
            let target = self.docs[doc_idx].settings.target.clone();
            dlg.copy = Some((path.clone(), variants::read_copy(&path, &target)));
            dlg.plan = None;
        }
        if !path_ok {
            dlg.copy = None;
            dlg.plan = None;
        }
        let key = (dlg.variant.clone(), dlg.opts);
        if let Some((_, Ok(copy))) = &dlg.copy
            && dlg.plan.as_ref().is_none_or(|(k, _)| *k != key)
        {
            let p = variants::plan(&self.docs[doc_idx].tm.entries, copy, &dlg.variant, dlg.opts);
            dlg.plan = Some((key, p));
        }
        let t = |k: &str| self.i18n.t(k);
        let title = t("variant-load-title");
        let fmt = |n: usize| crate::ui::export_dialog::fmt_count(&self.i18n, n);
        let preview: Option<Result<(String, String), String>> = match (&dlg.copy, &dlg.plan) {
            (Some((_, Err(e))), _) => Some(Err(self.i18n.localize(e))),
            (_, Some((_, p))) => Some(Ok((
                self.i18n.t_args(
                    "variant-load-preview",
                    &[
                        ("total", &fmt(p.total)),
                        ("matched", &fmt(p.matched)),
                        ("diff", &fmt(p.diff)),
                    ],
                ),
                self.i18n.t_args(
                    "variant-load-preview-rest",
                    &[
                        ("unmatched", &fmt(p.unmatched)),
                        ("existing", &fmt(p.existing)),
                        ("changes", &fmt(p.changes.len())),
                    ],
                ),
            ))),
            _ => None,
        };
        let can_load = dlg
            .plan
            .as_ref()
            .is_some_and(|(_, p)| !p.changes.is_empty());
        let (file_l, browse_l, var_l, match_l) = (
            t("review-file"),
            t("settings-browse"),
            t("filter-variant"),
            t("review-match"),
        );
        let (m_rec, m_text) = (t("review-match-record"), t("review-match-text"));
        let (only_l, over_l) = (t("variant-load-only-diff"), t("variant-load-overwrite"));
        let (preview_l, note_l) = (t("review-preview-title"), t("variant-load-note"));
        let (load_l, cancel_l) = (t("review-load"), t("btn-cancel"));
        let mut browse = false;
        let mut decided: Option<bool> = None;
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(640.0);
                egui::Grid::new("ximod-variant-load")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(rtl::v(ui, &file_l));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut dlg.path).desired_width(480.0));
                            if ui.button(rtl::t(&browse_l)).clicked() {
                                browse = true;
                            }
                        });
                        ui.end_row();
                        ui.label(rtl::v(ui, &var_l));
                        egui::ComboBox::from_id_salt("ximod-variant-load-name")
                            .selected_text(rtl::t(&dlg.variant))
                            .show_ui(ui, |ui| {
                                for n in &names {
                                    ui.selectable_value(&mut dlg.variant, n.clone(), rtl::t(n));
                                }
                            });
                        ui.end_row();
                        ui.label(rtl::v(ui, &match_l));
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut dlg.opts.matching, Match::Record, rtl::t(&m_rec));
                            ui.radio_value(&mut dlg.opts.matching, Match::Text, rtl::t(&m_text));
                        });
                        ui.end_row();
                        ui.label("");
                        ui.vertical(|ui| {
                            ui.checkbox(&mut dlg.opts.only_diff, rtl::t(&only_l));
                            ui.checkbox(&mut dlg.opts.overwrite, rtl::t(&over_l));
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.label(egui::RichText::new(rtl::v(ui, &preview_l)).strong());
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match &preview {
                        Some(Ok((a, b))) => {
                            ui.label(rtl::v(ui, a));
                            ui.label(egui::RichText::new(rtl::v(ui, b)).weak());
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, rtl::v(ui, e));
                        }
                        None => {
                            ui.label(egui::RichText::new("—").weak());
                        }
                    }
                    ui.label(egui::RichText::new(rtl::v(ui, &note_l)).weak().small());
                });
                ui.add_space(8.0);
                let (enter, esc) = ui.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                });
                ui.horizontal(|ui| {
                    let load = ui.add_enabled(
                        can_load,
                        egui::Button::new(egui::RichText::new(rtl::t(&load_l)).strong()),
                    );
                    if (load.clicked() || enter) && can_load {
                        decided = Some(true);
                    }
                    if ui.button(rtl::t(&cancel_l)).clicked() || esc {
                        decided = Some(false);
                    }
                });
            });
        if browse {
            let mut exts: Vec<String> = crate::games::registry().all_plugin_extensions();
            exts.extend(
                [
                    "xml",
                    "json",
                    "sst",
                    "eet",
                    "dsd",
                    "ximdb",
                    "strings",
                    "dlstrings",
                    "ilstrings",
                ]
                .iter()
                .map(|s| s.to_string()),
            );
            let mut d = rfd::FileDialog::new()
                .add_filter(
                    self.i18n.t("variant-load-filter"),
                    &exts.iter().map(String::as_str).collect::<Vec<_>>(),
                )
                .add_filter(self.i18n.t("dialog-all-files"), &["*"]);
            if let Some(dir) = path.parent().filter(|p| p.is_dir()) {
                d = d.set_directory(dir);
            } else if let Some(dir) = self.docs[doc_idx].path.parent() {
                d = d.set_directory(dir);
            }
            if let Some(p) = d.pick_file() {
                dlg.path = p.display().to_string();
            }
        }
        match decided {
            Some(true) => {
                if let Some(((name, _), plan)) = dlg.plan.take() {
                    let file = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.variant_commit(doc_idx, &name, &plan, &file);
                }
            }
            Some(false) => {}
            None => self.variant_load = Some(dlg),
        }
    }

    /// Write a loaded variant, one undoable operation and its journal entry;
    /// the columns show.
    fn variant_commit(&mut self, doc_idx: usize, name: &str, plan: &LoadPlan, file: &str) {
        self.close_edit_session();
        let Some(doc) = self.docs.get_mut(doc_idx) else {
            return;
        };
        let before: Vec<(usize, EntryState)> = plan
            .changes
            .iter()
            .filter_map(|(i, _)| doc.tm.entries.get(*i).map(|e| (*i, EntryState::capture(e))))
            .collect();
        let changed = variants::commit(&mut doc.tm.entries, plan, name);
        let mut op = op_from_before(OpKind::Variant, &before, &mut doc.tm.entries);
        op.label_arg = Some(name.to_string());
        if !op.changes.is_empty() {
            doc.undo.push(op);
        }
        self.pinned_rows.extend(changed.iter().copied());
        if !self.config.show_variants {
            self.config.show_variants = true;
            let _ = self.config.save();
        }
        let msg = self.i18n.t_args(
            "variant-loaded",
            &[
                ("name", name),
                (
                    "n",
                    &crate::ui::export_dialog::fmt_count(&self.i18n, changed.len()),
                ),
                ("file", file),
            ],
        );
        let doc_name = self.journal_doc_name(doc_idx);
        self.journal_for(Level::Info, Kind::Apply, doc_name.as_deref(), &msg);
        self.notify_ok(msg);
    }

    // ------------------------------------------- export: one output each

    /// The outputs of a document with variants (R-B27-07): the common
    /// translation then each variant, each written to its folder under one
    /// folder chosen once; the file names do not change (D-128).
    pub(crate) fn export_variants(
        &mut self,
        parent: &eframe::Frame,
        policy: crate::export::ExportPolicy,
        outputs: &[bool],
        esl_if_eligible: bool,
    ) {
        use crate::config::OutputMode;
        let Some(doc) = self.active_doc() else {
            return;
        };
        let Some(mode) = self.active_settings().output else {
            self.status = self.i18n.t("alert-output-missing");
            return;
        };
        let is_plugin = doc.tm.meta.source_format == "plugin";
        let supported = match mode {
            OutputMode::FullPlugin | OutputMode::OverridePatch => is_plugin,
            OutputMode::Hybrid => is_plugin,
            OutputMode::Strings => self.localize_table(doc).is_none(),
            OutputMode::Dsd => true,
            _ => false,
        };
        if !supported {
            self.notify_warn(self.i18n.t("variant-export-mode"));
            return;
        }
        let Some(base) = self.export_dialog(parent).pick_folder() else {
            return;
        };
        let doc = &self.docs[self.active];
        let game = crate::games::Game::from_id(&doc.tm.meta.game);
        let utf8 = if is_plugin { game.uses_utf8() } else { true };
        let stem = doc
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output")
            .to_string();
        let plugin_name = doc.file_name();
        let src = if is_plugin {
            match std::fs::read(&doc.path) {
                Ok(b) => Some(b),
                Err(e) => {
                    self.notify_err(
                        self.i18n
                            .colon(&self.i18n.t("status-export-read-error"), &e.to_string()),
                    );
                    return;
                }
            }
        } else {
            None
        };
        let lang = crate::lang::strings_suffix_for(game, &self.active_settings().target);
        // (folder, files) of each output chosen, built first.
        let mut planned: Vec<(PathBuf, String, Files)> = Vec::new();
        let names: Vec<Option<usize>> = std::iter::once(None)
            .chain((0..doc.tm.meta.variants.len()).map(Some))
            .collect();
        for (k, v) in names.into_iter().enumerate() {
            if !outputs.get(k).copied().unwrap_or(false) {
                continue;
            }
            let p = crate::export::ExportPolicy {
                variant: v.map(|i| i as u8),
                ..policy
            };
            let filtered = p.filtered(&doc.tm);
            let tm: &TranslationMemory = &filtered;
            let label = match v {
                Some(i) => doc.tm.meta.variants[i].name.clone(),
                None if doc.tm.meta.common.trim().is_empty() => {
                    self.i18n.t("variants-common-default")
                }
                None => doc.tm.meta.common.clone(),
            };
            let dir = variants::output_dir(
                &base,
                &doc.tm.meta,
                v.map(|i| doc.tm.meta.variants[i].name.as_str()),
            );
            let files: Result<Vec<(String, Vec<u8>)>, String> = match mode {
                OutputMode::FullPlugin => crate::plugin::write_delocalized_esp(
                    src.as_deref().unwrap_or(&[]),
                    tm,
                    doc.strings.as_ref(),
                )
                .map(|(b, _)| vec![(plugin_name.clone(), b)])
                .map_err(|e| e.to_string()),
                OutputMode::OverridePatch => {
                    let opts = crate::plugin::OverrideOptions {
                        bundle: doc.strings.as_ref(),
                        esl_if_eligible,
                    };
                    crate::plugin::write_override_esp_with(
                        src.as_deref().unwrap_or(&[]),
                        tm,
                        &plugin_name,
                        &opts,
                    )
                    .map(|(b, _)| vec![(format!("{stem}_patch.esp"), b)])
                    .map_err(|e| e.to_string())
                }
                OutputMode::Strings | OutputMode::Hybrid => {
                    Ok(crate::plugin::build_strings_files(tm, utf8)
                        .into_iter()
                        .map(|(kind, b)| (format!("{stem}_{lang}.{}", kind.extension()), b))
                        .collect())
                }
                OutputMode::Dsd => {
                    let (b, n) = crate::tm::dsd::to_json_bytes(tm);
                    Ok(if n == 0 {
                        Vec::new()
                    } else {
                        vec![(format!("{stem}.json"), b)]
                    })
                }
                _ => Ok(Vec::new()),
            };
            match files {
                Ok(f) => planned.push((dir, label, f)),
                Err(e) => {
                    self.notify_err(self.i18n.colon(&self.i18n.t("status-export-error"), &e));
                    return;
                }
            }
        }
        let mut written: Vec<String> = Vec::new();
        for (dir, label, files) in planned {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.notify_err(self.i18n.t_args(
                    "err-write-path",
                    &[
                        ("path", &dir.display().to_string()),
                        ("error", &e.to_string()),
                    ],
                ));
                return;
            }
            for (name, bytes) in files {
                if let Err(e) = self.export_write(&dir.join(&name), &bytes) {
                    self.notify_err(e);
                    return;
                }
            }
            written.push(label);
        }
        let msg = self.i18n.t_args(
            "variant-export-done",
            &[
                ("n", &written.len().to_string()),
                ("list", &self.i18n.list(&written)),
                ("dir", &base.display().to_string()),
            ],
        );
        let idx = self.active;
        let doc_name = self.journal_doc_name(idx);
        self.journal_for(Level::Info, Kind::Export, doc_name.as_deref(), &msg);
        self.notify_ok(msg);
        self.write_mod_dict(idx, false);
        self.personal_autofill(idx);
    }
}
