//! Full-text, Strong's, NEAR/N, and reference search view with book filter chips,
//! match mode, match-case toggle, and open-beside workflow.

use crate::nav::{self, Ref};
use crate::state::{AppState, Tab};
use crate::theme::Palette;
use crate::views::h_rule;
use crate::workspace::TabKind;
use bible_app_db::{MatchMode, SearchScope};
use rune::tok::TextStyle;
use rune::{El, Tx, col, row, text};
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
        .on_change(move |s: &mut AppState, _: &mut Tx| {
            s.run_search(is_guest);
        })
        .on_submit(move |s: &mut AppState, _: &mut Tx| {
            s.run_search(is_guest);
        })
        .build(kit)
        .key(format!("search-input-{}", tab.id));

    let mut scope_row = row().gap(4.0).wrap();
    for scope in SearchScope::ALL {
        let active = st.scope == scope;
        scope_row = scope_row.child(
            Button::new(scope.label())
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Mini)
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

    let mut mode_row = row().gap(4.0).wrap().center_y();
    for mode in MatchMode::ALL {
        let active = st.mode == mode;
        mode_row = mode_row.child(
            Button::new(mode.label())
                .variant(if active {
                    ButtonVariant::Neutral
                } else {
                    ButtonVariant::Ghost
                })
                .control_size(ControlSize::Mini)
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
        Button::new(if st.match_case {
            "Match case: On"
        } else {
            "Match case"
        })
        .variant(if st.match_case {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        })
        .control_size(ControlSize::Mini)
        .on_press(move |s: &mut AppState| {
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
        let mut chips = row().gap(4.0).wrap();
        chips = chips.child(
            Button::new(format!("All ({})", st.total))
                .variant(if st.book_chip.is_none() {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Neutral
                })
                .control_size(ControlSize::Mini)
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
        for bc in st.by_book.iter().take(18) {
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
                    .control_size(ControlSize::Mini)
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
        header = header.child(chips);
    }

    let mut results = col()
        .key(format!("search-results-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(12.0)
        .gap(8.0)
        .scroll(rune::ScrollSpec::default());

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
                        .font(TextStyle::new(13.5, 600.0))
                        .color(palette.accent_color()),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            Button::new("Open")
                                .variant(ButtonVariant::Contrast)
                                .control_size(ControlSize::Mini)
                                .on_press(move |s: &mut AppState| s.navigate_to(go_ref, true))
                                .build(kit),
                        )
                        .child(
                            Button::new("Beside")
                                .variant(ButtonVariant::Neutral)
                                .control_size(ControlSize::Mini)
                                .on_press(move |s: &mut AppState| {
                                    s.open_beside(TabKind::Passage { at: go_ref });
                                })
                                .build(kit),
                        ),
                ),
        );
    }

    if let Some(code) = &st.strongs_code {
        results = results.child(
            text(format!(
                "Strong’s {code} — {} occurrences (showing {})",
                st.strongs_total,
                st.strongs_hits.len()
            ))
            .font(TextStyle::new(12.5, 600.0))
            .color(palette.muted_color()),
        );
        for (idx, occ) in st.strongs_hits.iter().enumerate() {
            let at = Ref {
                book: occ.book,
                chapter: occ.chapter,
                verse: occ.verse,
            };
            let title = nav::format_ref(&s.books, at);
            let snippet =
                crate::layout::strip_supplied(&crate::layout::split_notes(&occ.text).0).0;
            results = results.child(
                col()
                    .key(format!("strongs-hit-{idx}"))
                    .w_full()
                    .padding(10.0)
                    .gap(4.0)
                    .radius(8.0)
                    .fill(palette.elevated_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| {
                        if is_guest {
                            s.navigate_to(at, true);
                        } else {
                            s.open_beside(TabKind::Passage { at });
                        }
                    })
                    .child(
                        text(title)
                            .font(TextStyle::new(13.0, 600.0))
                            .color(palette.accent_color()),
                    )
                    .child(
                        text(snippet)
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(13.0, 400.0).lh(19.0))
                            .color(palette.fg()),
                    ),
            );
        }
    } else if st.hits.is_empty() {
        let msg = if st.query.text.trim().is_empty() {
            "Type a word, phrase, Strong’s code (H430 / G2316), or reference to search."
        } else {
            "No matching results."
        };
        results = results.child(
            text(msg)
                .font(TextStyle::new(13.5, 400.0))
                .color(palette.muted_color()),
        );
    } else {
        results = results.child(
            text(format!("{} results (showing {})", st.total, st.hits.len()))
                .font(TextStyle::new(12.0, 600.0))
                .color(palette.muted_color()),
        );
        for (idx, hit) in st.hits.iter().enumerate() {
            let ref_opt = hit.book.zip(hit.chapter).map(|(b, c)| Ref {
                book: b,
                chapter: c,
                verse: hit.verse.unwrap_or(1),
            });
            let heading = if let Some(r) = ref_opt {
                if hit.module == "KJV" {
                    nav::format_ref(&s.books, r)
                } else {
                    format!("{} · {}", hit.title, nav::format_ref(&s.books, r))
                }
            } else if let Some(hw) = &hit.headword {
                format!("{} · {hw}", hit.title)
            } else {
                hit.title.clone()
            };
            let hit_module = hit.module.clone();
            let hit_hw = hit.headword.clone();

            results = results.child(
                col()
                    .key(format!("search-hit-{}-{idx}", tab.id))
                    .w_full()
                    .padding(10.0)
                    .gap(4.0)
                    .radius(8.0)
                    .fill(palette.elevated_color())
                    .border(1.0, palette.border_color())
                    .on_press(move |s: &mut AppState| {
                        if let Some(at) = ref_opt {
                            if is_guest {
                                s.navigate_to(at, true);
                            } else {
                                s.open_beside(TabKind::Passage { at });
                            }
                        } else {
                            let kind = TabKind::Library {
                                module: hit_module.clone(),
                                headword: hit_hw.clone(),
                            };
                            if is_guest {
                                s.new_tab(kind);
                            } else {
                                s.open_beside(kind);
                            }
                        }
                    })
                    .child(
                        text(heading)
                            .font(TextStyle::new(13.0, 600.0))
                            .color(palette.accent_color()),
                    )
                    .child(
                        text(hit.snippet.clone())
                            .w_full()
                            .wrap()
                            .font(TextStyle::new(13.0, 400.0).lh(19.0))
                            .color(palette.fg()),
                    ),
            );
        }
    }

    col()
        .key(format!("search-view-{}", tab.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(header)
        .child(h_rule(palette))
        .child(results)
}
