use std::borrow::Cow;

use crate::error::{Error, ErrorKind};

/// Decodes a validated string token (including its surrounding quotes).
/// Returns a borrowed slice when no escape sequence is present.
pub(crate) fn decode_token<'a>(
    input: &'a str,
    offset: usize,
    len: usize,
) -> Result<Cow<'a, str>, Error> {
    let token = &input[offset..offset + len];
    let inner = &token[1..token.len() - 1];
    if !inner.contains('\\') {
        return Ok(Cow::Borrowed(inner));
    }
    decode_escaped(inner, offset + 1).map(Cow::Owned)
}

fn hex_val(b: u8) -> Option<u16> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u16),
        b'a'..=b'f' => Some((b - b'a' + 10) as u16),
        b'A'..=b'F' => Some((b - b'A' + 10) as u16),
        _ => None,
    }
}

fn read_hex4(bytes: &[u8], pos: usize, base_offset: usize) -> Result<u16, Error> {
    if pos + 4 > bytes.len() {
        return Err(Error::at(
            ErrorKind::InvalidUnicodeEscape,
            base_offset + bytes.len(),
            "truncated unicode escape",
        ));
    }
    let mut value = 0u16;
    for i in 0..4 {
        let Some(v) = hex_val(bytes[pos + i]) else {
            return Err(Error::at(
                ErrorKind::InvalidUnicodeEscape,
                base_offset + pos + i,
                "invalid hex digit in unicode escape",
            ));
        };
        value = (value << 4) | v;
    }
    Ok(value)
}

fn decode_escaped(inner: &str, base_offset: usize) -> Result<String, Error> {
    let bytes = inner.as_bytes();
    let mut out = String::with_capacity(inner.len());
    let mut pos = 0;
    while pos < bytes.len() {
        let b = bytes[pos];
        if b == b'\\' {
            if pos + 1 >= bytes.len() {
                return Err(Error::at(
                    ErrorKind::UnexpectedEof,
                    base_offset + pos,
                    "unterminated string escape",
                ));
            }
            let kind = bytes[pos + 1];
            pos += 2;
            match kind {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'b' => out.push('\u{0008}'),
                b'f' => out.push('\u{000C}'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' => {
                    let hi = read_hex4(bytes, pos, base_offset)?;
                    pos += 4;
                    let scalar = if (0xD800..=0xDBFF).contains(&hi) {
                        if bytes.get(pos) != Some(&b'\\') || bytes.get(pos + 1) != Some(&b'u') {
                            return Err(Error::at(
                                ErrorKind::InvalidUnicodeEscape,
                                base_offset + pos,
                                "high surrogate must be followed by a low surrogate",
                            ));
                        }
                        let lo = read_hex4(bytes, pos + 2, base_offset)?;
                        pos += 6;
                        if !(0xDC00..=0xDFFF).contains(&lo) {
                            return Err(Error::at(
                                ErrorKind::InvalidUnicodeEscape,
                                base_offset + pos,
                                "invalid low surrogate",
                            ));
                        }
                        0x10000 + (((hi as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00))
                    } else if (0xDC00..=0xDFFF).contains(&hi) {
                        return Err(Error::at(
                            ErrorKind::InvalidUnicodeEscape,
                            base_offset + pos,
                            "lone low surrogate",
                        ));
                    } else {
                        hi as u32
                    };
                    let Some(ch) = char::from_u32(scalar) else {
                        return Err(Error::at(
                            ErrorKind::InvalidUnicodeEscape,
                            base_offset + pos,
                            "invalid unicode scalar value",
                        ));
                    };
                    out.push(ch);
                }
                _ => {
                    return Err(Error::at(
                        ErrorKind::InvalidEscape,
                        base_offset + pos - 2,
                        "invalid escape sequence",
                    ));
                }
            }
        } else {
            let ch = inner[pos..].chars().next().expect("valid UTF-8");
            out.push(ch);
            pos += ch.len_utf8();
        }
    }
    Ok(out)
}

/// Decodes an object key token (identifier or quoted string).
pub(crate) fn decode_key<'a>(
    input: &'a str,
    offset: usize,
    len: usize,
) -> Result<Cow<'a, str>, Error> {
    let token = &input[offset..offset + len];
    if token.starts_with('"') {
        decode_token(input, offset, len)
    } else {
        Ok(Cow::Borrowed(token))
    }
}

/// Appends `s` as a canonical quoted VEIL/JSON string.
pub(crate) fn write_escaped(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let code = c as u32;
                out.push_str("\\u00");
                out.push(HEX[((code >> 4) & 0xF) as usize] as char);
                out.push(HEX[(code & 0xF) as usize] as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Returns true when `s` can be used as an unquoted VEIL key/identifier.
pub fn is_identifier(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
