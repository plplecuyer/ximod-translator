//! The tags of the lines in the application (B-24, D-131): the Étiquettes
//! sub-menu of the row menu, Nouvelle étiquette…, the question of « En
//! attente de réponse », Outils › Étiquettes du document…, Dictionnaires ›
//! Exporter par étiquette… and Reprendre un dictionnaire partiel….

use crate::ui::rtl;
use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui;

use super::XimodApp;
use crate::journal::{Kind, Level};
use crate::line_tags::{self, PENDING, PartFormat, Returned};
use crate::undo::{Decls, EntryState, OpKind, op_from_before};

/// The windows of the tags.
#[derive(Default)]
pub(crate) struct TagsUi {
    pub manage: Option<TagsWin>,
    pub new: Option<TagNew>,
    pub question: Option<TagQuestion>,
    pub export: Option<TagExport>,
    pub ret: Option<TagReturn>,
}

/// Outils › Étiquettes du document… (« Gérer les étiquettes »).
#[derive(Default)]
pub(crate) struct TagsWin {
    pub doc_serial: u64,
    pub new_name: String,
    /// The tag being renamed and its new name.
    pub rename: Option<(String, String)>,
    /// The tag whose removal waits for its confirmation.
    pub confirm_remove: Option<String>,
    pub error: Option<String>,
}

/// Nouvelle étiquette… on lines.
pub(crate) struct TagNew {
    pub doc_serial: u64,
    pub lines: Vec<usize>,
    pub name: String,
    pub error: Option<String>,
}

/// The question of « En attente de réponse » (R-B24-02), facultative.
pub(crate) struct TagQuestion {
    pub doc_serial: u64,
    pub lines: Vec<usize>,
    pub text: String,
}

/// Dictionnaires › Exporter par étiquette… (R-B24-05).
#[derive(Default)]
pub(crate) struct TagExport {
    pub doc_serial: u64,
    pub chosen: BTreeSet<String>,
    pub format: PartFormat,
    /// « Un fichier par étiquette ».
    pub split: bool,
}

/// What a returned dictionary gives back and the plugin it belongs to
/// when it is another one, or why it cannot be read.
pub(crate) type ReturnRead = Result<(Vec<Returned>, Option<String>), String>;

/// Dictionnaires › Reprendre un dictionnaire partiel… (R-B24-06).
#[derive(Default)]
pub(crate) struct TagReturn {
    pub doc_serial: u64,
    pub path: String,
    /// The file read and what it gives back, or why it cannot be read.
    pub plan: Option<(PathBuf, ReturnRead)>,
}

impl XimodApp {
    // ---------------------------------------------------------- shared

    /// The shown name of a tag: the reserved one in the language of the
    /// interface (T-B24-05).
    pub(crate) fn tag_label(&self, name: &str) -> String {
        if name == PENDING {
            self.i18n.t("tag-pending")
        } else {
            name.to_string()
        }
    }

    fn tag_color32(hex: &str) -> egui::Color32 {
        let [r, g, b] = line_tags::rgb(hex).unwrap_or([0xcf, 0xe3, 0xf7]);
        egui::Color32::from_rgb(r, g, b)
    }

    /// What the Étiquettes column of the active document shows.
    pub(crate) fn tags_view(&self) -> super::grid::TagsView {
        let mut colors = std::collections::HashMap::new();
        colors.insert(
            PENDING.to_string(),
            Self::tag_color32(line_tags::PENDING_COLOR),
        );
        if let Some(d) = self.active_doc() {
            for t in &d.tm.meta.tags {
                colors.insert(
                    t.name.clone(),
                    Self::tag_color32(&line_tags::color_of(&d.tm.meta, &t.name)),
                );
            }
        }
        super::grid::TagsView {
            colors,
            pending: self.i18n.t("tag-pending"),
        }
    }

    /// The tags of the row menu: each declared tag and its state on the
    /// lines the menu acts on.
    pub(crate) fn tag_menu_items(&self) -> Vec<(String, Option<bool>)> {
        let Some(d) = self.active_doc() else {
            return Vec::new();
        };
        let lines = self.selection.targets();
        d.tm.meta
            .tags
            .iter()
            .map(|t| {
                (
                    t.name.clone(),
                    line_tags::state(&d.tm.entries, &lines, &t.name),
                )
            })
            .collect()
    }

    pub(crate) fn tag_pending_item(&self) -> (String, Option<bool>) {
        let state = self
            .active_doc()
            .map(|d| line_tags::state(&d.tm.entries, &self.selection.targets(), PENDING))
            .unwrap_or(Some(false));
        (self.i18n.t("tag-pending"), state)
    }

    /// The tags the lines have and the document does not declare (an
    /// undo, a returned dictionary, a pivot): declared, each its colour.
    pub(crate) fn sync_tags(&mut self, idx: usize) {
        if let Some(doc) = self.docs.get_mut(idx)
            && line_tags::sync_decls(&mut doc.tm.meta, &doc.tm.entries)
        {
            doc.undo.touch();
        }
        let known: Vec<String> = self
            .docs
            .get(self.active)
            .map(|d| d.tm.meta.tags.iter().map(|t| t.name.clone()).collect())
            .unwrap_or_default();
        self.filter_tags.retain_known(&known);
    }

    /// Pose (`on`) or take off the tag typed (declared if new, with
    /// `color` when given) on `lines` (R-B24-03): one undoable operation,
    /// its journal entry; the question of « En attente de réponse » after
    /// it is posed.
    pub(crate) fn tag_pose(&mut self, lines: &[usize], typed: &str, color: &str, on: bool) {
        self.close_edit_session();
        if lines.is_empty() {
            self.status = self.i18n.t("status-keys-no-selection");
            return;
        }
        let active = self.active;
        let Some(doc) = self.docs.get_mut(active) else {
            return;
        };
        let decls_before = Decls::of(&doc.tm.meta);
        let name = if typed == PENDING {
            PENDING.to_string()
        } else {
            match line_tags::find(&doc.tm.meta.tags, typed) {
                Some(d) => d.name.clone(),
                None => match line_tags::declare(&mut doc.tm.meta, typed, color) {
                    Ok(n) => n,
                    Err(e) => {
                        self.status = self.i18n.t(e.i18n_key());
                        return;
                    }
                },
            }
        };
        let before: Vec<(usize, EntryState)> = lines
            .iter()
            .filter_map(|&i| doc.tm.entries.get(i).map(|e| (i, EntryState::capture(e))))
            .collect();
        let changed = line_tags::set(&mut doc.tm.entries, lines, &name, on);
        let label = if name == PENDING {
            self.i18n.t("tag-pending")
        } else {
            name.clone()
        };
        let mut op = op_from_before(OpKind::Tags, &before, &mut doc.tm.entries)
            .with_decls(decls_before, Decls::of(&doc.tm.meta));
        op.label_arg = Some(label.clone());
        doc.undo.push(op);
        self.pinned_rows.extend(changed.iter().copied());
        if on && !changed.is_empty() && !self.config.show_tags {
            self.config.show_tags = true;
            let _ = self.config.save();
        }
        let n = crate::ui::export_dialog::fmt_count(&self.i18n, changed.len());
        let key = if on { "tag-posed" } else { "tag-taken-off" };
        let msg = self.i18n.t_args(key, &[("name", &label), ("n", &n)]);
        if !changed.is_empty() {
            let doc_name = self.journal_doc_name(active);
            self.journal_for(Level::Info, Kind::Edit, doc_name.as_deref(), &msg);
        }
        self.status = msg;
        if name == PENDING && on && !changed.is_empty() {
            let text = self
                .docs
                .get(active)
                .and_then(|d| changed.iter().find_map(|&i| d.tm.entries.get(i)))
                .map(|e| e.note.clone())
                .unwrap_or_default();
            self.tags_ui.question = Some(TagQuestion {
                doc_serial: self.docs[active].serial,
                lines: changed,
                text,
            });
        }
    }

    /// [`Self::tag_pose`] for a tag of the document.
    pub(crate) fn tag_set(&mut self, lines: &[usize], name: &str, on: bool) {
        self.tag_pose(lines, name, "", on);
    }

    /// Posed, or taken off when every line has it (the shortcut).
    pub(crate) fn tag_toggle(&mut self, lines: &[usize], name: &str) {
        let all = self
            .active_doc()
            .is_some_and(|d| line_tags::state(&d.tm.entries, lines, name) == Some(true));
        self.tag_set(lines, name, !all);
    }

    pub(crate) fn open_tag_new(&mut self, lines: Vec<usize>) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        if lines.is_empty() {
            self.status = self.i18n.t("status-keys-no-selection");
            return;
        }
        self.tags_ui.new = Some(TagNew {
            doc_serial: doc.serial,
            lines,
            name: String::new(),
            error: None,
        });
    }

    pub(crate) fn open_tags_window(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        self.tags_ui.manage = Some(TagsWin {
            doc_serial: doc.serial,
            ..Default::default()
        });
    }

    pub(crate) fn tag_windows(&mut self, ctx: &egui::Context) {
        self.tag_new_window(ctx);
        self.tag_question_window(ctx);
        self.tags_window(ctx);
        self.tag_export_window(ctx);
        self.tag_return_window(ctx);
    }

    /// The tags of the other open documents, not declared in `idx`
    /// (R-B24-01): offered by Nouvelle étiquette….
    fn tags_elsewhere(&self, idx: usize) -> Vec<crate::tm::TagDecl> {
        let Some(doc) = self.docs.get(idx) else {
            return Vec::new();
        };
        let others: Vec<&crate::tm::TmMeta> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, d)| &d.tm.meta)
            .collect();
        line_tags::proposed(&doc.tm.meta, &others)
            .into_iter()
            .filter(|t| line_tags::find(&doc.tm.meta.tags, &t.name).is_none())
            .collect()
    }

    // ------------------------------------------------ Nouvelle étiquette

    fn tag_new_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.tags_ui.new.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == dlg.doc_serial) else {
            return;
        };
        if idx != self.active {
            return;
        }
        let elsewhere = self.tags_elsewhere(idx);
        let t = |k: &str| self.i18n.t(k);
        let n = crate::ui::export_dialog::fmt_count(&self.i18n, dlg.lines.len());
        let title = t("tag-new-title");
        let intro = self.i18n.t_arg("tag-new-intro", "n", &n);
        let (hint, others_l, ok_l, cancel_l) = (
            t("tag-new-hint"),
            t("tag-new-others"),
            t("btn-ok"),
            t("btn-cancel"),
        );
        let mut decided: Option<Option<(String, String)>> = None;
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(rtl::v(ui, &intro));
                let r = ui.add(
                    egui::TextEdit::singleline(&mut dlg.name)
                        .hint_text(rtl::t(&hint))
                        .desired_width(400.0),
                );
                if ui.memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                if !elsewhere.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(rtl::v(ui, &others_l)).weak());
                    ui.horizontal_wrapped(|ui| {
                        for d in &elsewhere {
                            let c = Self::tag_color32(&d.color);
                            if super::grid::tag_pill(ui, &d.name, c).clicked() {
                                decided = Some(Some((d.name.clone(), d.color.clone())));
                            }
                        }
                    });
                }
                if let Some(e) = &dlg.error {
                    ui.colored_label(ui.visuals().error_fg_color, rtl::v(ui, e));
                }
                ui.add_space(6.0);
                let (enter, esc) = ui.input_mut(|i| {
                    (
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                });
                ui.horizontal(|ui| {
                    if ui.button(rtl::t(&ok_l)).clicked() || enter {
                        decided = Some(Some((dlg.name.clone(), String::new())));
                    }
                    if ui.button(rtl::t(&cancel_l)).clicked() || esc {
                        decided = Some(None);
                    }
                });
            });
        match decided {
            Some(Some((name, color))) => {
                let doc = &self.docs[idx];
                let known = line_tags::find(&doc.tm.meta.tags, &name).is_some();
                match line_tags::check_name(&doc.tm.meta.tags, &name, None) {
                    Err(e) if !(known && e == line_tags::NameError::Taken) => {
                        dlg.error = Some(self.i18n.t(e.i18n_key()));
                        self.tags_ui.new = Some(dlg);
                    }
                    _ => {
                        let lines = dlg.lines.clone();
                        self.tag_pose(&lines, name.trim(), &color, true);
                    }
                }
            }
            Some(None) => {}
            None => self.tags_ui.new = Some(dlg),
        }
    }

    // -------------------------------------- the question of the reserved

    fn tag_question_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.tags_ui.question.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == dlg.doc_serial) else {
            return;
        };
        let t = |k: &str| self.i18n.t(k);
        let (title, intro, ok_l, skip_l) = (
            t("tag-question-title"),
            t("tag-question-intro"),
            t("btn-ok"),
            t("tag-question-skip"),
        );
        let mut decided: Option<bool> = None;
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(egui::RichText::new(rtl::v(ui, &intro)).weak());
                let r = ui.add(
                    egui::TextEdit::multiline(&mut dlg.text)
                        .desired_rows(3)
                        .desired_width(440.0),
                );
                if ui.memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                ui.add_space(6.0);
                let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                ui.horizontal(|ui| {
                    if ui.button(rtl::t(&ok_l)).clicked() {
                        decided = Some(true);
                    }
                    if ui.button(rtl::t(&skip_l)).clicked() || esc {
                        decided = Some(false);
                    }
                });
            });
        match decided {
            Some(true) => self.tag_note(idx, &dlg.lines, dlg.text.trim()),
            Some(false) => {}
            None => self.tags_ui.question = Some(dlg),
        }
    }

    /// Write the note of `lines` (one undoable operation); the Commentaire
    /// column shows it first.
    pub(crate) fn tag_note(&mut self, idx: usize, lines: &[usize], text: &str) {
        self.close_edit_session();
        let Some(doc) = self.docs.get_mut(idx) else {
            return;
        };
        let before: Vec<(usize, EntryState)> = lines
            .iter()
            .filter_map(|&i| doc.tm.entries.get(i).map(|e| (i, EntryState::capture(e))))
            .collect();
        for &i in lines {
            if let Some(e) = doc.tm.entries.get_mut(i) {
                e.note = text.to_string();
            }
        }
        let op = op_from_before(OpKind::Note, &before, &mut doc.tm.entries);
        doc.undo.push(op);
        self.comment_cache.clear();
        self.comment_texts = None;
    }

    // ------------------------------------------- Étiquettes du document

    fn tags_window(&mut self, ctx: &egui::Context) {
        let Some(mut win) = self.tags_ui.manage.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == win.doc_serial) else {
            return;
        };
        let counts = line_tags::counts(&self.docs[idx].tm.entries);
        let mut rows: Vec<(String, [u8; 3], usize)> = self.docs[idx]
            .tm
            .meta
            .tags
            .iter()
            .map(|d| {
                (
                    d.name.clone(),
                    line_tags::rgb(&line_tags::color_of(&self.docs[idx].tm.meta, &d.name))
                        .unwrap_or([0xcf, 0xe3, 0xf7]),
                    counts.get(&d.name).copied().unwrap_or(0),
                )
            })
            .collect();
        let pending_n = counts.get(PENDING).copied().unwrap_or(0);
        let view: Vec<usize> = if idx == self.active {
            self.visible.clone()
        } else {
            Vec::new()
        };
        let fmt = |n: usize| crate::ui::export_dialog::fmt_count(&self.i18n, n);
        let t = |k: &str| self.i18n.t(k);
        let title = self
            .i18n
            .t_arg("tags-title", "doc", &self.docs[idx].file_name());
        let intro = t("tags-intro");
        let heads = [t("ctx-tags"), t("tags-col-color"), t("variants-col-lines")];
        let pose_l = self.i18n.t_arg("tags-pose-view", "n", &fmt(view.len()));
        let (take_l, rename_l, remove_l) = (
            t("tags-take-off-view"),
            t("variants-rename"),
            t("variants-remove"),
        );
        let (add_l, ok_l, cancel_l, close_l) = (
            t("variants-add"),
            t("btn-ok"),
            t("btn-cancel"),
            t("btn-close"),
        );
        let (show_l, hint_l) = (t("tags-show-column"), t("tag-new-hint"));
        let pending_l = t("tag-pending");
        let pending_tip = t("tag-pending-tip");
        let mut show = self.config.show_tags;
        let mut add = false;
        let mut do_rename: Option<(String, String)> = None;
        let mut ask_remove: Option<String> = None;
        let mut do_remove: Option<String> = None;
        let mut on_view: Option<(String, bool)> = None;
        let mut recolor: Option<(String, [u8; 3])> = None;
        let mut close = false;
        let confirm_text = win.confirm_remove.as_ref().map(|n| {
            let lines = rows.iter().find(|r| &r.0 == n).map(|r| r.2).unwrap_or(0);
            self.i18n
                .t_args("tags-remove-confirm", &[("name", n), ("n", &fmt(lines))])
        });
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(680.0);
                ui.label(egui::RichText::new(rtl::v(ui, &intro)).weak());
                ui.add_space(6.0);
                egui::Grid::new("ximod-tags")
                    .num_columns(4)
                    .striped(true)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for h in &heads {
                            ui.label(egui::RichText::new(rtl::v(ui, h)).strong());
                        }
                        ui.label("");
                        ui.end_row();
                        for (name, rgb, n) in rows.iter_mut() {
                            match &mut win.rename {
                                Some((old, new)) if old == name => {
                                    let r = ui
                                        .add(egui::TextEdit::singleline(new).desired_width(160.0));
                                    if r.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        do_rename = Some((old.clone(), new.clone()));
                                    }
                                }
                                _ => {
                                    let c = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                    super::grid::tag_pill(ui, name, c);
                                }
                            }
                            if egui::color_picker::color_edit_button_srgb(ui, rgb).changed() {
                                recolor = Some((name.clone(), *rgb));
                            }
                            ui.label(rtl::v(ui, fmt(*n)));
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
                                if ui
                                    .add_enabled(
                                        !view.is_empty(),
                                        egui::Button::new(rtl::t(&pose_l)).small(),
                                    )
                                    .clicked()
                                {
                                    on_view = Some((name.clone(), true));
                                }
                                if ui
                                    .add_enabled(*n > 0, egui::Button::new(rtl::t(&take_l)).small())
                                    .clicked()
                                {
                                    on_view = Some((name.clone(), false));
                                }
                            });
                            ui.end_row();
                        }
                        // The reserved tag: always there, neither renamed
                        // nor removed (R-B24-02).
                        let c = Self::tag_color32(line_tags::PENDING_COLOR);
                        super::grid::tag_pill(ui, &pending_l, c)
                            .on_hover_text(rtl::tip(&pending_tip));
                        ui.label("");
                        ui.label(rtl::v(ui, fmt(pending_n)));
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !view.is_empty(),
                                    egui::Button::new(rtl::t(&pose_l)).small(),
                                )
                                .clicked()
                            {
                                on_view = Some((PENDING.to_string(), true));
                            }
                            if ui
                                .add_enabled(
                                    pending_n > 0,
                                    egui::Button::new(rtl::t(&take_l)).small(),
                                )
                                .clicked()
                            {
                                on_view = Some((PENDING.to_string(), false));
                            }
                        });
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut win.new_name)
                            .hint_text(rtl::t(&hint_l))
                            .desired_width(240.0),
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
                ui.add_space(6.0);
                if ui.button(rtl::t(&close_l)).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    close = true;
                }
            });
        if show != self.config.show_tags {
            self.config.show_tags = show;
            let _ = self.config.save();
        }
        if let Some((name, rgb)) = recolor {
            line_tags::set_color(&mut self.docs[idx].tm.meta, &name, &line_tags::hex(rgb));
            self.docs[idx].undo.touch();
        }
        if add {
            let name = win.new_name.trim().to_string();
            let doc = &mut self.docs[idx];
            let before = Decls::of(&doc.tm.meta);
            match line_tags::declare(&mut doc.tm.meta, &name, "") {
                Ok(name) => {
                    let op = crate::undo::Op::new(OpKind::TagDecls, Some(name.clone()), Vec::new())
                        .with_decls(before, Decls::of(&doc.tm.meta));
                    doc.undo.push(op);
                    win.new_name.clear();
                    win.error = None;
                    let msg = self.i18n.t_arg("tag-declared", "name", &name);
                    let doc_name = self.journal_doc_name(idx);
                    self.journal_for(Level::Info, Kind::Edit, doc_name.as_deref(), &msg);
                }
                Err(e) => win.error = Some(self.i18n.t(e.i18n_key())),
            }
        }
        if let Some((old, new)) = do_rename {
            self.close_edit_session();
            let doc = &mut self.docs[idx];
            let decls = Decls::of(&doc.tm.meta);
            let before: Vec<(usize, EntryState)> = doc
                .tm
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| line_tags::has(e, &old))
                .map(|(i, e)| (i, EntryState::capture(e)))
                .collect();
            match line_tags::rename(&mut doc.tm.meta, &mut doc.tm.entries, &old, &new) {
                Ok(_) => {
                    let new = new.trim().to_string();
                    let mut op = op_from_before(OpKind::TagDecls, &before, &mut doc.tm.entries)
                        .with_decls(decls, Decls::of(&doc.tm.meta));
                    op.label_arg = Some(new.clone());
                    doc.undo.push(op);
                    win.rename = None;
                    win.error = None;
                    // The filter follows the name.
                    let st = self.filter_tags.get(&old);
                    self.filter_tags.set(&old, line_tags::Tri::Any);
                    self.filter_tags.set(&new, st);
                    let msg = self
                        .i18n
                        .t_args("tag-renamed", &[("old", &old), ("name", &new)]);
                    let doc_name = self.journal_doc_name(idx);
                    self.journal_for(Level::Info, Kind::Edit, doc_name.as_deref(), &msg);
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
            let decls = Decls::of(&doc.tm.meta);
            let before: Vec<(usize, EntryState)> = doc
                .tm
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| line_tags::has(e, &name))
                .map(|(i, e)| (i, EntryState::capture(e)))
                .collect();
            line_tags::remove(&mut doc.tm.meta, &mut doc.tm.entries, &name);
            let mut op = op_from_before(OpKind::TagDecls, &before, &mut doc.tm.entries)
                .with_decls(decls, Decls::of(&doc.tm.meta));
            op.label_arg = Some(name.clone());
            doc.undo.push(op);
            win.confirm_remove = None;
            self.filter_tags.set(&name, line_tags::Tri::Any);
            let msg = self.i18n.t_arg("tag-removed", "name", &name);
            let doc_name = self.journal_doc_name(idx);
            self.journal_for(Level::Info, Kind::Edit, doc_name.as_deref(), &msg);
        }
        if let Some((name, on)) = on_view {
            if on {
                self.tag_set(&view, &name, true);
            } else {
                // « Retirer de la vue »: the lines of the view that have it.
                self.tag_set(&view, &name, false);
            }
        }
        if !close {
            self.tags_ui.manage = Some(win);
        }
    }

    // --------------------------------------------- Exporter par étiquette

    pub(crate) fn open_tag_export(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        let serial = doc.serial;
        let keep = self
            .tags_ui
            .export
            .take()
            .filter(|d| d.doc_serial == serial);
        self.tags_ui.export = Some(keep.unwrap_or(TagExport {
            doc_serial: serial,
            ..Default::default()
        }));
    }

    fn tag_export_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.tags_ui.export.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == dlg.doc_serial) else {
            return;
        };
        let doc = &self.docs[idx];
        let counts = line_tags::counts(&doc.tm.entries);
        let mut names: Vec<String> = doc.tm.meta.tags.iter().map(|t| t.name.clone()).collect();
        names.push(PENDING.to_string());
        let chosen: Vec<String> = dlg.chosen.iter().cloned().collect();
        let lines = line_tags::lines_with(&doc.tm.entries, &chosen);
        let fmt = |n: usize| crate::ui::export_dialog::fmt_count(&self.i18n, n);
        let t = |k: &str| self.i18n.t(k);
        let title = t("tag-export-title");
        let (intro, fmt_l, split_l, note_l) = (
            t("tag-export-intro"),
            t("tag-export-format"),
            t("tag-export-split"),
            t("tag-export-note"),
        );
        let preview = if dlg.split {
            self.i18n.t_args(
                "tag-export-preview-split",
                &[
                    ("files", &fmt(chosen.len())),
                    (
                        "list",
                        &self.i18n.list(
                            &chosen
                                .iter()
                                .map(|n| {
                                    format!(
                                        "{} ({})",
                                        self.tag_label(n),
                                        fmt(counts.get(n).copied().unwrap_or(0))
                                    )
                                })
                                .collect::<Vec<_>>(),
                        ),
                    ),
                ],
            )
        } else {
            self.i18n
                .t_arg("tag-export-preview", "n", &fmt(lines.len()))
        };
        let formats: Vec<(PartFormat, String)> = PartFormat::ALL
            .iter()
            .map(|f| (*f, self.i18n.t(&format!("tag-format-{}", f.ext()))))
            .collect();
        let labels: Vec<(String, String, usize)> = names
            .iter()
            .map(|n| {
                (
                    n.clone(),
                    self.tag_label(n),
                    counts.get(n).copied().unwrap_or(0),
                )
            })
            .collect();
        let (export_l, cancel_l) = (t("btn-export"), t("btn-cancel"));
        let can = !chosen.is_empty() && !lines.is_empty();
        let mut decided: Option<bool> = None;
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(egui::RichText::new(rtl::v(ui, &intro)).weak());
                ui.add_space(4.0);
                for (name, label, n) in &labels {
                    let mut on = dlg.chosen.contains(name);
                    if ui
                        .add_enabled(
                            *n > 0,
                            egui::Checkbox::new(&mut on, rtl::t(format!("{label} ({})", fmt(*n)))),
                        )
                        .changed()
                    {
                        if on {
                            dlg.chosen.insert(name.clone());
                        } else {
                            dlg.chosen.remove(name);
                        }
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(rtl::v(ui, &fmt_l));
                    let cur = formats
                        .iter()
                        .find(|(f, _)| *f == dlg.format)
                        .map(|(_, l)| l.clone())
                        .unwrap_or_default();
                    egui::ComboBox::from_id_salt("ximod-tag-export-format")
                        .selected_text(rtl::t(cur))
                        .show_ui(ui, |ui| {
                            for (f, l) in &formats {
                                ui.selectable_value(&mut dlg.format, *f, rtl::t(l));
                            }
                        });
                });
                ui.checkbox(&mut dlg.split, rtl::t(&split_l));
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(rtl::v(ui, &preview));
                    ui.label(egui::RichText::new(rtl::v(ui, &note_l)).weak().small());
                });
                ui.add_space(6.0);
                let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can,
                            egui::Button::new(egui::RichText::new(rtl::t(&export_l)).strong()),
                        )
                        .clicked()
                    {
                        decided = Some(true);
                    }
                    if ui.button(rtl::t(&cancel_l)).clicked() || esc {
                        decided = Some(false);
                    }
                });
            });
        match decided {
            Some(true) => {
                if !self.tag_export_write(idx, &dlg) {
                    self.tags_ui.export = Some(dlg);
                }
            }
            Some(false) => {}
            None => self.tags_ui.export = Some(dlg),
        }
    }

    /// Write the export by tag; whether it was written (or given up).
    fn tag_export_write(&mut self, idx: usize, dlg: &TagExport) -> bool {
        let doc = &self.docs[idx];
        let stem = doc
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mod")
            .to_string();
        let ext = dlg.format.ext();
        let chosen: Vec<String> = dlg.chosen.iter().cloned().collect();
        let dir0 = self
            .last_save_dir
            .clone()
            .or_else(|| doc.path.parent().map(|p| p.to_path_buf()));
        // (file, lines) of each file written.
        let plan: Vec<(PathBuf, Vec<usize>)> = if dlg.split {
            let mut d = rfd::FileDialog::new();
            if let Some(dir) = &dir0 {
                d = d.set_directory(dir);
            }
            let Some(dir) = d.pick_folder() else {
                return false;
            };
            chosen
                .iter()
                .map(|n| {
                    let file = format!("{stem}_{}.{ext}", line_tags::file_part(&self.tag_label(n)));
                    (
                        dir.join(file),
                        line_tags::lines_with(&doc.tm.entries, std::slice::from_ref(n)),
                    )
                })
                .filter(|(_, l)| !l.is_empty())
                .collect()
        } else {
            let part: Vec<String> = chosen
                .iter()
                .map(|n| line_tags::file_part(&self.tag_label(n)))
                .collect();
            let mut d = rfd::FileDialog::new()
                .set_file_name(format!("{stem}_{}.{ext}", part.join("_")))
                .add_filter(self.i18n.t(&format!("tag-format-{ext}")), &[ext]);
            if let Some(dir) = &dir0 {
                d = d.set_directory(dir);
            }
            let Some(path) = d.save_file() else {
                return false;
            };
            vec![(path, line_tags::lines_with(&doc.tm.entries, &chosen))]
        };
        let lang = doc.settings.target.clone();
        let ident = doc.ident.clone();
        let mut total = 0;
        let mut files = Vec::new();
        for (path, lines) in &plan {
            match line_tags::write_part(&doc.tm, lines, dlg.format, path, &lang, ident.as_ref()) {
                Ok(n) => {
                    total += n;
                    files.push(
                        path.file_name()
                            .map(|f| f.to_string_lossy().to_string())
                            .unwrap_or_default(),
                    );
                }
                Err(e) => {
                    self.notify_err(self.i18n.t_args(
                        "err-write-path",
                        &[("path", &path.display().to_string()), ("error", &e)],
                    ));
                    return true;
                }
            }
        }
        if let Some(dir) = plan.first().and_then(|(p, _)| p.parent()) {
            self.last_save_dir = Some(dir.to_path_buf());
        }
        let msg = self.i18n.t_args(
            "tag-export-done",
            &[
                ("n", &crate::ui::export_dialog::fmt_count(&self.i18n, total)),
                ("list", &self.i18n.list(&files)),
            ],
        );
        let doc_name = self.journal_doc_name(idx);
        self.journal_for(Level::Info, Kind::Export, doc_name.as_deref(), &msg);
        self.notify_ok(msg);
        true
    }

    // ------------------------------------ Reprendre un dictionnaire partiel

    pub(crate) fn open_tag_return(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.status = self.i18n.t("status-no-doc");
            return;
        };
        self.tags_ui.ret = Some(TagReturn {
            doc_serial: doc.serial,
            ..Default::default()
        });
    }

    fn tag_return_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.tags_ui.ret.take() else {
            return;
        };
        let Some(idx) = self.docs.iter().position(|d| d.serial == dlg.doc_serial) else {
            return;
        };
        let path = PathBuf::from(dlg.path.trim());
        let path_ok = !dlg.path.trim().is_empty() && path.is_file();
        if path_ok && dlg.plan.as_ref().is_none_or(|(p, _)| p != &path) {
            let doc = &self.docs[idx];
            let read = match crate::basedb::BaseDb::from_file(&path) {
                Some(db) => {
                    let plan = line_tags::returned(&doc.tm.entries, &db);
                    // Another mod's file: said, not refused.
                    let other = crate::basedb::peek_ident(&path)
                        .map(|i| i.plugin)
                        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case(&doc.file_name()));
                    Ok((plan, other))
                }
                None => Err(self.i18n.t("tag-return-unreadable")),
            };
            dlg.plan = Some((path.clone(), read));
        }
        if !path_ok {
            dlg.plan = None;
        }
        let fmt = |n: usize| crate::ui::export_dialog::fmt_count(&self.i18n, n);
        let t = |k: &str| self.i18n.t(k);
        let (title, intro, file_l, browse_l) = (
            t("tag-return-title"),
            t("tag-return-intro"),
            t("review-file"),
            t("settings-browse"),
        );
        let preview: Option<Result<(String, Option<String>), String>> =
            dlg.plan.as_ref().map(|(_, r)| match r {
                Ok((p, other)) => Ok((
                    self.i18n.t_arg("tag-return-preview", "n", &fmt(p.len())),
                    other
                        .as_ref()
                        .map(|o| self.i18n.t_arg("tag-return-other", "plugin", o)),
                )),
                Err(e) => Err(e.clone()),
            });
        let can = matches!(&dlg.plan, Some((_, Ok((p, _)))) if !p.is_empty());
        let (ok_l, cancel_l) = (t("tag-return-btn"), t("btn-cancel"));
        let mut browse = false;
        let mut decided: Option<bool> = None;
        egui::Window::new(rtl::t(title))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(600.0);
                ui.label(egui::RichText::new(rtl::v(ui, &intro)).weak());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(rtl::v(ui, &file_l));
                    ui.add(egui::TextEdit::singleline(&mut dlg.path).desired_width(420.0));
                    if ui.button(rtl::t(&browse_l)).clicked() {
                        browse = true;
                    }
                });
                ui.add_space(4.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match &preview {
                        Some(Ok((a, other))) => {
                            ui.label(rtl::v(ui, a));
                            if let Some(o) = other {
                                ui.colored_label(ui.visuals().warn_fg_color, rtl::v(ui, o));
                            }
                        }
                        Some(Err(e)) => {
                            ui.colored_label(ui.visuals().error_fg_color, rtl::v(ui, e));
                        }
                        None => {
                            ui.label(egui::RichText::new("—").weak());
                        }
                    }
                });
                ui.add_space(6.0);
                let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can,
                            egui::Button::new(egui::RichText::new(rtl::t(&ok_l)).strong()),
                        )
                        .clicked()
                    {
                        decided = Some(true);
                    }
                    if ui.button(rtl::t(&cancel_l)).clicked() || esc {
                        decided = Some(false);
                    }
                });
            });
        if browse {
            let mut d =
                rfd::FileDialog::new().add_filter(self.i18n.t("tag-format-ximdb"), &["ximdb"]);
            if let Some(dir) = path
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| p.to_path_buf())
                .or_else(|| self.last_save_dir.clone())
            {
                d = d.set_directory(dir);
            }
            if let Some(p) = d.pick_file() {
                dlg.path = p.display().to_string();
            }
        }
        match decided {
            Some(true) => {
                if let Some((p, Ok((plan, _)))) = dlg.plan.take() {
                    self.tag_return_commit(idx, &p, &plan);
                }
            }
            Some(false) => {}
            None => self.tags_ui.ret = Some(dlg),
        }
    }

    /// Give the lines what the returned dictionary has (R-B24-06): one
    /// undoable operation, its journal entry; the tags it brings declared,
    /// with the colours of its header.
    pub(crate) fn tag_return_commit(
        &mut self,
        idx: usize,
        path: &std::path::Path,
        plan: &[Returned],
    ) {
        self.close_edit_session();
        let Some(doc) = self.docs.get_mut(idx) else {
            return;
        };
        let decls = Decls::of(&doc.tm.meta);
        let before: Vec<(usize, EntryState)> = plan
            .iter()
            .filter_map(|r| {
                doc.tm
                    .entries
                    .get(r.idx)
                    .map(|e| (r.idx, EntryState::capture(e)))
            })
            .collect();
        let changed = line_tags::commit_returned(&mut doc.tm.entries, plan);
        // The tags of the file's header first (their colours), then those
        // of the lines.
        if let Some(tags) = crate::basedb::peek_extra(path).tags {
            for d in tags {
                if line_tags::find(&doc.tm.meta.tags, &d.name).is_none()
                    && doc.tm.entries.iter().any(|e| line_tags::has(e, &d.name))
                {
                    doc.tm.meta.tags.push(d);
                }
            }
        }
        line_tags::sync_decls(&mut doc.tm.meta, &doc.tm.entries);
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut op = op_from_before(OpKind::ApplyBase, &before, &mut doc.tm.entries)
            .with_decls(decls, Decls::of(&doc.tm.meta));
        op.label_arg = Some(file.clone());
        doc.undo.push(op);
        self.pinned_rows.extend(changed.iter().copied());
        self.comment_cache.clear();
        self.comment_texts = None;
        let msg = self.i18n.t_args(
            "tag-return-done",
            &[
                (
                    "n",
                    &crate::ui::export_dialog::fmt_count(&self.i18n, changed.len()),
                ),
                ("file", &file),
            ],
        );
        let doc_name = self.journal_doc_name(idx);
        self.journal_for(Level::Info, Kind::Apply, doc_name.as_deref(), &msg);
        self.notify_ok(msg);
    }
}

impl XimodApp {
    /// Whether the filter bar shows « Étiquettes » (R-B24-04): the document
    /// declares a tag, a line has one, or the filter is on.
    pub(crate) fn tag_filter_shown(&self) -> bool {
        self.filter_tags.is_active()
            || self.active_doc().is_some_and(|d| {
                !d.tm.meta.tags.is_empty() || d.tm.entries.iter().any(|e| !e.tags.is_empty())
            })
    }

    /// The text of the « Étiquettes » button: its title, then « + à relire
    /// − lot 2 » when the filter is on.
    fn tag_filter_text(&self) -> String {
        let title = self.i18n.t("filter-tags");
        if !self.filter_tags.is_active() {
            return self.i18n.colon(&title, &self.i18n.t("filter-tags-any"));
        }
        let label = |n: &str| {
            if n == line_tags::UNTAGGED {
                self.i18n.t("filter-tags-none")
            } else {
                self.tag_label(n)
            }
        };
        let mut parts: Vec<String> = Vec::new();
        for n in self.filter_tags.included() {
            parts.push(format!("+ {}", label(n)));
        }
        for n in self.filter_tags.excluded() {
            parts.push(format!("− {}", label(n)));
        }
        let mut text = parts.join("  ");
        if self.filter_tags.all && self.filter_tags.included().len() > 1 {
            text = self.i18n.dash(&text, &self.i18n.t("filter-tags-all"));
        }
        self.i18n.colon(&title, &text)
    }

    /// The « Étiquettes » button of the filter bar and its pop-up: each tag
    /// at three states (included, excluded, indifferent), « Sans
    /// étiquette », « au moins une » / « toutes » (figure B.5, 3).
    pub(crate) fn tag_filter_ui(&mut self, ui: &mut egui::Ui) {
        let mut rows: Vec<(String, String, egui::Color32)> = Vec::new();
        if let Some(d) = self.active_doc() {
            for t in &d.tm.meta.tags {
                rows.push((
                    t.name.clone(),
                    t.name.clone(),
                    Self::tag_color32(&line_tags::color_of(&d.tm.meta, &t.name)),
                ));
            }
        }
        rows.push((
            PENDING.to_string(),
            self.i18n.t("tag-pending"),
            Self::tag_color32(line_tags::PENDING_COLOR),
        ));
        rows.push((
            line_tags::UNTAGGED.to_string(),
            self.i18n.t("filter-tags-none"),
            egui::Color32::TRANSPARENT,
        ));
        let text = self.tag_filter_text();
        let (any_l, all_l, legend, reset_l) = (
            self.i18n.t("filter-tags-any-one"),
            self.i18n.t("filter-tags-all"),
            self.i18n.t("filter-tags-legend"),
            self.i18n.t("filter-reset"),
        );
        let title = self.i18n.t("filter-tags-title");
        let mut f = self.filter_tags.clone();
        let resp = ui.selectable_label(f.is_active(), rtl::t(&text));
        egui::Popup::menu(&resp)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label(egui::RichText::new(rtl::v(ui, &title)).strong());
                for (name, label, color) in &rows {
                    ui.horizontal(|ui| {
                        let st = f.get(name);
                        let (glyph, c) = match st {
                            line_tags::Tri::Include => ("+", egui::Color32::from_rgb(40, 140, 60)),
                            line_tags::Tri::Exclude => ("−", egui::Color32::from_rgb(190, 50, 50)),
                            line_tags::Tri::Any => ("·", ui.visuals().weak_text_color()),
                        };
                        let b =
                            egui::Button::new(egui::RichText::new(rtl::t(glyph)).strong().color(c))
                                .frame(true)
                                .min_size(egui::vec2(24.0, 20.0));
                        if ui.add(b).clicked() {
                            f.set(name, st.next());
                        }
                        if *color == egui::Color32::TRANSPARENT {
                            if ui
                                .add(
                                    egui::Label::new(rtl::v(ui, label)).sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                f.set(name, f.get(name).next());
                            }
                        } else if super::grid::tag_pill(ui, label, *color).clicked() {
                            f.set(name, f.get(name).next());
                        }
                    });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.radio_value(&mut f.all, false, rtl::t(&any_l));
                    ui.radio_value(&mut f.all, true, rtl::t(&all_l));
                });
                ui.label(egui::RichText::new(rtl::v(ui, &legend)).weak().small());
                if ui.button(rtl::t(&reset_l)).clicked() {
                    f = line_tags::TagFilter::default();
                }
            });
        self.filter_tags = f;
    }
}

impl XimodApp {
    /// The tags of line `line` in the edit window (R-B24-03): pills with ×,
    /// a field to pose a tag (a new name is declared), « En attente de
    /// réponse » and its question.
    pub(crate) fn edit_window_tags(&mut self, ui: &mut egui::Ui, doc_idx: usize, line: usize) {
        let Some(doc) = self.docs.get(doc_idx) else {
            return;
        };
        let Some(e) = doc.tm.entries.get(line) else {
            return;
        };
        if !self.config.show_tags && e.tags.is_empty() && e.note.is_empty() {
            return;
        }
        let tags: Vec<(String, String, egui::Color32)> = e
            .tags
            .iter()
            .map(|t| {
                (
                    t.clone(),
                    self.tag_label(t),
                    Self::tag_color32(&line_tags::color_of(&doc.tm.meta, t)),
                )
            })
            .collect();
        let note = e.note.clone();
        let has_pending = line_tags::has(e, PENDING);
        let known: Vec<String> = doc
            .tm
            .meta
            .tags
            .iter()
            .filter(|t| !line_tags::has(e, &t.name))
            .map(|t| t.name.clone())
            .collect();
        let t = |k: &str| self.i18n.t(k);
        let (title, hint, add_l, pending_l, remove_tip, question_l, edit_l) = (
            t("col-tags"),
            t("tag-new-hint"),
            t("variants-add"),
            t("tag-pending"),
            t("tag-remove-tip"),
            t("tag-question"),
            t("tag-question-edit"),
        );
        let mut take_off: Option<String> = None;
        let mut pose: Option<String> = None;
        let mut ask = false;
        ui.label(egui::RichText::new(rtl::v(ui, &title)).strong());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (name, label, color) in &tags {
                super::grid::tag_pill(ui, label, *color);
                if ui
                    .small_button(crate::icons::X)
                    .on_hover_text(rtl::tip(&remove_tip))
                    .clicked()
                {
                    take_off = Some(name.clone());
                }
                ui.add_space(6.0);
            }
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.tags_ui_edit_add)
                    .hint_text(rtl::t(&hint))
                    .desired_width(160.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.small_button(rtl::t(&add_l)).clicked() || enter)
                && !self.tags_ui_edit_add.trim().is_empty()
            {
                pose = Some(self.tags_ui_edit_add.trim().to_string());
            }
            if !known.is_empty() {
                ui.menu_button("▾", |ui| {
                    for k in &known {
                        if ui.button(rtl::t(k)).clicked() {
                            pose = Some(k.clone());
                            ui.close();
                        }
                    }
                });
            }
            if !has_pending && ui.small_button(rtl::t(format!("+ {pending_l}"))).clicked() {
                pose = Some(PENDING.to_string());
            }
        });
        if has_pending || !note.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(rtl::v(ui, &question_l)).weak());
                if note.is_empty() {
                    ui.label(egui::RichText::new("—").weak());
                } else {
                    ui.label(rtl::v(ui, &note));
                }
                if ui.small_button(rtl::t(&edit_l)).clicked() {
                    ask = true;
                }
            });
        }
        if let Some(name) = take_off {
            self.tag_set(&[line], &name, false);
        }
        if let Some(name) = pose {
            self.tags_ui_edit_add.clear();
            self.tag_pose(&[line], &name, "", true);
        }
        if ask {
            self.tags_ui.question = Some(TagQuestion {
                doc_serial: self.docs[doc_idx].serial,
                lines: vec![line],
                text: note,
            });
        }
    }
}
