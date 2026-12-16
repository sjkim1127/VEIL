use veil_format::{Document, Error, ValueRef};

fn array_text(n: usize) -> String {
    let items: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    format!("[{}]", items.join(" "))
}

fn object_text(n: usize) -> String {
    let members: Vec<String> = (0..n).map(|i| format!("k{i} = {i}")).collect();
    format!("{{ {} }}", members.join(" "))
}

/// Same raw text on success, same error kind on failure.
fn same(a: Result<ValueRef<'_, '_>, Error>, b: Result<ValueRef<'_, '_>, Error>) {
    match (a, b) {
        (Ok(x), Ok(y)) => assert_eq!(x.raw(), y.raw()),
        (Err(x), Err(y)) => assert_eq!(x.kind(), y.kind()),
        (x, y) => panic!("linear {x:?} vs indexed {y:?}"),
    }
}

#[test]
fn indexed_matches_linear_on_generated_documents() {
    for n in [0usize, 1, 15, 16, 17, 1000] {
        let text = format!("{{ arr = {} obj = {} }}", array_text(n), object_text(n));
        let doc = Document::parse(&text).unwrap();
        let lookup = doc.build_lookup();
        let arr = doc.root().get("arr").unwrap();
        let obj = doc.root().get("obj").unwrap();

        assert_eq!(
            arr.count().unwrap(),
            arr.count_indexed(&lookup).unwrap(),
            "n={n}"
        );
        assert_eq!(
            obj.count().unwrap(),
            obj.count_indexed(&lookup).unwrap(),
            "n={n}"
        );
        for i in 0..=n {
            same(arr.at(i), arr.at_indexed(&lookup, i));
        }
        for i in 0..n {
            let key = format!("k{i}");
            same(obj.get(&key), obj.get_indexed(&lookup, &key));
        }
        same(obj.get("missing"), obj.get_indexed(&lookup, "missing"));
        same(
            doc.root().get("arr"),
            doc.root().get_indexed(&lookup, "arr"),
        );
    }
}

#[test]
fn escaped_keys_found_by_decoded_form() {
    let mut members: Vec<String> = (0..20).map(|i| format!("k{i} = {i}")).collect();
    members.push(r#""a" = "found""#.to_string());
    let text = format!("{{ {} }}", members.join(" "));
    let doc = Document::parse(&text).unwrap();
    let lookup = doc.build_lookup();
    let root = doc.root();
    assert_eq!(root.get("a").unwrap().as_str().unwrap(), "found");
    assert_eq!(
        root.get_indexed(&lookup, "a").unwrap().as_str().unwrap(),
        "found"
    );
}

fn check_tree(v: ValueRef<'_, '_>, lookup: &veil_format::Lookup) {
    match v.kind() {
        veil_format::Kind::Array => {
            let n = v.count().unwrap();
            assert_eq!(v.count_indexed(lookup).unwrap(), n);
            for i in 0..n {
                same(v.at(i), v.at_indexed(lookup, i));
                check_tree(v.at_indexed(lookup, i).unwrap(), lookup);
            }
        }
        veil_format::Kind::Object => {
            let n = v.count().unwrap();
            assert_eq!(v.count_indexed(lookup).unwrap(), n);
            for i in 0..n {
                let key = format!("k{i}");
                same(v.get(&key), v.get_indexed(lookup, &key));
                check_tree(v.get_indexed(lookup, &key).unwrap(), lookup);
            }
        }
        _ => {}
    }
}

#[test]
fn nested_containers_and_counts() {
    let inner: Vec<String> = (0..20)
        .map(|i| {
            format!(
                "{{ {} }}",
                (0..20)
                    .map(|k| format!("k{k} = [{i} {k}]"))
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        })
        .collect();
    let outer: Vec<String> = (0..20)
        .map(|k| format!("k{k} = [{}]", inner.join(" ")))
        .collect();
    let text = format!("{{ {} }}", outer.join(" "));
    let doc = Document::parse(&text).unwrap();
    let lookup = doc.build_lookup();
    check_tree(doc.root(), &lookup);
}

#[test]
fn type_mismatch_errors_match() {
    let doc = Document::parse("{ a = [1 2 3] b = 7 }").unwrap();
    let lookup = doc.build_lookup();
    let root = doc.root();
    let arr = root.get("a").unwrap();
    let num = root.get("b").unwrap();
    same(arr.get("x"), arr.get_indexed(&lookup, "x"));
    same(root.at(0), root.at_indexed(&lookup, 0));
    assert_eq!(
        num.count().unwrap_err().kind(),
        num.count_indexed(&lookup).unwrap_err().kind()
    );
}

#[test]
fn lookup_reports_heap_bytes() {
    let text = array_text(1000);
    let doc = Document::parse(&text).unwrap();
    let lookup = doc.build_lookup();
    assert!(lookup.heap_bytes() >= 1000 * 4);
    let small = Document::parse("[1 2 3]").unwrap();
    assert_eq!(small.build_lookup().heap_bytes(), 0);
}

#[test]
fn lookup_from_another_document_agrees_with_linear_access() {
    let big_obj = format!(
        "{{ {} }}",
        (0..32)
            .map(|i| format!("k{i} = {i}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let big_arr32 = array_text(32);
    let big_arr40 = array_text(40);
    let d_obj = Document::parse(&big_obj).unwrap();
    let d_a32 = Document::parse(&big_arr32).unwrap();
    let d_a40 = Document::parse(&big_arr40).unwrap();
    let small_obj = Document::parse("{ a = 1 }").unwrap();
    let small_arr = Document::parse("[1 2]").unwrap();

    // A Lookup built for a different document must never panic or lie.
    let lk_obj = d_obj.build_lookup();
    same(
        small_obj.root().get("k5"),
        small_obj.root().get_indexed(&lk_obj, "k5"),
    );
    same(
        small_obj.root().get("a"),
        small_obj.root().get_indexed(&lk_obj, "a"),
    );

    let lk32 = d_a32.build_lookup();
    for i in [0usize, 1, 20, 35, 39, 40] {
        same(
            small_arr.root().at(i),
            small_arr.root().at_indexed(&lk32, i),
        );
        same(d_a40.root().at(i), d_a40.root().at_indexed(&lk32, i));
    }
    assert_eq!(
        small_arr.root().count().unwrap(),
        small_arr.root().count_indexed(&lk32).unwrap()
    );
    assert_eq!(
        d_a40.root().count().unwrap(),
        d_a40.root().count_indexed(&lk32).unwrap()
    );
}

#[test]
fn tabulation_starts_at_sixteen_children() {
    let fifteen = array_text(15);
    let sixteen = array_text(16);
    assert_eq!(
        Document::parse(&fifteen)
            .unwrap()
            .build_lookup()
            .heap_bytes(),
        0
    );
    assert!(
        Document::parse(&sixteen)
            .unwrap()
            .build_lookup()
            .heap_bytes()
            > 0
    );
}
