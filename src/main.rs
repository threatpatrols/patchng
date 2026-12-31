mod config;
mod envsubst;
mod patchers;
mod state;

use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use std::collections::{BTreeMap, HashSet};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use config::{CompressedPolicy, FailurePolicy, FormatSpec, Manifest, PatchRule};
use state::StateStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Debug, Parser)]
#[command(
    name = "patchng",
    version,
    about = "Patch Next Generation — static multi-format declarative file patcher with snapshot/rollback and optional execve wrapper"
)]
struct Cli {
    /// Path to patchng YAML manifest or conf.d directory of *.yaml/*.yml manifests
    #[arg(short, long, env = "PATCHNG_CONFIG")]
    config: Option<PathBuf>,

    /// Base directory for relative snippet/overlay files (auto-discovers ., /etc/patchng, /app/patchng)
    #[arg(short = 'd', long, env = "PATCHNG_DIR")]
    patch_dir: Option<PathBuf>,

    /// Directory for storing clean .orig snapshots outside target directories
    #[arg(long, env = "PATCHNG_STATE_DIR")]
    state_dir: Option<PathBuf>,

    /// Disable patching and restore any previously patched targets from snapshots
    #[arg(long, env = "PATCHNG_DISABLE", value_parser = parse_bool_env, default_value_t = false)]
    disable: bool,

    /// Restore all snapshotted targets to their original state without applying patches
    #[arg(long, default_value_t = false)]
    restore: bool,

    /// Compute patches without writing any files
    #[arg(long, default_value_t = false)]
    dry_run: bool,

    /// Check for pending changes without writing (exits 2 if changes are needed, 0 if clean)
    #[arg(long, default_value_t = false)]
    check: bool,

    /// Print status of all targets tracked in --state-dir and exit
    #[arg(long, default_value_t = false)]
    status: bool,

    /// Print unified diff of changes to stderr
    #[arg(long, default_value_t = false)]
    diff: bool,

    /// Generate a bsdiff binary delta file: --make-bsdiff <OLD> <NEW> <OUT>
    #[arg(long, num_args = 3, value_names = ["OLD", "NEW", "OUT"])]
    make_bsdiff: Option<Vec<PathBuf>>,

    /// Drop privileges to user[:group] or uid[:gid] before exec'ing CMD (e.g. nginx:nginx or 1000:1000)
    #[arg(short, long, env = "PATCHNG_USER")]
    user: Option<String>,

    /// Log verbosity
    #[arg(long, env = "PATCHNG_LOG_LEVEL", value_enum, default_value_t = LogLevel::Info)]
    log_level: LogLevel,

    /// Optional command and arguments to exec via execve after patching (passed after --)
    #[arg(last = true)]
    cmd: Vec<String>,
}

fn parse_bool_env(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" | "" => Ok(false),
        other => Err(format!("invalid boolean value: '{}'", other)),
    }
}

struct Logger {
    level: LogLevel,
}

impl Logger {
    fn log(&self, lvl: LogLevel, msg: &str) {
        if lvl <= self.level {
            let tag = match lvl {
                LogLevel::Error => "ERROR",
                LogLevel::Warn => "WARN",
                LogLevel::Info => "INFO",
                LogLevel::Debug => "DEBUG",
            };
            eprintln!("[patchng] {}: {}", tag, msg);
        }
    }
    fn error(&self, msg: &str) {
        self.log(LogLevel::Error, msg);
    }
    fn warn(&self, msg: &str) {
        self.log(LogLevel::Warn, msg);
    }
    fn info(&self, msg: &str) {
        self.log(LogLevel::Info, msg);
    }
    fn debug(&self, msg: &str) {
        self.log(LogLevel::Debug, msg);
    }
}

enum RunOutcome {
    Clean,
    DriftDetected(usize),
}

fn main() {
    let cli = Cli::parse();
    let log = Logger {
        level: cli.log_level,
    };

    match run(&cli, &log) {
        Ok(RunOutcome::Clean) => {}
        Ok(RunOutcome::DriftDetected(count)) => {
            log.info(&format!("check failed: {} pending change(s)", count));
            std::process::exit(2);
        }
        Err(err) => {
            log.error(&format!("{:#}", err));
            std::process::exit(1);
        }
    }

    if !cli.cmd.is_empty() {
        if let Some(ref user_spec) = cli.user {
            if let Err(err) = drop_privileges(user_spec) {
                log.error(&format!("privilege drop failed: {:#}", err));
                std::process::exit(1);
            }
            log.debug(&format!("dropped privileges to {}", user_spec));
        }

        let err = Command::new(&cli.cmd[0]).args(&cli.cmd[1..]).exec();
        log.error(&format!("exec '{}' failed: {}", cli.cmd[0], err));
        std::process::exit(127);
    }
}

fn run(cli: &Cli, log: &Logger) -> Result<RunOutcome> {
    if let Some(ref paths) = cli.make_bsdiff {
        patchers::binary::make_bsdiff_file(&paths[0], &paths[1], &paths[2])?;
        log.info(&format!(
            "wrote bsdiff delta {} -> {} to {}",
            paths[0].display(),
            paths[1].display(),
            paths[2].display()
        ));
        return Ok(RunOutcome::Clean);
    }

    if cli.status {
        let state = StateStore::open(cli.state_dir.clone(), true);
        let report = state.status_report();
        if report.is_empty() {
            println!("no tracked targets in {}", state.dir().display());
        } else {
            for item in report {
                let orig = item
                    .orig_sha256
                    .as_deref()
                    .map(|s| &s[..s.len().min(12)])
                    .unwrap_or("-");
                let disk = item
                    .disk_sha256
                    .as_deref()
                    .map(|s| &s[..s.len().min(12)])
                    .unwrap_or("-");
                println!(
                    "{:<8}  {}  (orig:{} disk:{})",
                    item.state, item.target, orig, disk
                );
            }
        }
        return Ok(RunOutcome::Clean);
    }

    let effective_dry_run = cli.dry_run || cli.check;
    let mut state = StateStore::open(cli.state_dir.clone(), effective_dry_run);
    if state.is_writable() {
        log.debug(&format!("using state dir {}", state.dir().display()));
    } else if !effective_dry_run {
        log.warn(&format!(
            "state dir {} is not writable; patching in place without persistent snapshots",
            state.dir().display()
        ));
    }

    if cli.disable || cli.restore {
        let reason = if cli.disable {
            "PATCHNG_DISABLE/--disable is set"
        } else {
            "--restore requested"
        };
        log.info(&format!("{}, skipping patches", reason));
        let restored = state.restore_untracked(&HashSet::new(), CompressedPolicy::Remove)?;
        if restored > 0 {
            log.info(&format!(
                "{} {} file(s) from snapshots",
                if effective_dry_run {
                    "would restore"
                } else {
                    "restored"
                },
                restored
            ));
        }
        if cli.check && restored > 0 {
            return Ok(RunOutcome::DriftDetected(restored));
        }
        return Ok(RunOutcome::Clean);
    }

    let config_files = resolve_config_paths(cli)?;
    if config_files.is_empty() {
        log.info("no patchng.yaml config file found, skipping");
        return Ok(RunOutcome::Clean);
    }

    let mut manifests = Vec::with_capacity(config_files.len());
    for cfg_path in config_files {
        let patch_dir = if let Some(ref d) = cli.patch_dir {
            d.clone()
        } else {
            cfg_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."))
        };
        let manifest = config::load_manifest(&cfg_path)?;
        log.debug(&format!(
            "loaded {} rule(s) from {}",
            manifest.patches.len(),
            cfg_path.display()
        ));
        manifests.push((manifest, patch_dir));
    }

    apply_manifests(&manifests, cli, effective_dry_run, &mut state, log)
}

fn resolve_config_paths(cli: &Cli) -> Result<Vec<PathBuf>> {
    if let Some(ref p) = cli.config {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(p)
                .with_context(|| format!("failed to read config directory {}", p.display()))?
                .collect::<std::result::Result<Vec<_>, _>>()?
                .into_iter()
                .map(|e| e.path())
                .filter(|path| {
                    path.is_file()
                        && matches!(
                            path.extension().and_then(|e| e.to_str()),
                            Some("yaml" | "yml")
                        )
                })
                .collect();
            files.sort();
            return Ok(files);
        }
        return Ok(vec![p.clone()]);
    }
    let search_dirs: Vec<PathBuf> = if let Some(ref d) = cli.patch_dir {
        vec![d.clone()]
    } else {
        vec![
            PathBuf::from("."),
            PathBuf::from("/etc/patchng"),
            PathBuf::from("/app/patchng"),
        ]
    };
    for dir in search_dirs {
        for name in ["patchng.yaml", "patchng.yml"] {
            let cand = dir.join(name);
            if cand.exists() {
                return Ok(vec![cand]);
            }
        }
    }
    Ok(Vec::new())
}

fn apply_manifests(
    manifests: &[(Manifest, PathBuf)],
    cli: &Cli,
    dry_run: bool,
    state: &mut StateStore,
    log: &Logger,
) -> Result<RunOutcome> {
    // Accumulate in-memory mutations per target so multiple rules/manifests can cleanly chain
    // on the same target file starting from its clean .orig snapshot.
    let mut staged_files: BTreeMap<PathBuf, (Vec<u8>, CompressedPolicy)> = BTreeMap::new();
    let mut touched_targets: HashSet<PathBuf> = HashSet::new();
    let mut overlay_changed = 0usize;

    for (manifest, patch_dir) in manifests {
        apply_single_manifest(
            manifest,
            patch_dir,
            cli,
            dry_run,
            state,
            log,
            &mut staged_files,
            &mut touched_targets,
            &mut overlay_changed,
        )?;
    }

    for refreshed in state.take_refreshed_targets() {
        log.info(&format!(
            "upstream change detected on {}; {} .orig snapshot",
            refreshed.display(),
            if dry_run {
                "would refresh"
            } else {
                "refreshed"
            }
        ));
    }

    let mut written = 0usize;
    for (target, (content, compressed)) in staged_files {
        if state.write_target(&target, &content, compressed, cli.diff)? {
            written += 1;
            log.info(&format!(
                "{} {}",
                if dry_run { "would patch" } else { "patched" },
                target.display()
            ));
        } else {
            log.debug(&format!("unchanged {}", target.display()));
        }
    }

    let default_compressed = manifests
        .last()
        .map(|(m, _)| m.defaults.compressed_siblings)
        .unwrap_or(CompressedPolicy::Remove);

    // Restore any previously-tracked files that are no longer referenced by any active rule
    let restored = state.restore_untracked(&touched_targets, default_compressed)?;
    if restored > 0 {
        log.info(&format!(
            "{} {} previously-patched file(s) no longer in manifest",
            if dry_run { "would restore" } else { "restored" },
            restored
        ));
    }

    let total_changes = written + overlay_changed + restored;
    if total_changes == 0 {
        log.info("no changes needed");
        return Ok(RunOutcome::Clean);
    }

    if cli.check {
        return Ok(RunOutcome::DriftDetected(total_changes));
    }

    Ok(RunOutcome::Clean)
}

#[allow(clippy::too_many_arguments)]
fn apply_single_manifest(
    manifest: &Manifest,
    patch_dir: &Path,
    cli: &Cli,
    dry_run: bool,
    state: &mut StateStore,
    log: &Logger,
    staged_files: &mut BTreeMap<PathBuf, (Vec<u8>, CompressedPolicy)>,
    touched_targets: &mut HashSet<PathBuf>,
    overlay_changed: &mut usize,
) -> Result<()> {
    for (idx, rule) in manifest.patches.iter().enumerate() {
        let label = rule.display_name(idx);

        if let Some(ref guard) = rule.when {
            if !guard.evaluate() {
                log.debug(&format!("rule {} skipped by 'when' guard", label));
                continue;
            }
        }

        let on_missing = rule.effective_on_missing(&manifest.defaults);
        let on_no_match = rule.effective_on_no_match(&manifest.defaults);
        let compressed = rule.effective_compressed(&manifest.defaults);

        if let FormatSpec::Overlay {
            ref src,
            ref dest,
            ref dest_glob,
            only_if_exists,
            envsubst,
        } = rule.spec
        {
            match patchers::overlay::apply_overlay(
                src,
                dest.as_deref(),
                dest_glob.as_deref(),
                only_if_exists,
                rule.expected_sha256.as_deref(),
                patch_dir,
                envsubst,
                compressed,
                cli.diff,
                state,
                touched_targets,
            ) {
                Ok(outcome) => {
                    for msg in &outcome.missing {
                        handle_policy(on_missing, &format!("overlay {}: {}", label, msg), log)?;
                    }
                    for msg in &outcome.sha_mismatches {
                        handle_policy(on_no_match, &format!("overlay {}: {}", label, msg), log)?;
                    }
                    *overlay_changed += outcome.changed;
                    log.info(&format!(
                        "overlay {} synced ({} file(s) changed)",
                        label, outcome.changed
                    ));
                }
                Err(e) => handle_policy(on_missing, &format!("overlay {}: {:#}", label, e), log)?,
            }
            continue;
        }

        if let FormatSpec::Diff {
            ref content,
            ref from_file,
            base_dir: Some(ref base_dir_str),
            strip,
            fuzz,
            ignore_crlf,
            ignore_whitespace,
            detect_already_applied,
            envsubst,
        } = rule.spec
        {
            if rule.target.is_some() || rule.glob.is_some() {
                anyhow::bail!(
                    "rule {}: diff with 'base_dir' cannot also specify 'target' or 'glob'",
                    label
                );
            }
            let raw_patch = config::resolve_content(content, from_file, patch_dir, envsubst)?;
            let base_dir_expanded = if envsubst {
                envsubst::expand(base_dir_str)
            } else {
                base_dir_str.clone()
            };
            let sections = patchers::diff::parse_multi_file_diff(
                &raw_patch,
                Path::new(&base_dir_expanded),
                strip.unwrap_or(1),
            )?;
            let diff_opts = patchers::diff::DiffOptions {
                fuzz,
                ignore_crlf,
                ignore_whitespace,
                detect_already_applied,
            };

            for section in sections {
                match section.action {
                    patchers::diff::MultiFileAction::Create(target) => {
                        let new_content =
                            patchers::diff::extract_created_content(&section.patch_text)?;
                        if state.load_base_bytes(&target)?.is_none() {
                            state.record_created_target(&target)?;
                        }
                        staged_files.insert(target.clone(), (new_content.into_bytes(), compressed));
                        touched_targets.insert(target);
                    }
                    patchers::diff::MultiFileAction::Delete(target) => {
                        staged_files.remove(&target);
                        if !target.exists() {
                            if detect_already_applied {
                                log.info(&format!(
                                    "rule {}: {} already deleted upstream, skipping",
                                    label,
                                    target.display()
                                ));
                                touched_targets.insert(target);
                            } else {
                                handle_policy(
                                    on_missing,
                                    &format!(
                                        "rule {}: delete target {} does not exist",
                                        label,
                                        target.display()
                                    ),
                                    log,
                                )?;
                            }
                        } else {
                            if state.delete_target(&target, compressed, cli.diff)? {
                                *overlay_changed += 1;
                                log.info(&format!(
                                    "{} {}",
                                    if dry_run { "would delete" } else { "deleted" },
                                    target.display()
                                ));
                            }
                            touched_targets.insert(target);
                        }
                    }
                    patchers::diff::MultiFileAction::Modify(target) => {
                        let current_bytes = if let Some((existing, _)) = staged_files.get(&target) {
                            existing.clone()
                        } else {
                            match state.load_base_bytes(&target)? {
                                Some(bytes) => bytes,
                                None => {
                                    handle_policy(
                                        on_missing,
                                        &format!(
                                            "rule {}: target {} does not exist",
                                            label,
                                            target.display()
                                        ),
                                        log,
                                    )?;
                                    continue;
                                }
                            }
                        };
                        let current_text = String::from_utf8(current_bytes).with_context(|| {
                            format!("target {} is not valid UTF-8", target.display())
                        })?;

                        let res = patchers::diff::apply_patch_str(
                            &current_text,
                            &section.patch_text,
                            diff_opts,
                        )?;
                        if res.already_applied {
                            log.info(&format!(
                                "rule {} on {}: diff already applied upstream, skipping",
                                label,
                                target.display()
                            ));
                        }
                        for msg in &res.outcome.unmatched_ops {
                            handle_policy(
                                on_no_match,
                                &format!("rule {} on {}: {}", label, target.display(), msg),
                                log,
                            )?;
                        }
                        staged_files.insert(
                            target.clone(),
                            (res.outcome.output.into_bytes(), compressed),
                        );
                        touched_targets.insert(target);
                    }
                }
            }
            continue;
        }

        let targets = expand_rule_targets(rule)?;
        if targets.is_empty() {
            handle_policy(
                on_missing,
                &format!("rule {}: no matching target files found", label),
                log,
            )?;
            continue;
        }

        for target in targets {
            let current_bytes = if let Some((existing, _)) = staged_files.get(&target) {
                existing.clone()
            } else {
                match state.load_base_bytes(&target)? {
                    Some(bytes) => bytes,
                    None => {
                        handle_policy(
                            on_missing,
                            &format!("rule {}: target {} does not exist", label, target.display()),
                            log,
                        )?;
                        continue;
                    }
                }
            };

            if !verify_expected_sha256(
                &current_bytes,
                &rule.expected_sha256,
                &target,
                &label,
                on_no_match,
                log,
            )? {
                continue;
            }

            if let FormatSpec::Binary { ref ops } = rule.spec {
                let outcome = patchers::binary::apply(&current_bytes, ops, patch_dir)?;
                for msg in &outcome.unmatched_ops {
                    handle_policy(
                        on_no_match,
                        &format!("rule {} on {}: {}", label, target.display(), msg),
                        log,
                    )?;
                }
                log.debug(&format!(
                    "rule {} on {}: {} binary op(s) matched",
                    label,
                    target.display(),
                    outcome.matched_ops
                ));
                staged_files.insert(target.clone(), (outcome.output, compressed));
                touched_targets.insert(target);
                continue;
            }

            let current_text = String::from_utf8(current_bytes)
                .with_context(|| format!("target {} is not valid UTF-8", target.display()))?;

            let outcome = match &rule.spec {
                FormatSpec::Html { ops } => patchers::html::apply(&current_text, ops, patch_dir)?,
                FormatSpec::Json { pretty, ops } => {
                    patchers::json::apply(&current_text, ops, *pretty)?
                }
                FormatSpec::Yaml { ops } => patchers::yaml::apply(&current_text, ops)?,
                FormatSpec::Toml { ops } => patchers::toml::apply(&current_text, ops)?,
                FormatSpec::Text { ops } => patchers::text::apply(&current_text, ops, patch_dir)?,
                FormatSpec::Diff {
                    content,
                    from_file,
                    base_dir: None,
                    strip: _,
                    fuzz,
                    ignore_crlf,
                    ignore_whitespace,
                    detect_already_applied,
                    envsubst,
                } => {
                    let res = patchers::diff::apply_single(
                        &current_text,
                        content,
                        from_file,
                        patch_dir,
                        *envsubst,
                        patchers::diff::DiffOptions {
                            fuzz: *fuzz,
                            ignore_crlf: *ignore_crlf,
                            ignore_whitespace: *ignore_whitespace,
                            detect_already_applied: *detect_already_applied,
                        },
                    )?;
                    if res.already_applied {
                        log.info(&format!(
                            "rule {} on {}: diff already applied upstream, skipping",
                            label,
                            target.display()
                        ));
                    }
                    res.outcome
                }
                FormatSpec::Diff {
                    base_dir: Some(_), ..
                }
                | FormatSpec::Binary { .. }
                | FormatSpec::Overlay { .. } => unreachable!(),
            };

            for msg in &outcome.unmatched_ops {
                handle_policy(
                    on_no_match,
                    &format!("rule {} on {}: {}", label, target.display(), msg),
                    log,
                )?;
            }

            log.debug(&format!(
                "rule {} on {}: {} op(s) matched",
                label,
                target.display(),
                outcome.matched_ops
            ));
            staged_files.insert(target.clone(), (outcome.output.into_bytes(), compressed));
            touched_targets.insert(target);
        }
    }

    Ok(())
}

fn expand_rule_targets(rule: &PatchRule) -> Result<Vec<PathBuf>> {
    if let Some(ref t) = rule.target {
        let p = PathBuf::from(t);
        if p.exists() {
            return Ok(vec![p]);
        }
        return Ok(Vec::new());
    }
    if let Some(ref pattern) = rule.glob {
        let mut out = Vec::new();
        for entry in
            glob::glob(pattern).with_context(|| format!("invalid glob pattern '{}'", pattern))?
        {
            let p = entry?;
            if p.is_file() {
                out.push(p);
            }
        }
        out.sort();
        return Ok(out);
    }
    anyhow::bail!("rule requires either 'target' or 'glob'");
}

fn verify_expected_sha256(
    bytes: &[u8],
    expected: &Option<String>,
    target: &Path,
    label: &str,
    on_no_match: FailurePolicy,
    log: &Logger,
) -> Result<bool> {
    if let Some(ref exp) = expected {
        let actual = state::sha256_hex(bytes);
        if !actual.eq_ignore_ascii_case(exp.trim()) {
            handle_policy(
                on_no_match,
                &format!(
                    "rule {} on {}: expected_sha256 '{}' did not match actual '{}'",
                    label,
                    target.display(),
                    exp.trim(),
                    actual
                ),
                log,
            )?;
            return Ok(false);
        }
    }
    Ok(true)
}

fn handle_policy(policy: FailurePolicy, msg: &str, log: &Logger) -> Result<()> {
    match policy {
        FailurePolicy::Skip => {
            log.debug(msg);
            Ok(())
        }
        FailurePolicy::Warn => {
            log.warn(msg);
            Ok(())
        }
        FailurePolicy::Fail => anyhow::bail!("{}", msg),
    }
}

fn resolve_user_group(spec: &str) -> Result<(nix::unistd::Uid, nix::unistd::Gid)> {
    let (user_str, group_opt) = match spec.split_once(':') {
        Some((u, g)) => (u.trim(), Some(g.trim())),
        None => (spec.trim(), None),
    };

    let (uid, default_gid) = if let Ok(uid_num) = user_str.parse::<u32>() {
        (
            nix::unistd::Uid::from_raw(uid_num),
            nix::unistd::Gid::from_raw(uid_num),
        )
    } else {
        let user = nix::unistd::User::from_name(user_str)
            .with_context(|| format!("failed to look up user '{}'", user_str))?
            .ok_or_else(|| anyhow::anyhow!("user '{}' not found", user_str))?;
        (user.uid, user.gid)
    };

    let gid = match group_opt {
        Some(g_str) if !g_str.is_empty() => {
            if let Ok(gid_num) = g_str.parse::<u32>() {
                nix::unistd::Gid::from_raw(gid_num)
            } else {
                let group = nix::unistd::Group::from_name(g_str)
                    .with_context(|| format!("failed to look up group '{}'", g_str))?
                    .ok_or_else(|| anyhow::anyhow!("group '{}' not found", g_str))?;
                group.gid
            }
        }
        _ => default_gid,
    };

    Ok((uid, gid))
}

fn drop_privileges(spec: &str) -> Result<()> {
    let (uid, gid) = resolve_user_group(spec)?;

    // Clear supplementary groups when dropping from root so root's groups don't leak
    if nix::unistd::geteuid().is_root() {
        nix::unistd::setgroups(&[gid]).with_context(|| format!("setgroups([{}]) failed", gid))?;
    }
    nix::unistd::setgid(gid).with_context(|| format!("setgid({}) failed", gid))?;
    nix::unistd::setuid(uid).with_context(|| format!("setuid({}) failed", uid))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn end_to_end_snapshot_patch_and_restore() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("index.html");
        let gz = dir.path().join("index.html.gz");
        let patch_dir = dir.path().join("patch");
        let state_dir = dir.path().join("state");
        fs::create_dir_all(&patch_dir).unwrap();

        let orig_html = "<html><head><title>Upstream</title></head><body></body></html>\n";
        fs::write(&target, orig_html).unwrap();
        fs::write(&gz, b"stale-gz").unwrap();

        let cfg = format!(
            r#"
version: 1
patches:
  - name: brand-html
    target: "{}"
    format: html
    ops:
      - selector: title
        action: set_text
        content: "Foobar Portal"
      - selector: head
        action: append
        content: '<meta name="app" content="Foobar">'
"#,
            target.display()
        );
        let cfg_path = patch_dir.join("patchng.yaml");
        fs::write(&cfg_path, cfg).unwrap();

        let log = Logger {
            level: LogLevel::Error,
        };

        // Run 1: applies patch and removes stale .gz
        let cli = Cli {
            config: Some(cfg_path.clone()),
            patch_dir: Some(patch_dir.clone()),
            state_dir: Some(state_dir.clone()),
            disable: false,
            restore: false,
            dry_run: false,
            check: false,
            status: false,
            diff: false,
            make_bsdiff: None,
            user: None,
            log_level: LogLevel::Error,
            cmd: vec![],
        };
        run(&cli, &log).unwrap();
        let patched = fs::read_to_string(&target).unwrap();
        assert!(patched.contains("<title>Foobar Portal</title>"));
        assert!(patched.contains("<meta name=\"app\" content=\"Foobar\"></head>"));
        assert!(!gz.exists());

        // Run 2: idempotent (does not duplicate meta tag)
        run(&cli, &log).unwrap();
        let patched2 = fs::read_to_string(&target).unwrap();
        assert_eq!(patched, patched2);

        // Run 3: disable restores original snapshot
        let cli_disable = Cli {
            disable: true,
            ..cli
        };
        run(&cli_disable, &log).unwrap();
        let restored = fs::read_to_string(&target).unwrap();
        assert_eq!(restored, orig_html);
    }

    #[test]
    fn resolves_numeric_and_named_users() {
        let (u1, g1) = resolve_user_group("1000").unwrap();
        assert_eq!(u1.as_raw(), 1000);
        assert_eq!(g1.as_raw(), 1000);

        let (u2, g2) = resolve_user_group("1000:2000").unwrap();
        assert_eq!(u2.as_raw(), 1000);
        assert_eq!(g2.as_raw(), 2000);

        let (ur, gr) = resolve_user_group("root:root").unwrap();
        assert_eq!(ur.as_raw(), 0);
        assert_eq!(gr.as_raw(), 0);

        assert!(resolve_user_group("nonexistent_patchng_user_xyz").is_err());
    }
}
