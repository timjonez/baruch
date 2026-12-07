//! Bundled typefaces, registered once at startup so the reading face is the same on
//! every machine instead of falling back to whatever serif the OS happens to have.
//!
//! - **Literata** (roman + italic, variable `wght`/`opsz`) — the book face for KJV
//!   chapters, Matthew Henry, the Treasury, and Library articles. SIL OFL 1.1; see
//!   `fonts/Literata-OFL.txt`.
//!
//! The interface keeps Rune's built-in Inter, which pairs cleanly with Literata.

/// Family name the bundled reading face registers under.
#[cfg_attr(not(test), allow(dead_code))]
pub const READING_FAMILY: &str = "Literata";

const LITERATA: &[u8] = include_bytes!("../fonts/Literata-Variable.ttf");
const LITERATA_ITALIC: &[u8] = include_bytes!("../fonts/Literata-Italic-Variable.ttf");

/// Register every bundled face with Rune's process-wide font collection.
///
/// Safe to call more than once: Rune deduplicates identical bytes. Returns the
/// family names that were registered.
pub fn register() -> Vec<String> {
    let mut families = Vec::new();
    for bytes in [LITERATA, LITERATA_ITALIC] {
        for family in rune::text::add_font(bytes) {
            if !families.contains(&family) {
                families.push(family);
            }
        }
    }
    families
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_reading_face_registers_as_literata() {
        let families = register();
        assert!(
            families.iter().any(|f| f == READING_FAMILY),
            "expected {READING_FAMILY} in {families:?}"
        );
    }

    #[test]
    fn registering_twice_is_idempotent() {
        let first = register();
        let second = register();
        assert_eq!(first, second);
    }

    #[test]
    fn serif_stack_prefers_the_bundled_face() {
        let first = crate::rich_text::SERIF_FAMILY_STACK
            .split(',')
            .next()
            .unwrap()
            .trim()
            .trim_matches('"');
        assert_eq!(first, READING_FAMILY);
    }
}
