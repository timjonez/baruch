//! Rebuild the Word Study index in a library database.
//!
//! cargo run --release -p baruch-db --example word-index -- data/baruch.sqlite

use std::time::Instant;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: word-index <baruch.sqlite>");
        std::process::exit(2);
    };
    let conn = rusqlite::Connection::open(&path).expect("open database");
    baruch_db::init_schema(&conn).expect("schema");
    let started = Instant::now();
    baruch_db::rebuild_word_index(&conn).expect("build word index");
    let terms: i64 = conn
        .query_row("SELECT COUNT(*) FROM word_terms", [], |r| r.get(0))
        .expect("count terms");
    let words: i64 = conn
        .query_row("SELECT SUM(n) FROM word_books", [], |r| r.get(0))
        .expect("count words");
    println!(
        "word index {}: {terms} forms, {words} words, {:.1}s",
        baruch_db::WORD_INDEX_VERSION,
        started.elapsed().as_secs_f64()
    );
}
