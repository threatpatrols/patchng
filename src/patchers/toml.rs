use anyhow::{Context, Result};
use serde_json::Value as JsonValue;
use toml_edit::{Array, DocumentMut, Item, Table, Value as TomlValue};

use crate::config::StructuredOp;
use crate::envsubst::expand_json_value;
use crate::patchers::json::parse_path;
use crate::patchers::PatchOutcome;

/// Format- and comment-preserving TOML patcher powered by `toml_edit`.
pub fn apply(input: &str, ops: &[StructuredOp]) -> Result<PatchOutcome> {
    let mut doc: DocumentMut = input.parse().context("failed to parse TOML document")?;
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
                let item = json_to_toml_item(&val)?;
                if set_toml_path(doc.as_table_mut(), &segments, item, *create) {
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!("toml op #{}: path '{}' not found", idx + 1, path));
                }
            }
            StructuredOp::Delete { path } => {
                let segments = parse_path(path);
                if delete_toml_path(doc.as_table_mut(), &segments) {
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "toml op #{}: delete path '{}' not found",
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
                let tv = json_to_toml_value(&val)?;
                if append_toml_path(doc.as_table_mut(), &segments, tv)? {
                    matched_ops += 1;
                } else {
                    unmatched_ops.push(format!(
                        "toml op #{}: append path '{}' not found",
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
                let obj = val
                    .as_object()
                    .ok_or_else(|| anyhow::anyhow!("toml merge requires an object value"))?;
                let target_table = if let Some(p) = path {
                    let segments = parse_path(p);
                    match get_mut_table(doc.as_table_mut(), &segments) {
                        Some(t) => t,
                        None => {
                            unmatched_ops.push(format!(
                                "toml op #{}: merge path '{}' not found",
                                idx + 1,
                                p
                            ));
                            continue;
                        }
                    }
                } else {
                    doc.as_table_mut()
                };
                merge_into_table(target_table, obj)?;
                matched_ops += 1;
            }
        }
    }

    Ok(PatchOutcome {
        output: doc.to_string(),
        matched_ops,
        unmatched_ops,
    })
}

fn get_mut_table<'a>(mut table: &'a mut Table, segments: &[String]) -> Option<&'a mut Table> {
    for seg in segments {
        table = table.get_mut(seg)?.as_table_mut()?;
    }
    Some(table)
}

fn set_toml_path(mut table: &mut Table, segments: &[String], item: Item, create: bool) -> bool {
    if segments.is_empty() {
        return false;
    }
    for seg in &segments[..segments.len() - 1] {
        if !table.contains_key(seg) {
            if !create {
                return false;
            }
            table.insert(seg, Item::Table(Table::new()));
        }
        match table.get_mut(seg).and_then(|i| i.as_table_mut()) {
            Some(t) => table = t,
            None => return false,
        }
    }
    let last = segments.last().unwrap();
    if !create && !table.contains_key(last) {
        return false;
    }
    table.insert(last, item);
    true
}

fn delete_toml_path(mut table: &mut Table, segments: &[String]) -> bool {
    if segments.is_empty() {
        return false;
    }
    for seg in &segments[..segments.len() - 1] {
        match table.get_mut(seg).and_then(|i| i.as_table_mut()) {
            Some(t) => table = t,
            None => return false,
        }
    }
    table.remove(segments.last().unwrap()).is_some()
}

fn append_toml_path(mut table: &mut Table, segments: &[String], val: TomlValue) -> Result<bool> {
    if segments.is_empty() {
        return Ok(false);
    }
    for seg in &segments[..segments.len() - 1] {
        match table.get_mut(seg).and_then(|i| i.as_table_mut()) {
            Some(t) => table = t,
            None => return Ok(false),
        }
    }
    let last = segments.last().unwrap();
    match table.get_mut(last) {
        Some(item) => {
            if let Some(arr) = item.as_array_mut() {
                arr.push(val);
                Ok(true)
            } else {
                anyhow::bail!("toml append target '{}' is not an array", last);
            }
        }
        None => Ok(false),
    }
}

fn merge_into_table(table: &mut Table, obj: &serde_json::Map<String, JsonValue>) -> Result<()> {
    for (k, v) in obj {
        if v.is_null() {
            table.remove(k);
        } else if let Some(sub_obj) = v.as_object() {
            if let Some(existing_tbl) = table.get_mut(k).and_then(|i| i.as_table_mut()) {
                merge_into_table(existing_tbl, sub_obj)?;
            } else {
                table.insert(k, json_to_toml_item(v)?);
            }
        } else {
            table.insert(k, json_to_toml_item(v)?);
        }
    }
    Ok(())
}

fn json_to_toml_item(v: &JsonValue) -> Result<Item> {
    match v {
        JsonValue::Object(map) => {
            let mut tbl = Table::new();
            for (k, val) in map {
                tbl.insert(k, json_to_toml_item(val)?);
            }
            Ok(Item::Table(tbl))
        }
        _ => Ok(Item::Value(json_to_toml_value(v)?)),
    }
}

fn json_to_toml_value(v: &JsonValue) -> Result<TomlValue> {
    match v {
        JsonValue::Bool(b) => Ok(TomlValue::from(*b)),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(TomlValue::from(i))
            } else if let Some(f) = n.as_f64() {
                Ok(TomlValue::from(f))
            } else {
                anyhow::bail!("unsupported TOML number: {}", n)
            }
        }
        JsonValue::String(s) => Ok(TomlValue::from(s.as_str())),
        JsonValue::Array(arr) => {
            let mut out = Array::new();
            for item in arr {
                out.push(json_to_toml_value(item)?);
            }
            Ok(TomlValue::Array(out))
        }
        JsonValue::Object(map) => {
            let mut tbl = toml_edit::InlineTable::new();
            for (k, val) in map {
                tbl.insert(k, json_to_toml_value(val)?);
            }
            Ok(TomlValue::InlineTable(tbl))
        }
        JsonValue::Null => anyhow::bail!("TOML does not support null values"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn toml_preserves_comments_and_handles_all_ops() {
        let input = "# App settings\n[app]\nname = \"Old\" # keep comment\nremove_me = true\ntags = [\"a\"]\n\n[limits]\nmax = 10\n";
        let ops = vec![
            StructuredOp::Set {
                path: "app.name".into(),
                value: json!("Foobar"),
                create: true,
                envsubst: false,
            },
            StructuredOp::Delete {
                path: "app.remove_me".into(),
            },
            StructuredOp::Append {
                path: "app.tags".into(),
                value: json!("b"),
                envsubst: false,
            },
            StructuredOp::Merge {
                path: Some("limits".into()),
                value: json!({"max": 256, "timeout": 30}),
                envsubst: false,
            },
            StructuredOp::Set {
                path: "new_section.enabled".into(),
                value: json!(true),
                create: true,
                envsubst: false,
            },
        ];
        let out = apply(input, &ops).unwrap();
        assert_eq!(out.matched_ops, 5);
        assert!(out.unmatched_ops.is_empty());
        assert!(out.output.contains("# App settings"));
        assert!(out.output.contains("name = \"Foobar\""));
        assert!(!out.output.contains("remove_me"));
        assert!(out.output.contains("\"b\""));
        assert!(out.output.contains("max = 256"));
        assert!(out.output.contains("timeout = 30"));
        assert!(out.output.contains("enabled = true"));
    }

    #[test]
    fn toml_rejects_null_and_non_array_append() {
        let input = "[app]\nname = \"x\"\n";
        let null_op = vec![StructuredOp::Set {
            path: "app.name".into(),
            value: json!(null),
            create: true,
            envsubst: false,
        }];
        assert!(apply(input, &null_op).is_err());

        let bad_append = vec![StructuredOp::Append {
            path: "app.name".into(),
            value: json!("y"),
            envsubst: false,
        }];
        assert!(apply(input, &bad_append).is_err());
        assert!(apply("not = [valid toml", &[]).is_err());
    }
}
