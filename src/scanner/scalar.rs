use crate::error::{Error, ErrorKind};

const fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Byte class table: bit 0 = whitespace, bit 1 = identifier start,
/// bit 2 = identifier continue.
const CLASS_WS: u8 = 1;
const CLASS_IDENT_START: u8 = 2;
const CLASS_IDENT_CONTINUE: u8 = 4;

static CLASS: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        if is_ws(b) {
            table[i] |= CLASS_WS;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            table[i] |= CLASS_IDENT_START;
        }
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            table[i] |= CLASS_IDENT_CONTINUE;
        }
        i += 1;
    }
    table
};

/// Skips VEIL whitespace and returns the index of the first non-whitespace byte.
#[inline]
pub(crate) fn skip_ws(input: &[u8], mut pos: usize) -> usize {
    while pos < input.len() && CLASS[input[pos] as usize] & CLASS_WS != 0 {
        pos += 1;
    }
    pos
}

/// Returns the index of the first byte that is a quote, a backslash or a
/// control byte (< 0x20), or `input.len()` if there is none.
#[inline]
#[allow(dead_code)] // used by non-AArch64 dispatch and cross-backend tests
pub(crate) fn find_string_special(input: &[u8]) -> usize {
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        if b == b'"' || b == b'\\' || b < 0x20 {
            break;
        }
        i += 1;
    }
    i
}

const fn hex_val(b: u8) -> Option<u16> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u16),
        b'a'..=b'f' => Some((b - b'a' + 10) as u16),
        b'A'..=b'F' => Some((b - b'A' + 10) as u16),
        _ => None,
    }
}

fn parse_hex4(input: &[u8], start: usize) -> Result<u16, Error> {
    if start + 4 > input.len() {
        return Err(Error::at(
            ErrorKind::InvalidUnicodeEscape,
            input.len(),
            "truncated unicode escape",
        ));
    }
    let mut value = 0u16;
    for i in 0..4 {
        match hex_val(input[start + i]) {
            Some(v) => value = (value << 4) | v,
            None => {
                return Err(Error::at(
                    ErrorKind::InvalidUnicodeEscape,
                    start + i,
                    "invalid hex digit in unicode escape",
                ));
            }
        }
    }
    Ok(value)
}

/// Validates one escape sequence. `start` points at the byte after `\`.
/// Returns the index just past the escape sequence.
fn scan_escape(input: &[u8], start: usize) -> Result<usize, Error> {
    let Some(&kind) = input.get(start) else {
        return Err(Error::at(
            ErrorKind::UnexpectedEof,
            input.len(),
            "unterminated string escape",
        ));
    };
    match kind {
        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => Ok(start + 1),
        b'u' => {
            let hi = parse_hex4(input, start + 1)?;
            let mut end = start + 5;
            if (0xD800..=0xDBFF).contains(&hi) {
                if input.get(end) != Some(&b'\\') || input.get(end + 1) != Some(&b'u') {
                    return Err(Error::at(
                        ErrorKind::InvalidUnicodeEscape,
                        start,
                        "high surrogate must be followed by a low surrogate",
                    ));
                }
                let lo = parse_hex4(input, end + 2)?;
                if !(0xDC00..=0xDFFF).contains(&lo) {
                    return Err(Error::at(
                        ErrorKind::InvalidUnicodeEscape,
                        start,
                        "invalid low surrogate",
                    ));
                }
                end += 6;
            } else if (0xDC00..=0xDFFF).contains(&hi) {
                return Err(Error::at(
                    ErrorKind::InvalidUnicodeEscape,
                    start,
                    "lone low surrogate",
                ));
            }
            Ok(end)
        }
        _ => Err(Error::at(
            ErrorKind::InvalidEscape,
            start,
            "invalid escape sequence",
        )),
    }
}

/// Scans a JSON-compatible string starting at `start` (which must point at `"`).
/// Returns `(end, has_escape)` where `end` is the index just past the closing quote.
pub(crate) fn scan_string(input: &[u8], start: usize) -> Result<(usize, bool), Error> {
    debug_assert_eq!(input.get(start), Some(&b'"'));
    let mut pos = start + 1;
    let mut escaped = false;
    loop {
        pos += crate::scanner::find_string_special(&input[pos..]);
        let Some(&b) = input.get(pos) else {
            return Err(Error::at(
                ErrorKind::UnexpectedEof,
                input.len(),
                "unterminated string",
            ));
        };
        match b {
            b'"' => return Ok((pos + 1, escaped)),
            b'\\' => {
                escaped = true;
                pos = scan_escape(input, pos + 1)?;
            }
            _ => {
                return Err(Error::at(
                    ErrorKind::InvalidString,
                    pos,
                    "unescaped control character in string",
                ));
            }
        }
    }
}

/// Returns the index after the run of ASCII digits starting at `pos`.
#[inline(always)]
fn digit_run(input: &[u8], mut pos: usize) -> usize {
    while pos < input.len() && input[pos].wrapping_sub(b'0') < 10 {
        pos += 1;
    }
    pos
}

/// Scans a JSON-compatible number starting at `start`.
pub(crate) fn scan_number(input: &[u8], start: usize) -> Result<usize, Error> {
    let mut pos = start;
    if input.get(pos) == Some(&b'-') {
        pos += 1;
    }
    let Some(&first) = input.get(pos) else {
        return Err(Error::at(
            ErrorKind::InvalidNumber,
            pos,
            "expected digit after minus sign",
        ));
    };
    match first {
        b'0' => {
            pos += 1;
            if matches!(input.get(pos), Some(b'0'..=b'9')) {
                return Err(Error::at(
                    ErrorKind::InvalidNumber,
                    pos,
                    "leading zeros are not allowed in numbers",
                ));
            }
        }
        b'1'..=b'9' => pos = digit_run(input, pos + 1),
        _ => {
            return Err(Error::at(ErrorKind::InvalidNumber, pos, "expected digit"));
        }
    }
    // Fast path: plain integer, the common case.
    match input.get(pos) {
        Some(b'.' | b'e' | b'E') => {}
        _ => return Ok(pos),
    }
    if input[pos] == b'.' {
        pos += 1;
        let end = digit_run(input, pos);
        if end == pos {
            return Err(Error::at(
                ErrorKind::InvalidNumber,
                pos,
                "expected digit after decimal point",
            ));
        }
        pos = end;
    }
    if matches!(input.get(pos), Some(b'e' | b'E')) {
        pos += 1;
        if matches!(input.get(pos), Some(b'+' | b'-')) {
            pos += 1;
        }
        let end = digit_run(input, pos);
        if end == pos {
            return Err(Error::at(
                ErrorKind::InvalidNumber,
                pos,
                "expected exponent digits",
            ));
        }
        pos = end;
    }
    Ok(pos)
}

#[inline]
pub(crate) fn is_ident_start(b: u8) -> bool {
    CLASS[b as usize] & CLASS_IDENT_START != 0
}

#[inline]
pub(crate) fn is_ident_continue(b: u8) -> bool {
    CLASS[b as usize] & CLASS_IDENT_CONTINUE != 0
}

/// Scans an identifier starting at `start`.
pub(crate) fn scan_identifier(input: &[u8], start: usize) -> usize {
    let mut pos = start;
    if pos < input.len() && is_ident_start(input[pos]) {
        pos += 1;
        while pos < input.len() && is_ident_continue(input[pos]) {
            pos += 1;
        }
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ref_ws(b: u8) -> bool {
        matches!(b, b' ' | b'\t' | b'\r' | b'\n')
    }

    fn ref_ident_start(b: u8) -> bool {
        b.is_ascii_alphabetic() || b == b'_'
    }

    fn ref_ident_continue(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
    }

    fn ref_skip_ws(input: &[u8], mut pos: usize) -> usize {
        while pos < input.len() && ref_ws(input[pos]) {
            pos += 1;
        }
        pos
    }

    fn ref_scan_identifier(input: &[u8], start: usize) -> usize {
        let mut pos = start;
        if pos < input.len() && ref_ident_start(input[pos]) {
            pos += 1;
            while pos < input.len() && ref_ident_continue(input[pos]) {
                pos += 1;
            }
        }
        pos
    }

    #[test]
    fn classification_matches_reference_for_every_byte() {
        for b in 0..=255u8 {
            assert_eq!(is_ws(b), ref_ws(b), "ws {b:#x}");
            assert_eq!(is_ident_start(b), ref_ident_start(b), "start {b:#x}");
            assert_eq!(is_ident_continue(b), ref_ident_continue(b), "cont {b:#x}");
        }
    }

    #[test]
    fn skip_ws_and_scan_identifier_match_reference() {
        for len in 0..40usize {
            for &fill in b" \na_-7" {
                for stop in [b'x', b'=', 0x80u8, 0x00, b'"'] {
                    let mut data = vec![fill; len];
                    for pos in 0..=len {
                        let mut d = data.clone();
                        if pos < len {
                            d[pos] = stop;
                        }
                        for start in 0..=len {
                            assert_eq!(skip_ws(&d, start), ref_skip_ws(&d, start));
                            assert_eq!(scan_identifier(&d, start), ref_scan_identifier(&d, start));
                        }
                    }
                    data.clear();
                }
            }
        }
    }

    fn ref_scan_number(input: &[u8], start: usize) -> Result<usize, Error> {
        let mut pos = start;
        if input.get(pos) == Some(&b'-') {
            pos += 1;
        }
        let Some(&first) = input.get(pos) else {
            return Err(Error::at(
                ErrorKind::InvalidNumber,
                pos,
                "expected digit after minus sign",
            ));
        };
        match first {
            b'0' => {
                pos += 1;
                if matches!(input.get(pos), Some(b'0'..=b'9')) {
                    return Err(Error::at(
                        ErrorKind::InvalidNumber,
                        pos,
                        "leading zeros are not allowed in numbers",
                    ));
                }
            }
            b'1'..=b'9' => {
                pos += 1;
                while matches!(input.get(pos), Some(b'0'..=b'9')) {
                    pos += 1;
                }
            }
            _ => {
                return Err(Error::at(ErrorKind::InvalidNumber, pos, "expected digit"));
            }
        }
        if input.get(pos) == Some(&b'.') {
            pos += 1;
            if !matches!(input.get(pos), Some(b'0'..=b'9')) {
                return Err(Error::at(
                    ErrorKind::InvalidNumber,
                    pos,
                    "expected digit after decimal point",
                ));
            }
            while matches!(input.get(pos), Some(b'0'..=b'9')) {
                pos += 1;
            }
        }
        if matches!(input.get(pos), Some(b'e' | b'E')) {
            pos += 1;
            if matches!(input.get(pos), Some(b'+' | b'-')) {
                pos += 1;
            }
            if !matches!(input.get(pos), Some(b'0'..=b'9')) {
                return Err(Error::at(
                    ErrorKind::InvalidNumber,
                    pos,
                    "expected exponent digits",
                ));
            }
            while matches!(input.get(pos), Some(b'0'..=b'9')) {
                pos += 1;
            }
        }
        Ok(pos)
    }

    #[test]
    fn scan_number_matches_reference() {
        let cases: &[&str] = &[
            "0",
            "-0",
            "-",
            "",
            "01",
            "-01",
            "1.",
            "1.5",
            "1e5",
            "1E+5",
            "1e",
            "1e+",
            "-1.5e-3",
            "0.0",
            "0e0",
            "12345678901234567890",
            "1.5.5",
            "1-2",
            "9 ",
            "9]",
            "9}",
            "9\n",
            "9,",
            "7é",
            "-a",
            "00",
            "1.e5",
            ".5",
        ];
        for case in cases {
            for tail in ["", " ", "]", "}", "\n", "é"] {
                let text = format!("{case}{tail}");
                let b = text.as_bytes();
                assert_eq!(
                    scan_number(b, 0).map_err(|e| (e.kind(), e.offset())),
                    ref_scan_number(b, 0).map_err(|e| (e.kind(), e.offset())),
                    "{text:?}"
                );
            }
        }
        for len in 1..40 {
            let digits = "1234567890".repeat(4);
            let text = &digits[..len];
            assert_eq!(
                scan_number(text.as_bytes(), 0).unwrap(),
                ref_scan_number(text.as_bytes(), 0).unwrap()
            );
        }
    }
}
