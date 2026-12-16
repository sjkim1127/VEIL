use std::collections::HashSet;

use crate::error::{Error, ErrorKind};
use crate::index::entry::{
    Entry, FLAG_ESCAPED, FLAG_TRUE, KIND_ARRAY, KIND_BOOL, KIND_KEY, KIND_NULL, KIND_NUMBER,
    KIND_OBJECT, KIND_STRING,
};
use crate::limits::Limits;
use crate::scanner::{is_ident_start, scan_identifier, scan_number, scan_string, skip_ws};
use crate::string::decode_key;

pub(crate) fn parse(input: &str, limits: Limits) -> Result<Vec<Entry>, Error> {
    if input.len() > limits.max_document_bytes || input.len() > u32::MAX as usize {
        return Err(Error::kind_only(
            ErrorKind::LimitExceeded,
            "document exceeds maximum byte size",
        ));
    }
    let mut parser = Parser {
        bytes: input.as_bytes(),
        entries: Vec::with_capacity(estimated_entries(input.len(), limits.max_entries)),
        limits,
    };
    let mut pos = skip_ws(parser.bytes, 0);
    if pos >= parser.bytes.len() {
        return Err(Error::at(
            ErrorKind::UnexpectedEof,
            pos,
            "expected root value",
        ));
    }
    parser.parse_value(&mut pos, 0)?;
    let end = skip_ws(parser.bytes, pos);
    if end != parser.bytes.len() {
        return Err(Error::at(
            ErrorKind::TrailingData,
            end,
            "unexpected data after root value",
        ));
    }
    check_duplicate_keys(input, &parser.entries)?;
    // The up-front estimate can be far above the real entry count (e.g. long
    // strings); do not keep that reservation alive inside the Document.
    if parser.entries.capacity() > parser.entries.len() * 2 {
        parser.entries.shrink_to_fit();
    }
    Ok(parser.entries)
}

/// Upper bound on the up-front index reservation (64 MiB of entries); the
/// vector still grows beyond it when a document really has more entries.
const MAX_PRESIZED_ENTRIES: usize = 4 << 20;

/// Entries to reserve before parsing: about one per 6 input bytes, never more
/// than the entry limit or `MAX_PRESIZED_ENTRIES`.
fn estimated_entries(input_len: usize, max_entries: usize) -> usize {
    (input_len / 6).min(max_entries).min(MAX_PRESIZED_ENTRIES)
}

struct Parser<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
    limits: Limits,
}

impl<'a> Parser<'a> {
    fn push(&mut self, kind: u8) -> Result<usize, Error> {
        if self.entries.len() >= self.limits.max_entries || self.entries.len() >= u32::MAX as usize
        {
            return Err(Error::kind_only(
                ErrorKind::LimitExceeded,
                "structural index entry limit exceeded",
            ));
        }
        let idx = self.entries.len();
        self.entries.push(Entry::new(0, 0, 0, kind, 0));
        Ok(idx)
    }

    fn finish(&mut self, idx: usize, start: usize, end: usize, kind: u8, flags: u8) {
        self.entries[idx] = Entry::new(
            start as u32,
            (end - start) as u32,
            self.entries.len() as u32,
            kind,
            flags,
        );
    }

    fn parse_value(&mut self, pos: &mut usize, depth: usize) -> Result<(), Error> {
        let start = *pos;
        let Some(&first) = self.bytes.get(start) else {
            return Err(Error::at(ErrorKind::UnexpectedEof, start, "expected value"));
        };
        let kind = match first {
            b'{' => KIND_OBJECT,
            b'[' => KIND_ARRAY,
            b'"' => KIND_STRING,
            b't' | b'f' => KIND_BOOL,
            b'n' => KIND_NULL,
            b'-' | b'0'..=b'9' => KIND_NUMBER,
            _ => {
                return Err(Error::at(
                    ErrorKind::UnexpectedByte,
                    start,
                    "expected value",
                ));
            }
        };
        if (kind == KIND_OBJECT || kind == KIND_ARRAY) && depth >= self.limits.max_depth {
            return Err(Error::at(
                ErrorKind::LimitExceeded,
                start,
                "maximum nesting depth exceeded",
            ));
        }
        let idx = self.push(kind)?;
        let flags = match kind {
            KIND_OBJECT => {
                self.parse_object(pos, depth + 1)?;
                0
            }
            KIND_ARRAY => {
                self.parse_array(pos, depth + 1)?;
                0
            }
            KIND_STRING => {
                let (end, escaped) = scan_string(self.bytes, start)?;
                if end - start > self.limits.max_string_bytes {
                    return Err(Error::at(
                        ErrorKind::LimitExceeded,
                        start,
                        "string exceeds maximum length",
                    ));
                }
                *pos = end;
                if escaped {
                    FLAG_ESCAPED
                } else {
                    0
                }
            }
            KIND_BOOL => {
                if self.bytes[start..].starts_with(b"true") {
                    *pos = start + 4;
                    FLAG_TRUE
                } else if self.bytes[start..].starts_with(b"false") {
                    *pos = start + 5;
                    0
                } else {
                    return Err(Error::at(
                        ErrorKind::UnexpectedByte,
                        start,
                        "expected 'true' or 'false'",
                    ));
                }
            }
            KIND_NULL => {
                if self.bytes[start..].starts_with(b"null") {
                    *pos = start + 4;
                    0
                } else {
                    return Err(Error::at(
                        ErrorKind::UnexpectedByte,
                        start,
                        "expected 'null'",
                    ));
                }
            }
            KIND_NUMBER => {
                *pos = scan_number(self.bytes, start)?;
                0
            }
            _ => unreachable!(),
        };
        self.finish(idx, start, *pos, kind, flags);
        Ok(())
    }

    fn parse_key(&mut self, pos: &mut usize) -> Result<(), Error> {
        let start = *pos;
        let Some(&first) = self.bytes.get(start) else {
            return Err(Error::at(
                ErrorKind::UnexpectedEof,
                start,
                "expected object key",
            ));
        };
        let (end, escaped) = if first == b'"' {
            let (end, escaped) = scan_string(self.bytes, start)?;
            if end - start > self.limits.max_string_bytes {
                return Err(Error::at(
                    ErrorKind::LimitExceeded,
                    start,
                    "key exceeds maximum length",
                ));
            }
            (end, escaped)
        } else if is_ident_start(first) {
            let end = scan_identifier(self.bytes, start);
            if end - start > self.limits.max_string_bytes {
                return Err(Error::at(
                    ErrorKind::LimitExceeded,
                    start,
                    "key exceeds maximum length",
                ));
            }
            (end, false)
        } else {
            return Err(Error::at(
                ErrorKind::UnexpectedByte,
                start,
                "expected object key",
            ));
        };
        let idx = self.push(KIND_KEY)?;
        self.finish(
            idx,
            start,
            end,
            KIND_KEY,
            if escaped { FLAG_ESCAPED } else { 0 },
        );
        *pos = end;
        Ok(())
    }

    fn parse_object(&mut self, pos: &mut usize, level: usize) -> Result<(), Error> {
        *pos += 1; // consume '{'
        let after_open = skip_ws(self.bytes, *pos);
        if self.bytes.get(after_open) == Some(&b'}') {
            *pos = after_open + 1;
            return Ok(());
        }
        *pos = after_open;
        loop {
            self.parse_key(pos)?;
            let p = skip_ws(self.bytes, *pos);
            if self.bytes.get(p) != Some(&b'=') {
                return Err(Error::at(
                    ErrorKind::UnexpectedByte,
                    p,
                    "expected '=' after object key",
                ));
            }
            let after_eq = skip_ws(self.bytes, p + 1);
            *pos = after_eq;
            self.parse_value(pos, level)?;
            let after_value = *pos;
            let p = skip_ws(self.bytes, after_value);
            if self.bytes.get(p) == Some(&b'}') {
                *pos = p + 1;
                return Ok(());
            }
            if p == after_value {
                return Err(Error::at(
                    ErrorKind::UnexpectedByte,
                    p,
                    "expected whitespace or '}' after object member",
                ));
            }
            *pos = p;
        }
    }

    fn parse_array(&mut self, pos: &mut usize, level: usize) -> Result<(), Error> {
        *pos += 1; // consume '['
        let after_open = skip_ws(self.bytes, *pos);
        if self.bytes.get(after_open) == Some(&b']') {
            *pos = after_open + 1;
            return Ok(());
        }
        *pos = after_open;
        loop {
            self.parse_value(pos, level)?;
            let after_value = *pos;
            let p = skip_ws(self.bytes, after_value);
            if self.bytes.get(p) == Some(&b']') {
                *pos = p + 1;
                return Ok(());
            }
            if p == after_value {
                return Err(Error::at(
                    ErrorKind::UnexpectedByte,
                    p,
                    "expected whitespace or ']' after array element",
                ));
            }
            *pos = p;
        }
    }
}

fn key_content<'a>(input: &'a [u8], entry: &Entry) -> &'a [u8] {
    let token = &input[entry.offset()..entry.offset() + entry.len()];
    if token.first() == Some(&b'"') {
        &token[1..token.len() - 1]
    } else {
        token
    }
}

fn keys_equal(input: &str, a: &Entry, b: &Entry) -> Result<bool, Error> {
    if !a.is_escaped() && !b.is_escaped() {
        let bytes = input.as_bytes();
        return Ok(key_content(bytes, a) == key_content(bytes, b));
    }
    let ka = decode_key(input, a.offset(), a.len())?;
    let kb = decode_key(input, b.offset(), b.len())?;
    Ok(ka == kb)
}

fn check_duplicate_keys(input: &str, entries: &[Entry]) -> Result<(), Error> {
    for (idx, entry) in entries.iter().enumerate() {
        if entry.raw_kind() != KIND_OBJECT {
            continue;
        }
        let end = entry.subtree_end();
        let mut count = 0usize;
        let mut i = idx + 1;
        while i < end {
            count += 1;
            let value_idx = i + 1;
            i = entries[value_idx].subtree_end();
        }
        if count <= 1 {
            continue;
        }
        if count <= 16 {
            let mut a = idx + 1;
            while a < end {
                let ea = &entries[a];
                let mut b = entries[a + 1].subtree_end();
                while b < end {
                    let eb = &entries[b];
                    if keys_equal(input, ea, eb)? {
                        return Err(Error::at(
                            ErrorKind::DuplicateKey,
                            eb.offset(),
                            "duplicate object key",
                        ));
                    }
                    b = entries[b + 1].subtree_end();
                }
                a = entries[a + 1].subtree_end();
            }
        } else {
            let mut seen = HashSet::with_capacity(count);
            let mut i = idx + 1;
            while i < end {
                let key_entry = &entries[i];
                let key = decode_key(input, key_entry.offset(), key_entry.len())?.into_owned();
                if !seen.insert(key) {
                    return Err(Error::at(
                        ErrorKind::DuplicateKey,
                        key_entry.offset(),
                        "duplicate object key",
                    ));
                }
                i = entries[i + 1].subtree_end();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimated_entries_is_bounded_by_limits_and_a_fixed_cap() {
        assert_eq!(estimated_entries(600, usize::MAX), 100);
        assert_eq!(estimated_entries(1000, 10), 10);
        assert_eq!(
            estimated_entries(usize::MAX, usize::MAX),
            MAX_PRESIZED_ENTRIES
        );
    }

    #[test]
    fn index_capacity_is_released_when_far_above_entry_count() {
        // One 10 KB string: 2 entries, but the up-front estimate reserves far more.
        let text = format!("[\"{}\"]", "x".repeat(10_000));
        let entries = parse(&text, Limits::default()).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.capacity() <= entries.len() * 2);
    }
}
