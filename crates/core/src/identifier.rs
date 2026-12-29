use std::fmt;

pub const MAX_IDENTIFIER_CHARS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentifierError {
    ControlCharacter(u32),
    BidiControlCharacter(u32),
    InvisibleCharacter(u32),
    TooLong { len: usize, max: usize },
}

impl fmt::Display for IdentifierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ControlCharacter(cp) => write!(f, "Control character U+{cp:04X} is not allowed"),
            Self::BidiControlCharacter(cp) => {
                write!(f, "Bidi control character U+{cp:04X} is not allowed")
            }
            Self::InvisibleCharacter(cp) => {
                write!(f, "Invisible character U+{cp:04X} is not allowed")
            }
            Self::TooLong { len, max } => {
                write!(
                    f,
                    "Identifier length {len} exceeds maximum {max} characters"
                )
            }
        }
    }
}

impl std::error::Error for IdentifierError {}

pub fn is_forbidden_control_char(ch: char) -> bool {
    let cp = ch as u32;
    cp <= 0x001F || cp == 0x007F || (0x0080..=0x009F).contains(&cp)
}

pub fn is_forbidden_bidi_char(ch: char) -> bool {
    let cp = ch as u32;
    (0x202A..=0x202E).contains(&cp)
        || (0x2066..=0x2069).contains(&cp)
        || matches!(cp, 0x200E | 0x200F | 0x061C)
}

pub fn is_forbidden_invisible_char(ch: char) -> bool {
    matches!(ch as u32, 0x200B | 0xFEFF)
}

pub fn validate_identifier(nfc_input: &str) -> Result<Option<String>, IdentifierError> {
    for ch in nfc_input.chars() {
        if is_forbidden_control_char(ch) {
            return Err(IdentifierError::ControlCharacter(ch as u32));
        }
        if is_forbidden_bidi_char(ch) {
            return Err(IdentifierError::BidiControlCharacter(ch as u32));
        }
        if is_forbidden_invisible_char(ch) {
            return Err(IdentifierError::InvisibleCharacter(ch as u32));
        }
    }

    let trimmed = nfc_input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let char_len = trimmed.chars().count();
    if char_len > MAX_IDENTIFIER_CHARS {
        return Err(IdentifierError::TooLong {
            len: char_len,
            max: MAX_IDENTIFIER_CHARS,
        });
    }

    Ok(Some(trimmed.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_unicode_whitespace_and_maps_empty_to_none() {
        assert_eq!(validate_identifier("").unwrap(), None);
        assert_eq!(validate_identifier("   \u{3000}  ").unwrap(), None);
        assert_eq!(
            validate_identifier("\u{3000} session_01 \u{3000}").unwrap(),
            Some("session_01".to_string())
        );
    }

    #[test]
    fn rejects_control_chars_even_at_edges_before_trim() {
        assert_eq!(
            validate_identifier("\tsession_01"),
            Err(IdentifierError::ControlCharacter(0x0009))
        );
        assert_eq!(
            validate_identifier("session_01\n"),
            Err(IdentifierError::ControlCharacter(0x000A))
        );
        assert_eq!(
            validate_identifier("abc\rdef"),
            Err(IdentifierError::ControlCharacter(0x000D))
        );
        assert_eq!(
            validate_identifier("abc\u{007F}"),
            Err(IdentifierError::ControlCharacter(0x007F))
        );
        assert_eq!(
            validate_identifier("abc\u{0085}"),
            Err(IdentifierError::ControlCharacter(0x0085))
        );
    }

    #[test]
    fn rejects_bidi_and_invisible_characters() {
        assert_eq!(
            validate_identifier("clip\u{202E}01"),
            Err(IdentifierError::BidiControlCharacter(0x202E))
        );
        assert_eq!(
            validate_identifier("clip\u{2066}01"),
            Err(IdentifierError::BidiControlCharacter(0x2066))
        );
        assert_eq!(
            validate_identifier("clip\u{200E}01"),
            Err(IdentifierError::BidiControlCharacter(0x200E))
        );
        assert_eq!(
            validate_identifier(" \u{200B} "),
            Err(IdentifierError::InvisibleCharacter(0x200B))
        );
        assert_eq!(
            validate_identifier("\u{FEFF}clip"),
            Err(IdentifierError::InvisibleCharacter(0xFEFF))
        );
    }

    #[test]
    fn enforces_128_character_limit_after_trim() {
        let exact: String = "あ".repeat(128);
        assert_eq!(
            validate_identifier(&format!("  {exact}  ")).unwrap(),
            Some(exact)
        );
        let too_long: String = "あ".repeat(129);
        assert_eq!(
            validate_identifier(&too_long),
            Err(IdentifierError::TooLong { len: 129, max: 128 })
        );
    }
}
