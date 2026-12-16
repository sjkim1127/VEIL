//! Repository automation. Run with `cargo xtask <command>`.
//!
//! * `bench [--runs N]`: best-of-N of `cargo bench --bench compare` in this tree.
//! * `cpp [--runs N]`: the Rust contestants plus C++ simdjson and yyjson, on this machine.
//! * `ab --base <rev> [--runs N]`: interleaved best-of-N A/B of `<rev>` vs this tree.
//! * `remote --base <rev> [--head <rev>] [--runs N]`: run `ab` and `cpp` on GitHub Actions.
//! * `clean`: delete leftover `bench/*` branches on `origin`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

type Res<T> = Result<T, String>;

/// (dataset, row key) -> best MiB/s seen.
type Samples = BTreeMap<(String, &'static str), f64>;

/// Output rows of the benches we track: (line prefix, key).
const ROWS: [(&str, &str); 6] = [
    ("veil parse+index", "veil index"),
    ("veil parse+to_owned", "veil to_owned"),
    ("serde_json::Value", "serde_json"),
    ("simd-json owned", "simd-json"),
    ("simdjson dom", "simdjson"),
    ("yyjson", "yyjson"),
];

const USAGE: &str = "usage: cargo xtask bench [--runs N]\n       \
cargo xtask cpp [--runs N]\n       \
cargo xtask ab --base <rev> [--runs N]\n       \
cargo xtask remote --base <rev> [--head <rev>] [--runs N]\n       \
cargo xtask clean";

/// Folds the throughput rows of one bench run into `into`, keeping the best.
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

/// A bench that printed no throughput rows failed silently; refuse to report it.
fn ensure_rows(samples: &Samples, what: &str) -> Res<()> {
    if samples.is_empty() {
        Err(format!("{what} produced no benchmark rows"))
    } else {
        Ok(())
    }
}

/// Rejects revision arguments that git could take for options or ranges.
fn validate_rev(rev: &str) -> Res<()> {
    if rev.is_empty() || rev.starts_with('-') {
        return Err(format!("invalid revision {rev:?}"));
    }
    if rev.contains("..") || rev.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "invalid revision {rev:?}: ranges and whitespace are not allowed"
        ));
    }
    Ok(())
}

/// Label for the head side of an A/B; marks uncommitted changes.
fn head_label(sha7: &str, dirty: bool) -> String {
    if dirty {
        format!("{sha7}+dirty")
    } else {
        sha7.to_owned()
    }
}

/// Name of the throwaway branch that triggers the workflow. The timestamp
/// makes every run's branch unique, so an older run is never picked up.
fn branch_name(head7: &str, base7: &str, runs: usize, unix_secs: u64) -> String {
    format!("bench/{head7}-vs-{base7}-r{runs}-t{unix_secs}")
}

fn capture(cmd: &mut Command) -> Res<String> {
    let out = cmd
        .output()
        .map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{cmd:?} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git(args: &[&str]) -> Res<String> {
    Ok(capture(Command::new("git").args(args))?.trim().to_owned())
}

/// Resolves a user-supplied revision to a full commit sha.
fn resolve(rev: &str) -> Res<String> {
    validate_rev(rev)?;
    git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{rev}^{{commit}}"),
    ])
}

fn run_bench(dir: &Path) -> Res<String> {
    capture(
        Command::new("cargo")
            .args(["bench", "--bench", "compare", "--locked"])
            .current_dir(dir),
    )
}

fn machine() -> String {
    let cpu = if cfg!(target_os = "macos") {
        capture(Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]))
    } else {
        capture(
            Command::new("sh").args(["-c", "grep -m1 'model name' /proc/cpuinfo | cut -d: -f2"]),
        )
    }
    .unwrap_or_else(|_| "unknown cpu".into());
    format!(
        "{} / {} / {}",
        cpu.trim(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Prints every line prefixed with `AB| ` so `remote` can find it.
fn emit(line: &str) {
    println!("AB| {line}");
}

/// Temporary git worktree, removed on drop (also on error paths).
struct Worktree(PathBuf);

impl Worktree {
    fn add(rev_sha: &str) -> Res<Self> {
        let dir = std::env::temp_dir().join(format!("veil-ab-{}", std::process::id()));
        git(&["worktree", "add", "--detach", path_str(&dir)?, rev_sha])?;
        Ok(Self(dir))
    }
}

impl Drop for Worktree {
    fn drop(&mut self) {
        if let Some(p) = self.0.to_str() {
            let _ = git(&["worktree", "remove", "--force", p]);
        }
    }
}

/// Throwaway remote branch, deleted on drop (also on error paths; not on Ctrl-C,
/// use `cargo xtask clean` for that).
struct RemoteBranch(String);

impl Drop for RemoteBranch {
    fn drop(&mut self) {
        let _ = git(&["push", "origin", "--delete", &self.0]);
    }
}

fn path_str(p: &Path) -> Res<&str> {
    p.to_str().ok_or_else(|| format!("non-utf8 path {p:?}"))
}

struct Args {
    base: Option<String>,
    head: Option<String>,
    runs: usize,
}

fn parse_args(args: &[String]) -> Res<Args> {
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
                .ok_or_else(|| format!("{a} needs a value"))
        };
        match a.as_str() {
            "--base" => out.base = Some(value()?),
            "--head" => out.head = Some(value()?),
            "--runs" => {
                out.runs = value()?
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("--runs must be a positive number")?
            }
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    for rev in [&out.base, &out.head].into_iter().flatten() {
        validate_rev(rev)?;
    }
    Ok(out)
}

fn datasets(a: &Samples, b: &Samples) -> Vec<String> {
    let mut v: Vec<String> = a.keys().chain(b.keys()).map(|(d, _)| d.clone()).collect();
    v.sort();
    v.dedup();
    v
}

fn print_contestants(s: &Samples) {
    emit(
        "| dataset | veil index | veil to_owned | serde_json | simd-json | simdjson dom | yyjson |",
    );
    emit("|---|---|---|---|---|---|---|");
    for d in datasets(s, s) {
        let cell = |k: &'static str| {
            s.get(&(d.clone(), k))
                .map_or("-".into(), |v| format!("{v:.1}"))
        };
        emit(&format!(
            "| {d} | {} | {} | {} | {} | {} | {} |",
            cell("veil index"),
            cell("veil to_owned"),
            cell("serde_json"),
            cell("simd-json"),
            cell("simdjson"),
            cell("yyjson")
        ));
    }
}

fn cmd_bench(args: &Args) -> Res<()> {
    let mut s = Samples::new();
    emit(&format!("machine: {}", machine()));
    for _ in 0..args.runs {
        parse_output(&run_bench(Path::new("."))?, &mut s);
    }
    ensure_rows(&s, "cargo bench")?;
    emit(&format!("best of {} runs, MiB/s", args.runs));
    print_contestants(&s);
    Ok(())
}

/// Rust contestants plus the C++ ones (bench-cpp/), all on this machine.
fn cmd_cpp(args: &Args) -> Res<()> {
    let dir = std::env::temp_dir().join(format!("veil-datasets-{}", std::process::id()));
    capture(
        Command::new("cargo")
            .args(["bench", "--bench", "compare", "--locked"])
            .env("VEIL_DUMP_DATASETS", &dir),
    )?;
    let mut s = Samples::new();
    emit(&format!("machine: {}", machine()));
    for _ in 0..args.runs {
        parse_output(&run_bench(Path::new("."))?, &mut s);
    }
    let cpp = capture(
        Command::new("sh")
            .arg("bench-cpp/run.sh")
            .arg(&dir)
            .arg(args.runs.to_string()),
    );
    let _ = std::fs::remove_dir_all(&dir);
    let cpp = cpp?;
    if let Some(versions) = cpp.lines().next() {
        emit(versions);
    }
    parse_output(&cpp, &mut s);
    ensure_rows(&s, "benchmarks")?;
    if !s.keys().any(|(_, k)| *k == "simdjson") {
        return Err("C++ run produced no simdjson rows".into());
    }
    emit(&format!("best of {} runs, MiB/s of own input", args.runs));
    print_contestants(&s);
    Ok(())
}

fn cmd_ab(args: &Args) -> Res<()> {
    let base = args.base.as_deref().ok_or("ab needs --base <rev>")?;
    let base_sha = resolve(base)?;
    let worktree = Worktree::add(&base_sha)?;

    let (mut a, mut b) = (Samples::new(), Samples::new());
    // Interleave so slow drift on a shared runner hits both sides equally.
    for _ in 0..args.runs {
        parse_output(&run_bench(&worktree.0)?, &mut a);
        parse_output(&run_bench(Path::new("."))?, &mut b);
    }
    ensure_rows(&a, "base bench")?;
    ensure_rows(&b, "head bench")?;
    drop(worktree);

    let dirty = !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    emit(&format!("machine: {}", machine()));
    emit(&format!(
        "base {} vs head {}, best of {} interleaved runs, MiB/s",
        &base_sha[..7],
        head_label(&git(&["rev-parse", "--short=7", "HEAD"])?, dirty),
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
    Ok(())
}

fn cmd_remote(args: &Args) -> Res<()> {
    let base = args.base.as_deref().ok_or("remote needs --base <rev>")?;
    let head = args.head.as_deref().unwrap_or("HEAD");
    let head_sha = resolve(head)?;
    let base_sha = resolve(base)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let branch = branch_name(&head_sha[..7], &base_sha[..7], args.runs, now);

    git(&["push", "origin", &format!("{head_sha}:refs/heads/{branch}")])?;
    let _cleanup = RemoteBranch(branch.clone());
    eprintln!("pushed {branch}; waiting for the workflow run");

    let mut run_id = String::new();
    for _ in 0..30 {
        let listed = capture(Command::new("gh").args([
            "run",
            "list",
            "--branch",
            &branch,
            "--json",
            "databaseId,workflowName",
            "--jq",
            "map(select(.workflowName == \"Bench\"))[0].databaseId // empty",
            "--limit",
            "10",
        ]));
        if let Ok(l) = listed {
            if !l.trim().is_empty() {
                run_id = l.trim().to_owned();
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(4));
    }
    if run_id.is_empty() {
        return Err(
            "workflow run did not appear; is .github/workflows/bench.yml on this branch?".into(),
        );
    }

    // Poll instead of `gh run watch`: a transient API error must not lose the run.
    let mut state = String::new();
    for _ in 0..360 {
        state = capture(Command::new("gh").args([
            "run",
            "view",
            &run_id,
            "--json",
            "status,conclusion",
            "--jq",
            "(.status + \" \" + .conclusion)",
        ]))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
        if state.starts_with("completed") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    if !state.starts_with("completed") {
        let _ = capture(Command::new("gh").args(["run", "cancel", &run_id]));
        return Err(format!(
            "run {run_id} did not finish within 60 minutes; cancelled"
        ));
    }

    let dir = std::env::temp_dir().join(format!("veil-ab-run-{run_id}"));
    let _ = std::fs::remove_dir_all(&dir);
    for _ in 0..5 {
        if capture(Command::new("gh").args(["run", "download", &run_id, "--dir", path_str(&dir)?]))
            .is_ok()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    let mut artifacts: Vec<_> = std::fs::read_dir(&dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    artifacts.sort();
    let mut lines = 0;
    for path in artifacts {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for file in ["ab.txt", "cpp.txt"] {
            let text = std::fs::read_to_string(path.join(file)).unwrap_or_default();
            for line in text.lines().filter_map(|l| l.strip_prefix("AB| ")) {
                println!("[{name}] {line}");
                lines += 1;
            }
        }
    }
    if state != "completed success" {
        return Err(format!("workflow run {run_id} ended as: {state}"));
    }
    if lines == 0 {
        return Err(format!(
            "run {run_id} succeeded but no result rows were downloaded"
        ));
    }
    Ok(())
}

/// Deletes every `bench/*` branch on origin (leftovers from interrupted runs).
fn cmd_clean() -> Res<()> {
    let listing = git(&["ls-remote", "--heads", "origin", "refs/heads/bench/*"])?;
    for line in listing.lines() {
        if let Some(branch) = line
            .split_whitespace()
            .nth(1)
            .and_then(|r| r.strip_prefix("refs/heads/"))
        {
            git(&["push", "origin", "--delete", branch])?;
            eprintln!("deleted {branch}");
        }
    }
    Ok(())
}

fn run() -> Res<()> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = argv.split_first() else {
        return Err(USAGE.into());
    };
    let args = parse_args(rest)?;
    match cmd.as_str() {
        "bench" => cmd_bench(&args),
        "cpp" => cmd_cpp(&args),
        "ab" => cmd_ab(&args),
        "remote" => cmd_remote(&args),
        "clean" => cmd_clean(),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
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

    #[test]
    fn parse_output_reads_cpp_contestants() {
        let mut s = Samples::new();
        parse_output(
            "== records (json 9.03 MiB, 44 iterations x 7 runs) ==\nsimdjson dom                        2938.1\nyyjson                              2758.5\n",
            &mut s,
        );
        assert_eq!(s[&("records".to_string(), "simdjson")], 2938.1);
        assert_eq!(s[&("records".to_string(), "yyjson")], 2758.5);
    }

    #[test]
    fn validate_rev_rejects_options_ranges_and_whitespace() {
        for bad in ["", "-x", "--upload-pack=evil", "a..b", "a b", "a\nb"] {
            assert!(validate_rev(bad).is_err(), "{bad:?}");
        }
        for good in ["main", "abc1234", "HEAD~2", "origin/main", "v1.2.3"] {
            assert!(validate_rev(good).is_ok(), "{good:?}");
        }
    }

    #[test]
    fn parse_args_validates_revisions_and_runs() {
        let a = |v: &[&str]| parse_args(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(a(&["--base", "-x"]).is_err());
        assert!(a(&["--runs", "0"]).is_err());
        assert!(a(&["--runs", "abc"]).is_err());
        assert_eq!(a(&["--base", "main", "--runs", "7"]).unwrap().runs, 7);
    }

    #[test]
    fn head_label_marks_uncommitted_changes() {
        assert_eq!(head_label("abc1234", false), "abc1234");
        assert_eq!(head_label("abc1234", true), "abc1234+dirty");
    }

    #[test]
    fn branch_name_is_unique_per_timestamp() {
        let a = branch_name("aaaaaaa", "bbbbbbb", 7, 100);
        assert_eq!(a, "bench/aaaaaaa-vs-bbbbbbb-r7-t100");
        assert_ne!(a, branch_name("aaaaaaa", "bbbbbbb", 7, 101));
    }

    #[test]
    fn ensure_rows_rejects_empty_results() {
        assert!(ensure_rows(&Samples::new(), "x").is_err());
        let mut s = Samples::new();
        parse_output(SAMPLE, &mut s);
        assert!(ensure_rows(&s, "x").is_ok());
    }
}
