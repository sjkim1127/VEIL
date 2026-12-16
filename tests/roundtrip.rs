use veil_format::{json, Document, Encoding, Value};

#[test]
fn compact_pretty_and_canonical_outputs() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"{  name = "VEIL"  version=1 active = true }"#;
    let doc = Document::parse(source)?;
    assert_eq!(
        doc.encode(Encoding::Compact),
        r#"{name="VEIL" version=1 active=true}"#
    );
    assert_eq!(
        doc.encode(Encoding::Pretty),
        "{\n  name = \"VEIL\"\n  version = 1\n  active = true\n}"
    );
    assert_eq!(
        doc.encode(Encoding::Canonical),
        r#"{active=true name="VEIL" version=1}"#
    );
    let owned = doc.to_owned();
    assert_eq!(
        owned.encode(Encoding::Compact),
        doc.encode(Encoding::Compact)
    );
    assert_eq!(owned.encode(Encoding::Pretty), doc.encode(Encoding::Pretty));
    assert_eq!(
        owned.encode(Encoding::Canonical),
        doc.encode(Encoding::Canonical)
    );
    Ok(())
}

#[test]
fn canonical_normalizes_keys_strings_and_numbers() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"{ z = 1.0 a = -0.0 m = "a\/b" "B key" = { y = 1e3 x = 1.5e-7 } }"#;
    let doc = Document::parse(source)?;
    let canonical = doc.encode(Encoding::Canonical);
    assert_eq!(canonical, r#"{"B key"={x=1.5e-7 y=1000} a=0 m="a/b" z=1}"#);
    let reparsed = Document::parse(&canonical)?;
    assert_eq!(reparsed.encode(Encoding::Canonical), canonical);
    assert_eq!(doc.to_owned().encode(Encoding::Canonical), canonical);
    Ok(())
}

#[test]
fn compact_and_pretty_preserve_source_token_spellings() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"{ n = 1.0 s = "a\nb" }"#;
    let doc = Document::parse(source)?;
    let compact = doc.encode(Encoding::Compact);
    assert_eq!(compact, r#"{n=1.0 s="a\nb"}"#);
    let pretty = doc.encode(Encoding::Pretty);
    assert!(pretty.contains("n = 1.0"));
    assert!(pretty.contains(r#"s = "a\nb""#));
    let canonical = doc.encode(Encoding::Canonical);
    assert_eq!(canonical, "{n=1 s=\"a\\nb\"}");
    Ok(())
}

#[test]
fn pretty_nested_and_empty_containers() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::parse("{a=[1 {b=[]} ] c={}}")?;
    assert_eq!(
        doc.encode(Encoding::Pretty),
        "{\n  a = [\n    1\n    {\n      b = []\n    }\n  ]\n  c = {}\n}"
    );
    assert_eq!(doc.encode(Encoding::Compact), "{a=[1 {b=[]}] c={}}");
    assert_eq!(doc.encode(Encoding::Canonical), "{a=[1 {b=[]}] c={}}");
    Ok(())
}

#[test]
fn json_roundtrip_preserves_values_and_number_spelling() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"{"a":[1,2.50,true,null,"x\n"],"b":{"k":"v"},"n":1e10}"#;
    let value = json::from_json(source)?;
    assert_eq!(
        json::to_json(&value),
        "{\"a\":[1,2.50,true,null,\"x\\n\"],\"b\":{\"k\":\"v\"},\"n\":1e10}"
    );
    let veil = value.encode(Encoding::Compact);
    let doc = Document::parse(&veil)?;
    assert_eq!(doc.to_owned(), value);
    assert_eq!(json::to_json(&doc.to_owned()), json::to_json(&value));
    assert_eq!(json::from_json(&json::to_json(&value))?, value);
    Ok(())
}

#[test]
fn json_duplicate_keys_and_syntax_errors_are_rejected() {
    assert!(json::from_json(r#"{"a":1,"a":2}"#).is_err());
    for source in ["", "{", "[1,]", "{\"a\" 1}", "{'a':1}", "1 2", "01"] {
        assert!(json::from_json(source).is_err(), "{source}");
    }
}

#[test]
fn owned_values_encode_valid_veil() -> Result<(), Box<dyn std::error::Error>> {
    let value = Value::Object(vec![
        (
            "z".to_owned(),
            Value::Number(veil_format::Number::parse("-0.0")?),
        ),
        (
            "a b".to_owned(),
            Value::Array(vec![
                Value::Bool(true),
                Value::Null,
                Value::String("tab\tnul\u{0}".to_owned()),
            ]),
        ),
    ]);
    let canonical = value.encode(Encoding::Canonical);
    assert_eq!(canonical, "{\"a b\"=[true null \"tab\\tnul\\u0000\"] z=0}");
    assert_eq!(
        Document::parse(&canonical)?
            .to_owned()
            .encode(Encoding::Canonical),
        canonical
    );
    Ok(())
}
