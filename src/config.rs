use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub patches: Vec<PatchRule>,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct Defaults {
    #[serde(default = "default_on_missing")]
    pub on_missing: FailurePolicy,
    #[serde(default = "default_on_no_match")]
    pub on_no_match: FailurePolicy,
    #[serde(default = "default_compressed_siblings")]
    pub compressed_siblings: CompressedPolicy,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            on_missing: default_on_missing(),
            on_no_match: default_on_no_match(),
            compressed_siblings: default_compressed_siblings(),
        }
    }
}

fn default_on_missing() -> FailurePolicy {
    FailurePolicy::Warn
}

fn default_on_no_match() -> FailurePolicy {
    FailurePolicy::Warn
}

fn default_compressed_siblings() -> CompressedPolicy {
    CompressedPolicy::Remove
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailurePolicy {
    Skip,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompressedPolicy {
    Remove,
    Recompress,
    Ignore,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WhenGuard {
    pub env_set: Option<String>,
    pub env_not_set: Option<String>,
    pub env_equals: Option<EnvEquals>,
    pub file_exists: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EnvEquals {
    pub name: String,
    pub value: String,
}

impl WhenGuard {
    pub fn evaluate(&self) -> bool {
        if let Some(ref var) = self.env_set {
            match std::env::var(var) {
                Ok(v) if !v.is_empty() => {}
                _ => return false,
            }
        }
        if let Some(ref var) = self.env_not_set {
            if let Ok(v) = std::env::var(var) {
                if !v.is_empty() {
                    return false;
                }
            }
        }
        if let Some(ref eq) = self.env_equals {
            match std::env::var(&eq.name) {
                Ok(v) if v == eq.value => {}
                _ => return false,
            }
        }
        if let Some(ref path) = self.file_exists {
            if !Path::new(path).exists() {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchRule {
    pub name: Option<String>,
    /// Single file path (for html/json/yaml/toml/text/diff)
    pub target: Option<String>,
    /// Glob pattern matching one or more files
    pub glob: Option<String>,
    /// Format-specific configuration and operations
    #[serde(flatten)]
    pub spec: FormatSpec,
    /// Optional condition guard
    pub when: Option<WhenGuard>,
    /// Optional SHA-256 hex digest that the clean base target must match before patching
    pub expected_sha256: Option<String>,
    /// Override default missing-target policy
    pub on_missing: Option<FailurePolicy>,
    /// Override default no-match policy
    pub on_no_match: Option<FailurePolicy>,
    /// Override default compressed-sibling (.gz/.br) policy
    pub compressed_siblings: Option<CompressedPolicy>,
}

impl PatchRule {
    pub fn display_name(&self, idx: usize) -> String {
        if let Some(ref n) = self.name {
            return n.clone();
        }
        if let Some(ref t) = self.target {
            return format!("#{} ({})", idx + 1, t);
        }
        if let Some(ref g) = self.glob {
            return format!("#{} ({})", idx + 1, g);
        }
        format!("#{}", idx + 1)
    }

    pub fn effective_on_missing(&self, defaults: &Defaults) -> FailurePolicy {
        self.on_missing.unwrap_or(defaults.on_missing)
    }

    pub fn effective_on_no_match(&self, defaults: &Defaults) -> FailurePolicy {
        self.on_no_match.unwrap_or(defaults.on_no_match)
    }

    pub fn effective_compressed(&self, defaults: &Defaults) -> CompressedPolicy {
        self.compressed_siblings
            .unwrap_or(defaults.compressed_siblings)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "format", rename_all = "snake_case")]
pub enum FormatSpec {
    Html {
        ops: Vec<HtmlOp>,
    },
    Json {
        #[serde(default = "default_true")]
        pretty: bool,
        ops: Vec<StructuredOp>,
    },
    Yaml {
        ops: Vec<StructuredOp>,
    },
    Toml {
        ops: Vec<StructuredOp>,
    },
    Text {
        ops: Vec<TextOp>,
    },
    Diff {
        content: Option<String>,
        from_file: Option<String>,
        base_dir: Option<String>,
        strip: Option<usize>,
        #[serde(default)]
        fuzz: usize,
        #[serde(default)]
        ignore_crlf: bool,
        #[serde(default)]
        ignore_whitespace: bool,
        #[serde(default = "default_true")]
        detect_already_applied: bool,
        #[serde(default)]
        envsubst: bool,
    },
    Binary {
        ops: Vec<BinaryOp>,
    },
    Overlay {
        src: String,
        dest: Option<String>,
        dest_glob: Option<String>,
        #[serde(default)]
        only_if_exists: bool,
        #[serde(default)]
        envsubst: bool,
    },
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct HtmlOp {
    pub selector: String,
    pub action: HtmlAction,
    pub content: Option<String>,
    pub from_file: Option<String>,
    pub attr: Option<String>,
    pub value: Option<String>,
    /// Optional fallback selector + action if the primary selector matched 0 elements
    pub fallback_selector: Option<String>,
    pub fallback_action: Option<HtmlAction>,
    #[serde(default)]
    pub envsubst: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HtmlAction {
    Append,
    Prepend,
    Before,
    After,
    Replace,
    Remove,
    SetInnerHtml,
    SetText,
    SetAttr,
    RemoveAttr,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum StructuredOp {
    Set {
        path: String,
        value: serde_json::Value,
        #[serde(default = "default_true")]
        create: bool,
        #[serde(default)]
        envsubst: bool,
    },
    Merge {
        path: Option<String>,
        value: serde_json::Value,
        #[serde(default)]
        envsubst: bool,
    },
    Delete {
        path: String,
    },
    Append {
        path: String,
        value: serde_json::Value,
        #[serde(default)]
        envsubst: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TextOp {
    Replace {
        find: String,
        replace: Option<String>,
        from_file: Option<String>,
        #[serde(default)]
        all: bool,
        #[serde(default)]
        envsubst: bool,
    },
    RegexReplace {
        pattern: String,
        replace: Option<String>,
        from_file: Option<String>,
        #[serde(default = "default_true")]
        all: bool,
        #[serde(default)]
        envsubst: bool,
    },
    InsertBefore {
        anchor: String,
        content: Option<String>,
        from_file: Option<String>,
        #[serde(default)]
        envsubst: bool,
    },
    InsertAfter {
        anchor: String,
        content: Option<String>,
        from_file: Option<String>,
        #[serde(default)]
        envsubst: bool,
    },
    Prepend {
        content: Option<String>,
        from_file: Option<String>,
        #[serde(default)]
        envsubst: bool,
    },
    Append {
        content: Option<String>,
        from_file: Option<String>,
        #[serde(default)]
        envsubst: bool,
    },
    RemoveLines {
        pattern: String,
        #[serde(default)]
        regex: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BinaryOp {
    ReplaceHex {
        find: String,
        replace: String,
        #[serde(default = "default_true")]
        same_length: bool,
        #[serde(default)]
        all: bool,
        offset: Option<usize>,
    },
    ReplaceBytes {
        find: String,
        replace: String,
        #[serde(default = "default_true")]
        same_length: bool,
        pad_byte: Option<u8>,
        #[serde(default)]
        all: bool,
        offset: Option<usize>,
    },
    WriteAt {
        offset: usize,
        hex: Option<String>,
        bytes: Option<String>,
    },
    Bsdiff {
        from_file: String,
    },
    GitBinary {
        content: Option<String>,
        from_file: Option<String>,
    },
}

pub fn load_manifest(path: &Path) -> Result<Manifest> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config {}", path.display()))?;
    let manifest: Manifest = serde_yaml_ng::from_str(&raw)
        .with_context(|| format!("failed to parse YAML config {}", path.display()))?;
    if manifest.version != 1 {
        anyhow::bail!(
            "unsupported manifest version {} in {} (supported: 1)",
            manifest.version,
            path.display()
        );
    }
    Ok(manifest)
}

pub fn resolve_content(
    inline: &Option<String>,
    from_file: &Option<String>,
    patch_dir: &Path,
    do_envsubst: bool,
) -> Result<String> {
    let raw = match (inline, from_file) {
        (Some(s), _) => s.clone(),
        (None, Some(rel)) => {
            let p = resolve_rel_path(patch_dir, rel);
            std::fs::read_to_string(&p)
                .with_context(|| format!("failed to read snippet file {}", p.display()))?
        }
        (None, None) => {
            anyhow::bail!("operation requires either 'content'/'replace' or 'from_file'")
        }
    };
    if do_envsubst {
        Ok(crate::envsubst::expand(&raw))
    } else {
        Ok(raw)
    }
}

pub fn resolve_rel_path(patch_dir: &Path, rel: &str) -> PathBuf {
    let p = Path::new(rel);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        patch_dir.join(p)
    }
}
