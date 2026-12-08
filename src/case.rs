//! Character-by-character lowercase conversion, matching the R reference.
//!
//! `lowercase_char` and `lowercase_spelling` avoid Rust's contextual final sigma and dotted-I expansion, so that
//! `hyphens`, `lexicon`, and `sentences` compare spellings exactly as the R implementation does.

pub(crate) fn lowercase_char(ch: char) -> char {
    // R's lowercase conversion maps one character at a time. Rust's whole-string conversion
    // also applies contextual final sigma and expands the dotted capital I.
    ch.to_lowercase().next().unwrap()
}

pub(crate) fn lowercase_spelling(spelling: &str) -> String {
    if spelling.is_ascii() { spelling.to_ascii_lowercase() } else { spelling.chars().map(lowercase_char).collect() }
}

#[cfg(test)]
mod tests {
    use super::lowercase_spelling;

    #[test]
    fn folds_unicode_letters_without_context_or_expansion() {
        assert_eq!(lowercase_spelling("ÉCOSSE"), "écosse");
        assert_eq!(lowercase_spelling("ΟΣ İ"), "οσ i");
        assert_eq!(lowercase_spelling("IRIS"), "iris");
    }
}
