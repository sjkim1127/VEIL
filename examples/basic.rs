use veil_format::{Document, Encoding};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"
    {
        name = "VEIL"
        version = 1
        active = true
    }
    "#;

    let doc = Document::parse(source)?;
    let name = doc.root().get("name")?.as_str()?;
    println!("{name}");
    println!("entries: {}", doc.entry_count());
    println!("canonical: {}", doc.encode(Encoding::Canonical));
    Ok(())
}
