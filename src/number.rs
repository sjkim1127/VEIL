use std::cmp::Ordering;

use crate::error::{Error, ErrorKind};
use crate::scanner;

/// A validated VEIL/JSON number that preserves its original lexical form.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Number(String);

impl Number {
    /// Parses and validates a number token.
    pub fn parse(raw: impl Into<String>) -> Result<Self, Error> {
        let raw = raw.into();
        let bytes = raw.as_bytes();
        let end = scanner::scan_number(bytes, 0)?;
        if end != bytes.len() {
            return Err(Error::at(
                ErrorKind::InvalidNumber,
                end,
                "unexpected characters after number",
            ));
        }
        Ok(Self(raw))
    }

    pub(crate) fn from_validated(raw: &str) -> Self {
        Self(raw.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Converts to `i64` only when the mathematical value is an exact integer
    /// in range. `"1.0"` and `"1e2"` succeed; `"1.5"` and `"1e100"` fail.
    pub fn as_i64(&self) -> Result<i64, Error> {
        parse_i64_raw(&self.0)
    }

    /// Converts to IEEE-754 binary64 with round-to-nearest (documented as
    /// potentially lossy). Values outside the finite range are an error.
    pub fn as_f64(&self) -> Result<f64, Error> {
        parse_f64_raw(&self.0)
    }

    /// Returns the deterministic canonical spelling defined by VEIL v0.1.
    pub fn canonical(&self) -> String {
        canonicalize(&self.0)
    }
}

pub(crate) fn parse_i64_raw(raw: &str) -> Result<i64, Error> {
    to_i64(raw).ok_or(Error::kind_only(
        ErrorKind::NumberConversion,
        "number is not an exact i64 value",
    ))
}

pub(crate) fn parse_f64_raw(raw: &str) -> Result<f64, Error> {
    let value = raw
        .parse::<f64>()
        .map_err(|_| Error::kind_only(ErrorKind::NumberConversion, "invalid number"))?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(Error::kind_only(
            ErrorKind::NumberConversion,
            "number is outside the finite f64 range",
        ))
    }
}

impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct Parts<'a> {
    neg: bool,
    int: &'a str,
    frac: &'a str,
    exp: &'a str,
}

fn split_parts(raw: &str) -> Parts<'_> {
    let bytes = raw.as_bytes();
    let mut pos = 0;
    let neg = bytes.first() == Some(&b'-');
    if neg {
        pos += 1;
    }
    let int_start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    let int = &raw[int_start..pos];
    let mut frac = "";
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let frac_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        frac = &raw[frac_start..pos];
    }
    let mut exp = "0";
    if matches!(bytes.get(pos), Some(b'e' | b'E')) {
        pos += 1;
        let exp_start = pos;
        if matches!(bytes.get(pos), Some(b'+' | b'-')) {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        exp = &raw[exp_start..pos];
    }
    Parts {
        neg,
        int,
        frac,
        exp,
    }
}

fn parse_exp_clamped(exp: &str) -> i64 {
    let mut bytes = exp.as_bytes();
    let mut neg = false;
    if let Some(b'-') = bytes.first() {
        neg = true;
        bytes = &bytes[1..];
    } else if let Some(b'+') = bytes.first() {
        bytes = &bytes[1..];
    }
    let mut value: i64 = 0;
    for &b in bytes {
        if !b.is_ascii_digit() {
            continue;
        }
        value = value.saturating_mul(10).saturating_add((b - b'0') as i64);
        if value > 1_000_000_000_000 {
            value = 1_000_000_000_000;
        }
    }
    if neg {
        -value
    } else {
        value
    }
}

fn combined_digit(int: &str, frac: &str, index: usize) -> Option<u8> {
    let ib = int.as_bytes();
    if index < ib.len() {
        Some(ib[index])
    } else {
        frac.as_bytes().get(index - ib.len()).copied()
    }
}

fn to_i64(raw: &str) -> Option<i64> {
    let parts = split_parts(raw);
    let int_len = parts.int.len();
    let frac_len = parts.frac.len();
    let total = int_len + frac_len;
    let mut lead = 0;
    while lead < total && combined_digit(parts.int, parts.frac, lead)? == b'0' {
        lead += 1;
    }
    if lead == total {
        return Some(0);
    }
    let mut sig_len = total - lead;
    let exp = parse_exp_clamped(parts.exp);
    let scale = exp - frac_len as i64;
    if scale < 0 {
        let need = -scale;
        if need > sig_len as i64 {
            return None;
        }
        let need = need as usize;
        for i in 0..need {
            if combined_digit(parts.int, parts.frac, total - 1 - i)? != b'0' {
                return None;
            }
        }
        sig_len -= need;
    }
    let append_zeros = if scale > 0 { scale as usize } else { 0 };
    if sig_len + append_zeros > 19 {
        return None;
    }
    let mut acc: u128 = 0;
    for i in 0..sig_len {
        let d = (combined_digit(parts.int, parts.frac, lead + i)? - b'0') as u128;
        acc = acc.checked_mul(10)?.checked_add(d)?;
    }
    for _ in 0..append_zeros {
        acc = acc.checked_mul(10)?;
    }
    let limit = if parts.neg {
        (i64::MAX as u128) + 1
    } else {
        i64::MAX as u128
    };
    if acc > limit {
        return None;
    }
    if parts.neg {
        if acc == (i64::MAX as u128) + 1 {
            Some(i64::MIN)
        } else {
            Some(-(acc as i64))
        }
    } else {
        Some(acc as i64)
    }
}

pub(crate) fn canonicalize_raw(raw: &str) -> String {
    canonicalize(raw)
}

fn canonicalize(raw: &str) -> String {
    let parts = split_parts(raw);
    let mut digits = String::with_capacity(parts.int.len() + parts.frac.len());
    digits.push_str(parts.int);
    digits.push_str(parts.frac);
    let Some(first_nonzero) = digits.bytes().position(|b| b != b'0') else {
        return "0".to_owned();
    };
    let Some(last_nonzero) = digits.bytes().rposition(|b| b != b'0') else {
        return "0".to_owned();
    };
    let trailing_zeros = digits.len() - 1 - last_nonzero;
    let significant = &digits[first_nonzero..=last_nonzero];
    let frac_len = parts.frac.len() as i64;
    let e_adjusted = add_exp_small(
        parts.exp,
        trailing_zeros as i64 - frac_len + significant.len() as i64 - 1,
    );
    let mut out = String::new();
    if parts.neg {
        out.push('-');
    }
    if let Some(e) = parse_small_i64(&e_adjusted) {
        if (-6..=20).contains(&e) {
            let point = e + 1;
            let len = significant.len() as i64;
            if point >= len {
                out.push_str(significant);
                for _ in 0..(point - len) {
                    out.push('0');
                }
            } else if point > 0 {
                let point = point as usize;
                out.push_str(&significant[..point]);
                out.push('.');
                out.push_str(&significant[point..]);
            } else {
                out.push_str("0.");
                for _ in 0..(-point) {
                    out.push('0');
                }
                out.push_str(significant);
            }
            return out;
        }
    }
    out.push(significant.as_bytes()[0] as char);
    if significant.len() > 1 {
        out.push('.');
        out.push_str(&significant[1..]);
    }
    out.push('e');
    out.push_str(&e_adjusted);
    out
}

fn parse_small_i64(s: &str) -> Option<i64> {
    if s.len() > 19 {
        return None;
    }
    s.parse::<i64>().ok()
}

fn normalize_exp(exp: &str) -> (bool, String) {
    let bytes = exp.as_bytes();
    let neg = bytes.first() == Some(&b'-');
    let start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = &exp[start..];
    let trimmed = digits.trim_start_matches('0');
    if trimmed.is_empty() {
        (false, "0".to_owned())
    } else {
        (neg, trimmed.to_owned())
    }
}

fn cmp_mag(a: &str, b: &str) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.as_bytes().cmp(b.as_bytes()))
}

fn add_mag(a: &str, b: &str) -> String {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = ab.len();
    let mut j = bb.len();
    let mut carry = 0u8;
    let mut out = Vec::with_capacity(ab.len().max(bb.len()) + 1);
    while i > 0 || j > 0 || carry > 0 {
        let da = if i > 0 {
            i -= 1;
            ab[i] - b'0'
        } else {
            0
        };
        let db = if j > 0 {
            j -= 1;
            bb[j] - b'0'
        } else {
            0
        };
        let sum = da + db + carry;
        out.push(b'0' + sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    String::from_utf8(out).expect("digits are ASCII")
}

fn sub_mag(a: &str, b: &str) -> String {
    // Requires a >= b.
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = ab.len();
    let mut j = bb.len();
    let mut borrow = 0i8;
    let mut out = Vec::with_capacity(ab.len());
    while i > 0 {
        i -= 1;
        let da = (ab[i] - b'0') as i8;
        let db = if j > 0 {
            j -= 1;
            (bb[j] - b'0') as i8
        } else {
            0
        };
        let mut diff = da - db - borrow;
        if diff < 0 {
            diff += 10;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(b'0' + diff as u8);
    }
    while out.len() > 1 && out.last() == Some(&b'0') {
        out.pop();
    }
    out.reverse();
    String::from_utf8(out).expect("digits are ASCII")
}

fn add_signed(neg_a: bool, mag_a: &str, neg_b: bool, mag_b: &str) -> (bool, String) {
    if mag_a == "0" {
        return (neg_b && mag_b != "0", mag_b.to_owned());
    }
    if mag_b == "0" {
        return (neg_a, mag_a.to_owned());
    }
    if neg_a == neg_b {
        (neg_a, add_mag(mag_a, mag_b))
    } else {
        match cmp_mag(mag_a, mag_b) {
            Ordering::Equal => (false, "0".to_owned()),
            Ordering::Greater => (neg_a, sub_mag(mag_a, mag_b)),
            Ordering::Less => (neg_b, sub_mag(mag_b, mag_a)),
        }
    }
}

fn add_exp_small(exp: &str, delta: i64) -> String {
    let (exp_neg, exp_mag) = normalize_exp(exp);
    let delta_neg = delta < 0;
    let delta_mag = delta.unsigned_abs().to_string();
    let (neg, mag) = add_signed(exp_neg, &exp_mag, delta_neg, &delta_mag);
    if neg && mag != "0" {
        format!("-{mag}")
    } else {
        mag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_i64_conversions() {
        assert_eq!(Number::parse("0").unwrap().as_i64().unwrap(), 0);
        assert_eq!(Number::parse("-0").unwrap().as_i64().unwrap(), 0);
        assert_eq!(Number::parse("42").unwrap().as_i64().unwrap(), 42);
        assert_eq!(Number::parse("1.0").unwrap().as_i64().unwrap(), 1);
        assert_eq!(Number::parse("1e2").unwrap().as_i64().unwrap(), 100);
        assert_eq!(
            Number::parse("9223372036854775807")
                .unwrap()
                .as_i64()
                .unwrap(),
            i64::MAX
        );
        assert_eq!(
            Number::parse("-9223372036854775808")
                .unwrap()
                .as_i64()
                .unwrap(),
            i64::MIN
        );
        assert!(Number::parse("1.5").unwrap().as_i64().is_err());
        assert!(Number::parse("9223372036854775808")
            .unwrap()
            .as_i64()
            .is_err());
        assert!(Number::parse("1e100").unwrap().as_i64().is_err());
        assert!(Number::parse("1e-100").unwrap().as_i64().is_err());
    }

    #[test]
    fn canonical_numbers() {
        let cases = [
            ("0", "0"),
            ("-0", "0"),
            ("-0.000", "0"),
            ("1.0", "1"),
            ("1000e-2", "10"),
            ("123.4500", "123.45"),
            ("0.000001", "0.000001"),
            ("1.5e-7", "1.5e-7"),
            ("1e20", "100000000000000000000"),
            ("1e21", "1e21"),
            ("-1.25", "-1.25"),
            (
                "1e999999999999999999999999999",
                "1e999999999999999999999999999",
            ),
        ];
        for (raw, expected) in cases {
            assert_eq!(Number::parse(raw).unwrap().canonical(), expected, "{raw}");
        }
    }
}
