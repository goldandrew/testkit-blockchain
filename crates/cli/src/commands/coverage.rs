use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use clap::{Args, ValueEnum};

use super::output::{Output, Verbosity};
use super::CliError;

/// Output format for `soroban-testkit coverage`.
#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    /// Per-file coverage stats printed to the terminal.
    Text,
    /// Write ./lcov.info, for IDE and CI integrations (e.g. Coverage Gutters).
    Lcov,
    /// Write a browsable report to target/llvm-cov/html/.
    Html,
    /// A machine-readable summary written to `coverage.json`, for CI.
    ///
    /// The file is cargo-llvm-cov's `--json --summary-only` export (LLVM's
    /// `llvm.coverage.json.export` format: totals and per-file summaries,
    /// no per-line data). It is checked against that schema after the run;
    /// see [`validate_json_summary`].
    Json,
}

/// Where `--format json` writes its summary, relative to the working
/// directory (as `--format lcov` writes `lcov.info`).
pub const JSON_OUTPUT_PATH: &str = "coverage.json";

/// The `type` field of an LLVM coverage export, which cargo-llvm-cov's
/// `--json` output passes through unchanged.
const LLVM_EXPORT_TYPE: &str = "llvm.coverage.json.export";

/// Arguments for `soroban-testkit coverage`.
#[derive(Args)]
#[command(after_help = "EXAMPLES:\n    \
    soroban-testkit coverage --format html --open\n    \
    soroban-testkit coverage --format lcov\n    \
    soroban-testkit coverage --format json --fail-under 80\n    \
    soroban-testkit coverage --fail-under 80\n    \
    soroban-testkit coverage --format lcov --fail-under 80 --dry-run")]
pub struct CoverageArgs {
    /// Output format.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Write the report to this path (or directory for HTML). Defaults to
    /// `lcov.info`, `coverage.json`, or `target/llvm-cov/html` by format.
    #[arg(long, value_name = "PATH")]
    output: Option<std::path::PathBuf>,
    /// Exit 1 if line coverage is below PCT percent (0-100). Forwarded to
    /// cargo-llvm-cov as --fail-under-lines. Default: no threshold
    #[arg(long, value_name = "PCT", verbatim_doc_comment)]
    #[arg(value_parser = validate_percentage)]
    fail_under: Option<f64>,
    /// Cargo.toml to target when invoking from another directory.
    #[arg(long, value_name = "PATH")]
    manifest_path: Option<PathBuf>,
    /// Open the HTML report in a browser after generating it (implies
    /// --format html)
    #[arg(verbatim_doc_comment)]
    #[arg(long)]
    open: bool,
    /// Print the cargo command this would run, then exit without running
    /// it. Needs neither cargo nor cargo-llvm-cov.
    #[arg(long)]
    dry_run: bool,
    /// Workspace packages to cover; repeat to select multiple packages.
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    packages: Vec<String>,
    /// Integration test targets to cover; repeat to select multiple targets.
    #[arg(long = "test", value_name = "NAME")]
    tests: Vec<String>,
    /// Run cargo offline, using only already-downloaded dependencies
    #[arg(long)]
    offline: bool,
    /// Print the invocation as one JSON document, then exit without running it
    #[arg(long)]
    dry_run_json: bool,
    /// List files with no covered lines from a saved JSON summary, then exit
    #[arg(long, value_name = "PATH")]
    uncovered: Option<PathBuf>,
    /// Cargo features to enable; repeat to select multiple features
    #[arg(long = "features", value_name = "FEATURES")]
    features: Vec<String>,
    /// Do not enable the package's default features
    #[arg(long)]
    no_default_features: bool,
    /// Fail if any file's line coverage is below PCT percent (JSON format only)
    #[arg(long, value_name = "PCT")]
    #[arg(value_parser = validate_percentage)]
    min_file_lines: Option<f64>,
    /// Arguments forwarded to the test binary after `--`.
    #[arg(last = true, num_args = 0.., allow_hyphen_values = true)]
    test_args: Vec<String>,
}

/// Wraps `cargo llvm-cov test`, which handles Soroban's coverage needs
/// correctly out of the box — soroban_sdk's own test harness runs contract
/// logic natively (not through the WASM VM), so ordinary LLVM
/// source-based coverage instrumentation applies without any
/// Soroban-specific flags. This command's job is knowing *that*, and
/// knowing the right output-format flags, not reimplementing coverage
/// collection.
///
/// Requires `cargo-llvm-cov` to be installed
/// (`cargo install cargo-llvm-cov`), except with `--dry-run`, which only
/// prints the [`Invocation`] (so it can be tested, and inspected, without
/// the tool).
fn validate_percentage(raw: &str) -> Result<f64, String> {
    let value: f64 = raw
        .parse()
        .map_err(|_| "expected percentage 0..=100".to_string())?;
    if value.is_finite() && (0.0..=100.0).contains(&value) {
        Ok(value)
    } else {
        Err("expected finite percentage 0..=100".to_string())
    }
}

fn validate_manifest(path: &Path) -> Result<PathBuf, CliError> {
    let canonical = std::fs::canonicalize(path)
        .map_err(|e| CliError(format!("cannot access manifest {}: {e}", path.display())))?;
    if !canonical.is_file() || canonical.file_name().and_then(|n| n.to_str()) != Some("Cargo.toml")
    {
        return Err(CliError(
            "--manifest-path must point to an existing Cargo.toml".into(),
        ));
    }
    Ok(canonical)
}

/// The report destination as the child sees it: a relative path is resolved
/// against the manifest's directory, since the child runs there.
/// Where `--format html` writes when `--output` is not given.
const DEFAULT_HTML_DIR: &str = "target/llvm-cov/html";

 fix/issues-581-588-592-593
/// True when the run produces an HTML report (`--open` implies HTML).
fn wants_html(args: &CoverageArgs) -> bool {
    matches!(args.format, Format::Html) || (args.open && matches!(args.format, Format::Text))
}


 main
/// The HTML report's entry page for the effective destination, relative to
/// the manifest's directory when `--manifest-path` moves the child there.
fn html_index_path(args: &CoverageArgs, manifest: Option<&Path>) -> PathBuf {
    let dir = args
        .output
        .clone()
        .unwrap_or_else(|| PathBuf::from(DEFAULT_HTML_DIR));
    let dir = match manifest.and_then(Path::parent) {
        Some(root) if dir.is_relative() => root.join(dir),
        _ => dir,
    };
    dir.join("index.html")
}

 fix/issues-581-588-592-593
/// A successful HTML run must leave a browsable entry page behind.
fn check_html_index(index: &Path) -> Result<(), CliError> {
    if index.is_file() {
        return Ok(());
    }
    Err(CliError(format!(
        "cargo llvm-cov succeeded but the HTML report is incomplete: {} was not created",
        index.display()
    )))
}

/// The report destination as the child sees it: a relative path is resolved
/// against the manifest's directory, since the child runs there. Preflight,
/// validation and the final message all use this one location.
fn report_destination(args: &CoverageArgs, manifest: Option<&Path>) -> Option<PathBuf> {
    let path = report_path(args)?;
    Some(match manifest.and_then(Path::parent) {
        Some(root) if path.is_relative() => root.join(path),
        _ => path,
    })
}

/// A successful LCOV run must leave a readable, nonempty report behind.
fn check_lcov_artifact(path: &Path) -> Result<(), CliError> {
    let unreadable = |err: std::io::Error| {
        CliError(format!(
            "cargo llvm-cov succeeded but the LCOV report {} could not be read: {err}",
            path.display()
        ))
    };
    let meta = std::fs::metadata(path).map_err(unreadable)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(CliError(format!(
            "cargo llvm-cov succeeded but the LCOV report {} is empty or not a file",
            path.display()
        )));
    }
    std::fs::File::open(path).map(|_| ()).map_err(unreadable)
}

/// The directory a run would move into, as far as a dry run can tell without
/// touching the filesystem: the parent of `--manifest-path`, when it has one.
fn preview_working_dir(args: &CoverageArgs) -> Option<PathBuf> {
    args.manifest_path
        .as_deref()
        .and_then(Path::parent)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

 main
fn report_path(args: &CoverageArgs) -> Option<PathBuf> {
    args.output.clone().or_else(|| match args.format {
        Format::Lcov => Some("lcov.info".into()),
        Format::Json => Some(JSON_OUTPUT_PATH.into()),
        Format::Html => Some("target/llvm-cov/html".into()),
        Format::Text if args.open => Some("target/llvm-cov/html".into()),
        Format::Text => None,
    })
}

pub fn run(args: CoverageArgs, out: Output) -> Result<(), CliError> {
    if let Some(summary) = &args.uncovered {
        return report_uncovered(summary);
    }
    let invocation = Invocation::new(&args, out)?;

    if args.dry_run_json {
        println!(
            "{}",
            invocation.to_json(preview_working_dir(&args).as_deref())
        );
        return Ok(());
    }

    if args.dry_run {
        println!("{invocation}");
        return Ok(());
    }

    let manifest = args
        .manifest_path
        .as_deref()
        .map(validate_manifest)
        .transpose()?;
    if let Some(destination) = report_destination(&args, manifest.as_deref()) {
        if destination.exists() {
            return Err(CliError(format!(
                "coverage output already exists at {}; remove it or select a different --output path",
                destination.display()
            )));
        }
    }
    check_llvm_cov_version(args.offline)?;
 fix/issues-581-588-592-593
    // The version preflight and the run itself share one working directory.
    let workdir: Option<&Path> = manifest
        .as_deref()
        .map(|manifest| manifest.parent().unwrap_or(Path::new(".")));
    check_llvm_cov_version(workdir)?;

    let invocation = match manifest.as_deref() {
        Some(manifest) => with_resolved_manifest(invocation, manifest),
        None => invocation,
    };
    check_llvm_cov_version()?;
    let index = html_index_path(&args, manifest.as_deref());
 main
    if args.open {
        ensure_opener_available(&index)?;
    }
    out.detail(format!("running: {invocation}"));
    let mut command = invocation.command();
    if let Some(dir) = workdir {
        command.current_dir(dir);
    }
    let (status, stderr) = run_bounded(command).map_err(|err| {
        CliError(format!(
            "failed to run `cargo llvm-cov` ({err}); is cargo-llvm-cov installed? \
             try `cargo install cargo-llvm-cov`"
        ))
    })?;

    if !status.success() {
        let detail = stderr.render();
        if args.open {
            return Err(CliError(format!(
                "coverage run or HTML browser launch failed (cargo llvm-cov exited with {:?}); try without --open, then open {} manually; check your browser configuration{detail}",
                status.code(),
                index.display(),
            )));
        }
        return Err(CliError(format!(
            "coverage run failed (cargo llvm-cov exited with {:?}){detail}",
            status.code(),
        )));
    }

    if matches!(args.format, Format::Lcov) {
        if let Some(path) = report_destination(&args, manifest.as_deref()) {
            check_lcov_artifact(&path)?;
        }
 fix/issues-581-588-592-593
    if wants_html(&args) {
        check_html_index(&html_index_path(&args, manifest.as_deref()))?;

    if forwards_stdout(&args) {
        forward_stdout(&output.stdout);
 main
    }

    if matches!(args.format, Format::Json) {
        let path = report_destination(&args, manifest.as_deref())
            .unwrap_or_else(|| PathBuf::from(JSON_OUTPUT_PATH));
        let json = std::fs::read_to_string(&path).map_err(|err| {
            CliError(format!(
                "cargo llvm-cov succeeded but {} could not be read: {err}",
                path.display()
            ))
        })?;
        let lines = validate_json_summary(&json).map_err(|err| {
            CliError(format!(
                "{} is not a valid coverage summary: {err}",
                path.display()
            ))
        })?;
        if let Some(min) = args.min_file_lines {
            check_file_floor(&json, min).map_err(|err| {
                CliError(format!(
                    "{} fails the per-file coverage floor: {err}",
                    path.display()
                ))
            })?;
        }
        out.note(format!(
            "wrote {}: line coverage {:.2}% ({}/{} lines)",
            path.display(),
            lines.percent,
            lines.covered,
            lines.count
        ));
    }

    Ok(())
}

 fix/issues-589-590-596-597
/// Largest allowed gap, in percentage points, between a reported `percent`
/// and the value recomputed from `covered` and `count`.
const PERCENT_TOLERANCE: f64 = 0.01;

 fix/issues-580-586-587-594
/// Longest tail of the child's stderr kept for failure diagnostics.
const RETAINED_OUTPUT_BYTES: usize = 8 * 1024;

/// What survives of a child's stderr: its last [`RETAINED_OUTPUT_BYTES`].
struct StderrTail {
    bytes: Vec<u8>,
    truncated: bool,
}

impl StderrTail {
    /// Text to append to a failure message; empty when the child was silent.
    fn render(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes);
        let text = text.trim();
        if text.is_empty() {
            return String::new();
        }
        let note = if self.truncated {
            format!(" (truncated to the last {RETAINED_OUTPUT_BYTES} bytes)")
        } else {
            String::new()
        };
        format!("\n--- cargo llvm-cov stderr{note} ---\n{text}")
    }
}

/// Reads `reader` to the end, keeping only the last `limit` bytes. The flag
/// reports whether earlier bytes were dropped.
fn drain_tail<R: std::io::Read>(mut reader: R, limit: usize) -> (Vec<u8>, bool) {
    let mut kept: Vec<u8> = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Ok(0) | Err(_) => break,
            Ok(n) => {
                kept.extend_from_slice(&chunk[..n]);
                if kept.len() > limit {
                    let excess = kept.len() - limit;
                    kept.drain(..excess);
                    truncated = true;
                }
            }
        }
    }
    (kept, truncated)
}

/// Runs `command` to completion without buffering its output in full: stdout
/// is discarded as it arrives and only the tail of stderr is retained. Both
/// pipes are drained concurrently so a chatty child never blocks on a full
/// pipe.
fn run_bounded(mut command: Command) -> std::io::Result<(ExitStatus, StderrTail)> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || {
        if let Some(mut pipe) = stdout {
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        }
    });
    let stderr_thread = std::thread::spawn(move || match stderr {
        Some(pipe) => drain_tail(pipe, RETAINED_OUTPUT_BYTES),
        None => (Vec::new(), false),
    });
    let status = child.wait()?;
    let _ = stdout_thread.join();
    let (bytes, truncated) = stderr_thread.join().unwrap_or_default();
    Ok((status, StderrTail { bytes, truncated }))
}

/// Replaces the forwarded `--manifest-path` value with the resolved manifest.
/// The child runs inside the manifest's directory, where the path the user
/// typed relative to the caller would point at the wrong place.
fn with_resolved_manifest(mut invocation: Invocation, manifest: &Path) -> Invocation {
    if let Some(position) = invocation.args.iter().position(|a| a == "--manifest-path") {
        if let Some(value) = invocation.args.get_mut(position + 1) {
            *value = manifest.to_string_lossy().into_owned();
        }
    }
    invocation

/// True when a successful run's captured stdout is the report itself: the
/// plain text format with no `--output` file and no browser launch.
fn forwards_stdout(args: &CoverageArgs) -> bool {
    matches!(args.format, Format::Text) && args.output.is_none() && !args.open
}

/// Writes the captured report to stdout. Diagnostics stay on stderr.
fn forward_stdout(stdout: &[u8]) {
    use std::io::Write;
    let mut handle = std::io::stdout().lock();
    let _ = handle.write_all(stdout);
    let _ = handle.flush();
 main
}
 main

/// Totals for one coverage metric (lines, functions or regions) from a
/// coverage JSON summary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricTotals {
    /// Number of instrumented items.
    pub count: u64,
    /// Number of those items executed at least once.
    pub covered: u64,
    /// `covered / count` as a percentage, as reported by LLVM.
    pub percent: f64,
}

/// Checks that `json` has the shape `--format json` promises to CI
/// integrations and returns its line totals.
///
/// The required schema is the stable subset of LLVM's coverage export
/// (format version `2.x`):
///
/// ```text
/// {
///   "type": "llvm.coverage.json.export",
///   "version": "2.<minor>.<patch>",
///   "data": [{
///     "totals": {
///       "lines":     { "count": <u64>, "covered": <u64>, "percent": <number> },
///       "functions": { "count": <u64>, "covered": <u64>, "percent": <number> },
///       "regions":   { "count": <u64>, "covered": <u64>, "percent": <number> }
///     },
///     "files": [ ... ]
///   }]
/// }
/// ```
///
/// with `covered <= count` and `percent` in `0..=100`. Other fields (e.g.
/// `branches`, per-file `summary`) are allowed and ignored. Only the first
/// `data` entry is read; cargo-llvm-cov emits exactly one.
pub fn validate_json_summary(json: &str) -> Result<MetricTotals, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|err| format!("invalid JSON: {err}"))?;

    match root.get("type").and_then(|v| v.as_str()) {
        Some(LLVM_EXPORT_TYPE) => {}
        Some(other) => {
            return Err(format!(
                "`type` is {other:?}, expected {LLVM_EXPORT_TYPE:?}"
            ))
        }
        None => return Err("missing string field `type`".to_string()),
    }
    let version = root
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or("missing string field `version`")?;
    // The documented shape is `<major>.<minor>.<patch>`, all numeric.
    let parts: Option<Vec<u64>> = version
        .split('.')
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                part.parse().ok()
            } else {
                None
            }
        })
        .collect();
    match parts.as_deref() {
        Some([2, _, _]) => {}
        Some([_, _, _]) => {
            return Err(format!(
                "unsupported export `version` {version:?}, expected 2.x"
            ));
        }
        _ => {
            return Err(format!(
                "malformed export `version` {version:?}, expected numeric 2.<minor>.<patch>"
            ));
        }
    }

    let entry = root
        .get("data")
        .and_then(|v| v.as_array())
        .and_then(|data| data.first())
        .ok_or("`data` must be a non-empty array")?;
    if !entry.get("files").is_some_and(|v| v.is_array()) {
        return Err("missing array field `data[0].files`".to_string());
    }
    let totals = entry
        .get("totals")
        .ok_or("missing object field `data[0].totals`")?;

    let lines = metric_totals(totals, "lines")?;
    metric_totals(totals, "functions")?;
    metric_totals(totals, "regions")?;
    Ok(lines)
}

/// Prints the wholly uncovered files of a saved summary, one per line. Needs
/// neither cargo nor cargo-llvm-cov, and only reads `path`.
fn report_uncovered(path: &Path) -> Result<(), CliError> {
    let json = std::fs::read_to_string(path).map_err(|err| {
        CliError(format!(
            "cannot read coverage summary {}: {err}",
            path.display()
        ))
    })?;
    let files = uncovered_files(&json).map_err(|err| {
        CliError(format!(
            "{} is not a valid coverage summary: {err}",
            path.display()
        ))
    })?;
    for file in files {
        println!("{file}");
    }
    Ok(())
}

/// Files of a valid summary that have instrumented lines but none covered.
/// Files with zero instrumented lines are not reported.
pub fn uncovered_files(json: &str) -> Result<Vec<String>, String> {
    validate_json_summary(json)?;
/// Checks each instrumented file's line coverage against `min` percent, so a
/// high aggregate cannot hide one uncovered file. A file at exactly `min`
/// passes; a file with zero instrumented lines has nothing to cover and is
/// skipped.
pub fn check_file_floor(json: &str, min: f64) -> Result<(), String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|err| format!("invalid JSON: {err}"))?;
    let files = root
        .pointer("/data/0/files")
        .and_then(|v| v.as_array())
        .ok_or("missing array field `data[0].files`")?;
    let mut uncovered = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let name = file
            .get("filename")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("`data[0].files[{index}].filename` must be a string"))?;
        let lines = file
            .pointer("/summary/lines")
            .ok_or_else(|| format!("`data[0].files[{index}].summary.lines` is missing"))?;
        let field = |key: &str| {
            lines
                .get(key)
                .and_then(|v| v.as_u64())
                .ok_or_else(|| format!("`data[0].files[{index}].summary.lines.{key}` is invalid"))
        };
        if field("count")? > 0 && field("covered")? == 0 {
            uncovered.push(name.to_string());
        }
    }
    Ok(uncovered)
    for (index, file) in files.iter().enumerate() {
        let lines = file
            .pointer("/summary/lines")
            .ok_or_else(|| format!("`data[0].files[{index}].summary.lines` is missing"))?;
        let count = lines
            .get("count")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| format!("`data[0].files[{index}].summary.lines.count` is invalid"))?;
        if count == 0 {
            continue;
        }
        let percent = lines
            .get("percent")
            .and_then(|v| v.as_f64())
            .ok_or_else(|| format!("`data[0].files[{index}].summary.lines.percent` is invalid"))?;
        if percent < min {
            let name = file
                .get("filename")
                .and_then(|v| v.as_str())
                .unwrap_or("<unnamed>");
            return Err(format!(
                "{name} has {percent:.2}% line coverage, below the {min}% floor"
            ));
        }
    }
    Ok(())
}

/// Parses and checks `data[0].totals.<metric>`.
fn metric_totals(totals: &serde_json::Value, metric: &str) -> Result<MetricTotals, String> {
    let path = format!("data[0].totals.{metric}");
    let obj = totals
        .get(metric)
        .ok_or_else(|| format!("missing object field `{path}`"))?;
    let uint = |field: &str| {
        obj.get(field)
            .and_then(|v| v.as_u64())
            .ok_or_else(|| format!("`{path}.{field}` must be a non-negative integer"))
    };
    let count = uint("count")?;
    let covered = uint("covered")?;
    let percent = obj
        .get("percent")
        .and_then(|v| v.as_f64())
        .ok_or_else(|| format!("`{path}.percent` must be a number"))?;
    if covered > count {
        return Err(format!(
            "`{path}.covered` ({covered}) exceeds `{path}.count` ({count})"
        ));
    }
    if !(0.0..=100.0).contains(&percent) {
        return Err(format!("`{path}.percent` ({percent}) is outside 0..=100"));
    }
    // An empty metric reports 0 percent. Otherwise the figure must match
    // `covered / count` within PERCENT_TOLERANCE (reports round their output).
    let expected = if count == 0 {
        0.0
    } else {
        covered as f64 * 100.0 / count as f64
    };
    if (percent - expected).abs() > PERCENT_TOLERANCE {
        return Err(format!(
            "`{path}.percent` ({percent}) contradicts `{path}.covered`/`{path}.count` ({covered}/{count}), expected about {expected:.2}"
        ));
    }
    Ok(MetricTotals {
        count,
        covered,
        percent,
    })
}

/// Returns `path` as UTF-8, or an error naming `flag`, so a path that cannot
/// be forwarded exactly is rejected instead of silently replaced.
fn utf8_arg<'a>(path: &'a Path, flag: &str) -> Result<&'a str, CliError> {
    path.to_str().ok_or_else(|| {
        CliError(format!(
            "{flag} path {} is not valid UTF-8; rename it or choose a UTF-8 path",
            path.display()
        ))
    })
}

/// Everything `coverage` hands to the OS for a run: the program, its
/// arguments, and the environment variables it sets. Built by
/// [`Invocation::new`] without touching the filesystem or spawning
/// anything, so the forwarded flags are unit-testable and `--dry-run` can
/// print exactly what [`run`] would execute.
#[derive(Debug, PartialEq)]
pub struct Invocation {
    /// Always `cargo`; cargo-llvm-cov is a cargo subcommand.
    pub program: &'static str,
    /// Arguments after `cargo`, starting with `llvm-cov test`.
    pub args: Vec<String>,
    /// Extra environment variables for the child process.
    pub envs: Vec<(&'static str, &'static str)>,
}

impl Invocation {
    /// Maps `coverage`'s flags onto cargo-llvm-cov's:
    ///
    /// - `--format lcov` → `--lcov --output-path lcov.info`;
    ///   `--format html` → `--html`; `--format text` adds nothing.
    /// - `--open` → `--open`, plus `--html` unless the format already is
    ///   html. `--open` with `--format lcov` is an error: cargo-llvm-cov
    ///   cannot write lcov and HTML in one run.
    /// - `--fail-under PCT` → `--fail-under-lines PCT`, so the threshold is
    ///   enforced by cargo-llvm-cov itself and a shortfall surfaces as this
    ///   command's non-zero exit.
    /// - `--no-color` → `--color never`, plus `CARGO_TERM_COLOR=never` and
    ///   `NO_COLOR=1` for the tools cargo runs.
    /// - `--quiet`/`--verbose` → `--quiet`/`--verbose`.
    pub fn new(args: &CoverageArgs, out: Output) -> Result<Self, CliError> {
        if args.min_file_lines.is_some() && !matches!(args.format, Format::Json) {
            return Err(CliError(
                "--min-file-lines only applies to --format json; add --format json".to_string(),
            ));
        }
        let mut cargo_args = vec!["llvm-cov".to_string(), "test".to_string()];
        if let Some(path) = &args.manifest_path {
            cargo_args.push("--manifest-path".into());
            cargo_args.push(utf8_arg(path, "--manifest-path")?.to_string());
        }
        let mut push = |arg: &str| cargo_args.push(arg.to_string());

        // `--open` implies HTML, so pick destination flags for that format.
        let format = if args.open && matches!(args.format, Format::Text) {
            Format::Html
        } else {
            args.format
        };
        match format {
            Format::Text => {
                if let Some(path) = &args.output {
                    push("--output-path");
                    push(utf8_arg(path, "--output")?);
                }
            }
            Format::Lcov if args.open => {
                return Err(CliError(
                    "--open only applies to the HTML report; drop --open, or use \
                     --format html instead of --format lcov"
                        .to_string(),
                ))
            }
            Format::Lcov => {
                push("--lcov");
                push("--output-path");
                push(utf8_arg(
                    args.output
                        .as_deref()
                        .unwrap_or(std::path::Path::new("lcov.info")),
                    "--output",
                )?);
            }
            Format::Html => {
                push("--html");
                if let Some(path) = &args.output {
                    push("--output-dir");
                    push(utf8_arg(path, "--output")?);
                }
            }
            Format::Json if args.open => {
                return Err(CliError(
                    "--open only applies to the HTML report; drop --open, or use \
                     --format html instead of --format json"
                        .to_string(),
                ))
            }
            Format::Json => {
                push("--json");
                push("--summary-only");
                push("--output-path");
                push(utf8_arg(
                    args.output
                        .as_deref()
                        .unwrap_or(std::path::Path::new(JSON_OUTPUT_PATH)),
                    "--output",
                )?);
            }
        }

        if args.open {
            push("--open");
        }

        for package in &args.packages {
            push("--package");
            push(package);
        }
        for test in &args.tests {
            push("--test");
            push(test);
        }

        for feature in &args.features {
            push("--features");
            push(feature);
        }
        if args.no_default_features {
            push("--no-default-features");
        }

        if let Some(pct) = args.fail_under {
            push("--fail-under-lines");
            push(&pct.to_string());
        }

        let mut envs = Vec::new();
        if !out.color {
            push("--color");
            push("never");
            envs.push(("CARGO_TERM_COLOR", "never"));
            envs.push(("NO_COLOR", "1"));
        }
        if args.offline {
            envs.push(("CARGO_NET_OFFLINE", "true"));
        }
        match out.verbosity {
            Verbosity::Quiet => push("--quiet"),
            Verbosity::Normal => {}
            Verbosity::Verbose => push("--verbose"),
        }

        if !args.test_args.is_empty() {
            push("--");
            for arg in &args.test_args {
                push(arg);
            }
        }

        Ok(Self {
            program: "cargo",
            args: cargo_args,
            envs,
        })
    }

    /// A machine-readable preview: the program, the ordered argument array,
    /// the explicit environment overrides (never the inherited environment)
    /// and the working directory the child would use, if it changes.
    pub fn to_json(&self, working_dir: Option<&Path>) -> serde_json::Value {
        let env: serde_json::Map<String, serde_json::Value> = self
            .envs
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    serde_json::Value::String(value.to_string()),
                )
            })
            .collect();
        serde_json::json!({
            "program": self.program,
            "args": self.args,
            "env": env,
            "working_dir": working_dir.map(|dir| dir.to_string_lossy().into_owned()),
        })
    }

    /// The [`Command`] [`run`] spawns.
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(self.program);
        cmd.args(&self.args).envs(self.envs.iter().copied());
        cmd
    }
}

/// Quotes `arg` for display so argument boundaries are unambiguous: plain
/// words print as-is; anything else (spaces, quotes, the empty string) is
/// wrapped in single quotes with embedded `'` written as `'\''`.
fn shell_quote(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./=:,@%+".contains(c));
    if plain {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Shell-style: `NAME=value ... cargo llvm-cov test ...`, with each argument
/// quoted by [`shell_quote`] where needed. Display only; the child receives
/// the original arguments.
impl std::fmt::Display for Invocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (name, value) in &self.envs {
            write!(f, "{name}={value} ")?;
        }
        write!(f, "{}", self.program)?;
        for arg in &self.args {
            write!(f, " {}", shell_quote(arg))?;
        }
        Ok(())
    }
}

const MINIMUM_LLVM_COV_VERSION: (u64, u64, u64) = (0, 6, 0);

fn parse_version(output: &str) -> Option<(u64, u64, u64)> {
    let version = output
        .split_whitespace()
        .find(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let numbers: Vec<_> = version
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?
        .split('.')
        .collect();
    if numbers.len() < 3 {
        return None;
    }
    Some((
        numbers[0].parse().ok()?,
        numbers[1].parse().ok()?,
        numbers[2].parse().ok()?,
    ))
}

fn validate_version(output: &str) -> Result<(), CliError> {
    let found = parse_version(output).ok_or_else(|| {
        CliError(format!(
            "cannot parse cargo-llvm-cov version from {output:?}; update with `cargo install cargo-llvm-cov --locked --force`"
        ))
    })?;
    if found < MINIMUM_LLVM_COV_VERSION {
        return Err(CliError(format!(
            "cargo-llvm-cov {}.{}.{} is unsupported (minimum 0.6.0); update with `cargo install cargo-llvm-cov --locked --force`",
            found.0, found.1, found.2
        )));
    }
    Ok(())
}

/// The `cargo llvm-cov --version` probe; offline when the run is, so both
/// child commands see the same cargo network setting.
fn version_command(offline: bool) -> Command {
    let mut command = Command::new("cargo");
    command.args(["llvm-cov", "--version"]);
    if offline {
        command.env("CARGO_NET_OFFLINE", "true");
/// The `cargo llvm-cov --version` probe, run in `dir` when given so it
/// resolves the same project toolchain as the coverage run.
fn version_command(dir: Option<&Path>) -> Command {
    let mut command = Command::new("cargo");
    command.args(["llvm-cov", "--version"]);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    command
}

fn check_llvm_cov_version(offline: bool) -> Result<(), CliError> {
    let output = version_command(offline)
fn check_llvm_cov_version(dir: Option<&Path>) -> Result<(), CliError> {
    let output = version_command(dir)
        .output()
        .map_err(|err| {
            CliError(format!(
                "failed to inspect cargo-llvm-cov version ({err}); install with `cargo install cargo-llvm-cov`"
            ))
        })?;
    if !output.status.success() {
        return Err(CliError(
            "cargo llvm-cov --version failed; install or update with `cargo install cargo-llvm-cov --locked --force`".into(),
        ));
    }
    validate_version(&String::from_utf8_lossy(&output.stdout))
}

/// True when `path` is a regular file the current user may execute. On
/// non-Unix platforms any regular file counts.
fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// True when an executable named `opener` exists in a `PATH`-style list.
fn opener_in_path(path: Option<&std::ffi::OsStr>, opener: &str) -> bool {
    path.is_some_and(|path| {
        std::env::split_paths(path).any(|directory| is_executable_file(&directory.join(opener)))
    })
}

/// Check for the platform's browser opener before running coverage, so that
/// a missing opener produces a concrete diagnostic instead of a cryptic
/// non-zero exit status from cargo-llvm-cov. Does not contact the network.
fn ensure_opener_available(index: &Path) -> Result<(), CliError> {
    #[cfg(target_os = "windows")]
    let opener = "cmd.exe";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let opener = "xdg-open";

    if !opener_in_path(std::env::var_os("PATH").as_deref(), opener) {
        return Err(CliError(format!(
            "--open needs {opener} in PATH on this platform; install the opener or omit --open and open {} manually",
            index.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(format: Format, fail_under: Option<f64>, open: bool) -> CoverageArgs {
        CoverageArgs {
            format,
            output: None,
            fail_under,
            manifest_path: None,
            open,
            dry_run: false,
            packages: Vec::new(),
            tests: Vec::new(),
            offline: false,
            dry_run_json: false,
            uncovered: None,
            features: Vec::new(),
            no_default_features: false,
            min_file_lines: None,
            test_args: Vec::new(),
        }
    }

    fn out(verbosity: Verbosity, color: bool) -> Output {
        Output { verbosity, color }
    }

    fn normal() -> Output {
        out(Verbosity::Normal, true)
    }

    /// The forwarded arguments, for an invocation that must build.
    fn cargo_args(args: &CoverageArgs, out: Output) -> Vec<String> {
        Invocation::new(args, out).expect("valid flags").args
    }

    #[test]
    fn percentage_bounds() {
        for v in ["NaN", "inf", "-1", "101", "wat"] {
            assert!(validate_percentage(v).is_err());
        }
        assert!(validate_percentage("0").is_ok());
        assert!(validate_percentage("100").is_ok());
    }

    #[test]
    fn forwards_manifest_path() {
        let mut request = args(Format::Text, None, false);
        request.manifest_path = Some("/tmp/example/Cargo.toml".into());
        assert!(cargo_args(&request, normal())
            .windows(2)
            .any(|w| w == ["--manifest-path", "/tmp/example/Cargo.toml"]));
    }

    #[test]
    fn checks_tool_version_before_running_coverage() {
        assert_eq!(parse_version("cargo-llvm-cov 0.6.24"), Some((0, 6, 24)));
        assert_eq!(
            parse_version("cargo-llvm-cov 0.6.0-beta.1"),
            Some((0, 6, 0))
        );
        assert!(validate_version("cargo-llvm-cov 0.5.99").is_err());
        assert!(validate_version("not a version").is_err());
        assert!(validate_version("cargo-llvm-cov 0.6.0").is_ok());
    }

    #[test]
    fn forwards_packages_tests_and_test_harness_args() {
        let mut request = args(Format::Text, None, false);
        request.packages = vec!["contract".into(), "sdk".into()];
        request.tests = vec!["integration".into()];
        request.test_args = vec!["name_filter".into(), "--nocapture".into()];
        assert_eq!(
            cargo_args(&request, normal()),
            [
                "llvm-cov",
                "test",
                "--package",
                "contract",
                "--package",
                "sdk",
                "--test",
                "integration",
                "--",
                "name_filter",
                "--nocapture"
            ]
        );
    }

    #[test]
    fn fail_under_is_forwarded_as_fail_under_lines() {
        let cargo = cargo_args(&args(Format::Text, Some(80.0), false), normal());
        assert_eq!(cargo, ["llvm-cov", "test", "--fail-under-lines", "80"]);

        let cargo = cargo_args(&args(Format::Lcov, Some(92.5), false), normal());
        assert!(
            cargo.ends_with(&["--fail-under-lines".to_string(), "92.5".to_string()]),
            "{cargo:?}"
        );
    }

    #[test]
    fn no_threshold_means_no_fail_under_flag() {
        let cargo = cargo_args(&args(Format::Html, None, true), normal());
        assert_eq!(cargo, ["llvm-cov", "test", "--html", "--open"]);
    }

    #[test]
    fn color_and_verbosity_are_forwarded_to_cargo_llvm_cov() {
        let quiet = cargo_args(
            &args(Format::Text, None, false),
            out(Verbosity::Quiet, false),
        );
        assert_eq!(quiet, ["llvm-cov", "test", "--color", "never", "--quiet"]);

        let verbose = cargo_args(
            &args(Format::Text, None, false),
            out(Verbosity::Verbose, true),
        );
        assert_eq!(verbose, ["llvm-cov", "test", "--verbose"]);
    }

    #[test]
    fn json_format_writes_a_summary_only_export() {
        let cargo = cargo_args(
            &args(Format::Json, Some(80.0), false),
            out(Verbosity::Normal, true),
        );
        assert_eq!(
            cargo,
            [
                "llvm-cov",
                "test",
                "--json",
                "--summary-only",
                "--output-path",
                "coverage.json",
                "--fail-under-lines",
                "80",
            ]
        );
    }

    #[test]
    fn explicit_output_path_is_forwarded_for_each_file_format() {
        for (format, flag) in [
            (Format::Text, "--output-path"),
            (Format::Lcov, "--output-path"),
            (Format::Json, "--output-path"),
        ] {
            let mut request = args(format, None, false);
            request.output = Some("reports/result.out".into());
            let cargo = cargo_args(&request, normal());
            assert!(
                cargo
                    .windows(2)
                    .any(|pair| pair == [flag.to_string(), "reports/result.out".to_string()]),
                "{cargo:?}"
            );
        }
        let mut request = args(Format::Html, None, false);
        request.output = Some("reports/html".into());
        let cargo = cargo_args(&request, normal());
        assert!(cargo
            .windows(2)
            .any(|pair| pair == ["--output-dir".to_string(), "reports/html".to_string()]));
    }

    /// A trimmed `cargo llvm-cov test --json --summary-only` export.
    const SAMPLE: &str = r#"{
        "data": [{
            "files": [{
                "filename": "src/lib.rs",
                "summary": {"lines": {"count": 40, "covered": 34, "percent": 85.0}}
            }],
            "totals": {
                "branches": {"count": 0, "covered": 0, "notcovered": 0, "percent": 0},
                "functions": {"count": 10, "covered": 9, "percent": 90.0},
                "lines": {"count": 40, "covered": 34, "percent": 85.0},
                "regions": {"count": 60, "covered": 48, "notcovered": 12, "percent": 80.0}
            }
        }],
        "type": "llvm.coverage.json.export",
        "version": "2.0.1"
    }"#;

    const LINES: &str = r#""lines": {"count": 40, "covered": 34, "percent": 85.0}"#;

    #[test]
    fn valid_summary_yields_line_totals() {
        assert_eq!(
            validate_json_summary(SAMPLE),
            Ok(MetricTotals {
                count: 40,
                covered: 34,
                percent: 85.0,
            })
        );
    }

    #[test]
    fn each_format_maps_to_its_cargo_llvm_cov_flags() {
        let cases: [(Format, &[&str]); 4] = [
            (Format::Text, &["llvm-cov", "test"]),
            (
                Format::Lcov,
                &["llvm-cov", "test", "--lcov", "--output-path", "lcov.info"],
            ),
            (Format::Html, &["llvm-cov", "test", "--html"]),
            (
                Format::Json,
                &[
                    "llvm-cov",
                    "test",
                    "--json",
                    "--summary-only",
                    "--output-path",
                    "coverage.json",
                ],
            ),
        ];
        for (format, expected) in cases {
            assert_eq!(cargo_args(&args(format, None, false), normal()), expected);
        }
    }

    #[test]
    fn open_implies_html_from_the_default_format() {
        let cargo = cargo_args(&args(Format::Text, None, true), normal());
        assert_eq!(cargo, ["llvm-cov", "test", "--html", "--open"]);
    }

    #[test]
    fn open_with_lcov_is_rejected_instead_of_forwarding_conflicting_flags() {
        let err = Invocation::new(&args(Format::Lcov, None, true), normal())
            .expect_err("--lcov and --html conflict in cargo-llvm-cov");
        assert!(
            err.0.starts_with("--open only applies to the HTML report"),
            "{err}"
        );
    }

    #[test]
    fn zero_instrumented_lines_is_valid() {
        let json = SAMPLE.replace(
            LINES,
            r#""lines": {"count": 0, "covered": 0, "percent": 0}"#,
        );
        assert_eq!(validate_json_summary(&json).map(|lines| lines.count), Ok(0));
    }

    fn rejection(json: &str) -> String {
        validate_json_summary(json).expect_err("schema check should fail")
    }

    #[test]
    fn malformed_envelope_is_rejected() {
        assert!(rejection("not json").starts_with("invalid JSON"));
        assert!(rejection("{}").contains("`type`"));
        assert!(
            rejection(&SAMPLE.replace("llvm.coverage.json.export", "lcov")).contains("\"lcov\"")
        );
        assert!(rejection(&SAMPLE.replace("\"2.0.1\"", "\"3.0.0\"")).contains("2.x"));
        assert!(rejection(&SAMPLE.replace("\"data\"", "\"dat\"")).contains("non-empty"));
        assert!(rejection(&SAMPLE.replace("\"files\"", "\"filez\"")).contains("data[0].files"));
        assert!(rejection(&SAMPLE.replace("\"totals\"", "\"tot\"")).contains("data[0].totals"));
    }

    #[test]
    fn malformed_totals_are_rejected_with_the_offending_field() {
        assert!(rejection(&SAMPLE.replace("\"functions\"", "\"fns\""))
            .contains("data[0].totals.functions"));
        assert!(rejection(&SAMPLE.replace(
            LINES,
            r#""lines": {"count": -1, "covered": 34, "percent": 85.0}"#
        ))
        .contains("data[0].totals.lines.count"));
        assert!(rejection(&SAMPLE.replace(
            LINES,
            r#""lines": {"count": 40, "covered": 41, "percent": 85.0}"#
        ))
        .contains("exceeds"));
        assert!(rejection(&SAMPLE.replace(
            LINES,
            r#""lines": {"count": 40, "covered": 34, "percent": 185.0}"#
        ))
        .contains("outside 0..=100"));
        assert!(
            rejection(&SAMPLE.replace("\"percent\": 80.0", "\"percent\": \"80\""))
                .contains("data[0].totals.regions.percent")
        );
    }

    #[test]
    fn all_flags_combine_in_a_stable_order() {
        let invocation = Invocation::new(
            &args(Format::Html, Some(75.0), true),
            out(Verbosity::Verbose, false),
        )
        .expect("valid flags");
        assert_eq!(
            invocation,
            Invocation {
                program: "cargo",
                args: [
                    "llvm-cov",
                    "test",
                    "--html",
                    "--open",
                    "--fail-under-lines",
                    "75",
                    "--color",
                    "never",
                    "--verbose",
                ]
                .map(String::from)
                .to_vec(),
                envs: vec![("CARGO_TERM_COLOR", "never"), ("NO_COLOR", "1")],
            }
        );
    }

    #[test]
    fn color_leaves_the_child_environment_alone() {
        let invocation = Invocation::new(&args(Format::Text, None, false), normal()).unwrap();
        assert!(invocation.envs.is_empty());
    }

    #[test]
    fn command_carries_the_program_args_and_envs() {
        let invocation = Invocation::new(
            &args(Format::Lcov, Some(80.0), false),
            out(Verbosity::Normal, false),
        )
        .unwrap();
        let cmd = invocation.command();

        assert_eq!(cmd.get_program(), "cargo");
        let forwarded: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(forwarded, invocation.args);
        let envs: Vec<_> = cmd
            .get_envs()
            .map(|(k, v)| (k.to_str().unwrap(), v.and_then(|v| v.to_str())))
            .collect();
        assert_eq!(
            envs,
            [("CARGO_TERM_COLOR", Some("never")), ("NO_COLOR", Some("1"))]
        );
    }

    #[test]
    fn display_is_the_shell_command_dry_run_prints() {
        let plain = Invocation::new(&args(Format::Lcov, Some(80.0), false), normal()).unwrap();
        assert_eq!(
            plain.to_string(),
            "cargo llvm-cov test --lcov --output-path lcov.info --fail-under-lines 80"
        );

        let no_color = Invocation::new(
            &args(Format::Text, None, false),
            out(Verbosity::Quiet, false),
        )
        .unwrap();
        assert_eq!(
            no_color.to_string(),
            "CARGO_TERM_COLOR=never NO_COLOR=1 cargo llvm-cov test --color never --quiet"
        );
    }

    #[test]
    fn lcov_artifact_must_exist_and_be_nonempty() {
        let base = std::env::temp_dir().join(format!("testkit-lcov-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let missing = base.join("missing.info");
        let empty = base.join("empty.info");
        let custom = base.join("custom.info");
        std::fs::write(&empty, "").unwrap();
        std::fs::write(&custom, "TN:\nend_of_record\n").unwrap();

        let err = check_lcov_artifact(&missing).expect_err("no report was written");
        assert!(err.0.contains("missing.info"), "{err}");
        let err = check_lcov_artifact(&empty).expect_err("empty report");
        assert!(err.0.contains("empty"), "{err}");
        assert!(check_lcov_artifact(&custom).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn lcov_destination_follows_the_output_flag_and_manifest() {
        let mut request = args(Format::Lcov, None, false);
        assert_eq!(
            report_destination(&request, None),
            Some(PathBuf::from("lcov.info"))
        );
        request.output = Some("out/custom.info".into());
        assert_eq!(
            report_destination(&request, Some(Path::new("/proj/Cargo.toml"))),
            Some(PathBuf::from("/proj/out/custom.info"))
        );
    }

    #[test]
    fn offline_sets_cargo_net_offline_for_both_commands() {
        let mut request = args(Format::Text, None, false);
        request.offline = true;
        let invocation = Invocation::new(&request, normal()).unwrap();
        assert_eq!(invocation.envs, [("CARGO_NET_OFFLINE", "true")]);
        assert!(invocation
            .to_string()
            .starts_with("CARGO_NET_OFFLINE=true cargo llvm-cov test"));

        let envs: Vec<_> = version_command(true)
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_str().unwrap().to_string(),
                    v.map(|v| v.to_str().unwrap().to_string()),
                )
            })
            .collect();
        assert_eq!(
            envs,
            [("CARGO_NET_OFFLINE".to_string(), Some("true".to_string()))]
        );
    }

    #[test]
    fn without_offline_the_parent_environment_is_left_alone() {
        let invocation = Invocation::new(&args(Format::Text, None, false), normal()).unwrap();
        assert!(invocation.envs.is_empty());
        assert_eq!(version_command(false).get_envs().count(), 0);
    }

    #[test]
    fn json_preview_is_one_document_with_exact_argument_boundaries() {
        let mut request = args(Format::Text, None, false);
        request.test_args = vec!["two words".into(), String::new()];
        request.manifest_path = Some("proj/Cargo.toml".into());
        let invocation = Invocation::new(&request, out(Verbosity::Normal, false)).unwrap();
        let text = invocation
            .to_json(preview_working_dir(&request).as_deref())
            .to_string();

        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["program"], "cargo");
        let forwarded: Vec<&str> = parsed["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(forwarded, invocation.args);
        assert!(forwarded.ends_with(&["--", "two words", ""]));
        assert_eq!(parsed["working_dir"], "proj");
        assert_eq!(parsed["env"].as_object().unwrap().len(), 2);
        assert_eq!(parsed["env"]["NO_COLOR"], "1");
    }

    #[test]
    fn json_preview_without_overrides_has_an_empty_env_and_no_directory() {
        let invocation = Invocation::new(&args(Format::Text, None, false), normal()).unwrap();
        let parsed = invocation.to_json(None);
        assert!(parsed["env"].as_object().unwrap().is_empty());
        assert!(parsed["working_dir"].is_null());
    }

    fn summary_with_files(files: serde_json::Value) -> String {
        let zero = serde_json::json!({ "count": 0, "covered": 0, "percent": 0 });
        serde_json::json!({
            "type": "llvm.coverage.json.export",
            "version": "2.0.1",
            "data": [{
                "files": files,
                "totals": { "lines": zero, "functions": zero, "regions": zero }
            }]
        })
        .to_string()
    }

    fn line_summary(name: &str, count: u64, covered: u64) -> serde_json::Value {
        serde_json::json!({
            "filename": name,
            "summary": { "lines": { "count": count, "covered": covered, "percent": 0 } }
        })
    }

    #[test]
    fn uncovered_files_lists_only_wholly_uncovered_files() {
        let json = summary_with_files(serde_json::json!([
            line_summary("src/covered.rs", 10, 5),
            line_summary("src/uncovered.rs", 4, 0),
            line_summary("src/empty.rs", 0, 0),
        ]));
        assert_eq!(
            uncovered_files(&json),
            Ok(vec!["src/uncovered.rs".to_string()])
    fn export_version_must_be_numeric_major_minor_patch() {
        assert!(validate_json_summary(&SAMPLE.replace("\"2.0.1\"", "\"2.7.19\"")).is_ok());
        for bad in ["2.invalid", "2", "", "2.0", "2.0.1.9", "2..1", "2.0.-1"] {
            let err = rejection(&SAMPLE.replace("\"2.0.1\"", &format!("\"{bad}\"")));
            assert!(err.contains("malformed"), "{bad}: {err}");
            assert!(err.contains(&format!("{bad:?}")), "{bad}: {err}");
        }
        assert!(rejection(&SAMPLE.replace("\"2.0.1\"", "\"3.0.0\"")).contains("unsupported"));
    }

    #[test]
    fn percent_must_agree_with_covered_and_count() {
        let one_third = SAMPLE.replace(
            LINES,
            r#""lines": {"count": 3, "covered": 1, "percent": 33.33}"#,
        );
        assert!(validate_json_summary(&one_third).is_ok());

        let contradictory = SAMPLE.replace(
            LINES,
            r#""lines": {"count": 4, "covered": 1, "percent": 100}"#,
        );
        let err = rejection(&contradictory);
        assert!(err.contains("data[0].totals.lines.percent"), "{err}");
        assert!(err.contains("contradicts"), "{err}");

        let huge = SAMPLE.replace(
            LINES,
            r#""lines": {"count": 18446744073709551615, "covered": 18446744073709551615, "percent": 100}"#,
        );
        assert!(validate_json_summary(&huge).is_ok());
    }

    #[test]
    fn features_are_forwarded_before_the_harness_separator() {
        let mut request = args(Format::Text, None, false);
        request.packages = vec!["vault".into()];
        request.features = vec!["testutils".into(), "extra".into()];
        request.no_default_features = true;
        request.test_args = vec!["--features".into()];
        assert_eq!(
            cargo_args(&request, normal()),
            [
                "llvm-cov",
                "test",
                "--package",
                "vault",
                "--features",
                "testutils",
                "--features",
                "extra",
                "--no-default-features",
                "--",
                "--features"
            ]
        );
    }

    fn files_summary(files: serde_json::Value) -> String {
        serde_json::json!({ "data": [{ "files": files }] }).to_string()
    }

    fn file_entry(name: &str, count: u64, percent: f64) -> serde_json::Value {
        serde_json::json!({
            "filename": name,
            "summary": { "lines": { "count": count, "covered": 0, "percent": percent } }
        })
    }

    #[test]
    fn per_file_floor_names_the_file_below_the_threshold() {
        let json = files_summary(serde_json::json!([
            file_entry("src/a.rs", 100, 95.0),
            file_entry("src/b.rs", 10, 10.0),
        ]));
        let err = check_file_floor(&json, 50.0).expect_err("b.rs is below the floor");
        assert!(err.contains("src/b.rs"), "{err}");
        assert!(!err.contains("src/a.rs"), "{err}");
        assert!(check_file_floor(&json, 10.0).is_ok());
    }

    #[test]
    fn per_file_floor_skips_files_without_instrumented_lines() {
        let json = files_summary(serde_json::json!([file_entry("src/empty.rs", 0, 0.0)]));
        assert!(check_file_floor(&json, 100.0).is_ok());
    }

    #[test]
    fn min_file_lines_requires_the_json_format() {
        let mut request = args(Format::Text, None, false);
        request.min_file_lines = Some(50.0);
        let err = Invocation::new(&request, normal()).expect_err("text has no per-file data");
        assert!(err.0.contains("--format json"), "{err}");
        request.format = Format::Json;
        assert!(Invocation::new(&request, normal()).is_ok());
    fn report_destination_resolves_against_the_manifest_directory() {
        let manifest = Some(Path::new("/proj/Cargo.toml"));
        let json = args(Format::Json, None, false);
        assert_eq!(
            report_destination(&json, manifest),
            Some(PathBuf::from("/proj/coverage.json"))
        );
        assert_eq!(
            report_destination(&json, None),
            Some(PathBuf::from("coverage.json"))
        );

        let mut nested = args(Format::Json, None, false);
        nested.output = Some("out/c.json".into());
        assert_eq!(
            report_destination(&nested, manifest),
            Some(PathBuf::from("/proj/out/c.json"))
        );

        nested.output = Some("/abs/c.json".into());
        assert_eq!(
            report_destination(&nested, manifest),
            Some(PathBuf::from("/abs/c.json"))
        );
        assert_eq!(
            report_destination(&args(Format::Text, None, false), manifest),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_non_executable_opener_does_not_count_as_available() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("testkit-opener-{}", std::process::id()));
        let plain = base.join("plain");
        let exec = base.join("exec");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&exec).unwrap();
        std::fs::write(plain.join("xdg-open"), "").unwrap();
        std::fs::write(exec.join("xdg-open"), "").unwrap();
        let mode = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(plain.join("xdg-open"), mode(0o644)).unwrap();
        std::fs::set_permissions(exec.join("xdg-open"), mode(0o755)).unwrap();

        let only_plain = std::env::join_paths([&plain]).unwrap();
        assert!(!opener_in_path(Some(only_plain.as_os_str()), "xdg-open"));
        let both = std::env::join_paths([&plain, &exec]).unwrap();
        assert!(opener_in_path(Some(both.as_os_str()), "xdg-open"));
        assert!(!opener_in_path(None, "xdg-open"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn html_index_is_checked_at_the_effective_destination() {
        let base = std::env::temp_dir().join(format!("testkit-html-{}", std::process::id()));
        let empty_dir = base.join("empty");
        let custom = base.join("custom");
        std::fs::create_dir_all(&empty_dir).unwrap();
        std::fs::create_dir_all(&custom).unwrap();
        std::fs::write(custom.join("index.html"), "<html></html>").unwrap();

        let mut request = args(Format::Html, None, false);
        request.output = Some(empty_dir);
        let missing = html_index_path(&request, None);
        let err = check_html_index(&missing).expect_err("directory without an index");
        assert!(err.0.contains("index.html"), "{err}");

        request.output = Some(custom);
        assert!(check_html_index(&html_index_path(&request, None)).is_ok());
        assert!(wants_html(&request));
        assert!(wants_html(&args(Format::Text, None, true)));
        assert!(!wants_html(&args(Format::Lcov, None, false)));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn version_preflight_runs_in_the_requested_directory() {
        let external = version_command(Some(Path::new("/external/project")));
        assert_eq!(
            external.get_current_dir(),
            Some(Path::new("/external/project"))
        );
        assert_eq!(version_command(None).get_current_dir(), None);
        let args: Vec<_> = external.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args, ["llvm-cov", "--version"]);
    fn manifest_path_is_resolved_for_the_child_directory() {
        let mut request = args(Format::Text, None, false);
        request.manifest_path = Some("examples/my vault/Cargo.toml".into());
        let resolved = with_resolved_manifest(
            Invocation::new(&request, normal()).unwrap(),
            Path::new("/work/examples/my vault/Cargo.toml"),
        );
        assert!(resolved
            .args
            .windows(2)
            .any(|w| w == ["--manifest-path", "/work/examples/my vault/Cargo.toml"]));

        request.manifest_path = Some("/abs/Cargo.toml".into());
        let absolute = with_resolved_manifest(
            Invocation::new(&request, normal()).unwrap(),
            Path::new("/abs/Cargo.toml"),
        );
        assert!(absolute
            .args
            .windows(2)
            .any(|w| w == ["--manifest-path", "/abs/Cargo.toml"]));
    }

    #[test]
    fn shell_quote_keeps_argument_boundaries_distinct() {
        assert_eq!(shell_quote("--output-path"), "--output-path");
        assert_eq!(shell_quote("build reports/a.txt"), "'build reports/a.txt'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn dry_run_display_quotes_but_the_child_gets_original_arguments() {
        let mut request = args(Format::Text, None, false);
        request.output = Some("build reports/a.txt".into());
        request.test_args = vec!["two words".into(), String::new(), "it's".into()];
        let invocation = Invocation::new(&request, normal()).unwrap();
        assert_eq!(
            invocation.to_string(),
            "cargo llvm-cov test --output-path 'build reports/a.txt' -- 'two words' '' 'it'\\''s'"
        );
        let cmd = invocation.command();
        let forwarded: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(forwarded, invocation.args);
    }

    #[test]
    fn html_index_advice_follows_the_selected_destination() {
        let default = args(Format::Html, None, true);
        assert_eq!(
            html_index_path(&default, None),
            Path::new("target/llvm-cov/html/index.html")
        );

        let mut custom = args(Format::Html, None, true);
        custom.output = Some("out/cov".into());
        assert_eq!(
            html_index_path(&custom, None),
            Path::new("out/cov/index.html")
        );
        assert_eq!(
            html_index_path(&custom, Some(Path::new("/work/Cargo.toml"))),
            Path::new("/work/out/cov/index.html")
        );
        custom.output = Some("/abs/cov".into());
        assert_eq!(
            html_index_path(&custom, Some(Path::new("/work/Cargo.toml"))),
            Path::new("/abs/cov/index.html")
        );
    }

    #[test]
    fn uncovered_report_reads_the_file_without_modifying_it() {
        let path =
            std::env::temp_dir().join(format!("testkit-uncovered-{}.json", std::process::id()));
        let json = summary_with_files(serde_json::json!([line_summary("src/a.rs", 2, 0)]));
        std::fs::write(&path, &json).unwrap();
        assert!(report_uncovered(&path).is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), json);
        let _ = std::fs::remove_file(&path);
        assert!(report_uncovered(&path).is_err());
    fn drain_tail_bounds_retained_output_and_reports_truncation() {
        use std::io::Read as _;
        let (kept, truncated) = drain_tail(std::io::repeat(b'x').take(1_000_000), 16);
        assert_eq!(kept.len(), 16);
        assert!(truncated);

        let (kept, truncated) = drain_tail(&b"short"[..], 16);
        assert_eq!(kept, b"short");
        assert!(!truncated);
    }

    #[test]
    fn stderr_tail_renders_a_truncation_notice_only_when_needed() {
        let silent = StderrTail {
            bytes: Vec::new(),
            truncated: false,
        };
        assert_eq!(silent.render(), "");

        let cut = StderrTail {
            bytes: b"boom\n".to_vec(),
            truncated: true,
        };
        let rendered = cut.render();
        assert!(rendered.contains("truncated to the last"), "{rendered}");
        assert!(rendered.ends_with("boom"), "{rendered}");
    fn text_report_is_forwarded_only_without_a_file_or_browser() {
        assert!(forwards_stdout(&args(Format::Text, None, false)));
        assert!(!forwards_stdout(&args(Format::Text, None, true)));
        let mut file_report = args(Format::Text, None, false);
        file_report.output = Some("report.txt".into());
        assert!(!forwards_stdout(&file_report));
        for format in [Format::Lcov, Format::Html, Format::Json] {
            assert!(!forwards_stdout(&args(format, None, false)));
        }
    }

    #[test]
    fn open_with_json_is_rejected_before_anything_runs() {
        let err = Invocation::new(&args(Format::Json, None, true), normal())
            .expect_err("--json and --html conflict in cargo-llvm-cov");
        assert!(err.0.contains("--format json"), "{err}");
        assert!(Invocation::new(&args(Format::Json, None, false), normal()).is_ok());
        assert!(Invocation::new(&args(Format::Html, None, true), normal()).is_ok());
    }

    #[test]
    fn implicit_and_explicit_html_open_use_the_same_directory_arguments() {
        let mut implicit = args(Format::Text, None, true);
        implicit.output = Some("report".into());
        let mut explicit = args(Format::Html, None, true);
        explicit.output = Some("report".into());
        let implicit = cargo_args(&implicit, normal());
        assert_eq!(implicit, cargo_args(&explicit, normal()));
        assert!(implicit
            .windows(2)
            .any(|pair| pair == ["--output-dir", "report"]));
        assert!(!implicit.iter().any(|arg| arg == "--output-path"));
    }

    #[test]
    fn text_file_report_keeps_the_output_path_flag() {
        let mut request = args(Format::Text, None, false);
        request.output = Some("report.txt".into());
        assert!(cargo_args(&request, normal())
            .windows(2)
            .any(|pair| pair == ["--output-path", "report.txt"]));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_are_rejected_instead_of_replaced() {
        use std::os::unix::ffi::OsStringExt;
        let bad = PathBuf::from(std::ffi::OsString::from_vec(vec![b'o', 0xff]));
        for format in [Format::Text, Format::Lcov, Format::Html, Format::Json] {
            let mut request = args(format, None, false);
            request.output = Some(bad.clone());
            let err = Invocation::new(&request, normal()).expect_err("non-UTF-8 output");
            assert!(err.0.contains("not valid UTF-8"), "{err}");
        }
        let mut request = args(Format::Text, None, false);
        request.manifest_path = Some(bad);
        assert!(Invocation::new(&request, normal()).is_err());
    }

    #[test]
    fn unicode_paths_with_spaces_pass_through_unchanged() {
        let mut request = args(Format::Lcov, None, false);
        request.output = Some("my reports/résumé lcov.info".into());
        request.manifest_path = Some("my crate/Cargo.toml".into());
        let cargo = cargo_args(&request, normal());
        assert!(cargo
            .windows(2)
            .any(|pair| pair == ["--output-path", "my reports/résumé lcov.info"]));
        assert!(cargo
            .windows(2)
            .any(|pair| pair == ["--manifest-path", "my crate/Cargo.toml"]));
    }
}
