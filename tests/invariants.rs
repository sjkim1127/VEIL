use std::borrow::Cow;

use veil_format::{Document, Entry, ErrorKind, Kind};

#[test]
fn entry_layout_is_sixteen_bytes() {
    assert_eq!(std::mem::size_of::<Entry>(), 16);
}

#[test]
fn structural_index_matches_source_ranges() -> Result<(), Box<dyn std::error::Error>> {
    let source = "{a=1}";
    let doc = Document::parse(source)?;
    let entries = doc.entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(doc.entry_count(), 3);
    assert_eq!(entries[0].kind(), Kind::Object);
    assert_eq!(entries[0].range(), 0..5);
    assert_eq!(entries[0].subtree_end(), 3);
    assert_eq!(entries[1].kind(), Kind::Key);
    assert_eq!(entries[1].range(), 1..2);
    assert_eq!(entries[1].subtree_end(), 2);
    assert_eq!(entries[2].kind(), Kind::Number);
    assert_eq!(entries[2].range(), 3..4);
    assert_eq!(entries[2].subtree_end(), 3);
    doc.validate()?;
    Ok(())
}

#[test]
fn escaping_strings_is_zero_copy_when_possible() -> Result<(), Box<dyn std::error::Error>> {
    let source = "{\n  name = \"VEIL\"\n  esc = \"a\\nb\"\n}";
    let doc = Document::parse(source)?;
    let name = doc.root().get("name")?;
    let Cow::Borrowed(slice) = name.as_str()? else {
        panic!("unescaped string should be borrowed");
    };
    let base = source.as_ptr() as usize;
    let ptr = slice.as_ptr() as usize;
    assert!(ptr >= base && ptr + slice.len() <= base + source.len());
    assert_eq!(slice, "VEIL");
    let esc = doc.root().get("esc")?;
    assert!(matches!(esc.as_str()?, Cow::Owned(_)));
    assert_eq!(esc.as_str()?, "a\nb");
    assert_eq!(esc.raw(), "\"a\\nb\"");
    Ok(())
}

#[test]
fn lookup_handles_decoded_keys_arrays_and_errors() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse(r#"{"\u0061"=1 "a b"=2 arr=[10 20 30] nested={x=null}}"#)?;
    let root = doc.root();
    assert_eq!(root.get("a")?.as_i64()?, 1);
    assert_eq!(root.get("a b")?.as_i64()?, 2);
    assert_eq!(root.get("arr")?.at(2)?.as_i64()?, 30);
    assert_eq!(root.get("arr")?.count()?, 3);
    assert!(root.get("nested")?.get("x")?.is_null());
    assert_eq!(
        root.get("missing").unwrap_err().kind(),
        ErrorKind::KeyNotFound
    );
    assert_eq!(
        root.get("arr")?.at(3).unwrap_err().kind(),
        ErrorKind::IndexOutOfBounds
    );
    assert_eq!(root.at(0).unwrap_err().kind(), ErrorKind::TypeMismatch);
    assert_eq!(
        root.get("arr")?.get("x").unwrap_err().kind(),
        ErrorKind::TypeMismatch
    );
    assert_eq!(
        root.get("a")?.as_str().unwrap_err().kind(),
        ErrorKind::TypeMismatch
    );
    assert_eq!(
        root.get("a")?.as_bool().unwrap_err().kind(),
        ErrorKind::TypeMismatch
    );
    assert_eq!(
        root.get("a")?.count().unwrap_err().kind(),
        ErrorKind::TypeMismatch
    );
    Ok(())
}

#[test]
fn number_conversions_report_precision_and_range_errors() -> Result<(), Box<dyn std::error::Error>>
{
    let doc = Document::parse("{big=9223372036854775808 huge=1e400 tiny=1e-400}")?;
    let root = doc.root();
    assert_eq!(
        root.get("big")?.as_i64().unwrap_err().kind(),
        ErrorKind::NumberConversion
    );
    assert_eq!(
        root.get("huge")?.as_f64().unwrap_err().kind(),
        ErrorKind::NumberConversion
    );
    assert_eq!(root.get("huge")?.raw(), "1e400");
    assert_eq!(root.get("tiny")?.as_f64()?, 0.0);
    assert_eq!(root.get("tiny")?.raw(), "1e-400");
    Ok(())
}

#[test]
fn invalid_utf8_is_reported_by_from_bytes() {
    let err = Document::from_bytes(b"{\xFF}").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidUtf8);
    assert_eq!(err.offset(), Some(1));
}

#[test]
fn document_and_value_ref_views_are_consistent() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse("{a=[1 2 3] b={x=\"y\"}}")?;
    let items = doc.root().get("a")?;
    let owned = items.to_owned();
    assert_eq!(owned.encode(veil_format::Encoding::Compact), "[1 2 3]");
    assert_eq!(
        doc.root().get("b")?.encode(veil_format::Encoding::Compact),
        r#"{x="y"}"#
    );
    assert_eq!(
        doc.to_owned().encode(veil_format::Encoding::Pretty),
        doc.encode(veil_format::Encoding::Pretty)
    );
    Ok(())
}
