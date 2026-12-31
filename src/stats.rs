//! Cheap document statistics used by the status bar.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocStats {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
}

impl DocStats {
    pub fn reading_minutes(&self) -> usize {
        if self.words == 0 {
            0
        } else {
            (self.words + 299) / 300
        }
    }
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF)
}

/// Count characters, words and lines in one pass. CJK ideographs count as one
/// word each; runs of Latin letters/digits count as one word.
pub fn stats(text: &str) -> DocStats {
    let mut chars = 0usize;
    let mut words = 0usize;
    let mut lines = 1usize;
    let mut in_word = false;
    for c in text.chars() {
        chars += 1;
        if c == '\n' {
            lines += 1;
            in_word = false;
            continue;
        }
        if is_cjk(c) {
            words += 1;
            in_word = false;
        } else if c.is_alphanumeric() || c == '_' {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else if c == '\'' && in_word {
            // keep contractions as one word
        } else {
            in_word = false;
        }
    }
    if text.is_empty() {
        lines = 1;
    }
    DocStats { chars, words, lines }
}

pub fn human_bytes(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{:.2} MB", b / (KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_cjk_and_latin_words() {
        let s = stats("Hello world, 你好！\n\nDon't stop.");
        assert_eq!(s.words, 2 + 2 + 2);
        assert_eq!(s.lines, 3);
    }

    #[test]
    fn empty_document_has_one_line() {
        let s = stats("");
        assert_eq!(s.lines, 1);
        assert_eq!(s.words, 0);
        assert_eq!(s.reading_minutes(), 0);
    }

    #[test]
    fn formats_bytes() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
        assert_eq!(human_bytes(1024 * 1024 * 3 / 2), "1.50 MB");
    }
}
