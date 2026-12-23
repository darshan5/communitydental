//! Text as the original program writes it (SOut.StringScrub and SOut.StringNote).

/// Replaces the symbols and emoji that are not stored.
pub fn scrub(s: &str) -> String {
    if s.trim().is_empty() {
        return s.to_string();
    }
    s.chars()
        .map(|c| match c as u32 {
            0x2600..=0x27FF | 0x1F000..=0x1F7FF | 0x1F910..=0x1F9C0 => '\u{FFFD}',
            _ => c,
        })
        .collect()
}

/// Long notes: Windows line ends, no null characters, and no run of 100 or more blanks.
pub fn clean_note(s: &str) -> String {
    let s = scrub(s).replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(s.len());
    let mut blanks = String::new();
    for c in s.chars() {
        if c.is_whitespace() {
            blanks.push(c);
            continue;
        }
        push_blanks(&mut out, &mut blanks);
        if c != '\0' {
            out.push(c);
        }
    }
    push_blanks(&mut out, &mut blanks);
    out.replace('\n', "\r\n")
}

fn push_blanks(out: &mut String, blanks: &mut String) {
    if blanks.chars().count() >= 100 {
        out.push(' ');
    } else {
        out.push_str(blanks);
    }
    blanks.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes() {
        assert_eq!(clean_note("a\nb\r\nc\rd"), "a\r\nb\r\nc\r\nd");
        assert_eq!(clean_note(&format!("a{}b", "\n".repeat(120))), "a b");
        assert_eq!(clean_note("a\0b"), "ab");
        assert_eq!(scrub("ok \u{1F600} #30 é"), "ok \u{FFFD} #30 é");
        assert_eq!(scrub("\t\t"), "\t\t");
    }
}
