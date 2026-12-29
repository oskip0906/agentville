//! A snapshot of explicitly selected files. Only basenames and text cross the
//! model boundary. The reply never supplies a filesystem path to open.
mod files;
mod review;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_FILES: usize = 16;
const MAX_FILE: usize = 64 * 1024;
const MAX_TOTAL: usize = 192 * 1024;
const INVALID: &str = r#"Expected JSON with a "files" array of unique path and content pairs."#;
const STALE: &str = "A selected file changed or became unavailable. Select files again.";

#[derive(Clone)]
pub struct Workspace(Arc<BTreeMap<String, files::Source>>);

#[derive(Clone)]
pub struct Proposal {
    original: Workspace,
    revised: BTreeMap<String, String>,
}

impl fmt::Debug for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Workspace([redacted])")
    }
}

impl fmt::Debug for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Proposal([redacted])")
    }
}

pub fn load(paths: &[PathBuf]) -> Result<Workspace> {
    ensure!(
        (1..=MAX_FILES).contains(&paths.len()),
        "Select between 1 and {MAX_FILES} source files."
    );
    let mut sources = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut total = 0;
    for path in paths {
        let name = files::basename(path)?;
        ensure!(
            names.insert(name.to_ascii_lowercase()),
            "Select files with distinct names, including across folders and letter case."
        );
        let source = files::Source::read(path, name)?;
        total += source.text.len();
        ensure!(total <= MAX_TOTAL, "Selection exceeds 192 KiB.");
        sources.insert(name.to_owned(), source);
    }
    Ok(Workspace(Arc::new(sources)))
}

impl Workspace {
    pub fn context(&self) -> String {
        let files: Vec<_> = self
            .0
            .iter()
            .map(|(name, source)| json!({"path": name, "content": source.text}))
            .collect();
        json!({"files": files}).to_string()
    }

    pub fn propose(&self, reply: &str) -> Result<Proposal> {
        ensure!(reply.len() <= 512 * 1024, "Model reply exceeds 512 KiB.");
        let value: Value = serde_json::from_str(reply).map_err(|_| anyhow::anyhow!(INVALID))?;
        let entries = value
            .get("files")
            .and_then(Value::as_array)
            .context(INVALID)?;
        ensure!(
            (1..=self.0.len()).contains(&entries.len())
                && value.as_object().is_some_and(|o| o.len() == 1)
                && member_count(reply) == 1 + 2 * entries.len(),
            INVALID
        );
        let mut revised: BTreeMap<_, _> = self
            .0
            .iter()
            .map(|(name, source)| (name.clone(), source.text.clone()))
            .collect();
        let mut seen = BTreeSet::new();
        for entry in entries {
            ensure!(entry.as_object().is_some_and(|o| o.len() == 2), INVALID);
            let name = entry["path"].as_str().context(INVALID)?;
            let text = entry["content"].as_str().context(INVALID)?;
            ensure!(seen.insert(name), INVALID);
            let target = revised
                .get_mut(name)
                .context("Model edited a file outside the selection.")?;
            files::validate_text(text)?;
            *target = text.to_owned();
        }
        ensure!(
            revised.values().map(String::len).sum::<usize>() <= MAX_TOTAL,
            "Revised files exceed 192 KiB."
        );
        ensure!(
            revised
                .iter()
                .any(|(name, text)| self.0[name].text != *text),
            "No changes to review."
        );
        Ok(Proposal {
            original: self.clone(),
            revised,
        })
    }
}

// Value coalesces duplicate keys. In this fixed schema every unquoted colon
// must belong to one of the expected fields, even with escaped key names.
pub(crate) fn member_count(json: &str) -> usize {
    let mut quoted = false;
    let mut bytes = json.bytes();
    let mut count = 0;
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if quoted => {
                bytes.next();
            }
            b'"' => quoted = !quoted,
            b':' if !quoted => count += 1,
            _ => (),
        }
    }
    count
}

impl Proposal {
    pub fn diff(&self) -> String {
        let mut patch = String::new();
        for (name, new) in &self.revised {
            let old = &self.original.0[name].text;
            if old != new {
                review::append(&mut patch, name, old, new);
            }
        }
        patch
    }

    fn verify_sources(&self) -> Result<()> {
        for source in self.original.0.values() {
            ensure!(source.unchanged(), STALE);
        }
        Ok(())
    }

    pub fn check(&self) -> Result<String> {
        self.verify_sources()?;
        review::check(&self.revised)
    }

    pub fn export(&self, parent: &Path) -> Result<PathBuf> {
        self.check()?;
        files::export(parent, &self.revised, || self.verify_sources())
    }
}
