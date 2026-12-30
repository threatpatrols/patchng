use anyhow::{Context, Result};
use diffy::{Hunk, Line, Patch};
use std::path::{Component, Path, PathBuf};

use crate::config::resolve_content;
use crate::patchers::PatchOutcome;

#[derive(Debug, Clone, Copy)]
pub struct DiffOptions {
    pub fuzz: usize,
    pub ignore_crlf: bool,
    pub ignore_whitespace: bool,
    pub detect_already_applied: bool,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            fuzz: 0,
            ignore_crlf: false,
            ignore_whitespace: false,
            detect_already_applied: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DiffApplyOutcome {
    pub outcome: PatchOutcome,
    pub already_applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MultiFileAction {
    Modify(PathBuf),
    Create(PathBuf),
    Delete(PathBuf),
}

#[derive(Debug, Clone)]
pub struct FileDiffSection {
    pub action: MultiFileAction,
    pub patch_text: String,
}

/// Applies a single-file unified diff with GNU-patch-inspired features:
/// - Line-offset search
/// - Opt-in fuzz factor (`fuzz: 0` strict default)
/// - Opt-in CRLF and whitespace tolerance
/// - Reverse-hunk "already applied" detection
/// - Detailed per-hunk diagnostics on failure
pub fn apply_single(
    input: &str,
    content: &Option<String>,
    from_file: &Option<String>,
    patch_dir: &Path,
    envsubst: bool,
    opts: DiffOptions,
) -> Result<DiffApplyOutcome> {
    let raw_patch = resolve_content(content, from_file, patch_dir, envsubst)?;
    apply_patch_str(input, &raw_patch, opts)
}

pub fn apply_patch_str(
    input: &str,
    raw_patch: &str,
    opts: DiffOptions,
) -> Result<DiffApplyOutcome> {
    let normalized_patch = if opts.ignore_crlf {
        raw_patch.replace("\r\n", "\n")
    } else {
        raw_patch.to_string()
    };
    let patch = Patch::from_str(&normalized_patch).context("failed to parse unified diff")?;
    let hunks = patch.hunks();
    if hunks.is_empty() {
        return Ok(DiffApplyOutcome {
            outcome: PatchOutcome {
                output: input.to_string(),
                matched_ops: 0,
                unmatched_ops: vec!["unified diff contains 0 hunks".to_string()],
            },
            already_applied: false,
        });
    }

    let target_uses_crlf = detect_crlf(input);
    let mut lines: Vec<String> = split_lines_preserve(input);
    let mut delta: isize = 0;
    let mut matched = 0usize;
    let mut already_applied_count = 0usize;
    let mut unmatched = Vec::new();

    for (hunk_idx, hunk) in hunks.iter().enumerate() {
        let hunk_label = format_hunk_header(hunk_idx + 1, hunk);
        let expected_start =
            (hunk.old_range().start().saturating_sub(1) as isize + delta).max(0) as usize;

        if let Some((pos, old_len, replacement)) =
            try_apply_hunk(&lines, hunk, expected_start, opts, target_uses_crlf, false)
        {
            let new_len = replacement.len();
            lines.splice(pos..pos + old_len, replacement);
            delta += new_len as isize - old_len as isize;
            matched += 1;
            continue;
        }

        // Forward match failed — check if the hunk is already present in reverse
        if opts.detect_already_applied {
            let rev_expected =
                (hunk.new_range().start().saturating_sub(1) as isize).max(0) as usize;
            if try_apply_hunk(&lines, hunk, rev_expected, opts, target_uses_crlf, true).is_some() {
                already_applied_count += 1;
                continue;
            }
        }

        unmatched.push(format!(
            "{}: context mismatch (fuzz={}, ignore_crlf={}, ignore_whitespace={})",
            hunk_label, opts.fuzz, opts.ignore_crlf, opts.ignore_whitespace
        ));
    }

    let all_already_applied =
        matched == 0 && unmatched.is_empty() && already_applied_count == hunks.len();

    if !unmatched.is_empty() {
        // Atomic per-file behavior: do not partially corrupt input when a hunk fails
        return Ok(DiffApplyOutcome {
            outcome: PatchOutcome {
                output: input.to_string(),
                matched_ops: 0,
                unmatched_ops: unmatched,
            },
            already_applied: false,
        });
    }

    Ok(DiffApplyOutcome {
        outcome: PatchOutcome {
            output: lines.concat(),
            matched_ops: matched,
            unmatched_ops: Vec::new(),
        },
        already_applied: all_already_applied,
    })
}

/// Splits a multi-file unified diff (`git diff`, `diff -ru`, PR `.patch`/`.diff`) into
/// per-file sections with `strip` (`-pN`) path stripping and traversal protection.
pub fn parse_multi_file_diff(
    raw_patch: &str,
    base_dir: &Path,
    strip: usize,
) -> Result<Vec<FileDiffSection>> {
    let normalized = raw_patch.replace("\r\n", "\n");
    let raw_lines: Vec<&str> = normalized.lines().collect();
    let mut sections = Vec::new();
    let mut i = 0;

    while i < raw_lines.len() {
        // Advance to the next file diff header (`--- ...` followed by `+++ ...`)
        if raw_lines[i].starts_with("--- ")
            && i + 1 < raw_lines.len()
            && raw_lines[i + 1].starts_with("+++ ")
        {
            let old_hdr = parse_header_path(&raw_lines[i][4..]);
            let new_hdr = parse_header_path(&raw_lines[i + 1][4..]);

            let start = i;
            i += 2;
            while i < raw_lines.len() {
                if raw_lines[i].starts_with("diff --git ")
                    || (raw_lines[i].starts_with("--- ")
                        && i + 1 < raw_lines.len()
                        && raw_lines[i + 1].starts_with("+++ "))
                {
                    break;
                }
                i += 1;
            }

            let mut patch_text = raw_lines[start..i].join("\n");
            patch_text.push('\n');

            let action = match (old_hdr.as_str(), new_hdr.as_str()) {
                ("/dev/null", "/dev/null") => {
                    anyhow::bail!("invalid diff header: both old and new paths are /dev/null");
                }
                ("/dev/null", new_p) => {
                    let rel = strip_and_validate(new_p, strip)?;
                    MultiFileAction::Create(base_dir.join(rel))
                }
                (old_p, "/dev/null") => {
                    let rel = strip_and_validate(old_p, strip)?;
                    MultiFileAction::Delete(base_dir.join(rel))
                }
                (_, new_p) => {
                    let rel = strip_and_validate(new_p, strip)?;
                    MultiFileAction::Modify(base_dir.join(rel))
                }
            };

            sections.push(FileDiffSection { action, patch_text });
        } else {
            i += 1;
        }
    }

    if sections.is_empty() {
        anyhow::bail!("multi-file diff contains no valid '--- '/'+++ ' file sections");
    }

    Ok(sections)
}

/// Extracts the full new file content from a `--- /dev/null` creation patch.
pub fn extract_created_content(patch_text: &str) -> Result<String> {
    let patch = Patch::from_str(patch_text).context("failed to parse file-creation diff")?;
    let mut out = String::new();
    for hunk in patch.hunks() {
        for line in hunk.lines() {
            if let Line::Insert(s) = line {
                out.push_str(s);
            }
        }
    }
    Ok(out)
}

fn try_apply_hunk(
    target_lines: &[String],
    hunk: &Hunk<'_, str>,
    expected_start: usize,
    opts: DiffOptions,
    target_uses_crlf: bool,
    reverse: bool,
) -> Option<(usize, usize, Vec<String>)> {
    let raw_items: Vec<(char, &str)> = hunk
        .lines()
        .iter()
        .map(|l| match (l, reverse) {
            (Line::Context(s), _) => (' ', *s),
            (Line::Delete(s), false) => ('-', *s),
            (Line::Insert(s), false) => ('+', *s),
            (Line::Delete(s), true) => ('+', *s),
            (Line::Insert(s), true) => ('-', *s),
        })
        .collect();

    // Count leading and trailing pure-context lines available for fuzzing
    let lead_ctx = raw_items.iter().take_while(|(k, _)| *k == ' ').count();
    let trail_ctx = raw_items
        .iter()
        .rev()
        .take_while(|(k, _)| *k == ' ')
        .count();

    for fuzz in 0..=opts.fuzz {
        let trim_lead = fuzz.min(lead_ctx);
        let trim_trail = fuzz.min(trail_ctx);
        if trim_lead + trim_trail >= raw_items.len() {
            break;
        }
        let slice = &raw_items[trim_lead..raw_items.len() - trim_trail];

        let old_pattern: Vec<&str> = slice
            .iter()
            .filter(|(k, _)| *k == ' ' || *k == '-')
            .map(|(_, s)| *s)
            .collect();

        // Special case: empty old pattern (pure insertion into empty file)
        if old_pattern.is_empty() {
            if target_lines.is_empty() {
                let replacement = build_replacement(slice, &[], opts, target_uses_crlf);
                return Some((0, 0, replacement));
            }
            continue;
        }

        if old_pattern.len() > target_lines.len() {
            continue;
        }

        let max_start = target_lines.len() - old_pattern.len();
        let center = (expected_start + trim_lead).min(max_start);

        if let Some(pos) = find_matching_pos(target_lines, &old_pattern, center, opts) {
            let matched_slice = &target_lines[pos..pos + old_pattern.len()];
            let replacement = build_replacement(slice, matched_slice, opts, target_uses_crlf);
            return Some((pos, old_pattern.len(), replacement));
        }
    }

    None
}

fn find_matching_pos(
    target_lines: &[String],
    pattern: &[&str],
    center: usize,
    opts: DiffOptions,
) -> Option<usize> {
    let max_start = target_lines.len() - pattern.len();
    let max_dist = center.max(max_start.saturating_sub(center));

    for dist in 0..=max_dist {
        if dist == 0 {
            if slice_matches(&target_lines[center..center + pattern.len()], pattern, opts) {
                return Some(center);
            }
            continue;
        }
        if let Some(prev) = center.checked_sub(dist) {
            if slice_matches(&target_lines[prev..prev + pattern.len()], pattern, opts) {
                return Some(prev);
            }
        }
        let next = center + dist;
        if next <= max_start
            && slice_matches(&target_lines[next..next + pattern.len()], pattern, opts)
        {
            return Some(next);
        }
    }

    None
}

fn slice_matches(target: &[String], pattern: &[&str], opts: DiffOptions) -> bool {
    target
        .iter()
        .zip(pattern.iter())
        .all(|(t, p)| lines_equal(t, p, opts))
}

fn lines_equal(target_line: &str, patch_line: &str, opts: DiffOptions) -> bool {
    let t = strip_line_ending(target_line, opts.ignore_crlf);
    let p = strip_line_ending(patch_line, opts.ignore_crlf);
    if opts.ignore_whitespace {
        normalize_ws(t) == normalize_ws(p)
    } else {
        t == p
    }
}

fn strip_line_ending(s: &str, ignore_crlf: bool) -> &str {
    if ignore_crlf {
        s.trim_end_matches(['\r', '\n'])
    } else {
        s.strip_suffix('\n').unwrap_or(s)
    }
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_replacement(
    slice: &[(char, &str)],
    matched_target: &[String],
    opts: DiffOptions,
    target_uses_crlf: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut old_idx = 0usize;

    for &(kind, text) in slice {
        match kind {
            ' ' => {
                // Preserve exact original target line (keeps CRLF & original whitespace)
                if let Some(orig) = matched_target.get(old_idx) {
                    out.push(orig.clone());
                } else {
                    out.push(adapt_line_ending(
                        text,
                        opts.ignore_crlf && target_uses_crlf,
                    ));
                }
                old_idx += 1;
            }
            '-' => {
                old_idx += 1;
            }
            '+' => {
                out.push(adapt_line_ending(
                    text,
                    opts.ignore_crlf && target_uses_crlf,
                ));
            }
            _ => {}
        }
    }

    out
}

fn adapt_line_ending(line: &str, use_crlf: bool) -> String {
    if use_crlf {
        if let Some(stripped) = line.strip_suffix('\n') {
            if stripped.ends_with('\r') {
                line.to_string()
            } else {
                format!("{}\r\n", stripped)
            }
        } else {
            line.to_string()
        }
    } else {
        line.to_string()
    }
}

fn detect_crlf(input: &str) -> bool {
    input.contains("\r\n")
}

fn split_lines_preserve(input: &str) -> Vec<String> {
    if input.is_empty() {
        return Vec::new();
    }
    input.split_inclusive('\n').map(str::to_string).collect()
}

fn format_hunk_header(idx: usize, hunk: &Hunk<'_, str>) -> String {
    format!(
        "hunk #{} (@@ -{},{} +{},{} @@)",
        idx,
        hunk.old_range().start(),
        hunk.old_range().len(),
        hunk.new_range().start(),
        hunk.new_range().len()
    )
}

fn parse_header_path(raw: &str) -> String {
    let path_part = raw.split('\t').next().unwrap_or(raw).trim();
    path_part
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(path_part)
        .to_string()
}

fn strip_and_validate(raw: &str, strip: usize) -> Result<PathBuf> {
    let parts: Vec<&str> = raw.split('/').filter(|p| !p.is_empty()).collect();
    if strip >= parts.len() {
        anyhow::bail!(
            "cannot strip {} component(s) from diff path '{}'",
            strip,
            raw
        );
    }
    let rel = PathBuf::from(parts[strip..].join("/"));
    for comp in rel.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                anyhow::bail!("unsafe path '{}' in unified diff", raw);
            }
            _ => {}
        }
    }
    Ok(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_unified_diff_and_reports_hunk_diagnostics_on_drift() {
        let base = "line1\nline2\nline3\n";
        let diff_str = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n line1\n-line2\n+LINE_TWO\n line3\n";
        let res = apply_patch_str(base, diff_str, DiffOptions::default()).unwrap();
        assert_eq!(res.outcome.matched_ops, 1);
        assert!(!res.already_applied);
        assert!(res.outcome.unmatched_ops.is_empty());
        assert_eq!(res.outcome.output, "line1\nLINE_TWO\nline3\n");

        // Drift: reports exact hunk header and does not corrupt input
        let drifted = "line1\nDIFFERENT\nline3\n";
        let res2 = apply_patch_str(drifted, diff_str, DiffOptions::default()).unwrap();
        assert_eq!(res2.outcome.matched_ops, 0);
        assert_eq!(res2.outcome.unmatched_ops.len(), 1);
        assert!(res2.outcome.unmatched_ops[0].contains("hunk #1 (@@ -1,3 +1,3 @@)"));
        assert_eq!(res2.outcome.output, drifted);
    }

    #[test]
    fn handles_shifted_line_offsets() {
        let base = "header1\nheader2\nheader3\nline1\nline2\nline3\n";
        let diff_str = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n line1\n-line2\n+LINE_TWO\n line3\n";
        let res = apply_patch_str(base, diff_str, DiffOptions::default()).unwrap();
        assert_eq!(res.outcome.matched_ops, 1);
        assert_eq!(
            res.outcome.output,
            "header1\nheader2\nheader3\nline1\nLINE_TWO\nline3\n"
        );
    }

    #[test]
    fn detects_already_applied_patch_after_upstream_merge() {
        let already = "line1\nLINE_TWO\nline3\n";
        let diff_str = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n line1\n-line2\n+LINE_TWO\n line3\n";
        let res = apply_patch_str(already, diff_str, DiffOptions::default()).unwrap();
        assert!(res.already_applied);
        assert!(res.outcome.unmatched_ops.is_empty());
        assert_eq!(res.outcome.output, already);
    }

    #[test]
    fn opt_in_fuzz_allows_changed_outer_context() {
        let base = "CHANGED_TOP\nctx1\nold\nctx2\nCHANGED_BOT\n";
        let diff_str =
            "--- a/f\n+++ b/f\n@@ -1,5 +1,5 @@\n orig_top\n ctx1\n-old\n+new\n ctx2\n orig_bot\n";

        // Strict (fuzz=0) fails
        let strict = apply_patch_str(base, diff_str, DiffOptions::default()).unwrap();
        assert_eq!(strict.outcome.unmatched_ops.len(), 1);

        // Opt-in fuzz=1 succeeds while keeping base's outer lines intact
        let fuzzy = apply_patch_str(
            base,
            diff_str,
            DiffOptions {
                fuzz: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(fuzzy.outcome.matched_ops, 1);
        assert_eq!(
            fuzzy.outcome.output,
            "CHANGED_TOP\nctx1\nnew\nctx2\nCHANGED_BOT\n"
        );
    }

    #[test]
    fn ignore_crlf_and_ignore_whitespace() {
        let crlf_base = "a  =  1\r\nb = 2\r\nc = 3\r\n";
        let lf_diff = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n a = 1\n-b = 2\n+b = 99\n c = 3\n";

        let res = apply_patch_str(
            crlf_base,
            lf_diff,
            DiffOptions {
                ignore_crlf: true,
                ignore_whitespace: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(res.outcome.matched_ops, 1);
        // Preserves CRLF and original context whitespace
        assert_eq!(res.outcome.output, "a  =  1\r\nb = 99\r\nc = 3\r\n");
    }

    #[test]
    fn parses_multi_file_git_diff_and_blocks_path_traversal() {
        let multi = "\
diff --git a/src/a.txt b/src/a.txt
index 111..222 100644
--- a/src/a.txt
+++ b/src/a.txt
@@ -1 +1 @@
-old
+new
diff --git a/src/new.txt b/src/new.txt
new file mode 100644
--- /dev/null
+++ b/src/new.txt
@@ -0,0 +1,2 @@
+hello
+world
diff --git a/src/del.txt b/src/del.txt
deleted file mode 100644
--- a/src/del.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
";
        let sections = parse_multi_file_diff(multi, Path::new("/app"), 1).unwrap();
        assert_eq!(sections.len(), 3);
        assert_eq!(
            sections[0].action,
            MultiFileAction::Modify(PathBuf::from("/app/src/a.txt"))
        );
        assert_eq!(
            sections[1].action,
            MultiFileAction::Create(PathBuf::from("/app/src/new.txt"))
        );
        assert_eq!(
            sections[2].action,
            MultiFileAction::Delete(PathBuf::from("/app/src/del.txt"))
        );
        assert_eq!(
            extract_created_content(&sections[1].patch_text).unwrap(),
            "hello\nworld\n"
        );

        let traversal = "--- a/../../etc/passwd\n+++ b/../../etc/passwd\n@@ -1 +1 @@\n-a\n+b\n";
        assert!(parse_multi_file_diff(traversal, Path::new("/app"), 1).is_err());
    }

    #[test]
    fn malformed_diff_returns_error() {
        let res = apply_patch_str("abc\n", "@@ invalid @@\n", DiffOptions::default());
        assert!(res.is_err());
    }
}
