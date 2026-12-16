use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use veil_format::{json, Document, Encoding, Kind, Value};

const USAGE: &str = "\
veil - Vectorized Encoding with Indexed Layout

Usage:
  veil encode [--pretty] [-o FILE] [FILE]
  veil decode [-o FILE] [FILE]
  veil validate [FILE]
  veil fmt [--pretty|--compact|--canonical] [-w|-o FILE] [FILE]
  veil inspect [FILE]
  veil get FILE PATH
  veil stats [FILE]
  veil bench [--iters N] FILE

FILE defaults to stdin; '-' also denotes stdin. Output defaults to stdout.
PATH uses bare keys and dots (project.name), array indices (items[0]) and
quoted keys ([\"key.with.dots\"]).";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("veil: {message}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args_os();
    let _program = args.next();
    let Some(command) = args.next() else {
        return Err("missing command (try 'veil --help')".to_owned());
    };
    let command = command.to_string_lossy();
    match command.as_ref() {
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            Ok(())
        }
        "--version" | "-V" => {
            println!("veil {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "encode" => cmd_encode(args),
        "decode" => cmd_decode(args),
        "validate" => cmd_validate(args),
        "fmt" => cmd_fmt(args),
        "inspect" => cmd_inspect(args),
        "get" => cmd_get(args),
        "stats" => cmd_stats(args),
        "bench" => cmd_bench(args),
        other => Err(format!("unknown command '{other}' (try 'veil --help')")),
    }
}

fn read_input(path: Option<&Path>) -> Result<Vec<u8>, String> {
    match path {
        None => read_stdin(),
        Some(path) if path.as_os_str() == "-" => read_stdin(),
        Some(path) => {
            fs::read(path).map_err(|err| format!("failed to read {}: {err}", path.display()))
        }
    }
}

fn read_stdin() -> Result<Vec<u8>, String> {
    let mut buffer = Vec::new();
    io::stdin()
        .read_to_end(&mut buffer)
        .map_err(|err| format!("failed to read stdin: {err}"))?;
    Ok(buffer)
}

fn write_output(path: Option<&Path>, data: &[u8]) -> Result<(), String> {
    match path {
        Some(path) if path.as_os_str() != "-" => fs::write(path, data)
            .map_err(|err| format!("failed to write {}: {err}", path.display())),
        _ => {
            let stdout = io::stdout();
            let mut lock = stdout.lock();
            lock.write_all(data)
                .and_then(|_| lock.flush())
                .map_err(|err| format!("failed to write stdout: {err}"))
        }
    }
}

fn parse_document(bytes: &[u8]) -> Result<Document<'_>, String> {
    Document::from_bytes(bytes).map_err(|err| err.to_string())
}

fn text_arg(arg: &OsString) -> Result<&str, String> {
    arg.to_str()
        .ok_or_else(|| "arguments must be valid UTF-8".to_owned())
}

fn cmd_encode(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut pretty = false;
    let mut output: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match text_arg(&arg)? {
            "--pretty" => pretty = true,
            "-o" | "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing value for -o".to_owned())?;
                output = Some(PathBuf::from(value));
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    let bytes = read_input(input.as_deref())?;
    let source = std::str::from_utf8(&bytes).map_err(|err| format!("invalid UTF-8: {err}"))?;
    let value = json::from_json(source).map_err(|err| err.to_string())?;
    let mode = if pretty {
        Encoding::Pretty
    } else {
        Encoding::Compact
    };
    let mut encoded = value.encode(mode);
    encoded.push('\n');
    write_output(output.as_deref(), encoded.as_bytes())
}

fn cmd_decode(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut output: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match text_arg(&arg)? {
            "-o" | "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing value for -o".to_owned())?;
                output = Some(PathBuf::from(value));
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    let bytes = read_input(input.as_deref())?;
    let doc = parse_document(&bytes)?;
    let mut encoded = json::to_json(&doc.to_owned());
    encoded.push('\n');
    write_output(output.as_deref(), encoded.as_bytes())
}

fn cmd_validate(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    for arg in args.by_ref() {
        match text_arg(&arg)? {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    let bytes = read_input(input.as_deref())?;
    parse_document(&bytes)?;
    Ok(())
}

fn cmd_fmt(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut mode = Encoding::Pretty;
    let mut write_in_place = false;
    let mut output: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match text_arg(&arg)? {
            "--pretty" => mode = Encoding::Pretty,
            "--compact" => mode = Encoding::Compact,
            "--canonical" => mode = Encoding::Canonical,
            "-w" | "--write" => write_in_place = true,
            "-o" | "--output" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing value for -o".to_owned())?;
                output = Some(PathBuf::from(value));
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    if write_in_place && output.is_some() {
        return Err("cannot use --write and --output together".to_owned());
    }
    if write_in_place {
        match input.as_deref() {
            Some(path) if path.as_os_str() != "-" => {}
            _ => return Err("--write requires an input file".to_owned()),
        }
    }
    let bytes = read_input(input.as_deref())?;
    let doc = parse_document(&bytes)?;
    let mut encoded = doc.encode(mode);
    encoded.push('\n');
    let target = if write_in_place {
        input.as_deref()
    } else {
        output.as_deref()
    };
    write_output(target, encoded.as_bytes())
}

fn cmd_inspect(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    for arg in args.by_ref() {
        match text_arg(&arg)? {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    let bytes = read_input(input.as_deref())?;
    let doc = parse_document(&bytes)?;
    println!(
        "bytes={} entries={} root={}",
        bytes.len(),
        doc.entry_count(),
        doc.root().kind().as_str()
    );
    println!("#      offset    len  subtree_end  kind    flags");
    for (i, entry) in doc.entries().iter().enumerate() {
        println!(
            "{i:>5} {:>9} {:>6} {:>11}  {:<7} {:#04x}",
            entry.offset(),
            entry.len(),
            entry.subtree_end(),
            entry.kind().as_str(),
            entry.flags()
        );
    }
    Ok(())
}

fn cmd_stats(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    for arg in args.by_ref() {
        match text_arg(&arg)? {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    let bytes = read_input(input.as_deref())?;
    let doc = parse_document(&bytes)?;
    let mut counts = [0usize; 7];
    let mut stack: Vec<usize> = Vec::new();
    let mut max_depth = 0usize;
    for (i, entry) in doc.entries().iter().enumerate() {
        while stack.last().is_some_and(|&end| end <= i) {
            stack.pop();
        }
        let kind = entry.kind();
        let index = match kind {
            Kind::Null => 0,
            Kind::Bool => 1,
            Kind::Number => 2,
            Kind::String => 3,
            Kind::Array => 4,
            Kind::Object => 5,
            Kind::Key => 6,
        };
        counts[index] += 1;
        if matches!(kind, Kind::Array | Kind::Object) {
            max_depth = max_depth.max(stack.len() + 1);
            stack.push(entry.subtree_end());
        }
    }
    println!("document_bytes: {}", bytes.len());
    println!("index_entries: {}", doc.entry_count());
    println!(
        "index_bytes: {}",
        doc.entry_count() * std::mem::size_of::<veil_format::Entry>()
    );
    println!("max_container_depth: {max_depth}");
    println!("null: {}", counts[0]);
    println!("bool: {}", counts[1]);
    println!("number: {}", counts[2]);
    println!("string: {}", counts[3]);
    println!("array: {}", counts[4]);
    println!("object: {}", counts[5]);
    println!("key: {}", counts[6]);
    Ok(())
}

fn cmd_get(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut positional: Vec<OsString> = Vec::new();
    let mut args = args;
    for arg in args.by_ref() {
        match text_arg(&arg)? {
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => positional.push(arg),
        }
    }
    if positional.len() != 2 {
        return Err("usage: veil get FILE PATH".to_owned());
    }
    let file = PathBuf::from(&positional[0]);
    let path = text_arg(&positional[1])?;
    let segments = parse_path(path)?;
    let bytes = read_input(Some(&file))?;
    let doc = parse_document(&bytes)?;
    let mut current = doc.root();
    for segment in segments {
        current = match segment {
            Segment::Key(key) => current.get(&key).map_err(|err| err.to_string())?,
            Segment::Index(index) => current.at(index).map_err(|err| err.to_string())?,
        };
    }
    let mut encoded = current.encode(Encoding::Compact);
    encoded.push('\n');
    write_output(None, encoded.as_bytes())
}

fn cmd_bench(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut iterations = 50usize;
    let mut input: Option<PathBuf> = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        match text_arg(&arg)? {
            "--iters" => {
                let value = args
                    .next()
                    .ok_or_else(|| "missing value for --iters".to_owned())?;
                iterations = text_arg(&value)?
                    .parse::<usize>()
                    .map_err(|_| "invalid --iters value".to_owned())?;
                if iterations == 0 {
                    return Err("--iters must be greater than zero".to_owned());
                }
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            text if text.starts_with('-') && text != "-" => {
                return Err(format!("unknown option '{text}'"));
            }
            _ => set_input(&mut input, arg)?,
        }
    }
    if input.is_none() {
        return Err("bench requires a file".to_owned());
    }
    let bytes = read_input(input.as_deref())?;
    let source = std::str::from_utf8(&bytes).map_err(|err| format!("invalid UTF-8: {err}"))?;
    let doc = Document::parse(source).map_err(|err| err.to_string())?;
    let start = Instant::now();
    for _ in 0..iterations {
        let parsed = Document::parse(source).map_err(|err| err.to_string())?;
        std::hint::black_box(parsed.entry_count());
    }
    let parse_elapsed = start.elapsed();
    let start = Instant::now();
    for _ in 0..iterations {
        let encoded = doc.encode(Encoding::Compact);
        std::hint::black_box(encoded.len());
    }
    let encode_elapsed = start.elapsed();
    let mib = source.len() as f64 / (1024.0 * 1024.0);
    let parse_secs = parse_elapsed.as_secs_f64();
    let encode_secs = encode_elapsed.as_secs_f64();
    println!("document_bytes: {}", source.len());
    println!("index_entries: {}", doc.entry_count());
    println!("iterations: {iterations}");
    println!(
        "parse: {:.3} ms total, {:.3} ms/iter, {:.1} MiB/s",
        parse_secs * 1000.0,
        parse_secs * 1000.0 / iterations as f64,
        mib * iterations as f64 / parse_secs
    );
    println!(
        "encode_compact: {:.3} ms total, {:.3} ms/iter, {:.1} MiB/s",
        encode_secs * 1000.0,
        encode_secs * 1000.0 / iterations as f64,
        mib * iterations as f64 / encode_secs
    );
    Ok(())
}

fn set_input(slot: &mut Option<PathBuf>, arg: OsString) -> Result<(), String> {
    if slot.is_some() {
        return Err("multiple input files provided".to_owned());
    }
    *slot = Some(PathBuf::from(arg));
    Ok(())
}

enum Segment {
    Key(String),
    Index(usize),
}

fn parse_path(input: &str) -> Result<Vec<Segment>, String> {
    if input.is_empty() {
        return Err("empty path".to_owned());
    }
    let bytes = input.as_bytes();
    let mut pos = 0;
    let mut segments = Vec::new();
    while pos < bytes.len() {
        if bytes[pos] == b'[' {
            pos += 1;
            if bytes.get(pos) == Some(&b'"') {
                let start = pos;
                pos += 1;
                let mut closed = false;
                while pos < bytes.len() {
                    match bytes[pos] {
                        b'\\' => pos += 2,
                        b'"' => {
                            pos += 1;
                            closed = true;
                            break;
                        }
                        _ => pos += 1,
                    }
                }
                if !closed {
                    return Err("unterminated quoted key in path".to_owned());
                }
                let token = &input[start..pos];
                let value = json::from_json(token).map_err(|err| err.to_string())?;
                let Value::String(key) = value else {
                    return Err("quoted key must be a string".to_owned());
                };
                segments.push(Segment::Key(key));
            } else {
                let start = pos;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
                if start == pos {
                    return Err("expected array index in path".to_owned());
                }
                let index = input[start..pos]
                    .parse::<usize>()
                    .map_err(|_| "array index out of range".to_owned())?;
                segments.push(Segment::Index(index));
            }
            if bytes.get(pos) != Some(&b']') {
                return Err("expected ']' in path".to_owned());
            }
            pos += 1;
        } else {
            let start = pos;
            while pos < bytes.len() && !matches!(bytes[pos], b'.' | b'[' | b']') {
                pos += 1;
            }
            if start == pos {
                return Err("expected path segment".to_owned());
            }
            segments.push(Segment::Key(input[start..pos].to_owned()));
        }
        if pos >= bytes.len() {
            break;
        }
        match bytes[pos] {
            b'.' => {
                pos += 1;
                if pos >= bytes.len() {
                    return Err("trailing '.' in path".to_owned());
                }
            }
            b'[' => {}
            _ => return Err("unexpected character in path".to_owned()),
        }
    }
    if segments.is_empty() {
        return Err("empty path".to_owned());
    }
    Ok(segments)
}
