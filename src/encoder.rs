use std::borrow::Cow;

use crate::document::Document;
use crate::index::entry::{
    Entry, KIND_ARRAY, KIND_BOOL, KIND_NULL, KIND_NUMBER, KIND_OBJECT, KIND_STRING,
};
use crate::number;
use crate::string::{self, is_identifier, write_escaped};
use crate::value::Value;

/// Serialization layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// Minimal whitespace, preserving source token spellings.
    Compact,
    /// Human-readable layout with two-space indentation.
    Pretty,
    /// Deterministic layout: sorted keys, normalized strings and numbers.
    Canonical,
}

pub(crate) fn encode_document(doc: &Document<'_>, mode: Encoding) -> String {
    let mut out = String::with_capacity(doc.source().len());
    match mode {
        Encoding::Canonical => write_canonical_ref(doc, 0, &mut out),
        Encoding::Pretty => write_pretty_ref(doc, 0, 0, &mut out),
        Encoding::Compact => write_compact_ref(doc, 0, &mut out),
    }
    out
}

pub(crate) fn encode_value_ref(doc: &Document<'_>, idx: usize, mode: Encoding) -> String {
    let mut out = String::new();
    match mode {
        Encoding::Canonical => write_canonical_ref(doc, idx, &mut out),
        Encoding::Pretty => write_pretty_ref(doc, idx, 0, &mut out),
        Encoding::Compact => write_compact_ref(doc, idx, &mut out),
    }
    out
}

pub(crate) fn encode_owned(value: &Value, mode: Encoding) -> String {
    let mut out = String::new();
    write_owned(value, mode, 0, &mut out);
    out
}

fn indent(depth: usize, out: &mut String) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_compact_ref(doc: &Document<'_>, idx: usize, out: &mut String) {
    let entries = doc.entries();
    let entry = &entries[idx];
    match entry.raw_kind() {
        KIND_OBJECT => {
            out.push('{');
            let end = entry.subtree_end();
            let mut i = idx + 1;
            let mut first = true;
            while i < end {
                if !first {
                    out.push(' ');
                }
                first = false;
                let key_entry = &entries[i];
                out.push_str(&doc.source()[key_entry.range()]);
                out.push('=');
                let value_idx = i + 1;
                write_compact_ref(doc, value_idx, out);
                i = entries[value_idx].subtree_end();
            }
            out.push('}');
        }
        KIND_ARRAY => {
            out.push('[');
            let end = entry.subtree_end();
            let mut i = idx + 1;
            let mut first = true;
            while i < end {
                if !first {
                    out.push(' ');
                }
                first = false;
                write_compact_ref(doc, i, out);
                i = entries[i].subtree_end();
            }
            out.push(']');
        }
        _ => write_scalar_ref(doc, entry, Encoding::Compact, out),
    }
}

fn write_pretty_ref(doc: &Document<'_>, idx: usize, depth: usize, out: &mut String) {
    let entries = doc.entries();
    let entry = &entries[idx];
    match entry.raw_kind() {
        KIND_OBJECT => {
            let end = entry.subtree_end();
            if idx + 1 == end {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let mut i = idx + 1;
            while i < end {
                indent(depth + 1, out);
                let key_entry = &entries[i];
                out.push_str(&doc.source()[key_entry.range()]);
                out.push_str(" = ");
                let value_idx = i + 1;
                write_pretty_ref(doc, value_idx, depth + 1, out);
                out.push('\n');
                i = entries[value_idx].subtree_end();
            }
            indent(depth, out);
            out.push('}');
        }
        KIND_ARRAY => {
            let end = entry.subtree_end();
            if idx + 1 == end {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            let mut i = idx + 1;
            while i < end {
                indent(depth + 1, out);
                write_pretty_ref(doc, i, depth + 1, out);
                out.push('\n');
                i = entries[i].subtree_end();
            }
            indent(depth, out);
            out.push(']');
        }
        _ => write_scalar_ref(doc, entry, Encoding::Pretty, out),
    }
}

fn write_scalar_ref(doc: &Document<'_>, entry: &Entry, mode: Encoding, out: &mut String) {
    if mode != Encoding::Canonical {
        out.push_str(&doc.source()[entry.range()]);
        return;
    }
    match entry.raw_kind() {
        KIND_STRING => {
            let decoded = string::decode_token(doc.source(), entry.offset(), entry.len())
                .expect("validated string");
            write_escaped(&decoded, out);
        }
        KIND_NUMBER => out.push_str(&number::canonicalize_raw(&doc.source()[entry.range()])),
        KIND_BOOL => out.push_str(if entry.is_true() { "true" } else { "false" }),
        KIND_NULL => out.push_str("null"),
        _ => unreachable!("scalar writer called for container"),
    }
}

fn collect_sorted_members<'d>(doc: &'d Document<'_>, idx: usize) -> Vec<(Cow<'d, str>, usize)> {
    let entries = doc.entries();
    let end = entries[idx].subtree_end();
    let mut members = Vec::new();
    let mut i = idx + 1;
    while i < end {
        let key_entry = &entries[i];
        let key = string::decode_key(doc.source(), key_entry.offset(), key_entry.len())
            .expect("validated key");
        let value_idx = i + 1;
        members.push((key, value_idx));
        i = entries[value_idx].subtree_end();
    }
    members.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    members
}

fn write_canonical_ref(doc: &Document<'_>, idx: usize, out: &mut String) {
    let entries = doc.entries();
    let entry = &entries[idx];
    match entry.raw_kind() {
        KIND_OBJECT => {
            out.push('{');
            let members = collect_sorted_members(doc, idx);
            for (position, (key, value_idx)) in members.into_iter().enumerate() {
                if position > 0 {
                    out.push(' ');
                }
                if is_identifier(&key) {
                    out.push_str(&key);
                } else {
                    write_escaped(&key, out);
                }
                out.push('=');
                write_canonical_ref(doc, value_idx, out);
            }
            out.push('}');
        }
        KIND_ARRAY => {
            out.push('[');
            let end = entry.subtree_end();
            let mut i = idx + 1;
            let mut first = true;
            while i < end {
                if !first {
                    out.push(' ');
                }
                first = false;
                write_canonical_ref(doc, i, out);
                i = entries[i].subtree_end();
            }
            out.push(']');
        }
        _ => write_scalar_ref(doc, entry, Encoding::Canonical, out),
    }
}

fn write_owned(value: &Value, mode: Encoding, depth: usize, out: &mut String) {
    let pretty = mode == Encoding::Pretty;
    let canonical = mode == Encoding::Canonical;
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => {
            if canonical {
                out.push_str(&number.canonical());
            } else {
                out.push_str(number.as_str());
            }
        }
        Value::String(text) => write_escaped(text, out),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            if pretty {
                out.push_str("[\n");
            } else {
                out.push('[');
            }
            for (index, item) in items.iter().enumerate() {
                if pretty {
                    indent(depth + 1, out);
                    write_owned(item, mode, depth + 1, out);
                    out.push('\n');
                } else {
                    if index > 0 {
                        out.push(' ');
                    }
                    write_owned(item, mode, depth + 1, out);
                }
            }
            if pretty {
                indent(depth, out);
            }
            out.push(']');
        }
        Value::Object(members) => {
            if members.is_empty() {
                out.push_str("{}");
                return;
            }
            if pretty {
                out.push_str("{\n");
            } else {
                out.push('{');
            }
            if canonical {
                let mut order: Vec<usize> = (0..members.len()).collect();
                order.sort_by(|&a, &b| members[a].0.as_bytes().cmp(members[b].0.as_bytes()));
                for (position, &member_idx) in order.iter().enumerate() {
                    let (key, member_value) = &members[member_idx];
                    write_owned_member(key, member_value, mode, depth, position > 0, out);
                }
            } else {
                for (position, (key, member_value)) in members.iter().enumerate() {
                    write_owned_member(key, member_value, mode, depth, position > 0, out);
                }
            }
            if pretty {
                indent(depth, out);
            }
            out.push('}');
        }
    }
}

fn write_owned_member(
    key: &str,
    value: &Value,
    mode: Encoding,
    depth: usize,
    not_first: bool,
    out: &mut String,
) {
    let pretty = mode == Encoding::Pretty;
    if pretty {
        indent(depth + 1, out);
    } else if not_first {
        out.push(' ');
    }
    if is_identifier(key) {
        out.push_str(key);
    } else {
        write_escaped(key, out);
    }
    if pretty {
        out.push_str(" = ");
    } else {
        out.push('=');
    }
    write_owned(value, mode, depth + 1, out);
    if pretty {
        out.push('\n');
    }
}
