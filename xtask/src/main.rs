//! Repository automation. Run with `cargo xtask <command>`.
//!
//! * `bench [--runs N]`: best-of-N of `cargo bench --bench compare` in this tree.
//! * `ab --base <rev> [--runs N]`: interleaved best-of-N A/B of `<rev>` vs this tree.
//! * `remote --base <rev> [--head <rev>] [--runs N]`: run `ab` on GitHub Actions.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// (dataset, row key) -> best MiB/s seen.
type Samples = BTreeMap<(String, &'static str), f64>;

/// Output rows of `benches/compare.rs` we track: (line prefix, key).
const ROWS: [(&str, &str); 4] = [
    ("veil parse+index", "veil index"),
    ("veil parse+to_owned", "veil to_owned"),
    ("serde_json::Value", "serde_json"),
    ("simd-json owned", "simd-json"),
];

/// Folds the throughput rows of one `compare` run into `into`, keeping the best.
fn parse_output(text: &str, into: &mut Samples) {
    let mut dataset: Option<String> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("== ") {
            dataset = rest.split_whitespace().next().map(str::to_owned);
            continue;
        }
        let Some(dataset) = &dataset else { continue };
        for (prefix, key) in ROWS {
            let Some(rest) = line.strip_prefix(prefix) else {
                continue;
            };
            if let Some(v) = rest.split_whitespace().find_map(|t| t.parse::<f64>().ok()) {
                let best = into.entry((dataset.clone(), key)).or_insert(0.0);
                if v > *best {
                    *best = v;
                }
            }
        }
    }
}

/// Percentage change from `base` to `head`.
fn delta_percent(base: f64, head: f64) -> f64 {
    (head / base - 1.0) * 100.0
}

fn fail(msg: impl AsRef<str>) -> ! {
    eprintln!("xtask: {}", msg.as_ref());
    std::process::exit(1);
}

/// Runs a command, returns stdout; exits with its stderr on failure.
fn capture(cmd: &mut Command) -> String {
    let out = cmd
        .output()
        .unwrap_or_else(|e| fail(format!("cannot run {cmd:?}: {e}")));
    if !out.status.success() {
        fail(format!(
            "{cmd:?} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn run_bench(dir: &Path) -> String {
    capture(
        Command::new("cargo")
            .args(["bench", "--bench", "compare", "--locked"])
            .current_dir(dir),
    )
}

fn git(args: &[&str]) -> String {
    capture(Command::new("git").args(args)).trim().to_owned()
}

fn machine() -> String {
    let cpu = if cfg!(target_os = "macos") {
        capture(Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]))
    } else {
        capture(
            Command::new("sh").args(["-c", "grep -m1 'model name' /proc/cpuinfo | cut -d: -f2"]),
        )
    };
    format!(
        "{} / {} / {}",
        cpu.trim(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Prints every line prefixed with `AB| ` so `remote` can find it in CI logs.
fn emit(line: &str) {
    println!("AB| {line}");
}

struct Args {
    base: Option<String>,
    head: Option<String>,
    runs: usize,
}

fn parse_args(args: &[String]) -> Args {
    let mut out = Args {
        base: None,
        head: None,
        runs: 5,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || {
            it.next()
                .cloned()
                .unwrap_or_else(|| fail(format!("{a} needs a value")))
        };
        match a.as_str() {
            "--base" => out.base = Some(value()),
            "--head" => out.head = Some(value()),
            "--runs" => {
                out.runs = value()
                    .parse()
                    .unwrap_or_else(|_| fail("--runs must be a number"))
            }
            other => fail(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    out
}

fn datasets(a: &Samples, b: &Samples) -> Vec<String> {
    let mut v: Vec<String> = a.keys().chain(b.keys()).map(|(d, _)| d.clone()).collect();
    v.sort();
    v.dedup();
    v
}

fn print_contestants(s: &Samples) {
    emit("| dataset | veil index | veil to_owned | serde_json | simd-json |");
    emit("|---|---|---|---|---|");
    for d in datasets(s, s) {
        let cell = |k: &'static str| {
            s.get(&(d.clone(), k))
                .map_or("-".into(), |v| format!("{v:.1}"))
        };
        emit(&format!(
            "| {d} | {} | {} | {} | {} |",
            cell("veil index"),
            cell("veil to_owned"),
            cell("serde_json"),
            cell("simd-json")
        ));
    }
}

fn cmd_bench(args: &Args) {
    let mut s = Samples::new();
    emit(&format!("machine: {}", machine()));
    for _ in 0..args.runs {
        parse_output(&run_bench(Path::new(".")), &mut s);
    }
    emit(&format!("best of {} runs, MiB/s", args.runs));
    print_contestants(&s);
}

fn cmd_ab(args: &Args) {
    let base = args
        .base
        .clone()
        .unwrap_or_else(|| fail("ab needs --base <rev>"));
    let base_sha = git(&["rev-parse", &base]);
    let dir = std::env::temp_dir().join(format!("veil-ab-{}", std::process::id()));
    git(&[
        "worktree",
        "add",
        "--detach",
        dir.to_str().unwrap(),
        &base_sha,
    ]);

    let (mut a, mut b) = (Samples::new(), Samples::new());
    // Interleave so slow drift on a shared runner hits both sides equally.
    for _ in 0..args.runs {
        parse_output(&run_bench(&dir), &mut a);
        parse_output(&run_bench(Path::new(".")), &mut b);
    }
    git(&["worktree", "remove", "--force", dir.to_str().unwrap()]);

    emit(&format!("machine: {}", machine()));
    emit(&format!(
        "base {} vs head {}, best of {} interleaved runs, MiB/s",
        &base_sha[..7],
        git(&["rev-parse", "--short", "HEAD"]),
        args.runs
    ));
    emit("| dataset | row | base | head | change |");
    emit("|---|---|---|---|---|");
    for d in datasets(&a, &b) {
        for (_, key) in ROWS.iter().take(2) {
            if let (Some(x), Some(y)) = (a.get(&(d.clone(), key)), b.get(&(d.clone(), key))) {
                emit(&format!(
                    "| {d} | {key} | {x:.1} | {y:.1} | {:+.1}% |",
                    delta_percent(*x, *y)
                ));
            }
        }
    }
    emit("head, all contestants (MiB/s of own input):");
    print_contestants(&b);
}

fn cmd_remote(args: &Args) {
    let base = args
        .base
        .clone()
        .unwrap_or_else(|| fail("remote needs --base <rev>"));
    let head = args.head.clone().unwrap_or_else(|| "HEAD".into());
    let head_sha = git(&["rev-parse", &head]);
    let base7 = git(&["rev-parse", "--short=7", &base]);
    let branch = format!("bench/{}-vs-{base7}-r{}", &head_sha[..7], args.runs);

    git(&["push", "origin", &format!("{head_sha}:refs/heads/{branch}")]);
    eprintln!("pushed {branch}; waiting for the workflow run");
    let mut run_id = String::new();
    for _ in 0..30 {
        let listed = capture(Command::new("gh").args([
            "run",
            "list",
            "--workflow",
            "bench.yml",
            "--branch",
            &branch,
            "--json",
            "databaseId,workflowName",
            "--jq",
            "map(select(.workflowName == \"Bench\"))[0].databaseId // empty",
            "--limit",
            "1",
        ]));
        if !listed.trim().is_empty() {
            run_id = listed.trim().to_owned();
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(4));
    }
    if run_id.is_empty() || !run_id.chars().all(|c| c.is_ascii_digit()) {
        git(&["push", "origin", "--delete", &branch]);
        fail("workflow run did not appear; is .github/workflows/bench.yml on this branch?");
    }
    // Poll instead of `gh run watch`: a transient API error must not lose the run.
    let mut success = false;
    for _ in 0..180 {
        let state = Command::new("gh")
            .args([
                "run",
                "view",
                &run_id,
                "--json",
                "status,conclusion",
                "--jq",
                "(.status + \" \" + .conclusion)",
            ])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();
        if state.starts_with("completed") {
            success = state == "completed success";
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    let dir = std::env::temp_dir().join(format!("veil-ab-run-{run_id}"));
    let _ = std::fs::remove_dir_all(&dir);
    for _ in 0..5 {
        let ok = Command::new("gh")
            .args(["run", "download", &run_id, "--dir", dir.to_str().unwrap()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    let mut artifacts: Vec<_> = std::fs::read_dir(&dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    artifacts.sort();
    for path in artifacts {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(path.join("ab.txt")).unwrap_or_default();
        for line in text.lines().filter_map(|l| l.strip_prefix("AB| ")) {
            println!("[{name}] {line}");
        }
    }
    git(&["push", "origin", "--delete", &branch]);
    if !success {
        fail("workflow run failed; see `gh run view` for details");
    }
}

const USAGE: &str = "usage: cargo xtask bench [--runs N]\n       cargo xtask ab --base <rev> [--runs N]\n       cargo xtask remote --base <rev> [--head <rev>] [--runs N]";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = argv.split_first() else {
        fail(USAGE);
    };
    let args = parse_args(rest);
    match cmd.as_str() {
        "bench" => cmd_bench(&args),
        "ab" => cmd_ab(&args),
        "remote" => cmd_remote(&args),
        _ => fail(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
all datasets verified equivalent (VEIL value == JSON value)

== records (veil 9.03 MiB, json 9.03 MiB, 44 iterations) ==
parse (MiB/s of own input)           MiB/s vs serde_json
veil parse+index                     891.1         2.37x
veil parse+to_owned                  278.9         0.74x
serde_json::Value                    375.5         1.00x
simd-json owned (+input copy)        405.6         1.08x
peak heap MiB: veil 16.00

== numbers (veil 6.16 MiB, json 6.16 MiB, 64 iterations) ==
veil parse+index                     725.2         1.47x
";

    #[test]
    fn parse_output_reads_every_tracked_row_per_dataset() {
        let mut s = Samples::new();
        parse_output(SAMPLE, &mut s);
        assert_eq!(s[&("records".to_string(), "veil index")], 891.1);
        assert_eq!(s[&("records".to_string(), "veil to_owned")], 278.9);
        assert_eq!(s[&("records".to_string(), "serde_json")], 375.5);
        assert_eq!(s[&("records".to_string(), "simd-json")], 405.6);
        assert_eq!(s[&("numbers".to_string(), "veil index")], 725.2);
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn parse_output_keeps_the_best_run() {
        let mut s = Samples::new();
        parse_output(SAMPLE, &mut s);
        parse_output(&SAMPLE.replace("891.1", "900.0"), &mut s);
        parse_output(&SAMPLE.replace("891.1", "800.0"), &mut s);
        assert_eq!(s[&("records".to_string(), "veil index")], 900.0);
    }

    #[test]
    fn delta_percent_is_relative_to_base() {
        assert!((delta_percent(100.0, 110.0) - 10.0).abs() < 1e-9);
        assert!((delta_percent(200.0, 190.0) + 5.0).abs() < 1e-9);
    }
}
