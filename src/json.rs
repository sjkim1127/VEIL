//! Conversion between VEIL's owned value model and JSON.

use crate::error::{Error, ErrorKind};
use crate::limits::Limits;
use crate::number::Number;
use crate::scanner::{scan_number, scan_string, skip_ws};
use crate::string::{self, write_escaped};
use crate::value::Value;

/// Encodes an owned value as compact JSON.
pub fn to_json(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(number.as_str()),
        Value::String(text) => write_escaped(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Value::Object(members) => {
            out.push('{');
            for (index, (key, member_value)) in members.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_escaped(key, out);
                out.push(':');
                write_json(member_value, out);
            }
            out.push('}');
        }
    }
}

/// Parses JSON into the owned VEIL value model. Object keys must be unique.
pub fn from_json(source: &str) -> Result<Value, Error> {
    from_json_with_limits(source, Limits::default())
}

pub fn from_json_with_limits(source: &str, limits: Limits) -> Result<Value, Error> {
    if source.len() > limits.max_document_bytes {
        return Err(Error::kind_only(
            ErrorKind::LimitExceeded,
            "JSON input exceeds maximum byte size",
        ));
    }
    let mut parser = JsonParser {
        input: source,
        bytes: source.as_bytes(),
        pos: 0,
        limits,
    };
    let value = parser.parse_value(0)?;
    let end = skip_ws(parser.bytes, parser.pos);
    if end != parser.bytes.len() {
        return Err(Error::at(
            ErrorKind::TrailingData,
            end,
            "unexpected data after JSON value",
        ));
    }
    Ok(value)
}

struct JsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
    limits: Limits,
}

impl JsonParser<'_> {
    fn json_error(&self, offset: usize, detail: &'static str) -> Error {
        Error::at(ErrorKind::Json, offset, detail)
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, Error> {
        self.pos = skip_ws(self.bytes, self.pos);
        let Some(&b) = self.bytes.get(self.pos) else {
            return Err(Error::at(
                ErrorKind::UnexpectedEof,
                self.pos,
                "expected JSON value",
            ));
        };
        match b {
            b'{' => {
                if depth >= self.limits.max_depth {
                    return Err(Error::at(
                        ErrorKind::LimitExceeded,
                        self.pos,
                        "maximum nesting depth exceeded",
                    ));
                }
                self.parse_object(depth + 1)
            }
            b'[' => {
                if depth >= self.limits.max_depth {
                    return Err(Error::at(
                        ErrorKind::LimitExceeded,
                        self.pos,
                        "maximum nesting depth exceeded",
                    ));
                }
                self.parse_array(depth + 1)
            }
            b'"' => self.parse_string().map(Value::String),
            b't' => self.parse_literal(b"true", Value::Bool(true)),
            b'f' => self.parse_literal(b"false", Value::Bool(false)),
            b'n' => self.parse_literal(b"null", Value::Null),
            b'-' | b'0'..=b'9' => {
                let end = scan_number(self.bytes, self.pos)?;
                let raw = &self.input[self.pos..end];
                self.pos = end;
                Ok(Value::Number(Number::from_validated(raw)))
            }
            _ => Err(self.json_error(self.pos, "expected JSON value")),
        }
    }

    fn parse_literal(&mut self, literal: &[u8], value: Value) -> Result<Value, Error> {
        if self.bytes[self.pos..].starts_with(literal) {
            self.pos += literal.len();
            Ok(value)
        } else {
            Err(self.json_error(self.pos, "invalid JSON literal"))
        }
    }

    fn parse_string(&mut self) -> Result<String, Error> {
        let start = self.pos;
        let (end, _) = scan_string(self.bytes, start)?;
        if end - start > self.limits.max_string_bytes {
            return Err(Error::at(
                ErrorKind::LimitExceeded,
                start,
                "string exceeds maximum length",
            ));
        }
        self.pos = end;
        let decoded = string::decode_token(self.input, start, end - start)?;
        Ok(decoded.into_owned())
    }

    fn parse_object(&mut self, level: usize) -> Result<Value, Error> {
        self.pos += 1; // consume '{'
        self.pos = skip_ws(self.bytes, self.pos);
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(Value::Object(Vec::new()));
        }
        let mut members: Vec<(String, Value)> = Vec::new();
        loop {
            self.pos = skip_ws(self.bytes, self.pos);
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(self.json_error(self.pos, "expected JSON object key"));
            }
            let key_start = self.pos;
            let key = self.parse_string()?;
            if members.iter().any(|(existing, _)| existing == &key) {
                return Err(Error::at(
                    ErrorKind::DuplicateKey,
                    key_start,
                    "duplicate object key",
                ));
            }
            self.pos = skip_ws(self.bytes, self.pos);
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err(self.json_error(self.pos, "expected ':'"));
            }
            self.pos += 1;
            let value = self.parse_value(level)?;
            members.push((key, value));
            self.pos = skip_ws(self.bytes, self.pos);
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(members));
                }
                _ => return Err(self.json_error(self.pos, "expected ',' or '}'")),
            }
        }
    }

    fn parse_array(&mut self, level: usize) -> Result<Value, Error> {
        self.pos += 1; // consume '['
        self.pos = skip_ws(self.bytes, self.pos);
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(Value::Array(Vec::new()));
        }
        let mut items = Vec::new();
        loop {
            let value = self.parse_value(level)?;
            items.push(value);
            self.pos = skip_ws(self.bytes, self.pos);
            match self.bytes.get(self.pos) {
                Some(&b',') => self.pos += 1,
                Some(&b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.json_error(self.pos, "expected ',' or ']'")),
            }
        }
    }
}
