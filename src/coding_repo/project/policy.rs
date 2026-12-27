use super::{Assets, MAX_FILE, MAX_PATH, Map, check_size};
use anyhow::{Result, ensure};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn sensitive(name: &str) -> bool {
    matches!(
        name,
        ".env"
            | ".envrc"
            | ".ssh"
            | ".aws"
            | ".gnupg"
            | ".netrc"
            | "_netrc"
            | ".npmrc"
            | ".pypirc"
            | "secret"
            | ".secret"
            | "password"
            | "passwords"
            | "api_key"
            | "private_key"
            | "id_rsa"
            | "id_dsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "credentials"
            | "secrets"
            | ".secrets"
            | "service-account.json"
            | "serviceaccount.json"
    ) || (name.starts_with(".env.")
        && !matches!(name, ".env.example" | ".env.sample" | ".env.template"))
        || matches!(
            name.rsplit('.').next(),
            Some("env" | "pem" | "key" | "p12" | "pfx" | "jks" | "keystore" | "kdbx")
        )
        || (matches!(
            name.rsplit('.').next(),
            Some("json" | "yaml" | "yml" | "toml" | "ini" | "txt" | "conf" | "env")
        ) && [
            "secret",
            "credential",
            "private_key",
            "password",
            "api_key",
            "token",
        ]
        .iter()
        .any(|s| name.contains(s)))
}

pub(super) fn path_ok(path: &str) -> Result<()> {
    ensure!(
        path.len() <= MAX_PATH
            && !path.starts_with(['-', '!'])
            && !path.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            && !path.chars().any(hidden),
        "Unsafe project path or path longer than {MAX_PATH} bytes."
    );
    ensure!(!secret(path), "Possible credential in a project path.");
    for part in path.split('/') {
        let name = part.to_ascii_lowercase();
        let stem = name.split('.').next().unwrap().trim_end();
        ensure!(
            !part.is_empty()
                && part.len() <= 255
                && !part.ends_with(['.', ' '])
                && !part.starts_with(' ')
                && !matches!(stem, "aux" | "nul" | "prn" | "con" | "conin$" | "conout$")
                && !(stem.len() == 4
                    && stem.ends_with(|c: char| c.is_ascii_digit())
                    && (stem.starts_with("com") || stem.starts_with("lpt")))
                && !matches!(name.as_str(), ".git" | ".gitconfig" | ".git-credentials")
                && !name.starts_with("git~")
                && !name.starts_with(".git~"),
            "Unsafe path or Git metadata in {path}."
        );
        ensure!(
            !sensitive(&name),
            "Remove sensitive file {path} from the project."
        );
    }
    Ok(())
}

// Source code routinely declares fields like 'token: String' and calls env
// accessors. Look for credential values, not declarations or variable names.
pub(crate) fn secret(text: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?ix)
        -----BEGIN\x20+[^\r\n-]*PRIVATE\x20KEY
        |\b(?:AKIA|ASIA)[A-Z0-9]{16}\b
        |\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza|glpat-|[sr]k_(?:live|test)_)[\w-]{6,}
        |\b(?:npm_|hf_|pypi-|dop_v1_|SG\.)[\w-]{12,}
        |\beyJ[\w-]+\.[\w-]+\.[\w-]+
        |\bbearer\s+[\w.+/=-]{6,}|\bbasic\s+[\w+/]{8,}={1,2}
        |://[^\s/]+@|[?&](?:auth|key|sig|signature|x-amz-credential|x-amz-signature|x-goog-signature)=\S
        |(?:password|passwd|passphrase|pwd|secret|token|authorization|cookie
            |(?:api|private|secret|access|signing|encryption|account)[_-]?key(?:[_-]?id)?)
            [0-9]*(?:[-_](?:prod|production|dev|test|staging|local|qa))?["']?\s*
            (?::[\x20\t]*(?:typing\.)?Optional\[str\][\x20\t]*)?[:=]\s*["'\x60][^"'\x60\r\n]+
        |--(?:[\w-]+-)?(?:password|passwd|secret|token|api-key)(?:\s+|=)["'\x60]?[\w.+/=-]+
    "#).unwrap()
    });
    static BARE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?imx)
        (?:password|passwd|passphrase|pwd|secret|token|authorization|cookie|(?:api|private|secret|access|signing|encryption|account)[_-]?key)
        [0-9]*(?:[-_](?:prod|production|dev|test|staging|local|qa))?\s*
        (?::[\x20\t]*(?:typing\.)?Optional\[str\][\x20\t]*)?([:=])\s*([\w+/!@%&=.-]+)\s*(?:$|;|\x23)
        # Constructor copies start before the bare setting. Allow only a
        # standalone statement, and reject trailing comments or other text.
        |(?-i:^[\x20\t]*(?:self|this)\.
            (?:token[\x20\t]*=[\x20\t]*token|password[\x20\t]*=[\x20\t]*password)
            (?:[\x20\t]*(?:;[\x20\t]*)?\r?$|(?P<extra>[\x20\t;\x23]|//|/\*)))
    ").unwrap()
    });
    SECRET.is_match(text)
        || BARE.captures_iter(text).any(|m| {
            // Only the bare-setting alternative captures a separator and value.
            let Some(separator) = m.get(1) else {
                return m.name("extra").is_some();
            };
            !matches!(
                (separator.as_str(), &m[2]),
                (":", "Token")
                    | (
                        _,
                        "String" | "str" | "string" | "null" | "None" | "undefined"
                    )
            )
        })
}

pub(super) fn asset_secret(bytes: &[u8]) -> bool {
    if !bytes.contains(&0)
        && let Ok(text) = std::str::from_utf8(bytes)
    {
        return secret(text);
    }
    static BINARY: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
        regex::bytes::Regex::new(r#"(?ix-u)
            -----BEGIN\x20[A-Z0-9\x20]{0,40}PRIVATE\x20KEY
            |(?:password|passwd|passphrase|pwd|secret|token|authorization|cookie|(?:api|private|secret|access|signing|encryption|account)[_-]?key)["']?[\x20\t]{0,8}[:=][\x20\t]{0,8}(?:["'`][^\s\x00"'`]+|[a-z0-9_+/!@%&=.-]{4,})
            |\b(?:gh[pousr]_|github_pat_|sk-|npm_|hf_|pypi-|dop_v1_|xox[baprs]-|AIza|glpat-|[sr]k_(?:live|test)_)[a-z0-9_-]{6,}
            |\b(?:AKIA|ASIA)[A-Z0-9]{16}\b
            |\beyJ[\w-]+\.[\w-]+\.[\w-]+
            |\bbearer\s+[\w.+/=-]{6,}|\bbasic\s+[\w+/]{8,}={1,2}"#).unwrap()
    });
    BINARY.is_match(bytes)
}

pub(super) fn paths(files: &Map, assets: &Assets) -> Result<()> {
    // Reject ambiguous names and file/directory collisions before staging.
    let mut names = BTreeMap::new();
    for path in files.keys().chain(assets.paths()) {
        path_ok(path)?;
        ensure!(
            !(files.contains_key(path) && assets.size(path).is_some()),
            "Cannot change opaque file: {path}."
        );
        for end in path.match_indices('/').map(|(i, _)| i).chain([path.len()]) {
            let name = &path[..end];
            let previous = names.entry(name.to_lowercase()).or_insert(name);
            ensure!(
                *previous == name
                    && (end == path.len()
                        || (!files.contains_key(name) && assets.size(name).is_none())),
                "Conflicting project paths: {previous} and {path}."
            );
        }
    }
    Ok(())
}

pub(super) fn validate(files: &Map) -> Result<()> {
    check_size(files.len(), files.values().map(String::len).sum())?;
    paths(files, &Assets::default())?;
    for (path, text) in files {
        ensure!(text.len() <= MAX_FILE, "{path} exceeds 256 KiB.");
        ensure!(
            !text
                .chars()
                .any(|c| hidden(c) && !matches!(c, '\n' | '\r' | '\t')),
            "Binary or unsafe control characters in {path}."
        );
        ensure!(
            !secret(text),
            "Possible credential in {path}. Remove secrets before review."
        );
    }
    Ok(())
}

// Match declarations in the relevant language, avoiding loose references
// such as comments, quoted examples or calls to pattern.test().
fn inline_tests(path: &str, text: &str) -> bool {
    static RUST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?mx)
            (?:^|[{};]) [\x20\t]* \#\s*!?\s*\[\s* (?:
                cfg\s*\(\s*test\s*\)
              | (?:[a-zA-Z_][a-zA-Z_0-9]*\s*::\s*)* test (?:\s*\([^)]*\))?
            ) \s*\]
        ",
        )
        .unwrap()
    });
    static PYTHON: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?mx)
            ^[\x20\t]* class\s+\w+\s*\(\s* (?:[\w.]+\s*,\s*)*
            (?:unittest\.(?:case\.)?)? (?:IsolatedAsyncio)?TestCase\s*[,)]
        ",
        )
        .unwrap()
    });
    static NODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?mx)
            (?:^|;) [\x20\t]* (?:
                (?:import|export)\s* (?:[\w$*{},\s]+\bfrom\s*)?
              | (?:(?:const|let|var)\s*[\w$:{},\s]+\s*=\s*)?
                (?:await\s+)? (?:require|import)\s*\(\s*
            ) ['"]node:test['"]
        "#,
        )
        .unwrap()
    });
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("rs") => text.contains("test") && RUST.is_match(text),
        Some("py" | "pyw") => text.contains("TestCase") && PYTHON.is_match(text),
        Some("js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx") => {
            text.contains("node:test") && NODE.is_match(text)
        }
        _ => false,
    }
}

fn protected(path: &str) -> bool {
    let stem = path.rsplit('/').next().unwrap().split('.').next().unwrap();
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap();
    lower.split('/').any(|part| {
        part.starts_with('.')
            || matches!(
                part,
                "ci" | "config"
                    | "configs"
                    | "configuration"
                    | "settings"
                    | "e2e"
                    | "cypress"
                    | "playwright"
                    | "coverage"
                    | "snapshots"
                    | "testdata"
                    | "testcases"
                    | "testing"
                    | "mocks"
                    | "specs"
                    | "__mocks__"
                    | "testresources"
                    | "benchmarks"
                    | "benches"
            )
            || part.split(['.', '-', '_']).any(|s| {
                matches!(
                    s,
                    "test"
                        | "tests"
                        | "spec"
                        | "fixture"
                        | "fixtures"
                        | "snapshot"
                        | "snapshots"
                        | "conftest"
                        | "pytest"
                        | "unittest"
                        | "config"
                        | "settings"
                        | "manifest"
                )
            })
    }) || name.starts_with("test")
        || name.starts_with("spec_")
        || name.starts_with("pipfile.")
        || name.starts_with("gemfile.")
        || name.starts_with("dockerfile")
        || name.starts_with("requirements")
        || ["Test", "Tests", "Spec", "Config", "Fixture"]
            .iter()
            .any(|s| stem.ends_with(s))
        || matches!(
            name,
            "makefile"
                | "gnumakefile"
                | "procfile"
                | "jenkinsfile"
                | "gemfile"
                | "rakefile"
                | "pipfile"
                | "go.mod"
                | "go.sum"
                | "setup.py"
                | "build.rs"
                | "cmakelists.txt"
                | "meson.build"
                | "package.swift"
                | "workspace"
                | "build"
                | "gradlew"
                | "mvnw"
                | "justfile"
                | "bun.lockb"
        )
        || matches!(
            name.rsplit('.').next(),
            Some(
                "json"
                    | "jsonc"
                    | "json5"
                    | "yaml"
                    | "yml"
                    | "toml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "lock"
                    | "xml"
                    | "properties"
                    | "gradle"
                    | "kts"
                    | "snap"
                    | "golden"
                    | "feature"
                    | "props"
                    | "targets"
                    | "csproj"
                    | "fsproj"
                    | "sln"
                    | "gemspec"
                    | "cmake"
                    | "bazel"
            )
        )
}

#[derive(Default)]
pub(super) struct Locks<'a> {
    deny: BTreeSet<&'a str>,
    allow: BTreeSet<&'a str>,
}

impl<'a> Locks<'a> {
    pub(super) fn parse(locks: &'a str) -> Result<Self> {
        let mut rules = Self::default();
        for line in locks.lines().filter(|s| !s.trim().is_empty()) {
            if let Some(path) = line.strip_prefix('!') {
                ensure!(!path.ends_with('/'), "Unlock one exact file at a time.");
                path_ok(path)?;
                ensure!(
                    !matches!(
                        path.rsplit('/')
                            .next()
                            .unwrap()
                            .to_ascii_lowercase()
                            .as_str(),
                        ".gitattributes" | ".gitmodules"
                    ),
                    "Cannot unlock Git metadata: {path}."
                );
                rules.allow.insert(path);
            } else {
                path_ok(line.strip_suffix('/').unwrap_or(line))?;
                rules.deny.insert(line);
            }
        }
        Ok(rules)
    }

    pub(super) fn blocks(&self, path: &str, original: Option<&str>) -> bool {
        self.deny.contains(path)
            || path
                .match_indices('/')
                .any(|(i, _)| self.deny.contains(&path[..=i]))
            || (!self.allow.contains(path)
                && (protected(path) || original.is_some_and(|s| inline_tests(path, s))))
    }

    pub(super) fn check(&self, path: &str, original: Option<&str>) -> Result<()> {
        ensure!(!self.blocks(path, original), "Locked project file: {path}.");
        Ok(())
    }

    pub(super) fn warns(&self, path: &str, updated: Option<&str>) -> bool {
        // Existing protected files require an explicit unlock, even for
        // deletion. New inline tests are reviewable without a prior unlock.
        self.allow.contains(path) || updated.is_some_and(|s| inline_tests(path, s))
    }
}
