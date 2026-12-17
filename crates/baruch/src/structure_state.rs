//! State and actions for an open Passage Structure pane.

use crate::analytics::{track, track_with};
use crate::nav::{self, Ref};
use crate::state::{AppState, Tab};
use crate::structure::{self, Doc, History, Mode, Relation, Word};
use crate::user_db;
use crate::workspace::TabKind;
use baruch_db as db;
use rune::{Key, KeyEvent, Tx};
use rusqlite::Connection;

/// One open Structure pane: the chapter's words, the layout, and the word cursor.
#[derive(Clone)]
pub struct StructureState {
    /// `(book, chapter)` the words and layout belong to.
    pub loaded: Option<(u8, u8)>,
    pub words: Vec<Word>,
    pub doc: Doc,
    /// The word the keyboard cursor sits on. Its line is the selected line.
    pub cursor: usize,
    /// The reader has edited this chapter, so the layout is saved.
    pub saved: bool,
    /// Emphasize connecting words that open clauses.
    pub show_connectives: bool,
    /// Relation of each connecting word, by word index.
    pub connectives: Vec<Option<Relation>>,
    pub history: History,
    /// Re-drafting would discard saved edits; the first press asks to confirm.
    pub confirm_redraft: bool,
}

impl Default for StructureState {
    fn default() -> Self {
        Self {
            loaded: None,
            words: Vec::new(),
            doc: Doc {
                mode: Mode::Prose,
                lines: Vec::new(),
            },
            cursor: 0,
            saved: false,
            show_connectives: true,
            connectives: Vec::new(),
            history: History::default(),
            confirm_redraft: false,
        }
    }
}

impl StructureState {
    /// Load `at`'s chapter unless it is already loaded, then place the cursor
    /// on `at`'s verse.
    pub fn load(&mut self, library: &Connection, user: Option<&Connection>, at: Ref) {
        if self.loaded == Some((at.book, at.chapter)) {
            return;
        }
        let verses = db::chapter(library, at.book, at.chapter).unwrap_or_default();
        let words = structure::chapter_words(&verses);
        let saved = user.and_then(|u| {
            user_db::get_structure(u, at.book, at.chapter, words.len())
                .ok()
                .flatten()
        });
        self.saved = saved.is_some();
        self.doc =
            saved.unwrap_or_else(|| structure::suggest(&words, Mode::default_for_book(at.book)));
        self.connectives = connective_table(&words);
        self.words = words;
        self.loaded = Some((at.book, at.chapter));
        self.history.clear();
        self.confirm_redraft = false;
        self.cursor = self
            .words
            .iter()
            .position(|w| w.verse == at.verse)
            .unwrap_or(0);
    }

    pub fn selected_line(&self) -> usize {
        self.doc.line_of_word(self.cursor)
    }

    fn line_start(&self, idx: usize) -> usize {
        self.doc.lines.get(idx).map_or(0, |l| l.start)
    }

    /// Move the cursor to the start of the line `delta` lines away.
    pub fn move_line(&mut self, delta: isize) -> bool {
        if self.doc.lines.is_empty() {
            return false;
        }
        let cur = self.selected_line() as isize;
        let next = (cur + delta).clamp(0, self.doc.lines.len() as isize - 1) as usize;
        let start = self.line_start(next);
        let changed = start != self.cursor;
        self.cursor = start;
        changed
    }

    /// Move the cursor `delta` words, across line ends.
    pub fn move_word(&mut self, delta: isize) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let next = (self.cursor as isize + delta).clamp(0, self.words.len() as isize - 1) as usize;
        let changed = next != self.cursor;
        self.cursor = next;
        changed
    }

    /// Apply `edit` to the layout, recording undo when it changes anything.
    /// Returns whether it did.
    fn edit(&mut self, edit: impl FnOnce(&mut Doc, usize, usize) -> Option<usize>) -> bool {
        let before = self.doc.clone();
        let count = self.words.len();
        let selected = self.selected_line();
        let Some(cursor) = edit(&mut self.doc, selected, count) else {
            return false;
        };
        if self.doc == before {
            return false;
        }
        self.history.record(before);
        self.cursor = cursor.min(count.saturating_sub(1));
        self.confirm_redraft = false;
        true
    }

    /// Start a new line at the cursor word.
    pub fn break_at_cursor(&mut self) -> bool {
        let word = self.cursor;
        self.edit(|doc, _, count| doc.split_at(word, count).map(|_| word))
    }

    /// Fold the selected line into the one above it.
    pub fn join_selected(&mut self) -> bool {
        let word = self.cursor;
        self.edit(|doc, line, _| doc.join_with_previous(line).map(|_| word))
    }

    pub fn indent_selected(&mut self, delta: i8) -> bool {
        let word = self.cursor;
        self.edit(|doc, line, _| doc.shift_indent(line, delta).then_some(word))
    }

    pub fn label_selected(&mut self, label: Option<Relation>) -> bool {
        let word = self.cursor;
        self.edit(|doc, line, _| doc.toggle_label(line, label).then_some(word))
    }

    /// Replace the layout with a fresh draft in `mode`.
    pub fn redraft(&mut self, mode: Mode) -> bool {
        let words = self.words.clone();
        let word = self.cursor;
        self.edit(|doc, _, _| {
            *doc = structure::suggest(&words, mode);
            Some(word)
        })
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.history.undo(&self.doc) else {
            return false;
        };
        self.doc = prev;
        self.cursor = self.cursor.min(self.words.len().saturating_sub(1));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.history.redo(&self.doc) else {
            return false;
        };
        self.doc = next;
        true
    }

    /// Whether the layout differs from what a fresh draft would give.
    pub fn differs_from_draft(&self) -> bool {
        self.doc != structure::suggest(&self.words, self.doc.mode)
    }
}

fn connective_table(words: &[Word]) -> Vec<Option<Relation>> {
    let mut table = vec![None; words.len()];
    for (i, relation) in structure::connective_words(words) {
        table[i] = Some(relation);
    }
    table
}

/// What a pane action did, so the caller knows whether to save.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Unchanged,
    /// The cursor moved; nothing to save.
    Moved,
    /// The layout changed and should be saved.
    Edited,
}

impl AppState {
    /// Open Passage Structure for `at`'s chapter beside the current view.
    pub fn open_structure(&mut self, at: Ref) {
        self.open_beside(TabKind::Structure { at });
    }

    fn structure_pane_mut(&mut self, is_guest: bool) -> Option<&mut Tab> {
        let tab = self.pane_mut(is_guest)?;
        matches!(tab.kind, TabKind::Structure { .. }).then_some(tab)
    }

    /// Run `f` on a Structure pane's state, then save the layout when it changed.
    fn with_structure(
        &mut self,
        is_guest: bool,
        f: impl FnOnce(&mut StructureState) -> Outcome,
    ) -> bool {
        let Some(tab) = self.structure_pane_mut(is_guest) else {
            return false;
        };
        let outcome = f(&mut tab.structure);
        if outcome == Outcome::Edited {
            self.save_structure(is_guest);
        }
        outcome != Outcome::Unchanged
    }

    fn save_structure(&mut self, is_guest: bool) {
        let Some(udb) = self.user_db.clone() else {
            return;
        };
        let Some(tab) = self.structure_pane_mut(is_guest) else {
            return;
        };
        let st = &mut tab.structure;
        let Some((book, chapter)) = st.loaded else {
            return;
        };
        let result = if st.differs_from_draft() {
            user_db::save_structure(&udb, book, chapter, st.words.len(), &st.doc)
                .map(|_| st.saved = true)
        } else {
            // Back to the draft (by undo or by hand): nothing of the reader's to keep.
            user_db::delete_structure(&udb, book, chapter).map(|_| st.saved = false)
        };
        if let Err(err) = result {
            self.set_toast(format!("Could not save structure: {err}"));
        }
    }

    pub fn structure_click_word(&mut self, is_guest: bool, word: usize) -> bool {
        self.with_structure(is_guest, |st| {
            // A second click on the cursor word breaks the line there.
            if st.cursor == word {
                if st.break_at_cursor() {
                    track("structure_break");
                    return Outcome::Edited;
                }
                return Outcome::Unchanged;
            }
            st.cursor = word.min(st.words.len().saturating_sub(1));
            st.confirm_redraft = false;
            Outcome::Moved
        })
    }

    pub fn structure_select_line(&mut self, is_guest: bool, line: usize) -> bool {
        self.with_structure(is_guest, |st| {
            let Some(start) = st.doc.lines.get(line).map(|l| l.start) else {
                return Outcome::Unchanged;
            };
            if st.selected_line() == line {
                return Outcome::Unchanged;
            }
            st.cursor = start;
            Outcome::Moved
        })
    }

    pub fn structure_move_line(&mut self, is_guest: bool, delta: isize) -> bool {
        self.with_structure(is_guest, |st| moved(st.move_line(delta)))
    }

    pub fn structure_move_word(&mut self, is_guest: bool, delta: isize) -> bool {
        self.with_structure(is_guest, |st| moved(st.move_word(delta)))
    }

    pub fn structure_break(&mut self, is_guest: bool) -> bool {
        self.with_structure(is_guest, |st| edited(st.break_at_cursor()))
    }

    pub fn structure_join(&mut self, is_guest: bool) -> bool {
        self.with_structure(is_guest, |st| edited(st.join_selected()))
    }

    pub fn structure_indent(&mut self, is_guest: bool, delta: i8) -> bool {
        self.with_structure(is_guest, |st| edited(st.indent_selected(delta)))
    }

    pub fn structure_label(&mut self, is_guest: bool, label: Option<Relation>) -> bool {
        let changed = self.with_structure(is_guest, |st| edited(st.label_selected(label)));
        if changed {
            if let Some(l) = label {
                track_with("structure_label", vec![("relation", l.label().into())]);
            }
        }
        changed
    }

    pub fn structure_undo(&mut self, is_guest: bool) -> bool {
        self.with_structure(is_guest, |st| edited(st.undo()))
    }

    pub fn structure_redo(&mut self, is_guest: bool) -> bool {
        self.with_structure(is_guest, |st| edited(st.redo()))
    }

    pub fn structure_toggle_connectives(&mut self, is_guest: bool) {
        self.with_structure(is_guest, |st| {
            st.show_connectives = !st.show_connectives;
            Outcome::Moved
        });
    }

    /// Switch between phrase and poetry drafting. This re-drafts the chapter;
    /// it can be undone.
    pub fn structure_set_mode(&mut self, is_guest: bool, mode: Mode) {
        let changed = self.with_structure(is_guest, |st| {
            if st.doc.mode == mode {
                return Outcome::Unchanged;
            }
            edited(st.redraft(mode))
        });
        if changed {
            track_with("structure_mode", vec![("mode", mode.as_str().into())]);
            self.set_toast(format!(
                "Re-drafted as {} · Ctrl+Z to undo",
                mode.label().to_lowercase()
            ));
        }
    }

    /// Replace the layout with a fresh draft. With saved edits, the first call
    /// only asks to confirm.
    pub fn structure_redraft(&mut self, is_guest: bool) {
        let mut asked = false;
        let changed = self.with_structure(is_guest, |st| {
            if st.saved && !st.confirm_redraft {
                st.confirm_redraft = true;
                asked = true;
                return Outcome::Moved;
            }
            st.confirm_redraft = false;
            edited(st.redraft(st.doc.mode))
        });
        if asked {
            self.set_toast("Press Re-draft again to replace your layout · Ctrl+Z undoes it");
        } else if changed {
            track("structure_redraft");
            self.set_toast("Re-drafted · Ctrl+Z to undo");
        }
    }

    /// Step the pane to the previous or next chapter.
    pub fn structure_step_chapter(&mut self, is_guest: bool, forward: bool) {
        let Some(db) = self.db.clone() else { return };
        let Some(TabKind::Structure { at }) = self.pane(is_guest).map(|t| t.kind.clone()) else {
            return;
        };
        let step = if forward {
            nav::next_chapter(&db, &self.books, at)
        } else {
            nav::prev_chapter(&db, &self.books, at)
        };
        let Ok(target) = step else { return };
        if let Some(tab) = self.structure_pane_mut(is_guest) {
            tab.kind = TabKind::Structure { at: target };
            tab.history.retarget(tab.kind.clone());
        }
        self.ensure_active_loaded();
    }

    /// Save the layout as Markdown, asking where.
    pub fn export_structure(&mut self, is_guest: bool) {
        let Some(tab) = self.pane(is_guest) else {
            return;
        };
        let st = &tab.structure;
        let Some((book, chapter)) = st.loaded else {
            return;
        };
        let markdown = structure::to_markdown(&self.books, book, chapter, &st.words, &st.doc);
        let name = format!(
            "{} structure.md",
            nav::format_chapter(&self.books, book, chapter)
        );
        track("structure_export");
        let dialog = rfd::FileDialog::new()
            .set_title("Export Passage Structure")
            .set_file_name(name)
            .add_filter("Markdown", &["md"]);
        if let Some(toast) = crate::state::save_export(dialog, &markdown) {
            self.set_toast(toast);
        }
    }
}

/// Element key of line `line` in pane `tab_id`, for scrolling it into view.
pub fn line_key(tab_id: u64, line: usize) -> String {
    format!("st-line-{tab_id}-{line}")
}

impl AppState {
    /// Keys while a Structure pane has focus. Returns whether the key was used.
    pub fn structure_key(&mut self, is_guest: bool, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let m = ev.mods;
        let plain = !m.cmd && !m.ctrl && !m.alt;
        let used = match &ev.key {
            Key::Up if plain => {
                self.structure_move_line(is_guest, -1);
                true
            }
            Key::Down if plain => {
                self.structure_move_line(is_guest, 1);
                true
            }
            Key::Left if plain => {
                self.structure_move_word(is_guest, -1);
                true
            }
            Key::Right if plain => {
                self.structure_move_word(is_guest, 1);
                true
            }
            Key::Tab if !m.cmd && !m.ctrl && !m.alt => {
                self.structure_indent(is_guest, if m.shift { -1 } else { 1 });
                true
            }
            Key::Enter if plain && !m.shift => {
                self.structure_break(is_guest);
                true
            }
            Key::Backspace if plain => {
                self.structure_join(is_guest);
                true
            }
            Key::Text(t) if plain => match t.as_str() {
                "0" => {
                    let current = self
                        .pane(is_guest)
                        .and_then(|tab| tab.structure.doc.lines.get(tab.structure.selected_line()))
                        .and_then(|l| l.label);
                    // Toggling the current label clears it.
                    self.structure_label(is_guest, current);
                    true
                }
                d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
                    let relation = Relation::from_shortcut(d.as_bytes()[0] - b'0');
                    if relation.is_some() {
                        self.structure_label(is_guest, relation);
                    }
                    true
                }
                _ => false,
            },
            _ if ev.is_command('z') && m.shift => {
                self.structure_redo(is_guest);
                true
            }
            _ if ev.is_command('z') => {
                self.structure_undo(is_guest);
                true
            }
            _ if ev.is_command('y') => {
                self.structure_redo(is_guest);
                true
            }
            _ => false,
        };
        if used {
            if let Some(tab) = self.pane(is_guest) {
                tx.scroll_into_view(line_key(tab.id, tab.structure.selected_line()));
            }
        }
        used
    }
}

fn moved(changed: bool) -> Outcome {
    if changed {
        Outcome::Moved
    } else {
        Outcome::Unchanged
    }
}

fn edited(changed: bool) -> Outcome {
    if changed {
        Outcome::Edited
    } else {
        Outcome::Unchanged
    }
}

#[cfg(test)]
#[path = "structure_state_tests.rs"]
mod tests;
