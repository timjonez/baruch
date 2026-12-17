# Passage Structure

A study pane that lays out a chapter one clause per line. Baruch drafts the
layout; the reader refines it by splitting, joining, indenting and labelling
lines. This is phase 1 of a larger structure roadmap (see below).

## Where the code lives

| File | Role |
| --- | --- |
| `crates/baruch/src/structure.rs` | Pure logic: display words, connecting words, drafting, edits, undo, JSON encoding, Markdown export |
| `crates/baruch/src/structure_state.rs` | Per-pane state (`StructureState`) and `AppState` actions, saving, keyboard handling |
| `crates/baruch/src/views/structure.rs` | The pane: navigation bar, toolbar, relation buttons, lines |
| `crates/baruch/src/user_db.rs` | `passage_structure` table and `get_structure` / `save_structure` / `delete_structure` |

`TabKind::Structure { at }` opens beside a passage (or as its own tab in a
narrow window). Entry points: the verse right-click menu, the main menu's study
section, and the new-tab launcher.

## Data model

A layout never copies Scripture. Words come from the library on load, and a
line records only where it starts:

```rust
struct Line { start: usize /* word index in the chapter */, indent: u8, label: Option<Relation> }
struct Doc  { mode: Mode /* Prose | Poetry */, lines: Vec<Line> }
```

Lines partition the chapter's words in order; the first starts at word 0.

```sql
CREATE TABLE passage_structure (
    book INTEGER, chapter INTEGER,      -- one layout per chapter
    mode TEXT,                          -- 'prose' | 'poetry'
    word_count INTEGER,                 -- words when saved
    lines TEXT,                         -- JSON [{start, indent, label?}]
    created_at INTEGER, updated_at INTEGER,
    PRIMARY KEY (book, chapter)
);
```

- A row exists only while the layout differs from a fresh draft. Undoing back
  to the draft, or re-drafting, deletes it.
- `word_count` guards against library text changes: a layout saved against a
  different word count is ignored rather than pointing at the wrong words.
- Rows that fail to parse are ignored; on-disk lines are normalized (sorted,
  deduplicated, first line at 0, indent capped at 6).

## Drafting rules

Words are the verse text with `[supplied]` brackets removed (kept as italics),
`{translator notes}` dropped, and `<<titles>>` (Psalm titles and epistle
subscriptions) marked as title words.

**Phrases (prose)** break:

- always at a new verse, at either edge of a title, and after `:` `;` `.` `?` `!`;
- after a comma or closing parenthesis when the next word is *and* or a
  connecting word, but only if both sides keep at least three words.

A line opening with a connecting word gets that relation as its label, and is
indented one step when the word introduces a dependent clause (*because, that,
if, when, as, by*…) rather than a coordinate one (*for, but, therefore*).

**Poetry** (the default for Job, Psalms, Proverbs, Song of Solomon and
Lamentations) breaks at the same hard points only, so each verse splits at its
colon. The answering half-line is indented; drafts carry no labels.

Connecting words count only where a clause opens (first in a verse, or after a
pause), so *for his name's sake* is not read as *for* = because. Longer phrases
win: *so that* over *so*, *even as* over *as*.

## Roadmap

- **Phase 2: arcing and bracketing.** Group adjacent lines into propositions
  and relate them with arcs (Ground, Inference, Condition, Series…), drawn as
  generated paths beside the lines. The phase 1 lines are the units.
- **Inductive marking.** User-defined symbols for key words, applied across a
  passage with Word Study's word families.
- **Morphology data.** Robinson parsing (NT) and OpenScriptures MorphHB (OT)
  would let drafts recognize imperatives and participles, and enrich the word
  popover.
- **Sentence diagrams (Reed–Kellogg).** A structured builder over word ranges,
  most useful once morphology exists.
