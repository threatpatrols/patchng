use anyhow::{Context, Result};
use lol_html::html_content::{ContentType, Element};
use lol_html::{rewrite_str, ElementContentHandlers, RewriteStrSettings, Selector};
use std::borrow::Cow;
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use crate::config::{resolve_content, HtmlAction, HtmlOp};
use crate::patchers::PatchOutcome;

pub fn apply(input: &str, ops: &[HtmlOp], patch_dir: &Path) -> Result<PatchOutcome> {
    let mut current = input.to_string();
    let mut matched_ops = 0usize;
    let mut unmatched_ops = Vec::new();

    for (idx, op) in ops.iter().enumerate() {
        let (next, matched) = run_single_op(&current, &op.selector, op.action, op, patch_dir)
            .with_context(|| {
                format!(
                    "html op #{} (selector='{}', action={:?})",
                    idx + 1,
                    op.selector,
                    op.action
                )
            })?;

        if matched {
            current = next;
            matched_ops += 1;
        } else if let Some(ref fb_sel) = op.fallback_selector {
            let fb_action = op.fallback_action.unwrap_or(HtmlAction::Append);
            let (fb_next, fb_matched) = run_single_op(&current, fb_sel, fb_action, op, patch_dir)
                .with_context(|| {
                format!(
                    "html op #{} fallback (selector='{}', action={:?})",
                    idx + 1,
                    fb_sel,
                    fb_action
                )
            })?;
            if fb_matched {
                current = fb_next;
                matched_ops += 1;
            } else {
                unmatched_ops.push(format!(
                    "html op #{}: neither '{}' nor fallback '{}' matched",
                    idx + 1,
                    op.selector,
                    fb_sel
                ));
            }
        } else {
            unmatched_ops.push(format!(
                "html op #{}: selector '{}' matched 0 elements",
                idx + 1,
                op.selector
            ));
        }
    }

    Ok(PatchOutcome {
        output: current,
        matched_ops,
        unmatched_ops,
    })
}

fn run_single_op(
    input: &str,
    selector_str: &str,
    action: HtmlAction,
    op: &HtmlOp,
    patch_dir: &Path,
) -> Result<(String, bool)> {
    let selector: Selector = selector_str
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid CSS selector '{}': {}", selector_str, e))?;

    let payload = match action {
        HtmlAction::Remove | HtmlAction::RemoveAttr => None,
        HtmlAction::SetAttr => {
            let v = op
                .value
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("set_attr requires 'value'"))?;
            Some(if op.envsubst {
                crate::envsubst::expand(v)
            } else {
                v.clone()
            })
        }
        _ => Some(resolve_content(
            &op.content,
            &op.from_file,
            patch_dir,
            op.envsubst,
        )?),
    };

    let attr_name = match action {
        HtmlAction::SetAttr | HtmlAction::RemoveAttr => Some(
            op.attr
                .clone()
                .ok_or_else(|| anyhow::anyhow!("{:?} requires 'attr'", action))?,
        ),
        _ => None,
    };

    let matched = Rc::new(Cell::new(false));
    let matched_ref = Rc::clone(&matched);

    let output = rewrite_str(
        input,
        RewriteStrSettings {
            element_content_handlers: vec![(
                Cow::Owned(selector),
                ElementContentHandlers::default().element(move |el: &mut Element<'_, '_>| {
                    matched_ref.set(true);
                    match action {
                        HtmlAction::Append => {
                            if let Some(ref s) = payload {
                                el.append(s, ContentType::Html);
                            }
                        }
                        HtmlAction::Prepend => {
                            if let Some(ref s) = payload {
                                el.prepend(s, ContentType::Html);
                            }
                        }
                        HtmlAction::Before => {
                            if let Some(ref s) = payload {
                                el.before(s, ContentType::Html);
                            }
                        }
                        HtmlAction::After => {
                            if let Some(ref s) = payload {
                                el.after(s, ContentType::Html);
                            }
                        }
                        HtmlAction::Replace => {
                            if let Some(ref s) = payload {
                                el.replace(s, ContentType::Html);
                            }
                        }
                        HtmlAction::Remove => {
                            el.remove();
                        }
                        HtmlAction::SetInnerHtml => {
                            if let Some(ref s) = payload {
                                el.set_inner_content(s, ContentType::Html);
                            }
                        }
                        HtmlAction::SetText => {
                            if let Some(ref s) = payload {
                                el.set_inner_content(s, ContentType::Text);
                            }
                        }
                        HtmlAction::SetAttr => {
                            if let (Some(ref a), Some(ref v)) = (&attr_name, &payload) {
                                el.set_attribute(a, v)?;
                            }
                        }
                        HtmlAction::RemoveAttr => {
                            if let Some(ref a) = attr_name {
                                el.remove_attribute(a);
                            }
                        }
                    }
                    Ok(())
                }),
            )],
            ..RewriteStrSettings::default()
        },
    )?;

    Ok((output, matched.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_op(selector: &str, action: HtmlAction, content: Option<&str>) -> HtmlOp {
        HtmlOp {
            selector: selector.into(),
            action,
            content: content.map(str::to_string),
            from_file: None,
            attr: None,
            value: None,
            fallback_selector: None,
            fallback_action: None,
            envsubst: false,
        }
    }

    #[test]
    fn rewrites_title_and_appends_head_preserving_formatting() {
        let html = "<!doctype html>\n<!-- keep me -->\n<html lang=\"en\">\n  <head>\n    <title>Upstream</title>\n  </head>\n  <body><div id=\"root\"></div></body>\n</html>\n";
        let mut op1 = mk_op(
            "title",
            HtmlAction::Replace,
            Some("<title data-brand=\"foobar\">Foobar Portal</title>"),
        );
        op1.fallback_selector = Some("head".into());
        op1.fallback_action = Some(HtmlAction::Append);

        let op2 = mk_op(
            "head",
            HtmlAction::Append,
            Some("<meta name=\"application-name\" content=\"Foobar\">"),
        );

        let out = apply(html, &[op1, op2], Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 2);
        assert!(out.unmatched_ops.is_empty());
        assert!(out.output.contains("<!-- keep me -->"));
        assert!(out
            .output
            .contains("<title data-brand=\"foobar\">Foobar Portal</title>"));
        assert!(out
            .output
            .contains("<meta name=\"application-name\" content=\"Foobar\"></head>"));
    }

    #[test]
    fn fallback_inserts_title_when_missing_and_reports_double_miss() {
        let html = "<html><head><meta charset=\"utf-8\"></head><body></body></html>";
        let mut op = mk_op("title", HtmlAction::Replace, Some("<title>Brand</title>"));
        op.fallback_selector = Some("head".into());
        op.fallback_action = Some(HtmlAction::Append);
        let out = apply(html, &[op], Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 1);
        assert!(out.output.contains("<title>Brand</title></head>"));

        let mut miss = mk_op("article", HtmlAction::Replace, Some("<article>x</article>"));
        miss.fallback_selector = Some("aside".into());
        let out2 = apply(html, &[miss], Path::new(".")).unwrap();
        assert_eq!(out2.matched_ops, 0);
        assert_eq!(out2.unmatched_ops.len(), 1);
    }

    #[test]
    fn covers_all_html_actions_and_escaping() {
        let html = "<html><head></head><body><main id=\"m\"><h1 class=\"t\">Old</h1><img class=\"logo\" src=\"/old.svg\" data-rm=\"1\"><footer class=\"drop\">bye</footer></main></body></html>";
        let mut set_attr = mk_op("img.logo", HtmlAction::SetAttr, None);
        set_attr.attr = Some("src".into());
        set_attr.value = Some("/new.svg".into());

        let mut rm_attr = mk_op("img.logo", HtmlAction::RemoveAttr, None);
        rm_attr.attr = Some("data-rm".into());

        let ops = vec![
            mk_op(
                "head",
                HtmlAction::Prepend,
                Some("<meta charset=\"utf-8\">"),
            ),
            mk_op("main#m", HtmlAction::Before, Some("<header>Top</header>")),
            mk_op("main#m", HtmlAction::After, Some("<div>Bottom</div>")),
            mk_op("h1.t", HtmlAction::SetText, Some("A < B & C")),
            set_attr,
            rm_attr,
            mk_op("footer.drop", HtmlAction::Remove, None),
            mk_op("header", HtmlAction::SetInnerHtml, Some("<b>Bold</b>")),
        ];

        let out = apply(html, &ops, Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 8);
        assert!(out.unmatched_ops.is_empty());
        assert!(out.output.contains("<head><meta charset=\"utf-8\"></head>"));
        assert!(out.output.contains("<header><b>Bold</b></header><main"));
        assert!(out.output.contains("</main><div>Bottom</div>"));
        assert!(out.output.contains("<h1 class=\"t\">A &lt; B &amp; C</h1>"));
        assert!(out.output.contains("src=\"/new.svg\""));
        assert!(!out.output.contains("data-rm"));
        assert!(!out.output.contains("footer"));
    }

    #[test]
    fn handles_closing_tag_inside_script_and_multiline_tags() {
        let html = "<html>\n<head\n  data-x=\"1\">\n  <script>var s = '</head>';</script>\n</head>\n<body></body>\n</html>";
        let ops = vec![mk_op(
            "head",
            HtmlAction::Append,
            Some("<meta name=\"ok\" content=\"1\">"),
        )];
        let out = apply(html, &ops, Path::new(".")).unwrap();
        assert_eq!(out.matched_ops, 1);
        // Script string untouched, meta inserted right before real </head>
        assert!(out.output.contains("var s = '</head>';"));
        assert!(out
            .output
            .contains("<meta name=\"ok\" content=\"1\"></head>"));
    }

    #[test]
    fn invalid_css_selector_returns_error() {
        let ops = vec![mk_op("div[[[invalid", HtmlAction::Remove, None)];
        let err = apply("<html></html>", &ops, Path::new(".")).unwrap_err();
        assert!(format!("{:#}", err).contains("invalid CSS selector"));
    }
}
