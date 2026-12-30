use anyhow::{Context, Result};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{resolve_rel_path, CompressedPolicy};
use crate::state::StateStore;

#[derive(Debug, Default)]
pub struct OverlayOutcome {
    pub changed: usize,
    pub missing: Vec<String>,
    pub sha_mismatches: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub fn apply_overlay(
    src_raw: &str,
    dest_opt: Option<&str>,
    dest_glob_opt: Option<&str>,
    only_if_exists: bool,
    expected_sha256: Option<&str>,
    patch_dir: &Path,
    envsubst: bool,
    compressed: CompressedPolicy,
    print_diff: bool,
    state: &mut StateStore,
    touched: &mut HashSet<PathBuf>,
) -> Result<OverlayOutcome> {
    let src_expanded = if envsubst {
        crate::envsubst::expand(src_raw)
    } else {
        src_raw.to_string()
    };
    let src = resolve_rel_path(patch_dir, &src_expanded);

    if !src.exists() {
        anyhow::bail!("overlay source {} does not exist", src.display());
    }

    let mut outcome = OverlayOutcome::default();

    match (dest_opt, dest_glob_opt) {
        (Some(dest_raw), None) => {
            let dest_expanded = if envsubst {
                crate::envsubst::expand(dest_raw)
            } else {
                dest_raw.to_string()
            };
            let dest = PathBuf::from(dest_expanded);

            if src.is_file() {
                if only_if_exists && !dest.exists() {
                    outcome.missing.push(format!(
                        "destination {} does not exist (only_if_exists)",
                        dest.display()
                    ));
                    return Ok(outcome);
                }
                if copy_one(
                    &src,
                    &dest,
                    expected_sha256,
                    envsubst,
                    compressed,
                    print_diff,
                    state,
                    touched,
                    &mut outcome,
                )? {
                    outcome.changed += 1;
                }
            } else if src.is_dir() {
                walk_dir(
                    &src,
                    &src,
                    &dest,
                    only_if_exists,
                    expected_sha256,
                    envsubst,
                    compressed,
                    print_diff,
                    state,
                    touched,
                    &mut outcome,
                )?;
            }
        }
        (None, Some(glob_raw)) => {
            if !src.is_file() {
                anyhow::bail!(
                    "overlay with 'dest_glob' requires 'src' ({}) to be a regular file, not a directory",
                    src.display()
                );
            }
            let glob_expanded = if envsubst {
                crate::envsubst::expand(glob_raw)
            } else {
                glob_raw.to_string()
            };
            let mut matched_files = Vec::new();
            for entry in glob::glob(&glob_expanded)
                .with_context(|| format!("invalid dest_glob pattern '{}'", glob_expanded))?
            {
                let p = entry?;
                if p.is_file() {
                    matched_files.push(p);
                }
            }
            matched_files.sort();

            if matched_files.is_empty() {
                outcome
                    .missing
                    .push(format!("dest_glob '{}' matched 0 files", glob_expanded));
                return Ok(outcome);
            }

            for target in matched_files {
                if copy_one(
                    &src,
                    &target,
                    expected_sha256,
                    envsubst,
                    compressed,
                    print_diff,
                    state,
                    touched,
                    &mut outcome,
                )? {
                    outcome.changed += 1;
                }
            }
        }
        (Some(_), Some(_)) => {
            anyhow::bail!("overlay rule cannot specify both 'dest' and 'dest_glob'");
        }
        (None, None) => {
            anyhow::bail!("overlay rule requires either 'dest' or 'dest_glob'");
        }
    }

    Ok(outcome)
}

#[allow(clippy::too_many_arguments)]
fn walk_dir(
    root: &Path,
    cur: &Path,
    dest_root: &Path,
    only_if_exists: bool,
    expected_sha256: Option<&str>,
    envsubst: bool,
    compressed: CompressedPolicy,
    print_diff: bool,
    state: &mut StateStore,
    touched: &mut HashSet<PathBuf>,
    outcome: &mut OverlayOutcome,
) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(cur)
        .with_context(|| format!("failed to read dir {}", cur.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .map(|e| e.path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            walk_dir(
                root,
                &path,
                dest_root,
                only_if_exists,
                expected_sha256,
                envsubst,
                compressed,
                print_diff,
                state,
                touched,
                outcome,
            )?;
        } else if path.is_file() {
            let rel = path.strip_prefix(root)?;
            let target = dest_root.join(rel);
            if only_if_exists && !target.exists() {
                outcome.missing.push(format!(
                    "destination {} does not exist (only_if_exists)",
                    target.display()
                ));
                continue;
            }
            if copy_one(
                &path,
                &target,
                expected_sha256,
                envsubst,
                compressed,
                print_diff,
                state,
                touched,
                outcome,
            )? {
                outcome.changed += 1;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn copy_one(
    src: &Path,
    target: &Path,
    expected_sha256: Option<&str>,
    envsubst: bool,
    compressed: CompressedPolicy,
    print_diff: bool,
    state: &mut StateStore,
    touched: &mut HashSet<PathBuf>,
    outcome: &mut OverlayOutcome,
) -> Result<bool> {
    let raw = fs::read(src).with_context(|| format!("failed to read overlay {}", src.display()))?;
    let bytes = if envsubst {
        match std::str::from_utf8(&raw) {
            Ok(s) => crate::envsubst::expand(s).into_bytes(),
            Err(_) => raw,
        }
    } else {
        raw
    };

    // Snapshot existing file if present, otherwise record that overlay created it
    let base = state.load_base_bytes(target)?;
    if let Some(exp) = expected_sha256 {
        match &base {
            Some(orig_bytes) => {
                let actual = crate::state::sha256_hex(orig_bytes);
                if !actual.eq_ignore_ascii_case(exp.trim()) {
                    outcome.sha_mismatches.push(format!(
                        "{}: expected_sha256 '{}' did not match actual '{}'",
                        target.display(),
                        exp.trim(),
                        actual
                    ));
                    return Ok(false);
                }
            }
            None => {
                outcome.sha_mismatches.push(format!(
                    "{}: expected_sha256 '{}' set but target does not exist",
                    target.display(),
                    exp.trim()
                ));
                return Ok(false);
            }
        }
    } else if base.is_none() {
        state.record_created_target(target)?;
    }
    touched.insert(target.to_path_buf());
    state.write_target(target, &bytes, compressed, print_diff)
}
