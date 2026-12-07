//! Crisp vector icons for Baruch chrome and study controls.

use rune::Icon;

pub static BARUCH: Icon = Icon {
    name: "baruch-emblem",
    view: 16.0,
    body: r#"<rect x="2" y="1.5" width="12" height="2" rx="1" fill="currentColor"/><rect x="2" y="12.5" width="12" height="2" rx="1" fill="currentColor"/><path fill-rule="evenodd" d="M3.5 3.5H12.5V12.5H3.5ZM5 4.5H11V11.5H5Z" fill="currentColor"/><rect x="6" y="6" width="4" height="1" rx="0.5" fill="currentColor"/><rect x="6" y="7.75" width="4" height="1" rx="0.5" fill="currentColor"/><rect x="6" y="9.5" width="2.75" height="1" rx="0.5" fill="currentColor"/>"#,
};

pub static CHEVRON_LEFT: Icon = Icon {
    name: "bible-chevron-left",
    view: 16.0,
    body: r#"<path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static CHEVRON_RIGHT: Icon = Icon {
    name: "bible-chevron-right",
    view: 16.0,
    body: r#"<path d="M6 3.5L10.5 8L6 12.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static ARROW_LEFT: Icon = Icon {
    name: "bible-arrow-left",
    view: 16.0,
    body: r#"<path d="M12.5 8H3.5M7 4.5L3.5 8L7 11.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static ARROW_RIGHT: Icon = Icon {
    name: "bible-arrow-right",
    view: 16.0,
    body: r#"<path d="M3.5 8H12.5M9 4.5L12.5 8L9 11.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static PLUS: Icon = Icon {
    name: "bible-plus",
    view: 16.0,
    body: r#"<path d="M8 3.5V12.5M3.5 8H12.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static CLOSE: Icon = Icon {
    name: "bible-close",
    view: 16.0,
    body: r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static SEARCH: Icon = Icon {
    name: "bible-search",
    view: 16.0,
    body: r#"<circle cx="7" cy="7" r="3.8" stroke="currentColor" stroke-width="1.4" fill="none"/><path d="M10 10L13 13" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static BOOK: Icon = Icon {
    name: "bible-book",
    view: 16.0,
    body: r#"<path d="M3 3.5C4.5 3.5 6.5 4 8 5C9.5 4 11.5 3.5 13 3.5V12C11.5 12 9.5 12.5 8 13.5C6.5 12.5 4.5 12 3 12V3.5Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/><path d="M8 5V13.5" stroke="currentColor" stroke-width="1.2"/>"#,
};

pub static BOOKMARK: Icon = Icon {
    name: "bible-bookmark",
    view: 16.0,
    body: r#"<path d="M4.5 2.75H11.5V13.25L8 10.75L4.5 13.25V2.75Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/>"#,
};

pub static NOTE: Icon = Icon {
    name: "bible-note",
    view: 16.0,
    body: r#"<path d="M3.5 3.5H12.5V10.5L10 13H3.5V3.5Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" fill="none"/><path d="M5.5 6.5H10.5M5.5 9H8.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>"#,
};

pub static MENU: Icon = Icon {
    name: "bible-menu",
    view: 16.0,
    body: r#"<path d="M3 4.5H13M3 8H13M3 11.5H13" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static PIN: Icon = Icon {
    name: "bible-pin",
    view: 16.0,
    body: r#"<path d="M5.5 3H10.5L9.5 7.5L11.5 9.5H4.5L6.5 7.5L5.5 3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 9.5V13.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

pub static MOVE_TAB: Icon = Icon {
    name: "bible-move-tab",
    view: 16.0,
    body: r#"<path d="M3 4.5H7.5L8.5 6.5H13V12.5H3V4.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M9.5 3H13V6.5M13 3L8.5 7.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static COPY: Icon = Icon {
    name: "bible-copy",
    view: 16.0,
    body: r#"<rect x="5.5" y="5.5" width="7" height="7.5" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.5 5.5V4C10.5 3.45 10.05 3 9.5 3H4C3.45 3 3 3.45 3 4V9.5C3 10.05 3.45 10.5 4 10.5H5.5" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

pub static LIBRARY: Icon = Icon {
    name: "bible-library",
    view: 16.0,
    body: r#"<path d="M3 3.5H5.5V12.5H3V3.5ZM7 3.5H9.5V12.5H7V3.5ZM11 4.2L13.3 3.7L14.8 12.2L12.5 12.7L11 4.2Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static WORD_STUDY: Icon = Icon {
    name: "bible-word-study",
    view: 16.0,
    body: r#"<path d="M3 12.5V8.5M6.3 12.5V5.5M9.7 12.5V7M13 12.5V3.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#,
};
