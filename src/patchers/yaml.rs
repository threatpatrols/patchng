use anyhow::{Context, Result};
use serde_json::Value;

use crate::config::StructuredOp;
use crate::patchers::json::apply_to_value;
use crate::patchers::PatchOutcome;

pub fn apply(input: &str, ops: &[StructuredOp]) -> Result<PatchOutcome> {
    let mut doc: Value = serde_yaml_ng::from_str(input).context("failed to parse YAML document")?;
    let (matched_ops, unmatched_ops) = apply_to_value(&mut doc, ops)?;

    let output = serde_yaml_ng::to_string(&doc).context("failed to serialize YAML document")?;
    Ok(PatchOutcome {
        output,
        matched_ops,
        unmatched_ops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yaml_set_nested() {
        let input = "app:\n  title: Old\n";
        let ops = vec![StructuredOp::Set {
            path: "app.title".into(),
            value: json!("Foobar"),
            create: true,
            envsubst: false,
        }];
        let out = apply(input, &ops).unwrap();
        assert_eq!(out.matched_ops, 1);
        assert!(out.output.contains("title: Foobar"));
    }
}
