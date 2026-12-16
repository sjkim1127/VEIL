use std::borrow::Cow;
use std::fmt::Write as _;

use veil_format::{validate, Document, Encoding, ErrorKind, Limits};

const SAMPLE: &str = r#"
{
  project = "VEIL"
  version = "0.1.0"
  language = "Rust"
  stable = false

  features = [
    "simd"
    "zero-copy"
    "indexing"
  ]

  performance = {
    threads = 4
    target_gbps = 1.0
  }

  maintainers = [
    { name = "Alice" role = "Developer" }
    { name = "Bob" role = "Contributor" }
  ]
}
"#;

#[test]
fn sample_document_supports_borrowed_access() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse(SAMPLE)?;
    let root = doc.root();
    assert_eq!(root.kind(), veil_format::Kind::Object);
    assert_eq!(root.count()?, 7);
    assert_eq!(root.get("project")?.as_str()?, "VEIL");
    assert_eq!(root.get("version")?.as_str()?, "0.1.0");
    assert_eq!(root.get("language")?.as_str()?, "Rust");
    assert!(!root.get("stable")?.as_bool()?);
    let features = root.get("features")?;
    assert_eq!(features.count()?, 3);
    assert_eq!(features.at(1)?.as_str()?, "zero-copy");
    assert_eq!(root.get("performance")?.get("threads")?.as_i64()?, 4);
    assert_eq!(root.get("performance")?.get("target_gbps")?.as_f64()?, 1.0);
    let maintainers = root.get("maintainers")?;
    assert_eq!(maintainers.at(1)?.get("role")?.as_str()?, "Contributor");
    doc.validate()?;
    validate(SAMPLE)?;
    Ok(())
}

#[test]
fn layouts_of_the_same_data_are_equivalent() -> Result<(), Box<dyn std::error::Error>> {
    let compact = Document::parse(r#"{name="VEIL" version=1 active=true}"#)?;
    let pretty = Document::parse("{\n  name = \"VEIL\"\n  version = 1\n  active = true\n}")?;
    assert_eq!(compact.to_owned(), pretty.to_owned());
    assert_eq!(
        compact.encode(Encoding::Canonical),
        pretty.encode(Encoding::Canonical)
    );
    Ok(())
}

#[test]
fn every_value_kind_and_key_form() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse(
        r#"{ _a-b1 = null flag = true off = false n = -1.25 s = "hi" a = [1 "x" []] o = {} "spaced key" = 2 }"#,
    )?;
    let root = doc.root();
    assert!(root.get("_a-b1")?.is_null());
    assert!(root.get("flag")?.as_bool()?);
    assert!(!root.get("off")?.as_bool()?);
    assert_eq!(root.get("n")?.as_f64()?, -1.25);
    assert_eq!(root.get("s")?.as_str()?, "hi");
    assert_eq!(root.get("a")?.count()?, 3);
    assert!(root.get("a")?.at(2)?.count()?.eq(&0));
    assert_eq!(root.get("o")?.count()?, 0);
    assert_eq!(root.get("spaced key")?.as_i64()?, 2);
    Ok(())
}

#[test]
fn strings_and_unicode_escapes() -> Result<(), Box<dyn std::error::Error>> {
    let doc =
        Document::parse(r#"{ s = "\u0041\u00e9\ud83d\ude00\n\t\"\\\/\u0000" plain = "héllo" }"#)?;
    let expected = "Aé😀\n\t\"\\/\u{0000}";
    let value = doc.root().get("s")?;
    assert_eq!(value.as_str()?, expected);
    assert!(matches!(value.as_str()?, Cow::Owned(_)));
    let plain = doc.root().get("plain")?;
    assert_eq!(plain.as_str()?, "héllo");
    assert!(matches!(plain.as_str()?, Cow::Borrowed(_)));
    Ok(())
}

#[test]
fn numbers_preserve_raw_spelling() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse("{a=1e10 b=-1.25 c=1.0 d=1e2 e=-0}")?;
    let root = doc.root();
    assert_eq!(root.get("a")?.raw(), "1e10");
    assert_eq!(root.get("a")?.as_f64()?, 1e10);
    assert_eq!(root.get("b")?.raw(), "-1.25");
    assert_eq!(root.get("b")?.as_f64()?, -1.25);
    assert_eq!(root.get("c")?.as_i64()?, 1);
    assert_eq!(root.get("d")?.as_i64()?, 100);
    assert_eq!(root.get("e")?.as_i64()?, 0);
    assert!(root.get("b")?.as_i64().is_err());
    Ok(())
}

#[test]
fn only_veil_whitespace_is_allowed() -> Result<(), Box<dyn std::error::Error>> {
    assert!(Document::parse("{\ta=1\r\n b=2 }").is_ok());
    assert!(Document::parse("[\r1\t2\n3 ]").is_ok());
    assert_eq!(
        Document::parse("{\u{000C}a=1}").unwrap_err().kind(),
        ErrorKind::UnexpectedByte
    );
    assert_eq!(
        Document::parse("{\u{00A0}a=1}").unwrap_err().kind(),
        ErrorKind::UnexpectedByte
    );
    Ok(())
}

#[test]
fn limits_are_enforced() {
    let depth = Limits {
        max_depth: 2,
        ..Limits::default()
    };
    assert!(Document::parse_with_limits("[[1]]", depth).is_ok());
    assert_eq!(
        Document::parse_with_limits("[[[1]]]", depth)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
    let entries = Limits {
        max_entries: 3,
        ..Limits::default()
    };
    assert_eq!(
        Document::parse_with_limits("[1 2 3]", entries)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
    let strings = Limits {
        max_string_bytes: 4,
        ..Limits::default()
    };
    assert!(Document::parse_with_limits(r#""ab""#, strings).is_ok());
    assert_eq!(
        Document::parse_with_limits(r#""abc""#, strings)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
    let bytes = Limits {
        max_document_bytes: 4,
        ..Limits::default()
    };
    assert_eq!(
        Document::parse_with_limits("{a=1}", bytes)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
}

#[test]
fn duplicate_keys_are_rejected_after_decoding() {
    let cases = [
        "{a=1 a=2}",
        r#"{"a"=1 a=2}"#,
        r#"{"\u0061"=1 "a"=2}"#,
        r#"{a={x=1} b={x=2} a=3}"#,
    ];
    for source in cases {
        let err = Document::parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::DuplicateKey, "{source}");
    }
    assert!(Document::parse("{a={x=1} b={x=2}}").is_ok());

    let mut big = String::from("{");
    for i in 0..24 {
        if i > 0 {
            big.push(' ');
        }
        write!(big, "k{i}={i}").unwrap();
    }
    big.push('}');
    let doc = Document::parse(&big).unwrap();
    assert_eq!(doc.root().count().unwrap(), 24);
    let duplicate = format!("{}{}", &big[..big.len() - 1], " k23=0}");
    assert_eq!(
        Document::parse(&duplicate).unwrap_err().kind(),
        ErrorKind::DuplicateKey
    );
}
