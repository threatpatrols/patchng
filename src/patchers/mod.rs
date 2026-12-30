pub mod binary;
pub mod diff;
pub mod html;
pub mod json;
pub mod overlay;
pub mod text;
pub mod toml;
pub mod yaml;

#[derive(Debug, Clone)]
pub struct PatchOutcome {
    pub output: String,
    pub matched_ops: usize,
    pub unmatched_ops: Vec<String>,
}
