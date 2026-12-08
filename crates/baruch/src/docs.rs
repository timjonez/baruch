//! Structured in-app documentation and feature guide (About & Guide dialog).
//!
//! One static table drives the dialog's sidebar and reading pane. Keep it in
//! step with the app's features and `shortcuts.rs`.

pub const APP_NAME: &str = "Baruch";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_TAGLINE: &str =
    "A fast, offline reader for the King James Bible with commentary, lexicons, dictionaries, and word study.";

#[cfg(target_os = "macos")]
const PRIMARY: &str = "⌘";
#[cfg(not(target_os = "macos"))]
const PRIMARY: &str = "Ctrl";

pub enum DocBlock {
    Paragraph(&'static str),
    Feature {
        title: &'static str,
        body: &'static str,
    },
    Tip(&'static str),
    Catalog(&'static [(&'static str, &'static str)]),
}

pub struct DocSection {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub blocks: &'static [DocBlock],
}

pub fn primary_key() -> &'static str {
    PRIMARY
}

pub const SECTIONS: &[DocSection] = &[
    DocSection {
        id: "overview",
        title: "Overview & Library",
        subtitle: "Everything lives locally on your machine — fast, quiet, and completely offline.",
        blocks: &[
            DocBlock::Paragraph(
                "Baruch pairs the 1769 King James Version with a complete public-domain reference library. Every lookup, cross-reference, commentary entry, and search runs locally against an embedded SQLite database.",
            ),
            DocBlock::Catalog(&[
                (
                    "King James Version (1769)",
                    "Complete text with italics for supplied words, Strong’s Hebrew/Greek tagging, and translator margin notes.",
                ),
                (
                    "Matthew Henry’s Commentary",
                    "Whole-Bible commentary linked directly to KJV verses and chapters.",
                ),
                (
                    "Treasury of Scripture Knowledge",
                    "Phrase-level cross-references anchored directly inside verses.",
                ),
                (
                    "Strong’s, BDB & Thayer Lexicons",
                    "Strong’s Hebrew and Greek definitions paired with Brown-Driver-Briggs (1906) and Thayer’s (1889) lexicons.",
                ),
                (
                    "Dictionaries & Topical Works",
                    "Webster’s 1828, Easton, Smith, Hitchcock’s Names, American Tract Society, Nave, Torrey, Spurgeon, Daily Light, Josephus, and more.",
                ),
            ]),
            DocBlock::Tip(
                "Use the sidebar on the left—or the Next button below—to walk through each feature.",
            ),
        ],
    },
    DocSection {
        id: "reading",
        title: "Reading & Layout",
        subtitle: "Navigate quickly and tailor the page to a comfortable reading column.",
        blocks: &[
            DocBlock::Feature {
                title: "Book & chapter pickers",
                body: "Click the book or chapter name in the toolbar to jump anywhere. In the book popup, start typing to filter by name or abbreviation, then press Enter.",
            },
            DocBlock::Feature {
                title: "Go to a reference",
                body: "Press Ctrl+L (⌘L on macOS) to type a reference like John 3:16, Ps 23, or 1 Cor 13:4. Press Enter to jump here, or Shift+Enter to open it beside your current chapter.",
            },
            DocBlock::Feature {
                title: "Chapters & history",
                body: "Use the toolbar arrows or Alt+← / Alt+→ to step between chapters. Use Alt+Shift+← / Alt+Shift+→ (or mouse back/forward buttons) to walk your reading history.",
            },
            DocBlock::Feature {
                title: "Continuous scrolling",
                body: "Turn on Continuous Scrolling in the main menu to read a whole book as one scroll. Earlier chapters load above and later ones below, from the book's first chapter to its last. The book and chapter menus, tab title, and following study panes change as you scroll from one chapter to the next.",
            },
            DocBlock::Feature {
                title: "Paragraphs, text size & column width",
                body: "Switch between flowing paragraphs and verse-by-verse layout from the main menu. Adjust Text Size in the menu or with Ctrl+− / Ctrl++. Drag either edge of the reading column to set your preferred line width (or choose Reset Column Width in the menu).",
            },
            DocBlock::Feature {
                title: "Supplied words & translator notes",
                body: "Words supplied by the KJV translators appear in italics. A small dagger (†) marks a translator margin note—click it to read the note in place.",
            },
        ],
    },
    DocSection {
        id: "tabs-splits",
        title: "Tabs & Split View",
        subtitle: "Keep multiple passages open and study side by side.",
        blocks: &[
            DocBlock::Feature {
                title: "Tabs & New Tab chooser",
                body: "Click + or press Ctrl+T (⌘T) to open a new tab. A blank tab shows quick cards for the Bible, Search, Matthew Henry, Word Study, Bookmarks & Notes, and every Library work. Close a tab with × or Ctrl+W.",
            },
            DocBlock::Feature {
                title: "Side-by-side study pane",
                body: "Opening Search, Matthew Henry, Treasury, Word Study, a Library article, or a Verse Note opens it on the right of your chapter. Drag the center divider to resize the split.",
            },
            DocBlock::Feature {
                title: "Keep a pane with Move to tab",
                body: "Opening a new study tool replaces the current side pane. Click Move to tab in the side pane’s header first to promote it into its own full tab—preserving Search queries, results, and scroll position.",
            },
            DocBlock::Feature {
                title: "Follow along automatically",
                body: "In a split Matthew Henry, Treasury, or Word Study pane, toggle Follow in the header to keep the study view synced as you turn chapters.",
            },
        ],
    },
    DocSection {
        id: "word-lookup",
        title: "Word Lookup & Lexicons",
        subtitle: "Inspect Hebrew and Greek roots, definitions, and dictionaries without leaving the verse.",
        blocks: &[
            DocBlock::Feature {
                title: "Click any word",
                body: "KJV words underline on hover. Click one to open a floating, draggable, resizable Word Lookup popover anchored near the word. Strong’s appears when the word carries a Strong’s number.",
            },
            DocBlock::Feature {
                title: "Switch between sources",
                body: "The left sidebar lists Strong’s definitions, BDB (Hebrew) or Thayer (Greek) lexicons, and matching English/Bible dictionary articles. Right-click any source in the sidebar to open it beside your chapter or in a new tab.",
            },
            DocBlock::Feature {
                title: "See all occurrences & related codes",
                body: "Click See all in a Strong’s card to search every KJV verse tagged with that Strong’s number. Click any See also code chip to open that related Strong’s entry beside your chapter.",
            },
            DocBlock::Feature {
                title: "Clickable Scripture references",
                body: "Verse references inside lexicons and dictionaries are live links—including Thayer’s roman-numeral chapters (e.g., Mt. ii. 4). Click to jump, or right-click to open beside or in a new tab.",
            },
        ],
    },
    DocSection {
        id: "commentary-tsk",
        title: "Cross-References & Commentary",
        subtitle: "Follow Treasury links phrase by phrase and read Matthew Henry alongside the text.",
        blocks: &[
            DocBlock::Feature {
                title: "Treasury of Scripture Knowledge (TSK)",
                body: "Superscript letters inside a verse mark phrase-level cross-references. Click a letter to open the Treasury popover: linked references sit on the left, and the selected verse previews on the right with Go to verse and Open beside buttons.",
            },
            DocBlock::Feature {
                title: "Full-chapter Treasury & Matthew Henry",
                body: "Right-click any verse to open Matthew Henry’s Commentary or the Treasury of Scripture Knowledge beside the chapter, or open them anytime from the main menu.",
            },
            DocBlock::Feature {
                title: "Standalone or synced reading",
                body: "With Follow turned on, the side pane tracks your chapter. Move it to a tab (or turn Follow off) to browse Matthew Henry or the Treasury independently.",
            },
        ],
    },
    DocSection {
        id: "search",
        title: "Search",
        subtitle: "Search the KJV, commentary, dictionaries, topics, notes, or the whole library.",
        blocks: &[
            DocBlock::Feature {
                title: "Fast filtering by scope & book",
                body: "Open Search from the toolbar icon or Ctrl+F (⌘F). Choose a scope (KJV, Commentary, Dictionaries, Topics, Notes, or All). KJV searches show book chips with hit counts—click a book to narrow, or All to show every match.",
            },
            DocBlock::Feature {
                title: "Match modes & case sensitivity",
                body: "Contains is the default (so ear matches ear, earth, hear, and heart). Switch to All words, Any word, or Exact word, and toggle Match case when you want case-sensitive matching.",
            },
            DocBlock::Feature {
                title: "Power queries",
                body: "Type a Strong’s code like H430 or G26 to list every tagged verse. Type John 3:16 for a quick Go to jump. Prefix with a book like John/light to limit to one book. Use NEAR/N (e.g., Holy NEAR/3 One) for proximity search.",
            },
            DocBlock::Tip(
                "In Search, press Esc to close a split Search pane and return cleanly to your passage.",
            ),
        ],
    },
    DocSection {
        id: "word-study",
        title: "Word Study",
        subtitle: "Analyze word frequencies, keyness, and Strong’s renderings across any passage.",
        blocks: &[
            DocBlock::Feature {
                title: "Chapter or custom verse range",
                body: "Open Word Study from the main menu, a new tab, or by right-clicking a verse. Track the active chapter automatically with Follow, or pick any From and To book, chapter, and verse range (such as John 13–17).",
            },
            DocBlock::Feature {
                title: "Group & sort",
                body: "Count by Word, Word family (e.g., love, loveth, loved), or Strong’s number. Sort by raw count, rate per 1,000 words, or how distinctive the word is compared to the rest of the book or whole Bible. Toggle common words, supplied italic words, and Psalm titles.",
            },
            DocBlock::Feature {
                title: "Interactive breakdown",
                body: "Click any row to highlight that word in the chapter beside it, view a chapter-by-chapter bar chart (click a bar to jump there), inspect underlying Strong’s numbers or English renderings, and jump to Find in Search.",
            },
        ],
    },
    DocSection {
        id: "marks",
        title: "Bookmarks, Notes & Highlights",
        subtitle: "Keep personal study marks locally and export them anytime.",
        blocks: &[
            DocBlock::Feature {
                title: "Right-click any verse",
                body: "Right-clicking a verse opens its actions menu: Copy verse with citation, Bookmark verse, Add/Edit note, Highlight, and quick links to Commentary, Treasury, and Word Study.",
            },
            DocBlock::Feature {
                title: "Highlights (verse or selection)",
                body: "Choose from four highlight colors (gold, green, blue, rose). Highlight an entire verse, or select specific words first and right-click to highlight just your selection.",
            },
            DocBlock::Feature {
                title: "Visual indicators & shortcuts",
                body: "Bookmarked verse numbers are underlined; verses with notes receive a subtle background wash. Use Ctrl+D (⌘D) to toggle a bookmark, Ctrl+Shift+N to add or edit a note, and Ctrl+C with no selection to copy the current verse with its citation.",
            },
            DocBlock::Feature {
                title: "Review & export as Markdown",
                body: "Open Bookmarks or Notes from the main menu to browse everything you’ve saved. Choose Export Marks as Markdown in the menu to copy all your bookmarks, notes, and highlights to the clipboard.",
            },
        ],
    },
    DocSection {
        id: "library-themes",
        title: "Library, Themes & Data",
        subtitle: "Browse reference works directly, customize appearance, and know where your data lives.",
        blocks: &[
            DocBlock::Feature {
                title: "Reference Library browser",
                body: "Open Library (Dictionaries & Topics) in the main menu to pick any lexicon, dictionary, or topical work directly, filter headwords, and read articles side by side with Scripture.",
            },
            DocBlock::Feature {
                title: "Automatic & manual themes",
                body: "Baruch follows your operating system’s light or dark appearance automatically, and supports Omarchy color palettes (or a custom colors.toml via BARUCH_THEME). You can also switch Light/Dark manually from the main menu.",
            },
            DocBlock::Feature {
                title: "Local storage",
                body: "Your bookmarks, notes, and highlights are stored separately from the shipped Bible database in your platform’s local user data directory, and reading preferences (last position, text size, column width, paragraphs) are saved automatically.",
            },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn sections_are_populated_with_unique_ids() {
        assert!(!SECTIONS.is_empty());
        let mut ids = HashSet::new();
        for section in SECTIONS {
            assert!(!section.id.is_empty());
            assert!(ids.insert(section.id), "duplicate doc section id: {}", section.id);
            assert!(!section.title.is_empty());
            assert!(!section.subtitle.is_empty());
            assert!(!section.blocks.is_empty());
            for block in section.blocks {
                match block {
                    DocBlock::Paragraph(p) | DocBlock::Tip(p) => assert!(!p.is_empty()),
                    DocBlock::Feature { title, body } => {
                        assert!(!title.is_empty());
                        assert!(!body.is_empty());
                    }
                    DocBlock::Catalog(items) => {
                        assert!(!items.is_empty());
                        for (name, desc) in *items {
                            assert!(!name.is_empty());
                            assert!(!desc.is_empty());
                        }
                    }
                }
            }
        }
    }
}
