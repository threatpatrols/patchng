use anyhow::{Context, Result};
use regex::Regex;
use std::path::Path;

use crate::config::{resolve_content, TextOp};
use crate::patchers::PatchOutcome;

pub fn apply(input: &str, ops: &[TextOp], patch_dir: &Path) -> Result<PatchOutcome> {
    let mut current = input.to_string();
    let mut matched_ops = 0usize;
    let mut unmatched_ops = Vec::new();

    for (idx, op) in ops.iter().enumerate() {
        match op {
            TextOp::Replace {
                find,
                replace,
                from_file,
                all,
                envsubst,
            } => {
                let repl = resolve_content(replace, from_file, patch_dir, *envsubst)?;
                if current.contains(find.as_str()) {
                    current = if *all {
                        current.replace(find.as_str(), &repl)
                    } else {
                        current.replacen(find.as_str(), &repl, 1)
                    };
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "text op #{}: literal '{}' not found",
                        idx + 1,
                        find
                    ));
                }
            }
            TextOp::RegexReplace {
                pattern,
                replace,
                from_file,
                all,
                envsubst,
            } => {
                let re = Regex::new(pattern).with_context(|| {
                    format!("text op #{}: invalid regex '{}'", idx + 1, pattern)
                })?;
                let repl = resolve_content(replace, from_file, patch_dir, *envsubst)?;
                if re.is_match(&current) {
                    current = if *all {
                        re.replace_all(&current, repl.as_str()).into_owned()
                    } else {
                        re.replace(&current, repl.as_str()).into_owned()
                    };
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "text op #{}: regex '{}' did not match",
                        idx + 1,
                        pattern
                    ));
                }
            }
            TextOp::InsertBefore {
                anchor,
                content,
                from_file,
                envsubst,
            } => {
                let snippet = resolve_content(content, from_file, patch_dir, *envsubst)?;
                if let Some(pos) = current.find(anchor.as_str()) {
                    current.insert_str(pos, &snippet);
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "text op #{}: anchor '{}' not found",
                        idx + 1,
                        anchor
                    ));
                }
            }
            TextOp::InsertAfter {
                anchor,
                content,
                from_file,
                envsubst,
            } => {
                let snippet = resolve_content(content, from_file, patch_dir, *envsubst)?;
                if let Some(pos) = current.find(anchor.as_str()) {
                    current.insert_str(pos + anchor.len(), &snippet);
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "text op #{}: anchor '{}' not found",
                        idx + 1,
                        anchor
                    ));
                }
            }
            TextOp::Prepend {
                content,
                from_file,
                envsubst,
            } => {
                let snippet = resolve_content(content, from_file, patch_dir, *envsubst)?;
                current.insert_str(0, &snippet);
                matched_ops += 1;
            }
            TextOp::Append {
                content,
                from_file,
                envsubst,
            } => {
                let snippet = resolve_content(content, from_file, patch_dir, *envsubst)?;
                current.push_str(&snippet);
                matched_ops += 1;
            }
            TextOp::RemoveLines { pattern, regex } => {
                let re = if *regex {
                    Some(Regex::new(pattern).with_context(|| {
                        format!("text op #{}: invalid regex '{}'", idx + 1, pattern)
                    })?)
                } else {
                    None
                };
                let trailing_nl = current.ends_with('\n');
                let mut kept = Vec::new();
                let mut removed = 0usize;
                for line in current.lines() {
                    let is_match = match &re {
                        Some(r) => r.is_match(line),
                        None => line.contains(pattern.as_str()),
                    };
                    if is_match {
                        removed += 1;
                    } else {
                        kept.push(line);
                    }
                }
                if removed > 0 {
                    current = kept.join("\n");
                    if trailing_nl && !current.is_empty() {
                        current.push('\n');
                    }
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "text op #{}: remove_lines '{}' matched 0 lines",
                        idx + 1,
                        pattern
                    ));
                }
            }
        }
    }

    Ok(PatchOutcome {
        output: current,
        matched_ops,
        unmatched_ops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_all_operations() {
        let input = "alpha=1\nalpha=1\n@import bad\n/* anchor */\n";
        let ops = vec![
            TextOp::Replace {
                find: "alpha=1".into(),
                replace: Some("alpha=2".into()),
                from_file: None,
                all: false,
                envsubst: false,
            },
            TextOp::RegexReplace {
                pattern: r"alpha=(\d)".into(),
                replace: Some("beta=$1".into()),
                from_file: None,
                all: true,
                envsubst: false,
            },
            TextOp::RemoveLines {
                pattern: "^@import".into(),
                regex: true,
            },
            TextOp::InsertBefore {
                anchor: "/* anchor */".into(),
                content: Some("before\n".into()),
                from_file: None,
                envsubst: false,
            },
            TextOp::InsertAfter {
                anchor: "/* anchor */".into(),
                content: Some("\nafter".into()),
                from_file: None,
                envsubst: false,
            },
            TextOp::Prepend {
                content: Some("HEADER\n".into()),
                from_file: None,
                envsubst: false,
            },
            TextOp::Append {
                content: Some("FOOTER\n".into()),
                from_file: None,
                envsubst: false,
            },
        ];

        let out = apply(input, &ops, Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 7);
        assert!(out.unmatched_ops.is_empty());
        assert_eq!(
            out.output,
            "HEADER\nbeta=2\nbeta=1\nbefore\n/* anchor */\nafter\nFOOTER\n"
        );
    }

    #[test]
    fn text_unmatched_and_invalid_regex() {
        let ops = vec![
            TextOp::Replace {
                find: "missing".into(),
                replace: Some("x".into()),
                from_file: None,
                all: true,
                envsubst: false,
            },
            TextOp::RemoveLines {
                pattern: "nope".into(),
                regex: false,
            },
        ];
        let out = apply("hello\n", &ops, Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 0);
        assert_eq!(out.unmatched_ops.len(), 2);

        let bad_re = vec![TextOp::RegexReplace {
            pattern: "[unclosed".into(),
            replace: Some("x".into()),
            from_file: None,
            all: true,
            envsubst: false,
        }];
        assert!(apply("hello", &bad_re, Path::new(".")).is_err());
    }
}
