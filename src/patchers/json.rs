use anyhow::{Context, Result};
use serde_json::Value;

use crate::config::StructuredOp;
use crate::envsubst::expand_json_value;
use crate::patchers::PatchOutcome;

pub fn apply(input: &str, ops: &[StructuredOp], pretty: bool) -> Result<PatchOutcome> {
    let mut doc: Value = serde_json::from_str(input).context("failed to parse JSON document")?;
    let (matched_ops, unmatched_ops) = apply_to_value(&mut doc, ops)?;

    let mut output = if pretty {
        serde_json::to_string_pretty(&doc)?
    } else {
        serde_json::to_string(&doc)?
    };
    if input.ends_with('\n') && !output.ends_with('\n') {
        output.push('\n');
    }

    Ok(PatchOutcome {
        output,
        matched_ops,
        unmatched_ops,
    })
}

pub fn apply_to_value(doc: &mut Value, ops: &[StructuredOp]) -> Result<(usize, Vec<String>)> {
    let mut matched_ops = 0usize;
    let mut unmatched_ops = Vec::new();

    for (idx, op) in ops.iter().enumerate() {
        match op {
            StructuredOp::Set {
                path,
                value,
                create,
                envsubst,
            } => {
                let val = if *envsubst {
                    expand_json_value(value)
                } else {
                    value.clone()
                };
                let segments = parse_path(path);
                if set_path(doc, &segments, val, *create) {
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "structured op #{}: path '{}' not found",
                        idx + 1,
                        path
                    ));
                }
            }
            StructuredOp::Merge {
                path,
                value,
                envsubst,
            } => {
                let val = if *envsubst {
                    expand_json_value(value)
                } else {
                    value.clone()
                };
                if let Some(p) = path {
                    let segments = parse_path(p);
                    if let Some(target) = get_mut_path(doc, &segments) {
                        merge_value(target, val);
                        matched_ops += 1;
                    } else {
                        unmatched_ops.push(format!(
                            "structured op #{}: merge path '{}' not found",
                            idx + 1,
                            p
                        ));
                    }
                } else {
                    merge_value(doc, val);
                    matched_ops += 1;
                }
            }
            StructuredOp::Delete { path } => {
                let segments = parse_path(path);
                if delete_path(doc, &segments) {
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "structured op #{}: delete path '{}' not found",
                        idx + 1,
                        path
                    ));
                }
            }
            StructuredOp::Append {
                path,
                value,
                envsubst,
            } => {
                let val = if *envsubst {
                    expand_json_value(value)
                } else {
                    value.clone()
                };
                let segments = parse_path(path);
                match get_mut_path(doc, &segments) {
                    Some(Value::Array(arr)) => {
                        arr.push(val);
                        matched_ops += 1;
                    }
                    Some(_) => {
                        anyhow::bail!(
                            "structured op #{}: append target '{}' is not an array",
                            idx + 1,
                            path
                        );
                    }
                    None => {
                        unmatched_ops.push(format!(
                            "structured op #{}: append path '{}' not found",
                            idx + 1,
                            path
                        ));
                    }
                }
            }
        }
    }

    Ok((matched_ops, unmatched_ops))
}

/// Supports both JSON Pointer (`/a/b/0`) and dot-path (`a.b.0`).
pub fn parse_path(path: &str) -> Vec<String> {
    if let Some(stripped) = path.strip_prefix('/') {
        if stripped.is_empty() {
            return Vec::new();
        }
        stripped
            .split('/')
            .map(|s| s.replace("~1", "/").replace("~0", "~"))
            .collect()
    } else {
        path.split('.')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect()
    }
}

fn get_mut_path<'a>(mut cur: &'a mut Value, segments: &[String]) -> Option<&'a mut Value> {
    for seg in segments {
        match cur {
            Value::Object(map) => {
                cur = map.get_mut(seg)?;
            }
            Value::Array(arr) => {
                let idx: usize = seg.parse().ok()?;
                cur = arr.get_mut(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn set_path(doc: &mut Value, segments: &[String], val: Value, create: bool) -> bool {
    if segments.is_empty() {
        *doc = val;
        return true;
    }

    let mut cur = doc;
    for seg in &segments[..segments.len() - 1] {
        match cur {
            Value::Object(map) => {
                if !map.contains_key(seg) {
                    if !create {
                        return false;
                    }
                    map.insert(seg.clone(), Value::Object(serde_json::Map::new()));
                }
                cur = map.get_mut(seg).unwrap();
            }
            Value::Array(arr) => {
                let idx: usize = match seg.parse() {
                    Ok(i) => i,
                    Err(_) => return false,
                };
                match arr.get_mut(idx) {
                    Some(v) => cur = v,
                    None => return false,
                }
            }
            _ => return false,
        }
    }

    let last = segments.last().unwrap();
    match cur {
        Value::Object(map) => {
            if !create && !map.contains_key(last) {
                return false;
            }
            map.insert(last.clone(), val);
            true
        }
        Value::Array(arr) => {
            let idx: usize = match last.parse() {
                Ok(i) => i,
                Err(_) => return false,
            };
            if idx < arr.len() {
                arr[idx] = val;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn delete_path(doc: &mut Value, segments: &[String]) -> bool {
    if segments.is_empty() {
        return false;
    }
    let parent = match get_mut_path(doc, &segments[..segments.len() - 1]) {
        Some(p) => p,
        None => return false,
    };
    let last = segments.last().unwrap();
    match parent {
        Value::Object(map) => map.remove(last).is_some(),
        Value::Array(arr) => {
            if let Ok(idx) = last.parse::<usize>() {
                if idx < arr.len() {
                    arr.remove(idx);
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

/// RFC 7396 JSON Merge Patch
fn merge_value(target: &mut Value, patch: Value) {
    match (target, patch) {
        (Value::Object(t_map), Value::Object(p_map)) => {
            for (k, v) in p_map {
                if v.is_null() {
                    t_map.remove(&k);
                } else if let Some(existing) = t_map.get_mut(&k) {
                    merge_value(existing, v);
                } else {
                    t_map.insert(k, v);
                }
            }
        }
        (t, p) => {
            *t = p;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_set_merge_delete_append_and_pointer_escaping() {
        let input = "{\n  \"name\": \"Upstream\",\n  \"theme\": {\"color\": \"#000\", \"drop\": 1},\n  \"tags\": [\"a\"],\n  \"a/b\": {\"c~d\": 1}\n}\n";
        let ops = vec![
            StructuredOp::Set {
                path: "name".into(),
                value: json!("Foobar"),
                create: true,
                envsubst: false,
            },
            StructuredOp::Merge {
                path: Some("theme".into()),
                value: json!({"accent": "#00ff00", "drop": null}),
                envsubst: false,
            },
            StructuredOp::Append {
                path: "tags".into(),
                value: json!("b"),
                envsubst: false,
            },
            StructuredOp::Set {
                path: "/a~1b/c~0d".into(),
                value: json!(99),
                create: false,
                envsubst: false,
            },
            StructuredOp::Set {
                path: "deep.new.key".into(),
                value: json!(true),
                create: true,
                envsubst: false,
            },
            StructuredOp::Delete {
                path: "tags.0".into(),
            },
        ];
        let out = apply(input, &ops, true).unwrap();
        assert_eq!(out.matched_ops, 6);
        assert!(out.unmatched_ops.is_empty());
        assert!(out.output.ends_with('\n'));
        let parsed: Value = serde_json::from_str(&out.output).unwrap();
        assert_eq!(parsed["name"], "Foobar");
        assert_eq!(parsed["theme"]["accent"], "#00ff00");
        assert!(parsed["theme"].get("drop").is_none());
        assert_eq!(parsed["tags"], json!(["b"]));
        assert_eq!(parsed["a/b"]["c~d"], 99);
        assert_eq!(parsed["deep"]["new"]["key"], true);
    }

    #[test]
    fn json_create_false_and_non_array_append_and_compact() {
        let input = r#"{"a":1}"#;
        let ops = vec![StructuredOp::Set {
            path: "missing.key".into(),
            value: json!(2),
            create: false,
            envsubst: false,
        }];
        let out = apply(input, &ops, false).unwrap();
        assert_eq!(out.matched_ops, 0);
        assert_eq!(out.unmatched_ops.len(), 1);
        assert!(!out.output.contains('\n'));

        let bad_append = vec![StructuredOp::Append {
            path: "a".into(),
            value: json!(2),
            envsubst: false,
        }];
        assert!(apply(input, &bad_append, false).is_err());
        assert!(apply("{invalid json", &[], false).is_err());
    }
}
