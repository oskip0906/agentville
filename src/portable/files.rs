use super::MAX_FILE;
use crate::coding_repo::project::secret;
use anyhow::{Context, Result, ensure};
use regex::Regex;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

const UNSAFE: &str = "Choose a local absolute path without links or traversal.";
const SENSITIVE: &str = "Possible credentials detected. Remove sensitive data before continuing.";
const UNSUPPORTED: &str = "Choose a supported text source file with a simple, non-hidden name.";

fn local(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), UNSAFE);
    for component in path.components() {
        ensure!(
            !matches!(component, Component::ParentDir | Component::CurDir),
            UNSAFE
        );
        if let Component::Normal(part) = component {
            let name = part.to_str().context(UNSAFE)?.to_ascii_lowercase();
            ensure!(
                !matches!(
                    name.as_str(),
                    ".ssh"
                        | ".aws"
                        | ".azure"
                        | ".gnupg"
                        | ".kube"
                        | ".git"
                        | ".docker"
                        | ".secrets"
                        | ".env"
                        | ".config"
                        | ".codex"
                        | ".t3"
                        | "credentials"
                        | ".credentials"
                        | ".claude"
                        | ".gemini"
                        | ".npm"
                        | ".password-store"
                        | "secrets"
                ),
                SENSITIVE
            );
        }
    }
    Ok(())
}

pub(super) fn basename(path: &Path) -> Result<&str> {
    local(path)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context(UNSUPPORTED)?;
    ensure!(
        path.as_os_str()
            .as_encoded_bytes()
            .ends_with(name.as_bytes())
            && name.len() <= 128
            && !name.starts_with(['.', '-'])
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        UNSUPPORTED
    );
    let lower = name.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap();
    ensure!(
        !matches!(stem, "con" | "prn" | "aux" | "nul" | "key" | "keys" | "env")
            && !(stem.len() == 4
                && stem.ends_with(|c: char| c.is_ascii_digit())
                && (stem.starts_with("com") || stem.starts_with("lpt"))),
        UNSUPPORTED
    );
    ensure!(
        !secret(name)
            && ![
                "secret",
                "credential",
                "password",
                "token",
                "private_key",
                "private-key",
                "apikey",
                "api_key",
                "api-key",
                "service-account",
                "serviceaccount",
                "id_rsa",
                "id_ed25519",
                ".env."
            ]
            .iter()
            .any(|s| lower.contains(s)),
        SENSITIVE
    );
    const TYPES: &[&str] = &[
        "rs", "py", "js", "ts", "jsx", "tsx", "mjs", "cjs", "go", "java", "c", "h", "cc", "cpp",
        "hpp", "cs", "swift", "kt", "rb", "php", "lua", "sh", "sql", "html", "css", "vue",
        "svelte", "md", "txt", "json", "toml", "yml", "yaml", "xml",
    ];
    ensure!(
        lower
            .rsplit_once('.')
            .is_some_and(|(_, ext)| TYPES.contains(&ext)),
        UNSUPPORTED
    );
    Ok(name)
}

pub(super) fn validate_text(text: &str) -> Result<()> {
    ensure!(text.len() <= MAX_FILE, "Each file must fit in 64 KiB.");
    // Include invisible tags, variation selectors, format characters and
    // Hangul fillers, even when a font would show no visible glyph.
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[\p{Cf}\p{Default_Ignorable_Code_Point}\p{Zl}\p{Zp}]").unwrap()
    });
    ensure!(
        !HIDDEN.is_match(text)
            && !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            && !text
                .split_inclusive('\n')
                .any(|line| line.trim_end_matches("\r\n").contains('\r')),
        "Only UTF-8 source text without hidden controls is supported."
    );
    // Also catch literal assignments after a type annotation in source code.
    static TYPED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:password|passwd|passphrase|secret|token|api[_-]?key|private[_-]?key)\s*:\s*[&\w.<>\[\] ]{1,64}=\s*["'\x60][^"'\x60\r\n]+"#).unwrap()
    });
    static EXTRA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?ix)
            \bos\s*\.\s*environ\s*\[\s*["']?[\w-]*(?:token|secret|passw(?:or)?d|api[_-]?key|private[_-]?key)[\w-]*["']?\s*\]
                \s*=\s*[rubf]{0,2}["'][^"'\r\n]+
            |\bhooks\.slack(?:-gov)?\.com/(?:services|workflows)/[^\s"']+
        "#).unwrap()
    });
    ensure!(
        !secret(text) && !TYPED.is_match(text) && !EXTRA.is_match(text),
        SENSITIVE
    );
    Ok(())
}

#[derive(PartialEq)]
pub(super) struct Source {
    path: PathBuf,
    id: (u64, u64),
    modified: SystemTime,
    pub text: String,
}

impl Source {
    pub fn read(path: &Path, name: &str) -> Result<Self> {
        let dir = platform::Dir::open(path.parent().context(UNSAFE)?)?;
        let mut file = dir.source(name)?;
        let meta = file.metadata()?;
        let id = platform::identity(&file)?;
        ensure!(meta.is_file(), UNSAFE);
        ensure!(
            meta.len() <= MAX_FILE as u64,
            "Each file must fit in 64 KiB."
        );
        let modified = meta.modified()?;
        let mut text = String::new();
        (&mut file)
            .take(MAX_FILE as u64 + 1)
            .read_to_string(&mut text)
            .map_err(|_| anyhow::anyhow!("Could not read a UTF-8 source file."))?;
        ensure!(
            text.len() as u64 == meta.len() && file.metadata()?.modified()? == modified,
            super::STALE
        );
        validate_text(&text)?;
        Ok(Self {
            path: path.into(),
            id,
            modified,
            text,
        })
    }

    pub fn unchanged(&self) -> bool {
        basename(&self.path)
            .and_then(|name| Self::read(&self.path, name))
            .is_ok_and(|current| current == *self)
    }
}

pub(super) fn export(
    parent: &Path,
    files: &BTreeMap<String, String>,
    verify: impl FnOnce() -> Result<()>,
) -> Result<PathBuf> {
    local(parent)?;
    let root = platform::Dir::open(parent)?;
    let name = format!("AgentVille-{}", uuid::Uuid::new_v4().simple());
    root.mkdir(&name)?;
    let path = parent.join(&name);
    let mut created = Vec::new();
    let result = (|| -> Result<()> {
        let dir = root.child(&name)?;
        let write = (|| -> Result<()> {
            for (filename, text) in files {
                let mut file = dir.create(filename)?;
                created.push(filename);
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
            }
            verify()?;
            ensure!(dir.same_as(&platform::Dir::open(&path)?)?, UNSAFE);
            Ok(())
        })();
        if write.is_err() {
            for filename in created {
                dir.remove(filename, false);
            }
        }
        write
    })();
    if result.is_err() {
        root.remove(&name, true);
    }
    result?;
    Ok(path)
}
