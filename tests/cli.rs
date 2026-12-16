use std::io::Write;
use std::process::{Command, Stdio};

fn run_with_stdin(args: &[&str], input: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_veil"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn cli_encode_validate_and_decode_pipeline() {
    let json = r#"{"project":"VEIL","version":1,"tags":["a","b"]}"#;
    let encoded = run_with_stdin(&["encode"], json);
    assert!(
        encoded.status.success(),
        "{}",
        String::from_utf8_lossy(&encoded.stderr)
    );
    let veil = String::from_utf8(encoded.stdout).unwrap();
    assert_eq!(veil, "{project=\"VEIL\" version=1 tags=[\"a\" \"b\"]}\n");

    let validated = run_with_stdin(&["validate"], &veil);
    assert!(validated.status.success());
    assert!(validated.stdout.is_empty());

    let decoded = run_with_stdin(&["decode"], &veil);
    assert!(decoded.status.success());
    assert_eq!(
        String::from_utf8(decoded.stdout).unwrap(),
        format!("{json}\n")
    );

    let canonical = run_with_stdin(&["fmt", "--canonical"], &veil);
    assert!(canonical.status.success());
    assert_eq!(
        String::from_utf8(canonical.stdout).unwrap(),
        "{project=\"VEIL\" tags=[\"a\" \"b\"] version=1}\n"
    );
}

#[test]
fn cli_reports_errors_with_nonzero_status() {
    let invalid = run_with_stdin(&["validate"], "{a=}");
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("veil:"));
    let unknown = run_with_stdin(&["nope"], "");
    assert!(!unknown.status.success());
}

#[test]
fn cli_get_and_stats_read_files() {
    let path = std::env::temp_dir().join(format!("veil-cli-test-{}.veil", std::process::id()));
    std::fs::write(&path, "{ project = { name = \"VEIL\" } list = [10 20] }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_veil"))
        .args(["get", path.to_str().unwrap(), "project.name"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "\"VEIL\"\n");

    let output = Command::new(env!("CARGO_BIN_EXE_veil"))
        .args(["get", path.to_str().unwrap(), "list[1]"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "20\n");

    let output = Command::new(env!("CARGO_BIN_EXE_veil"))
        .args(["get", path.to_str().unwrap(), r#"["project"]"#])
        .output()
        .unwrap();
    assert!(output.status.success());

    let output = Command::new(env!("CARGO_BIN_EXE_veil"))
        .args(["stats", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("index_bytes:"));
    let _ = std::fs::remove_file(path);
}
