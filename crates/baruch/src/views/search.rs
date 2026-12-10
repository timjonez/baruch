//! Full-text, Strong's, NEAR/N, and reference search view with book filter chips,
//! grouped results by book/source, rich italic/bold snippets, pagination, and open-beside.

use crate::highlight::HighlightQuery;
use crate::nav::{self, Ref};
use crate::rich_text;
use crate::state::{AppState, SEARCH_DEBOUNCE, Tab};
use crate::theme::Palette;
use crate::views::{center_column, h_rule, toggle_button, ui_text};
use crate::workspace::TabKind;
use baruch_db::{self as db, LibraryKind, MatchMode, SearchScope};
use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

pub fn render_search(
    s: &AppState,
    tab: &Tab,
    is_guest: bool,
    palette: &Palette,
    kit: &Kit,
) -> El {
    let st = &tab.search;

    let query_input = TextInput::new(&st.query)
        .placeholder("Search KJV, Strong’s (H430), John 3:16, John/light, or Holy NEAR/3 One")
        .width(None)
        .on_edit(move |s: &mut AppState| {
            if is_guest {
                &mut s.current_tab_mut().guest.as_deref_mut().unwrap().search.query
            } else {
                &mut s.current_tab_mut().search.query
            }
        })
        .on_change(move |s: &mut AppState, tx: &mut Tx| {
            // Wait for a pause in typing; the app poll runs it when due.
            s.schedule_search(is_guest, tx.clock());
            tx.wake_after(SEARCH_DEBOUNCE);
        })
        .on_submit(move |s: &mut AppState, _: &mut Tx| {
            s.run_search(is_guest);
        })
        .build(kit)
        .key(format!("search-input-{}", tab.id));

    let mut scope_row = row().w_full().gap(4.0).flex_wrap();
    for scope in SearchScope::ALL {
        let active = st.scope == scope;
        scope_row = scope_row.child(
            Button::new(scope.label())
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    let t = if is_guest {
                        s.current_tab_mut().guest.as_deref_mut().unwrap()
                    } else {
                        s.current_tab_mut()
                    };
                    t.search.scope = scope;
                    t.search.book_chip = None;
                    s.run_search(is_guest);
                })
                .build(kit),
        );
    }

    let mut mode_row = row().w_full().gap(4.0).flex_wrap().center_y();
    for mode in MatchMode::ALL {
        let active = st.mode == mode;
        mode_row = mode_row.child(
            Button::new(mode.label())
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    let t = if is_guest {
                        s.current_tab_mut().guest.as_deref_mut().unwrap()
                    } else {
                        s.current_tab_mut()
                    };
                    t.search.mode = mode;
                    s.config.search_mode = match mode {
                        MatchMode::Phrase => 0,
                        MatchMode::AllWords => 1,
                        MatchMode::AnyWord => 2,
                        MatchMode::ExactWord => 3,
                    };
                    s.run_search(is_guest);
                    s.persist_config();
                })
                .build(kit),
        );
    }
    mode_row = mode_row.child(
        toggle_button("Match case", st.match_case, kit).on_press(move |s: &mut AppState| {
            let t = if is_guest {
                s.current_tab_mut().guest.as_deref_mut().unwrap()
            } else {
                s.current_tab_mut()
            };
            t.search.match_case = !t.search.match_case;
            s.config.search_match_case = t.search.match_case;
            s.run_search(is_guest);
            s.persist_config();
        })
        .build(kit),
    );

    let mut header = col()
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .child(query_input)
        .child(scope_row)
        .child(mode_row);

    if !st.by_book.is_empty() {
        let mut chips = row().w_full().gap(4.0).flex_wrap();
        chips = chips.child(
            Button::new(format!("All ({})", st.total))
                .variant(if st.book_chip.is_none() {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut AppState| {
                    let t = if is_guest {
                        s.current_tab_mut().guest.as_deref_mut().unwrap()
                    } else {
                        s.current_tab_mut()
                    };
                    t.search.book_chip = None;
                    s.run_search(is_guest);
                })
                .build(kit),
        );
        for bc in &st.by_book {
            let book_id = bc.book;
            let abbrev = s
                .books
                .iter()
                .find(|b| b.id == book_id)
                .map(|b| b.abbrev.clone())
                .unwrap_or_else(|| format!("Bk{book_id}"));
            let active = st.book_chip == Some(book_id);
            chips = chips.child(
                Button::new(format!("{abbrev} {}", bc.count))
                    .variant(if active {
                        ButtonVariant::Contrast
                    } else {
                        ButtonVariant::Neutral
                    })
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut AppState| {
                        let t = if is_guest {
                            s.current_tab_mut().guest.as_deref_mut().unwrap()
                        } else {
                            s.current_tab_mut()
                        };
                        t.search.book_chip = Some(book_id);
                        s.run_search(is_guest);
                    })
                    .build(kit),
            );
        }
        header = header.child(
            col()
                .w_full()
                .max_h(72.0)
                .scroll(ScrollSpec::default())
                .child(chips),
        );
    }

    let max_w = (!is_guest).then(|| s.effective_column_width());
    let mut results = col().w_full().padding(12.0).gap(4.0);

    if let Some(go_ref) = st.goto_ref {
        let label = nav::format_ref(&s.books, go_ref);
        results = results.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(8.0)
                .justify_between()
                .center_y()
                .fill(palette.elevated_color())
                .border(1.0, palette.accent_color())
                .child(
                    text(format!("Go to {label}"))
                        .font(ui_text(s, 13.5, 600.0))
                        .color(palette.accent_color()),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            Button::new("Open")
                                .variant(ButtonVariant::Contrast)
                                .control_size(ControlSize::Small)
                                .on_press(move |s: &mut AppState| s.navigate_to(go_ref, true))
                                .build(kit),
                        )
                        .child(
                            Button::new("Beside")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Small)
                                .on_press(move |s: &mut AppState| {
                                    s.open_beside(TabKind::Passage { at: go_ref });
                                })
                                .build(kit),
                        ),
                ),
        );
    }

    if let Some(code) = &st.strongs_code {
        let shown = st.strongs_hits.len();
        let summary = if shown < st.strongs_total {
            format!("Strong’s {code} — {shown} of {} verses", st.strongs_total)
        } else {
            format!("Strong’s {code} — {} verses", st.strongs_total)
        };
        results = results.child(
            text(summary)
            .font(ui_text(s, 12.0, 600.0))
            .color(palette.muted_color()),
        );
        let mut last_book = 0u8;
        for (idx, occ) in st.strongs_hits.iter().enumerate() {
            if occ.book != last_book {
                last_book = occ.book;
                let bname = s
                    .books
                    .iter()
                    .find(|b| b.id == occ.book)
                    .map(|b| b.name.clone())
                    .unwrap_or_default();
                results = results.child(
                    text(bname)
                        .pt(8.0)
                        .pb(2.0)
                        .font(ui_text(s, 12.0, 700.0))
                        .color(palette.muted_color()),
                );
            }
            let occ_highlight = HighlightQuery::forms(&occurrence_tokens(occ));
            let click_occ_highlight = occ_highlight.clone();
            let at = Ref {
                book: occ.book,
                chapter: occ.chapter,
                verse: occ.verse,
            };
            results = results.child(
                row()
                    .key(format!("strongs-hit-{idx}"))
                    .w_full()
                    .px(8.0)
                    .py(7.0)
                    .gap(10.0)
                    .radius(6.0)
                    .items_start()
                    .fill(if idx % 2 == 0 {
                        palette.elevated_color()
                    } else {
                        palette.bg()
                    })
                    .hover_fill(palette.hover_color())
                    .on_press(move |s: &mut AppState| {
                        if is_guest {
                            s.navigate_to(at, true);
                            s.highlight_query_in_passage(&click_occ_highlight);
                        } else {
                            s.open_beside(TabKind::Passage { at });
                        }
                    })
                    .child(
                        text(format!("{}:{}", occ.chapter, occ.verse))
                            .w(44.0)
                            .font(ui_text(s, 12.5, 600.0))
                            .color(palette.accent_color()),
                    )
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            rich_text::render_search_snippet(
                                &format!("strongs-snip-{idx}"),
                                &occ.text,
                                &occ_highlight,
                                s.ui_scale(),
                                palette,
                            ),
                        ),
                    ),
            );
        }
        if shown < st.strongs_total {
            results = results.child(show_more(st.strongs_total - shown, is_guest, kit));
        }
    } else if st.hits.is_empty() {
        let msg = if st.query.text.trim().is_empty() {
            "Search by word or phrase, Strong’s code (H430), reference (John 3:16), or book/query (John/light)."
        } else {
            "No results."
        };
        results = results.child(
            text(msg)
                .w_full()
                .wrap()
                .font(ui_text(s, 13.0, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        results = results.child(
            text(format!("{} of {} results", st.hits.len(), st.total))
                .pb(4.0)
                .font(ui_text(s, 12.0, 600.0))
                .color(palette.muted_color()),
        );

        let mut last_group = String::new();
        let highlight = &st.highlight;

        for (idx, hit) in st.hits.iter().enumerate() {
            let group = if st.scope == SearchScope::All {
                match hit.kind {
                    LibraryKind::Verse => "Verses".to_string(),
                    LibraryKind::Commentary => "Commentary".to_string(),
                    LibraryKind::Dictionary => "Dictionaries".to_string(),
                    LibraryKind::Topic => "Topics".to_string(),
                    LibraryKind::Lexicon => "Lexicons".to_string(),
                    LibraryKind::Note => "Notes".to_string(),
                }
            } else if let Some(b_id) = hit.book {
                s.books
                    .iter()
                    .find(|b| b.id == b_id)
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| hit.title.clone())
            } else {
                hit.title.clone()
            };

            if group != last_group {
                last_group = group.clone();
                results = results.child(
                    text(group)
                        .pt(if idx == 0 { 2.0 } else { 10.0 })
                        .pb(2.0)
                        .font(ui_text(s, 12.0, 700.0))
                        .color(palette.muted_color()),
                );
            }

            let ref_opt = hit.book.zip(hit.chapter).map(|(b, c)| Ref {
                book: b,
                chapter: c,
                verse: hit.verse.unwrap_or(1),
            });
            let short_ref = if let Some(r) = ref_opt {
                if st.scope == SearchScope::All {
                    nav::format_ref(&s.books, r)
                } else {
                    format!("{}:{}", r.chapter, r.verse)
                }
            } else {
                hit.headword.clone().unwrap_or_else(|| hit.title.clone())
            };

            let target = hit_target(hit, ref_opt);
            let click_highlight = highlight.clone();

            results = results.child(
                row()
                    .key(format!("search-hit-{}-{idx}", tab.id))
                    .w_full()
                    .px(8.0)
                    .py(7.0)
                    .gap(10.0)
                    .radius(6.0)
                    .items_start()
                    .fill(if idx % 2 == 0 {
                        palette.elevated_color()
                    } else {
                        palette.bg()
                    })
                    .hover_fill(palette.hover_color())
                    .on_press(move |s: &mut AppState| match target.clone() {
                        // A verse in a side Search pane moves the host passage and
                        // marks the match there.
                        TabKind::Passage { at } if is_guest => {
                            s.navigate_to(at, true);
                            s.highlight_query_in_passage(&click_highlight);
                        }
                        kind if is_guest => s.new_tab(kind),
                        kind => s.open_beside(kind),
                    })
                    .child(
                        text(short_ref)
                            .w(if st.scope == SearchScope::All { 88.0 } else { 48.0 })
                            .font(ui_text(s, 12.5, 600.0))
                            .color(palette.accent_color())
                            .truncate(),
                    )
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            rich_text::render_search_snippet(
                                &format!("search-snip-{}-{idx}", tab.id),
                                &hit.snippet,
                                highlight,
                                s.ui_scale(),
                                palette,
                            ),
                        ),
                    ),
            );
        }

        if (st.hits.len() as i64) < st.total {
            let remaining = (st.total - st.hits.len() as i64) as usize;
            results = results.child(show_more(remaining, is_guest, kit));
        }
    }

    col()
        .key(format!("search-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(center_column(header, max_w))
        .child(h_rule(palette))
        .child(
            col()
                .key(format!("search-results-{}", tab.id))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(center_column(results, max_w)),
        )
}

fn show_more(remaining: usize, is_guest: bool, kit: &Kit) -> El {
    row().w_full().py(10.0).justify_center().child(
        Button::new(format!("Show more ({remaining} remaining)"))
            .variant(ButtonVariant::Neutral)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut AppState| s.load_more_search(is_guest))
            .build(kit),
    )
}

fn occurrence_tokens(occ: &db::Occurrence) -> Vec<String> {
    let chars: Vec<char> = occ.text.chars().collect();
    let mut out = Vec::new();
    for sp in &occ.spans {
        let s = (sp.start() as usize).min(chars.len());
        let e = (sp.end() as usize).min(chars.len());
        if e > s {
            let raw: String = chars[s..e].iter().collect();
            // The number belongs to the last word of its span.
            let clean = raw
                .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
                .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
                .rfind(|w| !w.is_empty())
                .unwrap_or_default();
            if !clean.is_empty() && !out.iter().any(|t: &String| t.eq_ignore_ascii_case(clean)) {
                out.push(clean.to_string());
            }
        }
    }
    out
}

/// Where a search hit opens: verses in the Bible, commentary in its commentary
/// view at that verse, notes in the note editor, and dictionary, topic, and
/// lexicon entries in the Library.
fn hit_target(hit: &db::LibraryHit, at: Option<Ref>) -> TabKind {
    let library = || TabKind::Library {
        module: hit.module.clone(),
        headword: hit.headword.clone(),
    };
    match (hit.kind, at) {
        (LibraryKind::Verse, Some(at)) => TabKind::Passage { at },
        (LibraryKind::Commentary, Some(at)) if hit.module.eq_ignore_ascii_case("TSK") => {
            TabKind::Tsk { at, follow: false }
        }
        (LibraryKind::Commentary, Some(at)) => TabKind::Mhc { at, follow: false },
        (LibraryKind::Note, Some(at)) => TabKind::Note { at },
        _ => library(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: LibraryKind, module: &str) -> db::LibraryHit {
        db::LibraryHit {
            kind,
            module: module.into(),
            title: "t".into(),
            book: Some(1),
            chapter: Some(4),
            verse: Some(1),
            headword: Some("Church".into()),
            snippet: String::new(),
        }
    }

    #[test]
    fn hits_open_in_their_own_resource() {
        let at = Some(Ref { book: 1, chapter: 4, verse: 1 });
        let r = at.unwrap();
        assert!(matches!(
            hit_target(&hit(LibraryKind::Verse, "KJV"), at),
            TabKind::Passage { at } if at == r
        ));
        assert!(matches!(
            hit_target(&hit(LibraryKind::Commentary, "MHC"), at),
            TabKind::Mhc { at, follow: false } if at == r
        ));
        assert!(matches!(
            hit_target(&hit(LibraryKind::Commentary, "TSK"), at),
            TabKind::Tsk { at, follow: false } if at == r
        ));
        assert!(matches!(
            hit_target(&hit(LibraryKind::Note, "Notes"), at),
            TabKind::Note { at } if at == r
        ));
        for kind in [LibraryKind::Dictionary, LibraryKind::Topic, LibraryKind::Lexicon] {
            assert!(matches!(
                hit_target(&hit(kind, "Easton"), at),
                TabKind::Library { ref module, ref headword }
                    if module == "Easton" && headword.as_deref() == Some("Church")
            ));
        }
    }
}
