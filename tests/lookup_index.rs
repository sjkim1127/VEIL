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
