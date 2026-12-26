//! Complete UTF-8 trees. Only committed objects enter a project, and only
//! a freshly validated patch can be exported to a new branch.
mod policy;
#[cfg(test)]
mod tests;

use super::{Git, STALE, UNSAFE, entry, is_oid, oid, publish};
use anyhow::{Context, Result, ensure};
pub(crate) use policy::secret;
use policy::{Locks, path_ok, validate};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

pub type Map = BTreeMap<String, String>;
const MAX_FILES: usize = 2000;
const MAX_FILE: usize = 256 * 1024;
const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_PATH: usize = 1024;
const MAX_DIFF: usize = 256 * 1024;
const MAX_CHANGED: usize = 128 * 1024;
const LIST_LIMIT: usize = MAX_FILES * (MAX_PATH + 80);

fn check_size(count: usize, bytes: usize) -> Result<()> {
    ensure!(count <= MAX_FILES, "Project exceeds 2000 files.");
    ensure!(bytes <= MAX_TOTAL, "Project exceeds 8 MiB.");
    Ok(())
}

// Additional inert settings commonly left by clones and desktop Git clients.
// Keep includes, external commands, alternate storage and promisor remotes out.
pub(super) fn ordinary_config(key: &str) -> bool {
    matches!(
        key,
        "core.eol"
            | "core.safecrlf"
            | "core.ignorestat"
            | "core.trustctime"
            | "core.longpaths"
            | "core.checkstat"
            | "core.whitespace"
            | "core.editor"
            | "core.pager"
            | "core.compression"
            | "core.protectntfs"
            | "core.protecthfs"
            | "user.signingkey"
            | "user.useconfigonly"
            | "commit.gpgsign"
            | "commit.template"
            | "tag.gpgsign"
            | "gpg.format"
            | "init.defaultbranch"
            | "merge.ff"
            | "fetch.prune"
            | "fetch.prunetags"
            | "rebase.autostash"
            | "rebase.autosquash"
            | "credential.helper"
            | "credential.usehttppath"
    ) || ["push.", "pull.", "color.", "alias.", "gui.", "maintenance."]
        .iter()
        .any(|p| key.starts_with(p))
        || (key.starts_with("remote.")
            && [".pushurl", ".push", ".tagopt", ".prune", ".mirror"]
                .iter()
                .any(|s| key.ends_with(s)))
}

// Check existing checkout components without opening any working file.
// Missing paths and ordinary dirty files do not affect committed content.
fn check_checkout(root: &Path, path: &str) -> Result<()> {
    let mut current = root.to_owned();
    for part in path.split('/') {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_dir() => {
                #[cfg(windows)]
                super::check_dir(&current)?;
            }
            Ok(meta) if meta.is_file() => break,
            Ok(_) => anyhow::bail!("Unsafe symlink or special file at {path}."),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

struct Tree {
    head: String,
    files: Map,
    // ls-tree headers retain the original mode and object ID for export.
    headers: Map,
}

impl Tree {
    fn read(git: &Git, expected: Option<&str>) -> Result<Self> {
        let head = git.head()?;
        ensure!(expected.is_none_or(|base| base == head), STALE);
        let listing = git
            .run(&["ls-tree", "-rtzl", &head], &[], LIST_LIMIT)
            .context("Cannot list project within the 2000-file path limit.")?;
        let mut headers = Map::new();
        let mut requests = Vec::new();
        let mut total = 0;
        let mut rows = Vec::new();
        let root = git.dir.parent().context(UNSAFE)?;
        let mut subtree: Option<&str> = None;
        for row in listing.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let (header, name) = entry(row)?;
            let path = std::str::from_utf8(name).context("Project paths must be UTF-8.")?;
            path_ok(path)?;
            // A map of files cannot preserve explicitly stored empty trees.
            if let Some(parent) = subtree.take() {
                ensure!(
                    path.strip_prefix(parent)
                        .is_some_and(|p| p.starts_with('/')),
                    "Unsupported empty Git directory at {parent}."
                );
            }
            if header.starts_with("040000 tree ") {
                subtree = Some(path);
                continue;
            }
            let mut fields = header.split_ascii_whitespace();
            let mode = fields.next().context(UNSAFE)?;
            ensure!(
                matches!(mode, "100644" | "100755") && fields.next() == Some("blob"),
                "Unsupported symlink, submodule or file mode at {path}."
            );
            let id = fields.next().filter(|s| is_oid(s)).context(UNSAFE)?;
            let size: usize = fields.next().context(UNSAFE)?.parse()?;
            ensure!(size <= MAX_FILE, "{path} exceeds 256 KiB.");
            total += size;
            check_size(rows.len() + 1, total)?;
            ensure!(
                headers
                    .insert(path.to_owned(), format!("{mode} blob {id}"))
                    .is_none(),
                "Duplicate tree entry at {path}."
            );
            check_checkout(root, path)?;
            writeln!(requests, "{id}")?;
            rows.push((path, id, size));
        }

        if let Some(parent) = subtree {
            anyhow::bail!("Unsupported empty Git directory at {parent}.");
        }
        // Size-check the entire listing before asking for any blob bodies.
        // Consume the binary framing by byte count, including empty files.
        let output = git.run(&["cat-file", "--batch"], &requests, total + rows.len() * 64)?;
        let mut rest = output.as_slice();
        let mut files = Map::new();
        for (path, id, size) in rows {
            rest = rest
                .strip_prefix(format!("{id} blob {size}\n").as_bytes())
                .context(UNSAFE)?;
            let (blob, tail) = rest.split_at_checked(size).context(UNSAFE)?;
            rest = tail.strip_prefix(b"\n").context(UNSAFE)?;
            let text =
                std::str::from_utf8(blob).with_context(|| format!("{path} must be UTF-8 text."))?;
            files.insert(path.to_owned(), text.to_owned());
        }
        ensure!(rest.is_empty(), UNSAFE);
        validate(&files)?;
        Ok(Self {
            head,
            files,
            headers,
        })
    }

    fn write(&self, git: &Git, updated: &Map) -> Result<String> {
        // Populate the dedicated, initially absent GIT_INDEX_FILE in one
        // operation. No checkout, pathspec expansion or clean/smudge filters.
        let mut index = Vec::new();
        for (path, text) in updated {
            let header = self.headers.get(path);
            if self.files.get(path) == Some(text) {
                write!(index, "{}", header.context(UNSAFE)?)?;
            } else {
                let mode = header.map_or("100644", |h| &h[..6]);
                let hash = git.run(
                    &["hash-object", "-w", "--no-filters", "--stdin"],
                    text.as_bytes(),
                    64,
                )?;
                write!(index, "{mode} blob {}", oid(&hash)?)?;
            }
            write!(index, "\t{path}\0")?;
        }
        git.run(&["update-index", "-z", "--index-info"], &index, 128)?;
        let tree = git.run(&["write-tree"], &[], 64)?;
        let id = oid(&tree)?;
        // Git can skip some index entries with only a diagnostic on stderr.
        ensure!(
            git.run(&["ls-tree", "-rz", id], &[], LIST_LIMIT)? == index,
            "Exported tree did not match the reviewed files."
        );
        Ok(id.to_owned())
    }
}

pub fn snapshot(root: &str) -> Result<(String, Map)> {
    let tree = Tree::read(&Git::open_repo(root, None)?, None)?;
    Ok((tree.head, tree.files))
}

pub fn locked(files: &Map, locks: &str) -> Result<Vec<String>> {
    let rules = Locks::parse(locks)?;
    validate(files)?;
    Ok(files
        .iter()
        .filter(|(path, text)| rules.blocks(path, Some(text)))
        .map(|(path, _)| path.clone())
        .collect())
}

pub fn edit(files: &mut Map, path: &str, body: Option<&str>, locks: &str) -> Result<()> {
    path_ok(path)?;
    Locks::parse(locks)?.check(path, files.get(path).map(String::as_str))?;
    ensure!(
        body.is_some() || files.contains_key(path),
        "Cannot delete missing file {path}."
    );
    ensure!(
        body.is_none_or(|s| s.len() <= MAX_CHANGED),
        "Changed content exceeds 128 KiB."
    );
    check_size(files.len(), files.values().map(String::len).sum())?;
    let mut next = files.clone();
    if let Some(text) = body {
        next.insert(path.to_owned(), text.to_owned());
    } else {
        next.remove(path);
    }
    diff(files, &next, locks)?;
    *files = next;
    Ok(())
}

fn changed<'a>(base: &'a Map, updated: &'a Map, rules: &Locks) -> Result<Vec<&'a str>> {
    let mut paths = Vec::new();
    let mut size = 0;
    for path in base
        .keys()
        .chain(updated.keys().filter(|p| !base.contains_key(*p)))
    {
        let (old, new) = (base.get(path), updated.get(path));
        if old != new {
            rules.check(path, old.map(String::as_str))?;
            paths.push(path.as_str());
            ensure!(paths.len() <= 64, "Change at most 64 files per review.");
            // Count the larger side once, including deleted content.
            size += old.map_or(0, String::len).max(new.map_or(0, String::len));
            ensure!(size <= MAX_CHANGED, "Changed content exceeds 128 KiB.");
        }
    }
    Ok(paths)
}

pub fn merge(base: &Map, candidates: &[Map], locks: &str) -> Result<Map> {
    let rules = Locks::parse(locks)?;
    validate(base)?;
    let mut merged = base.clone();
    let mut conflicts = BTreeSet::new();
    for candidate in candidates {
        validate(candidate)?;
        for path in changed(base, candidate, &rules)? {
            let next = candidate.get(path);
            if merged.get(path) != base.get(path) && merged.get(path) != next {
                conflicts.insert(path);
            } else if let Some(text) = next {
                merged.insert(path.to_owned(), text.clone());
            } else {
                merged.remove(path);
            }
        }
    }
    ensure!(
        conflicts.is_empty(),
        "Resolve conflicting edits to {} before merging.",
        conflicts.into_iter().collect::<Vec<_>>().join(", ")
    );
    diff(base, &merged, locks)?;
    Ok(merged)
}

pub fn diff(base: &Map, updated: &Map, locks: &str) -> Result<String> {
    let rules = Locks::parse(locks)?;
    validate(base)?;
    validate(updated)?;
    let paths = changed(base, updated, &rules)?;
    if paths.is_empty() {
        return Ok(String::new());
    }
    let git = Git::new()?;
    let mut patch = String::new();
    let scratch = git.scratch.path();
    for side in ["a", "b"] {
        fs::create_dir(scratch.join(side))?;
    }
    for path in paths {
        if rules.warns(path, updated.get(path).map(String::as_str)) {
            patch.push_str(&format!("!!! WARNING: TEST/CONFIG CHANGE: {path}\n"));
        }
        for (side, files) in [("a", base), ("b", updated)] {
            if let Some(body) = files.get(path) {
                let file = scratch.join(side).join(path);
                fs::create_dir_all(file.parent().context(UNSAFE)?)?;
                fs::write(file, body)?;
            }
        }
    }
    let bytes = git
        .run(
            &[
                "diff",
                "--no-index",
                "--no-prefix",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--text",
                "--",
                "a",
                "b",
            ],
            &[],
            MAX_DIFF - patch.len(),
        )
        .context("Cannot produce a review diff within 256 KiB.")?;
    ensure!(!bytes.is_empty(), "Missing diff for changed project.");
    patch.push_str(std::str::from_utf8(&bytes)?);
    Ok(patch)
}

pub fn apply(root: &str, sha: &str, updated: &Map, locks: &str) -> Result<String> {
    ensure!(is_oid(sha), STALE);
    let git = Git::open_repo(root, None)?;
    let tree = Tree::read(&git, Some(sha))?;
    ensure!(
        !diff(&tree.files, updated, locks)?.is_empty(),
        "No changes to export."
    );
    for path in updated.keys().filter(|p| !tree.files.contains_key(*p)) {
        check_checkout(Path::new(root), path)?;
    }
    let id = tree.write(&git, updated)?;
    publish(&git, sha, &id)
}
