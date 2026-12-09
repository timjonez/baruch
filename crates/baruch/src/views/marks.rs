//! Bookmarks and Notes views.

use crate::icons;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, Tab};
use crate::theme::Palette;
use crate::user_db;
use crate::views::{h_rule, ui_text};
use crate::workspace::TabKind;
use rune::{El, TextEdit, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Field, IconButton, IconButtonVariant, Kit, TextInput,
};

fn resolve_verse(s: &AppState, input: &str) -> Result<Ref, &'static str> {
    let at = nav::parse_verse_ref(input, &s.books)
        .ok_or("Enter a book, chapter, and verse, such as John 3:16.")?;
    if s.db
        .as_deref()
        .is_some_and(|db| baruch_db::get_verse(db, at.book, at.chapter, at.verse).is_ok())
    {
        Ok(at)
    } else {
        Err("That verse does not exist.")
    }
}

fn render_marks_header(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let is_bookmarks = matches!(tab.kind, TabKind::Bookmarks);
    let default_input = TextEdit::new(nav::format_ref(&s.books, s.active_ref()));
    let input = tab.mark_ref_input.as_ref().unwrap_or(&default_input);
    let target = resolve_verse(s, &input.text);
    let (title, action, already_bookmarked) = if is_bookmarks {
        let bookmarked = target.is_ok_and(|at| s.bookmarks_cache.iter().any(|bm| bm.at() == at));
        let action = if bookmarked {
            "Bookmarked"
        } else {
            "Add bookmark"
        };
        ("Bookmarks", action, bookmarked)
    } else {
        let has_note = target.is_ok_and(|at| s.notes_cache.iter().any(|note| note.at() == at));
        let action = if has_note { "Edit note" } else { "Add note" };
        ("Study Notes", action, false)
    };
    let error = target.err();
    let resolved = target
        .ok()
        .map(|at| nav::format_ref(&s.books, at))
        .filter(|label| label != input.text.trim());
    let submit = move |s: &mut AppState| {
        let tab = s.current_tab();
        let pane = if is_guest {
            tab.guest.as_deref()
        } else {
            Some(tab)
        };
        let Some(pane) = pane else { return };
        // Enter can arrive before the latest edit has been painted.
        let target = pane
            .mark_ref_input
            .as_ref()
            .map_or(target, |input| resolve_verse(s, &input.text));
        if let Ok(at) = target {
            if is_bookmarks {
                s.add_bookmark(at);
            } else if s.user_db.is_some() {
                s.open_note_for(at);
            }
        }
    };

    let label = "Verse reference";
    let mut input = TextInput::new(input)
        .label(label)
        .placeholder("John 3:16")
        .width(Some((200.0 * s.ui_scale()).round()))
        .invalid(error.is_some())
        .on_edit(move |s: &mut AppState| {
            s.pane_mut(is_guest)
                .unwrap()
                .mark_ref_input
                .get_or_insert_with(|| default_input.clone())
        })
        .on_submit(move |s: &mut AppState, _| submit(s));
    if let Some(error) = error {
        input = input.description(error);
    }

    let mut field = Field::new().label(label).error_opt(error).control(
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .center_y()
            .child(
                input
                    .build(kit)
                    .key(format!("marks-reference-{}", tab.id))
                    .grow(1.0)
                    .shrink(),
            )
            .child(
                Button::new(action)
                    .variant(ButtonVariant::Contrast)
                    .control_size(ControlSize::Small)
                    .disabled(target.is_err() || already_bookmarked || s.user_db.is_none())
                    .on_press(submit)
                    .build(kit)
                    .key(format!("marks-submit-{}", tab.id)),
            ),
    );
    if s.user_db.is_none() {
        field = field.suffix("Saved bookmarks and notes are unavailable.");
    } else if let Some(reference) = resolved {
        field = field.suffix(reference);
    }

    col()
        .w_full()
        .gap(12.0)
        .child(
            text(title)
                .font(ui_text(s, 20.0, 600.0).family(rich_text::SERIF_FAMILY))
                .color(palette.fg()),
        )
        .child(field.build(kit))
}

pub fn render_bookmarks(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .child(render_marks_header(s, tab, is_guest, palette, kit))
        .child(h_rule(palette));

    if s.bookmarks_cache.is_empty() {
        inner = inner.child(
            text("No bookmarks yet. Choose a verse reference above to add one.")
                .w_full()
                .wrap()
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        for (idx, bm) in s.bookmarks_cache.iter().enumerate() {
            let at = bm.at();
            let title = nav::format_ref(&s.books, at);
            let quote = s
                .db
                .as_deref()
                .map(|c| user_db::verse_quote(c, bm.book, bm.chapter, bm.verse))
                .unwrap_or_default();
            inner = inner.child(
                row()
                    .key(format!("bm-row-{idx}"))
                    .w_full()
                    .padding(12.0)
                    .gap(12.0)
                    .radius(8.0)
                    .justify_between()
                    .center_y()
                    .fill(palette.elevated_color())
                    .hover_fill(palette.hover_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| s.navigate_to(at, true))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                text(title)
                                    .font(ui_text(s, 13.5, 600.0))
                                    .color(palette.accent_color()),
                            )
                            .child(
                                text(quote)
                                    .w_full()
                                    .wrap()
                                    .font(ui_text(s, 13.0, 400.0).lh((19.0 * s.ui_scale()).round()))
                                    .color(palette.fg()),
                            ),
                    )
                    .child(
                        IconButton::new(&icons::CLOSE)
                            .variant(IconButtonVariant::GhostMuted)
                            .control_size(ControlSize::Mini)
                            .help("Remove bookmark")
                            .on_press(move |s: &mut AppState| s.toggle_bookmark(at))
                            .build(kit),
                    ),
            );
        }
    }

    col()
        .key("bookmarks-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(row().w_full().justify_center().child(inner))
}

/// Lines of note text shown per row in the Notes list; the full note opens on click.
const NOTE_PREVIEW_LINES: usize = 2;

/// One-paragraph preview of a note: line breaks and runs of whitespace collapse to
/// single spaces so the clamp shows content rather than blank lines.
fn note_preview(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn render_notes(s: &AppState, tab: &Tab, is_guest: bool, palette: &Palette, kit: &Kit) -> El {
    let col_w = s.effective_column_width();
    let mut inner = col()
        .w_full()
        .max_w(col_w)
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .child(render_marks_header(s, tab, is_guest, palette, kit))
        .child(h_rule(palette));

    if s.notes_cache.is_empty() {
        inner = inner.child(
            text("No notes yet. Choose a verse reference above to write one.")
                .w_full()
                .wrap()
                .font(ui_text(s, 13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        for (idx, note) in s.notes_cache.iter().enumerate() {
            let at = note.at();
            let title = nav::format_ref(&s.books, at);
            inner = inner.child(
                col()
                    .key(format!("note-list-row-{idx}"))
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(8.0)
                    .fill(palette.elevated_color())
                    .hover_fill(palette.hover_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| s.open_note_for(at))
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .center_y()
                            .child(
                                text(title)
                                    .font(ui_text(s, 13.5, 600.0))
                                    .color(palette.accent_color()),
                            )
                            .child(
                                row()
                                    .gap(4.0)
                                    .child(
                                        Button::new("Open verse")
                                            .variant(ButtonVariant::Ghost)
                                            .control_size(ControlSize::Small)
                                            .on_press(move |s: &mut AppState| {
                                                s.navigate_to(at, true);
                                            })
                                            .build(kit),
                                    )
                                    .child(
                                        IconButton::new(&icons::CLOSE)
                                            .variant(IconButtonVariant::GhostMuted)
                                            .control_size(ControlSize::Mini)
                                            .help("Delete note")
                                            .on_press(move |s: &mut AppState| {
                                                s.delete_note(at);
                                            })
                                            .build(kit),
                                    ),
                            ),
                    )
                    .child(
                        text(note_preview(&note.text))
                            .w_full()
                            .max_lines(NOTE_PREVIEW_LINES)
                            .font(ui_text(s, 13.5, 400.0).lh((20.0 * s.ui_scale()).round()))
                            .color(palette.muted_color()),
                    ),
            );
        }
    }

    col()
        .key("notes-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(row().w_full().justify_center().child(inner))
}

#[cfg(test)]
mod tests {
    use super::note_preview;

    #[test]
    fn note_preview_collapses_line_breaks() {
        assert_eq!(
            note_preview("\n\n  First thought.\n\nSecond   line\tthird\n"),
            "First thought. Second line third"
        );
        assert_eq!(note_preview("   \n "), "");
    }
}
