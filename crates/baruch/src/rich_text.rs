//! Rich inline text rendering for Rune: chapter passages (with Strong's word links,
//! TSK superscripts, translator note daggers, italics, highlights, bookmarks, and notes)
//! and study articles (with clickable Scripture citation links).

use crate::highlight::HighlightQuery;
use crate::layout::{self, ChapterLayout};
use crate::nav::ReferenceLookup;
use crate::theme::Palette;
use crate::tsk_parse;
use crate::user_db::VerseMarks;
use rune::tok::{Family, TextStyle};
use rune::{Color, Direction, El, Link, LinkPaint, PointerPress, Span, TextHighlight, Tx, text};
use std::collections::HashMap;
use std::ops::Range;

/// Book serif stack used for KJV chapters, Matthew Henry, Treasury, and Library
/// articles. Literata ships with the app (see `fonts.rs`); the rest only matter if
/// registration ever fails.
pub const SERIF_FAMILY_STACK: &str =
    "\"Literata\", \"Source Serif 4\", \"Noto Serif\", \"Georgia\", \"Liberation Serif\", serif";
pub const SERIF_FAMILY: Family = Family::Named(SERIF_FAMILY_STACK);

/// OpenType features for running text: kerning, standard and contextual ligatures,
/// and proportional figures so numbers sit naturally inside prose.
pub const PROSE_FEATURES: &str = "'kern' 1, 'liga' 1, 'calt' 1, 'pnum' 1";

/// Reading size in points for a configured font size (96-DPI CSS pt scaling, ~1.28x,
/// so 14pt renders as comfortable book prose).
pub fn reading_px(font_size: i32) -> f32 {
    (font_size.clamp(layout::MIN_FONT, layout::MAX_FONT) as f32 * 1.28).round()
}

pub fn serif_style(font_size: i32) -> TextStyle {
    let size = reading_px(font_size);
    TextStyle::new(size, 400.0)
        .family(SERIF_FAMILY)
        .features(PROSE_FEATURES)
        .lh((size * 1.6).round())
}

/// Display serif for headings (chapter titles, library article titles), sized
/// relative to the reading text so it tracks Text Size.
pub fn serif_display(font_size: i32, scale: f32, weight: f32) -> TextStyle {
    let size = (reading_px(font_size) * scale).round();
    TextStyle::new(size, weight)
        .family(SERIF_FAMILY)
        .features(PROSE_FEATURES)
        .tracking(-0.01 * size)
        .lh((size * 1.15).round())
}

/// Map char indices (`0..=chars().count()`) to UTF-8 byte offsets in `s`.
/// Selectable text whose selection paints in the theme's color rather than Rune's
/// default, which is invisible on a light page.
pub trait ThemedSelect {
    fn themed_selectable(self, palette: &Palette) -> Self;
}

impl ThemedSelect for El {
    fn themed_selectable(self, palette: &Palette) -> Self {
        self.selectable(true).selection_color(palette.selection_color())
    }
}

pub fn char_to_byte_map(s: &str) -> Vec<usize> {
    let mut map: Vec<usize> = s.char_indices().map(|(b, _)| b).collect();
    map.push(s.len());
    map
}

pub fn span_bytes(map: &[usize], start: i32, end: i32) -> Option<Range<usize>> {
    if start < 0 || end <= start {
        return None;
    }
    let s = *map.get(start as usize)?;
    let e = *map.get(end as usize)?;
    (e > s).then_some(s..e)
}

/// Build a styled, interactive Rune text element for a KJV chapter.
///
/// Link IDs emitted to `on_link` / `on_link_secondary`:
/// - `verse:<v>` — verse number clicked / right-clicked
/// - `word:<idx>` — tagged KJV word clicked (index into `chapter.words`)
/// - `tsk:<idx>` — TSK superscript letter clicked (index into `chapter.tsk`)
/// - `note:<idx>` — translator note dagger clicked (index into `chapter.notes`)
#[allow(clippy::too_many_arguments)]
pub fn render_chapter_text<S: 'static>(
    key: &str,
    chapter: &ChapterLayout,
    font_size: i32,
    palette: &Palette,
    current_verse: u8,
    marks: &HashMap<u8, VerseMarks>,
    open_word_idx: Option<usize>,
    highlight_ranges: &[(i32, i32)],
    verse_highlight: Option<(u8, Color)>,
    on_link: impl Fn(&mut S, &str, &mut Tx) + 'static,
    on_link_secondary: impl Fn(&mut S, &str, PointerPress, &mut Tx) + 'static,
) -> El {
    let map = char_to_byte_map(&chapter.text);
    let base_size = reading_px(font_size);
    let sup_size = (base_size * 0.62).max(10.0);
    let sup_offset = base_size * 0.28;

    let mut spans: Vec<Span> = Vec::new();
    let mut baseline_offsets: Vec<(Range<usize>, f32)> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let mut anchor: Option<TextHighlight> = None;

    // 1. Italics for supplied KJV words
    for sp in &chapter.italics {
        if let Some(r) = span_bytes(&map, sp.start, sp.end) {
            spans.push(Span::new(r.start, r.end).italic());
        }
    }

    // 2. Apparatus (Psalm titles / epistle colophons)
    for sp in &chapter.apparatus {
        if let Some(r) = span_bytes(&map, sp.start, sp.end) {
            spans.push(
                Span::new(r.start, r.end)
                    .italic()
                    .color(palette.muted_color()),
            );
        }
    }

    // 3. Verse numbers (superscript, accent if current verse, underline if bookmarked, wash if noted)
    for (idx, sp) in chapter.verse_nums.iter().enumerate() {
        let Some(r) = span_bytes(&map, sp.start, sp.end) else {
            continue;
        };
        let verse = chapter
            .verse_start
            .get(idx)
            .map(|(v, _)| *v)
            .unwrap_or((idx + 1) as u8);
        let vm = marks.get(&verse);
        let mut s = Span::new(r.start, r.end)
            .size(sup_size)
            .weight(600.0)
            .color(if verse == current_verse {
                palette.accent_color()
            } else {
                palette.muted_color()
            });
        if vm.is_some_and(|m| m.bookmark) {
            s = s.underline(palette.bookmark_underline());
        }
        if vm.is_some_and(|m| m.note) {
            s = s.bg(palette.note_wash_bg(), 2.0);
        }
        spans.push(s);
        if verse == current_verse {
            anchor = Some(TextHighlight::new(r.clone(), Color::TRANSPARENT).key(verse_anchor_key(key, verse)));
        }
        baseline_offsets.push((r.clone(), sup_offset));
        links.push(
            Link::new(r, format!("verse:{verse}"))
                .role("button")
                .label(format!("Verse {verse}"))
                .hover(LinkPaint::new().color(palette.accent_color())),
        );
    }

    // 4. User highlights (whole-verse or char-range)
    for (&verse, vm) in marks {
        if vm.highlights.is_empty() {
            continue;
        }
        let body_start = chapter
            .verse_body
            .iter()
            .find(|(v, _)| *v == verse)
            .map(|(_, o)| *o);
        let verse_end = chapter
            .verse_end
            .iter()
            .find(|(v, _)| *v == verse)
            .map(|(_, o)| *o);
        let (Some(b_start), Some(v_end)) = (body_start, verse_end) else {
            continue;
        };
        for hl in &vm.highlights {
            let (s, e) = if hl.end == layout::WHOLE_VERSE {
                (b_start, v_end)
            } else {
                ((b_start + hl.start).min(v_end), (b_start + hl.end).min(v_end))
            };
            if let Some(r) = span_bytes(&map, s, e) {
                spans.push(Span::new(r.start, r.end).bg(palette.highlight_color(&hl.color), 1.0));
            }
        }
    }

    // 5. Search / Word Study highlight ranges
    for &(s, e) in highlight_ranges {
        if let Some(r) = span_bytes(&map, s, e) {
            spans.push(
                Span::new(r.start, r.end)
                    .bg(palette.search_hit_bg(), 1.5)
                    .underline(palette.accent_color()),
            );
        }
    }

    // 6. Tagged KJV words (Strong's lookup) — collect links so TSK / translator
    //    note superscripts inside a phrase take hit-test priority over the word link.
    let mut word_links: Vec<Link> = Vec::new();
    for (idx, word) in chapter.words.iter().enumerate() {
        if let Some(r) = span_bytes(&map, word.span.start, word.span.end) {
            if open_word_idx == Some(idx) {
                spans.push(
                    Span::new(r.start, r.end)
                        .bg(palette.word_open_bg(), 1.5)
                        .underline(palette.accent_color()),
                );
            }
            if word.has_entries {
                word_links.push(
                    Link::new(r, format!("word:{idx}"))
                        .role("button")
                        .hover(LinkPaint::new().underline(palette.muted_color())),
                );
            }
        }
        if let Some(lemma_sp) = word.lemma_span {
            if let Some(r) = span_bytes(&map, lemma_sp.start, lemma_sp.end) {
                spans.push(
                    Span::new(r.start, r.end)
                        .size(sup_size)
                        .color(palette.dim_color()),
                );
            }
        }
    }

    // 7. TSK superscript letters
    for (idx, tsk) in chapter.tsk.iter().enumerate() {
        if let Some(r) = span_bytes(&map, tsk.span.start, tsk.span.end) {
            spans.push(
                Span::new(r.start, r.end)
                    .size(sup_size)
                    .weight(600.0)
                    .color(palette.accent_color()),
            );
            baseline_offsets.push((r.clone(), sup_offset));
            links.push(
                Link::new(r, format!("tsk:{idx}"))
                    .role("button")
                    .label(format!("Treasury note {}", tsk.letter))
                    .hover(
                        LinkPaint::new()
                            .color(palette.accent_color())
                            .underline(palette.accent_color()),
                    ),
            );
        }
    }

    // 8. Translator note daggers (†)
    for (idx, note) in chapter.notes.iter().enumerate() {
        if let Some(r) = span_bytes(&map, note.span.start, note.span.end) {
            spans.push(
                Span::new(r.start, r.end)
                    .size(sup_size)
                    .color(palette.dim_color()),
            );
            baseline_offsets.push((r.clone(), sup_offset));
            links.push(
                Link::new(r, format!("note:{idx}"))
                    .role("button")
                    .label("Translator note")
                    .help(note.text.clone())
                    .hover(LinkPaint::new().color(palette.accent_color())),
            );
        }
    }

    links.extend(word_links);

    let mut el = text(chapter.text.clone())
        .key(key.to_owned())
        .w_full()
        .wrap()
        .font(serif_style(font_size))
        .color(palette.fg())
        .themed_selectable(palette)
        .spans(spans)
        .span_baseline_offsets(baseline_offsets)
        .on_link(on_link)
        .on_link_secondary(on_link_secondary);
    if let Some(anchor) = anchor {
        el = el.text_highlight(anchor);
    }
    // Keep the wash separate from the verse-number anchor so wrapped verses land
    // on the same reading line, and so it never changes text layout or saved marks.
    if let Some((verse, color)) = verse_highlight {
        let range = layout::verse_text_span(chapter, verse)
            .and_then(|span| span_bytes(&map, span.start, span.end));
        if let Some(range) = range {
            el = el.text_highlight(
                TextHighlight::new(range, color).key(verse_highlight_key(key, verse)),
            );
        }
    }

    for link in links {
        el = el.link(link);
    }
    el
}

/// Key of the invisible mark on the current verse's number in the chapter text keyed
/// `text_key`, for scrolling the verse into view.
pub fn verse_anchor_key(text_key: &str, verse: u8) -> String {
    format!("{text_key}-verse-{verse}")
}

pub fn verse_highlight_key(text_key: &str, verse: u8) -> String {
    format!("{text_key}-verse-{verse}-highlight")
}

/// Build a styled Rune text element with clickable Scripture citation links
/// (`cite:<book>:<chapter>:<verse>`) for Matthew Henry, Treasury, Library, and lexicons.
pub fn render_cited_text<S: 'static>(
    key: &str,
    body: &str,
    references: ReferenceLookup<'_>,
    font_size: i32,
    palette: &Palette,
    serif: bool,
    on_cite: impl Fn(&mut S, &str, &mut Tx) + 'static,
    on_cite_secondary: impl Fn(&mut S, &str, PointerPress, &mut Tx) + 'static,
) -> El {
    render_linked_text(
        key,
        body,
        &[],
        references,
        font_size,
        palette,
        serif,
        on_cite,
        on_cite_secondary,
    )
}

/// [`render_cited_text`] plus caller links (`(byte range, link id)`), styled like
/// citations. A caller link overlapping a citation is dropped.
pub fn render_linked_text<S: 'static>(
    key: &str,
    body: &str,
    extra_links: &[(Range<usize>, String)],
    references: ReferenceLookup<'_>,
    font_size: i32,
    palette: &Palette,
    serif: bool,
    on_link: impl Fn(&mut S, &str, &mut Tx) + 'static,
    on_link_secondary: impl Fn(&mut S, &str, PointerPress, &mut Tx) + 'static,
) -> El {
    let map = char_to_byte_map(body);
    let citations = tsk_parse::citations(body, references);
    let mut ranges: Vec<(Range<usize>, String)> =
        Vec::with_capacity(citations.len() + extra_links.len());
    for cite in &citations {
        if let Some(r) = span_bytes(&map, cite.start, cite.end) {
            let id = format!(
                "cite:{}:{}:{}",
                cite.at.book, cite.at.chapter, cite.at.verse
            );
            ranges.push((r, id));
        }
    }
    let cite_count = ranges.len();
    for (r, id) in extra_links {
        let valid = r.start < r.end
            && r.end <= body.len()
            && body.is_char_boundary(r.start)
            && body.is_char_boundary(r.end);
        let overlaps = ranges[..cite_count]
            .iter()
            .any(|(c, _)| c.start < r.end && r.start < c.end);
        if valid && !overlaps {
            ranges.push((r.clone(), id.clone()));
        }
    }
    ranges.sort_by_key(|(r, _)| r.start);

    let mut spans = Vec::with_capacity(ranges.len());
    let mut links = Vec::with_capacity(ranges.len());
    for (r, id) in ranges {
        spans.push(
            Span::new(r.start, r.end)
                .color(palette.accent_color())
                .underline(palette.link_underline()),
        );
        links.push(Link::new(r, id).hover(LinkPaint::new().bg(palette.word_open_bg())));
    }

    let style = if serif {
        serif_style(font_size)
    } else {
        let size = (font_size.clamp(layout::MIN_FONT, layout::MAX_FONT) as f32 * 0.92).max(12.5);
        TextStyle::new(size, 400.0).lh(size * 1.55)
    };

    let mut el = text(body.to_owned())
        .key(key.to_owned())
        .dir(Direction::Ltr)
        .w_full()
        .wrap()
        .font(style)
        .color(palette.fg())
        .themed_selectable(palette)
        .spans(spans)
        .on_link(on_link)
        .on_link_secondary(on_link_secondary);

    for link in links {
        el = el.link(link);
    }
    el
}

/// Render a search snippet: strips `[supplied]` brackets into italic spans, strips trailing
/// `{translator notes}`, and bolds/highlights search matches per the match mode.
pub fn render_search_snippet(
    key: &str,
    raw: &str,
    highlight: &HighlightQuery,
    ui_scale: f32,
    palette: &Palette,
) -> El {
    let (no_notes, _) = layout::split_notes(raw);
    let (clean, italics) = layout::strip_supplied(&no_notes);
    let map = char_to_byte_map(&clean);
    let mut spans: Vec<Span> = Vec::new();

    for sp in &italics {
        if let Some(r) = span_bytes(&map, sp.start, sp.end) {
            spans.push(Span::new(r.start, r.end).italic());
        }
    }

    for r in highlight.find(&clean) {
        spans.push(
            Span::new(r.start, r.end)
                .weight(700.0)
                .bg(palette.search_hit_bg(), 1.0),
        );
    }

    text(clean)
        .key(key.to_owned())
        .w_full()
        .wrap()
        .font(
            TextStyle::new((13.0 * ui_scale).round(), 400.0)
                .lh((19.5 * ui_scale).round()),
        )
        .color(palette.fg())
        .spans(spans)
}
