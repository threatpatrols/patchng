/// Expands `${VAR}` and `${VAR:-default}` references using process environment variables.
/// Escaped `\$` produces a literal `$`. Unset variables without a default expand to empty string.
pub fn expand(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'$' {
            out.push('$');
            i += 2;
            continue;
        }
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(close) = find_closing_brace(input, i + 2) {
                let expr = &input[i + 2..close];
                if let Some((var, default)) = expr.split_once(":-") {
                    match std::env::var(var) {
                        Ok(val) if !val.is_empty() => out.push_str(&val),
                        _ => out.push_str(default),
                    }
                } else if let Some((var, default)) = expr.split_once('-') {
                    match std::env::var(var) {
                        Ok(val) => out.push_str(&val),
                        Err(_) => out.push_str(default),
                    }
                } else if let Ok(val) = std::env::var(expr) {
                    out.push_str(&val);
                }
                i = close + 1;
                continue;
            }
        }
        // Safe UTF-8 char step
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Recursively expands string values inside a `serde_json::Value`.
pub fn expand_json_value(val: &serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::String(s) => serde_json::Value::String(expand(s)),
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(expand_json_value).collect())
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), expand_json_value(v));
            }
            serde_json::Value::Object(out)
        }
        other => other.clone(),
    }
}

fn find_closing_brace(s: &str, start: usize) -> Option<usize> {
    s[start..].find('}').map(|rel| start + rel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expands_vars_and_defaults() {
        std::env::set_var("PATCHNG_TEST_BRAND", "Foobar");
        std::env::set_var("PATCHNG_TEST_EMPTY", "");
        std::env::remove_var("PATCHNG_TEST_UNSET");

        assert_eq!(
            expand("Hello ${PATCHNG_TEST_BRAND} (${PATCHNG_TEST_UNSET:-fallback}) \\${LITERAL}"),
            "Hello Foobar (fallback) ${LITERAL}"
        );
        // :- treats empty as unset, - preserves empty
        assert_eq!(expand("${PATCHNG_TEST_EMPTY:-def}"), "def");
        assert_eq!(expand("${PATCHNG_TEST_EMPTY-def}"), "");
        assert_eq!(expand("${PATCHNG_TEST_UNSET-def}"), "def");
        assert_eq!(expand("${PATCHNG_TEST_UNSET}"), "");
    }

    #[test]
    fn handles_unclosed_braces_lone_dollar_and_utf8() {
        assert_eq!(
            expand("price $100 and ${UNCLOSED and café €"),
            "price $100 and ${UNCLOSED and café €"
        );
        assert_eq!(
            expand("escaped \\$var and trailing $"),
            "escaped $var and trailing $"
        );
    }

    #[test]
    fn expands_nested_json_values() {
        std::env::set_var("PATCHNG_TEST_J", "Foobar");
        let v = json!({
            "title": "${PATCHNG_TEST_J}",
            "nested": ["a", "${PATCHNG_TEST_J:-x}", 42, true, null],
            "num": 7
        });
        let expanded = expand_json_value(&v);
        assert_eq!(expanded["title"], "Foobar");
        assert_eq!(expanded["nested"][1], "Foobar");
        assert_eq!(expanded["nested"][2], 42);
        assert_eq!(expanded["nested"][3], true);
        assert!(expanded["nested"][4].is_null());
        assert_eq!(expanded["num"], 7);
    }
}
