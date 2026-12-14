//! What a reader sees of a text: whether it shows anything, and whether it reorders what follows.

use icu_properties::props::{DefaultIgnorableCodePoint, GeneralCategory};
use icu_properties::{CodePointMapData, CodePointSetData};

/// U+2800, a Braille cell without dots: a symbol that shows as a space.
const BLANK_BRAILLE_PATTERN: char = '\u{2800}';

/// Whether `text` shows anything: a character that is neither whitespace, nor a format character such as a zero-width
/// space, nor one Unicode lets a renderer leave out (`Default_Ignorable_Code_Point`), such as a Hangul filler.
pub(crate) fn shows_anything(text: &str) -> bool {
    let ignorable = CodePointSetData::new::<DefaultIgnorableCodePoint>();
    let categories = CodePointMapData::<GeneralCategory>::new();
    text.chars().any(|character| {
        !character.is_whitespace()
            && character != BLANK_BRAILLE_PATTERN
            && !ignorable.contains(character)
            && categories.get(character) != GeneralCategory::Format
    })
}

/// Whether `text` has a bidi embedding, override or isolate (U+202A to U+202E, U+2066 to U+2069), which turns the
/// text after it around, so that `invoice\u{202E}fdp.exe` shows as `invoiceexe.pdf`. The marks U+200E and U+200F,
/// which a text in Arabic or Hebrew needs, only set a direction and stay.
pub(crate) fn reorders(text: &str) -> bool {
    text.chars()
        .any(|character| matches!(character, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
}
