//! The Perso column (B-26, D-127): a personal variant of the translation,
//! beside the shared one. The translation never moves: a line « uses »
//! its Perso when it is marked so and the Perso is not empty, and only the
//! outputs of the game then take it. Pure library; the interface makes the
//! commands undoable operations.

use crate::status::{self, Status};
use crate::tm::TmEntry;

/// Whether the line gives its Perso to the game (R-B26-01).
pub fn uses(e: &TmEntry) -> bool {
    e.perso_on && !e.perso.is_empty()
}

/// The text the game receives for the line (R-B26-01): its Perso when it
/// uses it, its translation otherwise.
pub fn effective(e: &TmEntry) -> &str {
    if uses(e) { &e.perso } else { &e.trans }
}

/// Whether a line can take part in a Perso command: shown in game and not
/// deliberately ignored (as the other commands of the row menu, R-M01-08).
fn workable(e: &TmEntry) -> bool {
    !e.unused && status::derive(e) != Status::Ignored
}

/// « Utiliser la colonne Perso » (R-B26-02): every line of `lines` whose
/// Perso is not empty is marked used. Returns the lines changed.
pub fn use_on(entries: &mut [TmEntry], lines: &[usize]) -> Vec<usize> {
    let mut changed = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && workable(e)
            && !e.perso.is_empty()
            && !e.perso_on
        {
            e.perso_on = true;
            changed.push(i);
        }
    }
    changed
}

/// « Annuler la colonne Perso » (R-B26-02): the mark is taken off; the
/// texts stay. Returns the lines changed.
pub fn cancel(entries: &mut [TmEntry], lines: &[usize]) -> Vec<usize> {
    let mut changed = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && e.perso_on
        {
            e.perso_on = false;
            changed.push(i);
        }
    }
    changed
}

/// « Copier la traduction dans Perso » (R-B26-03): a line with a
/// translation gets it as its Perso, to retouch.
pub fn from_trans(entries: &mut [TmEntry], lines: &[usize]) -> Vec<usize> {
    let mut changed = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && workable(e)
            && !e.trans.is_empty()
            && e.perso != e.trans
        {
            e.perso = e.trans.clone();
            changed.push(i);
        }
    }
    changed
}

/// « Effacer Perso » (R-B26-03): the Perso and its mark are taken off.
pub fn clear(entries: &mut [TmEntry], lines: &[usize]) -> Vec<usize> {
    let mut changed = Vec::new();
    for &i in lines {
        if let Some(e) = entries.get_mut(i)
            && (!e.perso.is_empty() || e.perso_on)
        {
            e.perso.clear();
            e.perso_on = false;
            changed.push(i);
        }
    }
    changed
}

/// A Perso emptied by typing loses its mark: an empty Perso is never used.
pub fn settle(e: &mut TmEntry) {
    if e.perso.is_empty() {
        e.perso_on = false;
    }
}

/// « Perso : » of the filter bar (R-B26-07).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PersoFilter {
    #[default]
    All,
    /// A Perso, used or not.
    With,
    Used,
    /// A Perso not used.
    Unused,
}

impl PersoFilter {
    pub const ALL: [PersoFilter; 4] = [
        PersoFilter::All,
        PersoFilter::With,
        PersoFilter::Used,
        PersoFilter::Unused,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            PersoFilter::All => "filter-perso-all",
            PersoFilter::With => "filter-perso-with",
            PersoFilter::Used => "filter-perso-used",
            PersoFilter::Unused => "filter-perso-unused",
        }
    }

    pub fn matches(self, e: &TmEntry) -> bool {
        match self {
            PersoFilter::All => true,
            PersoFilter::With => !e.perso.is_empty(),
            PersoFilter::Used => uses(e),
            PersoFilter::Unused => !e.perso.is_empty() && !uses(e),
        }
    }
}

/// How many lines have a Perso, and how many use it (the status bar, the
/// export dialog).
pub fn counts(entries: &[TmEntry]) -> (usize, usize) {
    entries.iter().fold((0, 0), |(w, u), e| {
        (
            w + usize::from(!e.perso.is_empty()),
            u + usize::from(uses(e)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(trans: &str, perso: &str) -> TmEntry {
        let mut e = TmEntry {
            source: "You're right. I'm sorry.".into(),
            trans: trans.into(),
            perso: perso.into(),
            ..Default::default()
        };
        if !trans.is_empty() {
            status::set(&mut e, Status::Validated);
        }
        e
    }

    /// R-B26-01 / 02: the translation never moves; the game gets the Perso
    /// of the lines that use it, and only those that have one.
    #[test]
    fn use_and_cancel_never_move_the_translation() {
        let mut es = vec![
            line("Vous avez raison, désolé.", "T'as raison, pardon."),
            line("Prêt.", ""),
            line("", "Rien"),
        ];
        assert_eq!(use_on(&mut es, &[0, 1, 2]), [0, 2]);
        assert_eq!(effective(&es[0]), "T'as raison, pardon.");
        assert_eq!(es[0].trans, "Vous avez raison, désolé.");
        assert_eq!(effective(&es[1]), "Prêt.");
        assert_eq!(counts(&es), (2, 2));
        assert!(PersoFilter::Used.matches(&es[0]));
        assert!(!PersoFilter::With.matches(&es[1]));
        assert_eq!(cancel(&mut es, &[0, 1]), [0]);
        assert_eq!(effective(&es[0]), "Vous avez raison, désolé.");
        assert!(PersoFilter::Unused.matches(&es[0]));
        // An empty Perso is never used.
        es[2].perso.clear();
        settle(&mut es[2]);
        assert!(!es[2].perso_on);
        assert_eq!(from_trans(&mut es, &[1]), [1]);
        assert_eq!(es[1].perso, "Prêt.");
        assert_eq!(clear(&mut es, &[0, 1]), [0, 1]);
        assert_eq!(counts(&es), (0, 0));
    }

    /// An Ignoré line or one never shown takes no Perso command.
    #[test]
    fn ignored_lines_are_left() {
        let mut e = line("Bonjour", "Salut");
        status::set(&mut e, Status::Ignored);
        let mut u = line("Bonjour", "Salut");
        u.unused = true;
        let mut es = vec![e, u];
        assert!(use_on(&mut es, &[0, 1]).is_empty());
        assert!(from_trans(&mut es, &[0, 1]).is_empty());
    }
}
