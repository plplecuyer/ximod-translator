//! The Perso column in the application (B-26, D-127): the commands of the
//! row menu and of Outils › Transformer (Utiliser / Annuler la colonne
//! Perso, Copier la traduction dans Perso, Effacer Perso) as undoable
//! operations with their journal entry, and the edit session of a Perso
//! cell.

use super::XimodApp;
use crate::journal::{Kind, Level};
use crate::undo::{EntryState, OpKind, op_from_before};

/// The commands of the Perso sub-menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PersoCmd {
    Use,
    Cancel,
    FromTrans,
    Clear,
}

impl XimodApp {
    /// A Perso command on `lines` (R-B26-02, R-B26-03): one operation, its
    /// count in the status line and, for Utiliser / Annuler, in the journal.
    pub(crate) fn perso_command(&mut self, cmd: PersoCmd, lines: &[usize]) {
        self.close_edit_session();
        let active = self.active;
        let Some(doc) = self.docs.get_mut(active) else {
            return;
        };
        let before: Vec<(usize, EntryState)> = lines
            .iter()
            .filter_map(|&i| doc.tm.entries.get(i).map(|e| (i, EntryState::capture(e))))
            .collect();
        let entries = &mut doc.tm.entries;
        let (kind, changed) = match cmd {
            PersoCmd::Use => (OpKind::PersoUse, crate::perso::use_on(entries, lines)),
            PersoCmd::Cancel => (OpKind::PersoCancel, crate::perso::cancel(entries, lines)),
            PersoCmd::FromTrans => (OpKind::Perso, crate::perso::from_trans(entries, lines)),
            PersoCmd::Clear => (OpKind::Perso, crate::perso::clear(entries, lines)),
        };
        let op = op_from_before(kind, &before, &mut doc.tm.entries);
        if !op.changes.is_empty() {
            doc.undo.push(op);
            self.pinned_rows.extend(changed.iter().copied());
        }
        // The column shows what was done.
        if !changed.is_empty() && !self.config.show_perso {
            self.config.show_perso = true;
            let _ = self.config.save();
        }
        let n = crate::ui::export_dialog::fmt_count(&self.i18n, changed.len());
        let msg = match cmd {
            PersoCmd::Use => self.i18n.t_arg("perso-used", "n", &n),
            PersoCmd::Cancel => self.i18n.t_arg("perso-cancelled", "n", &n),
            PersoCmd::FromTrans => self.i18n.t_arg("perso-copied", "n", &n),
            PersoCmd::Clear => self.i18n.t_arg("perso-cleared", "n", &n),
        };
        if matches!(cmd, PersoCmd::Use | PersoCmd::Cancel) && !changed.is_empty() {
            let doc_name = self.journal_doc_name(active);
            self.journal_for(Level::Info, Kind::Transform, doc_name.as_deref(), &msg);
        }
        self.status = msg;
    }

    /// Open a Perso edit session on line `idx` (the cell of the column or
    /// the field of the edit window): one « Perso » operation when it
    /// closes.
    pub(crate) fn open_perso_session(&mut self, idx: usize) {
        self.close_edit_session();
        let active = self.active;
        if let Some(e) = self.docs.get(active).and_then(|d| d.tm.entries.get(idx)) {
            self.edit_session = Some(super::EditSession {
                doc: active,
                before: vec![(idx, EntryState::capture(e))],
                review: false,
                perso: true,
                variant: None,
            });
        }
    }
}
