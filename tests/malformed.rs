use veil_format::{Document, ErrorKind};

#[test]
fn malformed_documents_return_structured_errors() {
    let cases: &[(&str, ErrorKind)] = &[
        ("", ErrorKind::UnexpectedEof),
        ("  \n\t", ErrorKind::UnexpectedEof),
        ("{", ErrorKind::UnexpectedEof),
        ("[", ErrorKind::UnexpectedEof),
        ("\"abc", ErrorKind::UnexpectedEof),
        ("{} {}", ErrorKind::TrailingData),
        ("1 2", ErrorKind::TrailingData),
        ("{a=1,}", ErrorKind::UnexpectedByte),
        ("[1,2]", ErrorKind::UnexpectedByte),
        ("{a=1;b=2}", ErrorKind::UnexpectedByte),
        ("{a=1b=2}", ErrorKind::UnexpectedByte),
        ("[1\"a\"]", ErrorKind::UnexpectedByte),
        ("{=1}", ErrorKind::UnexpectedByte),
        ("{a 1}", ErrorKind::UnexpectedByte),
        ("{a=}", ErrorKind::UnexpectedByte),
        ("{a==1}", ErrorKind::UnexpectedByte),
        ("{-a=1}", ErrorKind::UnexpectedByte),
        ("{1=2}", ErrorKind::UnexpectedByte),
        ("{a.b=1}", ErrorKind::UnexpectedByte),
        ("{a=foo}", ErrorKind::UnexpectedByte),
        ("{a=truex}", ErrorKind::UnexpectedByte),
        ("foo", ErrorKind::UnexpectedByte),
        ("True", ErrorKind::UnexpectedByte),
        ("\"bad\\x\"", ErrorKind::InvalidEscape),
        ("\"bad\\u12G4\"", ErrorKind::InvalidUnicodeEscape),
        ("\"\\uD800\"", ErrorKind::InvalidUnicodeEscape),
        ("\"\\uDC00\"", ErrorKind::InvalidUnicodeEscape),
        ("\"\\uD800\\u0041\"", ErrorKind::InvalidUnicodeEscape),
        ("\"a\nb\"", ErrorKind::InvalidString),
        ("\"a\tb\"", ErrorKind::InvalidString),
        ("\"a\u{0001}b\"", ErrorKind::InvalidString),
        ("01", ErrorKind::InvalidNumber),
        ("-", ErrorKind::InvalidNumber),
        ("1.", ErrorKind::InvalidNumber),
        ("1e", ErrorKind::InvalidNumber),
        ("1e+", ErrorKind::InvalidNumber),
        ("+1", ErrorKind::UnexpectedByte),
        (".5", ErrorKind::UnexpectedByte),
        ("NaN", ErrorKind::UnexpectedByte),
        ("Infinity", ErrorKind::UnexpectedByte),
        ("1_000", ErrorKind::TrailingData),
        ("0x10", ErrorKind::TrailingData),
        ("\u{FEFF}{}", ErrorKind::UnexpectedByte),
    ];
    for (source, kind) in cases {
        let err = Document::parse(source).unwrap_err();
        assert_eq!(err.kind(), *kind, "input: {source:?}, error: {err}");
        if let Some(offset) = err.offset() {
            assert!(
                offset <= source.len(),
                "offset out of bounds for {source:?}"
            );
        }
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn invalid_utf8_is_rejected_at_the_first_bad_byte() {
    let err = Document::from_bytes(b"{\"a\"=\"\xFF\"}").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidUtf8);
    assert_eq!(err.offset(), Some(6));
    let err = Document::from_bytes(b"\xC3\x28").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidUtf8);
    assert_eq!(err.offset(), Some(0));
}

#[test]
fn empty_containers_and_minimal_documents_are_valid() {
    for source in [
        "{}", "[]", "null", "true", "false", "0", "\"\"", "{a={}}", "[[]]",
    ] {
        assert!(Document::parse(source).is_ok(), "{source}");
    }
}
