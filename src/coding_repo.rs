//! Read committed programs only. Export builds a tree from the pinned tree and
//! publishes one new ref. Neither operation needs the checkout or its index.
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Seek, Write},
    path::{Component, Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub mod project;

type Map = BTreeMap<String, String>;
const MAX_FILE: usize = 2048;
const MAX_TREE: usize = 512 * 1024;
const INVALID: &str = "Choose two distinct, tracked Python programs in the repository root.";
const UNSAFE: &str = "Unsupported or unsafe local Git repository.";
const FAILED: &str = "Local Git operation failed.";
const STALE: &str = "The repository changed. Start a new review.";

fn paths_ok<'a>(paths: impl Iterator<Item = &'a String>) -> Result<()> {
    let mut names = Vec::new();
    for path in paths {
        ensure!(names.len() < 2 && path.len() <= 51, INVALID);
        let name = path.strip_suffix(".py").context(INVALID)?;
        ensure!(
            !name.is_empty()
                && !name.as_bytes()[0].is_ascii_digit()
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            INVALID
        );
        let lower = name.to_ascii_lowercase();
        ensure!(
            !names.contains(&lower)
                && !lower.starts_with("test")
                && !lower.split('_').any(|part| matches!(
                    part,
                    "test" | "tests" | "conftest" | "pytest" | "unittest"
                ))
                && !matches!(
                    lower.as_str(),
                    "key" | "keys" | "con" | "prn" | "aux" | "nul"
                )
                && !(lower.len() == 4
                    && lower.ends_with(|c: char| c.is_ascii_digit())
                    && (lower.starts_with("com") || lower.starts_with("lpt")))
                && ![
                    "secret",
                    "credential",
                    "password",
                    "token",
                    "api_key",
                    "private_key"
                ]
                .iter()
                .any(|s| lower.contains(s)),
            INVALID
        );
        names.push(lower);
    }
    ensure!(names.len() == 2, INVALID);
    Ok(())
}

fn check_files(files: &Map) -> Result<()> {
    paths_ok(files.keys())?;
    for text in files.values() {
        ensure!(
            text.len() <= MAX_FILE,
            "Each program must fit in 2048 bytes."
        );
        crate::team::clean(text, MAX_FILE, false)?;
        crate::memory::check_credentials(text)?;
    }
    Ok(())
}

fn is_oid(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn oid(bytes: &[u8]) -> Result<&str> {
    let id = std::str::from_utf8(bytes)?.trim_end();
    ensure!(is_oid(id), FAILED);
    Ok(id)
}

// All commands run outside the project, with explicit repository selection.
// Never let a subprocess inherit Git overrides, credentials or a pager.
struct Git {
    exe: PathBuf,
    scratch: TempDir,
    dir: PathBuf,
    deadline: Instant,
}

impl Git {
    fn new() -> Result<Self> {
        let exe = crate::desktop_cli::locate("git")
            .context("Install Git on PATH and restart AgentVille.")?;
        // Diff staging may contain complete private source files. Restrict
        // access at creation, before the first file or directory is written.
        let mut scratch = tempfile::Builder::new();
        scratch.prefix("agentville-git-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            scratch.permissions(fs::Permissions::from_mode(0o700));
        }
        let scratch = scratch.tempdir()?;
        let dir = scratch.path().join("empty");
        fs::create_dir(&dir)?;
        Ok(Self {
            exe,
            scratch,
            dir,
            deadline: Instant::now() + Duration::from_secs(12),
        })
    }

    fn command(&self, args: &[&str]) -> Result<Command> {
        ensure!(Instant::now() < self.deadline, "Git timed out.");
        let mut cmd = crate::desktop_cli::isolated(&self.exe, self.scratch.path());
        cmd.env("GIT_DIR", &self.dir)
            .env("GIT_WORK_TREE", self.scratch.path())
            .env("GIT_INDEX_FILE", self.scratch.path().join("index"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.scratch.path().join("global"))
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "AgentVille")
            .env("GIT_AUTHOR_EMAIL", "agentville@localhost")
            .env("GIT_COMMITTER_NAME", "AgentVille")
            .env("GIT_COMMITTER_EMAIL", "agentville@localhost")
            .arg("-c")
            .arg(format!(
                "core.hooksPath={}",
                self.scratch.path().join("empty").to_str().context(UNSAFE)?
            ))
            .args([
                "-c",
                "core.logAllRefUpdates=false",
                "-c",
                "core.commitGraph=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.ignorecase=false",
                "-c",
                "core.precomposeunicode=false",
                "-c",
                "core.longpaths=true",
            ])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(cmd)
    }

    fn wait(child: &mut Child, deadline: Instant) -> Result<ExitStatus> {
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Git timed out.");
            }
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn run(&self, args: &[&str], input: &[u8], limit: usize) -> Result<Vec<u8>> {
        self.read_output(args, input, |stdout| {
            let mut bytes = Vec::new();
            stdout.take(limit as u64 + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= limit, "Git output too large.");
            Ok(bytes)
        })
    }

    fn read_output<T: Send>(
        &self,
        args: &[&str],
        input: &[u8],
        read: impl FnOnce(std::process::ChildStdout) -> Result<T> + Send,
    ) -> Result<T> {
        // A seekable input cannot deadlock against a full stdout pipe.
        let mut stdin = tempfile::tempfile_in(self.scratch.path())?;
        stdin.write_all(input)?;
        stdin.rewind()?;
        let mut child = self.command(args)?.stdin(stdin).spawn().context(FAILED)?;
        let stdout = child.stdout.take().context(FAILED)?;
        thread::scope(|scope| {
            let reader = scope.spawn(move || read(stdout));
            let status = Self::wait(&mut child, self.deadline)?;
            let result = reader.join().map_err(|_| anyhow::anyhow!(FAILED))??;
            ensure!(
                status.success() || (args[0] == "diff" && status.code() == Some(1)),
                FAILED
            );
            Ok(result)
        })
    }

    // Committing a verify-only update to symbolic HEAD can append a bogus
    // zero OID to its reflog (Git 2.53). Prepare locks HEAD and its referent.
    // Keep those locks through branch creation, then abort the read-only
    // transaction. A no-deref verify alone would leave the branch unlocked.
    fn with_verified_head(&self, base: &str, publish: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut guard = self
            .command(&["update-ref", "--stdin"])?
            .stdin(Stdio::piped())
            .spawn()
            .context(FAILED)?;
        let mut stdin = guard.stdin.take().context(FAILED)?;
        let stdout = guard.stdout.take().context(FAILED)?;
        let (tx, rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            let mut lines = BufReader::new(stdout.take(64)).lines();
            let mut next = || lines.next().and_then(Result::ok);
            let ready =
                next().as_deref() == Some("start: ok") && next().as_deref() == Some("prepare: ok");
            let _ = tx.send(ready);
            next().as_deref() == Some("abort: ok")
        });
        let result = (|| {
            writeln!(stdin, "start\nverify HEAD {base}\nprepare")?;
            let ready = rx.recv_timeout(self.deadline.saturating_duration_since(Instant::now()))?;
            ensure!(ready && guard.try_wait()?.is_none(), STALE);
            publish()
        })();
        // Even if publication timed out, allow Git to remove its own locks.
        let _ = stdin.write_all(b"abort\n");
        drop(stdin);
        let cleanup = self
            .deadline
            .max(Instant::now() + Duration::from_millis(500));
        let status = Self::wait(&mut guard, cleanup)?;
        let aborted = reader.join().unwrap_or(false);
        result?;
        ensure!(status.success() && aborted, FAILED);
        Ok(())
    }

    fn open(root: &str, paths: &[String]) -> Result<Self> {
        paths_ok(paths.iter())?;
        Self::open_repo(root, Some(paths))
    }

    // Project mode reads the entire committed tree, without a path selection.
    fn open_repo(root: &str, selection: Option<&[String]>) -> Result<Self> {
        let mut git = Self::new()?;
        let root = Path::new(root);
        ensure!(
            root.is_absolute() && !root.components().any(|c| c == Component::ParentDir),
            UNSAFE
        );
        #[cfg(windows)]
        ensure!(
            matches!(root.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))),
            UNSAFE
        );
        for ancestor in root.ancestors() {
            check_dir(ancestor)?;
        }
        for name in selection.unwrap_or_default() {
            let path = root.join(name);
            check_optional_file(&path)?;
        }
        let dir = root.join(".git");
        check_dir(&dir).context("Choose a standalone Git checkout with a local .git directory.")?;
        // Bound the metadata walk and reject redirects and special files even
        // below an object fan-out directory or a nested branch namespace.
        let mut budget = 50_000;
        for subdir in ["objects", "refs"] {
            check_storage(&dir.join(subdir), &mut budget, 0)?;
        }
        for optional in ["info", "logs"] {
            let path = dir.join(optional);
            if path.try_exists()? || path.is_symlink() {
                check_storage(&path, &mut budget, 0)?;
            }
        }
        for file in [
            "commondir",
            "objects/info/alternates",
            "objects/info/http-alternates",
            "info/grafts",
        ] {
            ensure!(
                matches!(fs::symlink_metadata(dir.join(file)), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
                UNSAFE
            );
        }
        for file in ["HEAD", "config", "packed-refs", "shallow"] {
            check_optional_file(&dir.join(file))?;
        }
        let config = dir.join("config");
        ensure!(config.metadata()?.len() <= 65536, UNSAFE);
        // Parse without discovering the project or following any includes.
        let keys = git.run(
            &[
                "config",
                "--no-includes",
                "--file",
                "-",
                "-z",
                "--name-only",
                "--list",
            ],
            &fs::read(config)?,
            65536,
        )?;
        for key in std::str::from_utf8(&keys)?.split_terminator('\0') {
            ensure!(
                matches!(
                    key,
                    "core.repositoryformatversion"
                        | "core.filemode"
                        | "core.bare"
                        | "core.logallrefupdates"
                        | "core.ignorecase"
                        | "core.precomposeunicode"
                        | "core.symlinks"
                        | "core.autocrlf"
                        | "user.name"
                        | "user.email"
                ) || key.starts_with("branch.")
                    || (key.starts_with("remote.")
                        && (key.ends_with(".url") || key.ends_with(".fetch")))
                    || (selection.is_none() && project::ordinary_config(key)),
                "Unsupported local Git setting. Check repository configuration."
            );
        }
        git.dir = dir;
        Ok(git)
    }

    fn head(&self) -> Result<String> {
        let head = self
            .run(&["rev-parse", "--verify", "HEAD"], &[], 64)
            .context("Expected a local repository with a committed HEAD.")?;
        let base = oid(&head)?;
        ensure!(
            self.run(&["cat-file", "-t", base], &[], 32)? == b"commit\n",
            UNSAFE
        );
        Ok(base.to_owned())
    }

    fn read(&self, paths: &[String]) -> Result<(String, Map, Vec<u8>)> {
        let base = self.head()?;
        let tree = self.run(&["ls-tree", "-z", &base], &[], MAX_TREE)?;
        let mut files = Map::new();
        for row in tree.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let (header, name) = entry(row)?;
            if let Some(path) = paths.iter().find(|s| s.as_bytes() == name) {
                let id = header
                    .strip_prefix("100644 blob ")
                    .or_else(|| header.strip_prefix("100755 blob "))
                    .context(INVALID)?;
                ensure!(is_oid(id) && !files.contains_key(path), INVALID);
                let meta = self.run(
                    &["cat-file", "--batch-check=%(objecttype) %(objectsize)"],
                    format!("{id}\n").as_bytes(),
                    32,
                )?;
                let size = std::str::from_utf8(&meta)?
                    .strip_prefix("blob ")
                    .context(INVALID)?;
                ensure!(size.trim().parse::<usize>()? <= MAX_FILE, INVALID);
                let text = self.run(&["cat-file", "blob", id], &[], MAX_FILE)?;
                files.insert(path.clone(), String::from_utf8(text).context(INVALID)?);
            }
        }
        check_files(&files)?;
        Ok((base, files, tree))
    }
}

fn check_optional_file(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(meta.is_file(), UNSAFE);
            check_redirect(&meta)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

fn check_dir(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_dir(), UNSAFE);
    check_redirect(&meta)
}

fn check_redirect(_meta: &fs::Metadata) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can redirect a directory.
        ensure!(_meta.file_attributes() & 0x400 == 0, UNSAFE);
    }
    Ok(())
}

fn check_storage(path: &Path, budget: &mut usize, depth: usize) -> Result<()> {
    ensure!(depth <= 32, UNSAFE);
    check_dir(path)?;
    for entry in fs::read_dir(path)? {
        ensure!(*budget > 0, UNSAFE);
        *budget -= 1;
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            check_storage(&entry.path(), budget, depth + 1)?;
        } else {
            ensure!(kind.is_file(), UNSAFE);
            #[cfg(windows)]
            check_redirect(&entry.metadata()?)?;
        }
    }
    Ok(())
}

fn entry(row: &[u8]) -> Result<(&str, &[u8])> {
    let tab = row.iter().position(|&b| b == b'\t').context(UNSAFE)?;
    Ok((std::str::from_utf8(&row[..tab])?, &row[tab + 1..]))
}

pub fn snapshot(root: &str, paths: &[String]) -> Result<(String, Map)> {
    let (head, files, _) = Git::open(root, paths)?.read(paths)?;
    Ok((head, files))
}

pub fn diff(original: &Map, updated: &Map) -> Result<String> {
    check_files(original)?;
    ensure!(original.keys().eq(updated.keys()), INVALID);
    check_files(updated)?;
    let git = Git::new()?;
    for (dir, files) in [("a", original), ("b", updated)] {
        let dir = git.scratch.path().join(dir);
        fs::create_dir(&dir)?;
        for (name, text) in files {
            fs::write(dir.join(name), text)?;
        }
    }
    let bytes = git.run(
        &[
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-prefix",
            "--",
            "a",
            "b",
        ],
        &[],
        32768,
    )?;
    Ok(String::from_utf8(bytes)?)
}

pub fn apply(root: &str, base: &str, changed: &Map) -> Result<String> {
    ensure!(is_oid(base), STALE);
    check_files(changed)?;
    let paths: Vec<_> = changed.keys().cloned().collect();
    let git = Git::open(root, &paths)?;
    let (head, original, mut tree) = git.read(&paths)?;
    ensure!(head == base, STALE);
    ensure!(&original != changed, "No changes to export.");
    // Replace just the blob IDs, preserving modes and unrelated raw filenames.
    for row in tree.split_mut(|b| *b == 0).filter(|r| !r.is_empty()) {
        let (header, name) = entry(row)?;
        if let Some((path, text)) = changed.iter().find(|(p, _)| p.as_bytes() == name)
            && text != &original[path]
        {
            let hash = git.run(
                &["hash-object", "-w", "--no-filters", "--stdin"],
                text.as_bytes(),
                64,
            )?;
            let end = header.len();
            row[end - 40..end].copy_from_slice(oid(&hash)?.as_bytes());
        }
    }
    let tree_id = git.run(&["mktree", "-z"], &tree, 64)?;
    publish(&git, base, oid(&tree_id)?)
}

fn publish(git: &Git, base: &str, tree: &str) -> Result<String> {
    let commit = git.run(
        &[
            "commit-tree",
            tree,
            "-p",
            base,
            "-m",
            "Apply reviewed AgentVille changes",
        ],
        &[],
        64,
    )?;
    let branch = format!("agentville-{}", uuid::Uuid::new_v4().simple());
    git.with_verified_head(base, || {
        // An empty old OID requires that the destination does not exist.
        git.run(
            &[
                "update-ref",
                "--no-deref",
                &format!("refs/heads/{branch}"),
                oid(&commit)?,
                "",
            ],
            &[],
            128,
        )?;
        Ok(())
    })?;
    Ok(branch)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn review_staging_is_private() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let git = Git::new()?;
        let mode = git.scratch.path().metadata()?.permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        Ok(())
    }

    pub(crate) fn local(root: &Path, args: &[&str]) -> String {
        let mut cmd = Command::new("git");
        cmd.env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("disabled"))
            .env("GIT_ALLOW_PROTOCOL", "")
            .current_dir(root)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@localhost",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=disabled",
            ])
            .args(args);
        #[cfg(windows)]
        if let Some(system) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", system);
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{args:?} failed");
        String::from_utf8(out.stdout).unwrap()
    }

    pub(crate) fn fixture() -> Result<(TempDir, String, [String; 2])> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        local(&root, &["init", "--template=", "-b", "main"]);
        fs::write(root.join("one.py"), "print(1)\n")?;
        fs::write(root.join("_two2.py"), "print(2)\n")?;
        fs::create_dir(root.join("docs"))?;
        fs::write(root.join("docs/note"), "unrelated")?;
        local(&root, &["add", "."]);
        local(&root, &["update-index", "--chmod=+x", "one.py"]);
        local(&root, &["commit", "-m", "original"]);
        Ok((
            dir,
            root.to_str().unwrap().into(),
            ["one.py".into(), "_two2.py".into()],
        ))
    }

    #[test]
    fn export_preserves_dirty_checkout_index_and_unrelated_tree() -> Result<()> {
        let (_dir, root, paths) = fixture()?;
        let repo = Path::new(&root);
        fs::write(repo.join("one.py"), "staged")?;
        local(repo, &["add", "one.py"]);
        fs::write(repo.join("one.py"), "unstaged")?;
        fs::write(repo.join("other.py"), "untracked")?;
        let index = fs::read(repo.join(".git/index"))?;
        let (base, original) = snapshot(&root, &paths)?;
        assert_eq!(base, local(repo, &["rev-parse", "HEAD"]).trim());
        assert_eq!(original["one.py"], "print(1)\n");
        assert_eq!(diff(&original, &original)?, "");
        assert!(apply(&root, &base, &original).is_err());
        let mut updated = original.clone();
        updated.insert("one.py".into(), "print('é')".into());
        let patch = diff(&original, &updated)?;
        assert!(patch.contains("--- a/one.py\n+++ b/one.py"));
        assert!(patch.contains("-print(1)\n+print('é')"));
        assert!(!patch.contains("_two2.py"));
        let branch = apply(&root, &base, &updated)?;
        assert_eq!(local(repo, &["branch", "--show-current"]).trim(), "main");
        assert_eq!(local(repo, &["rev-parse", "HEAD"]).trim(), base);
        assert_eq!(
            local(repo, &["rev-parse", &format!("{branch}^")]).trim(),
            base
        );
        assert_eq!(
            local(repo, &["show", &format!("{branch}:one.py")]),
            updated["one.py"]
        );
        assert!(local(repo, &["ls-tree", &branch, "one.py"]).starts_with("100755 "));
        assert_eq!(
            local(repo, &["diff", "--name-only", &base, &branch]),
            "one.py\n"
        );
        assert_eq!(fs::read(repo.join(".git/index"))?, index);
        assert_eq!(fs::read_to_string(repo.join("one.py"))?, "unstaged");
        assert_eq!(fs::read_to_string(repo.join("other.py"))?, "untracked");
        Ok(())
    }

    #[test]
    fn export_preserves_head_and_reflogs_attached_and_detached() -> Result<()> {
        for detached in [false, true] {
            let (_dir, root, paths) = fixture()?;
            let repo = Path::new(&root);
            if detached {
                local(repo, &["update-ref", "--no-deref", "HEAD", "HEAD"]);
            }
            let state = || {
                [
                    ".git/HEAD",
                    ".git/logs/HEAD",
                    ".git/logs/refs/heads/main",
                    ".git/index",
                ]
                .map(|name| fs::read(repo.join(name)).unwrap())
            };
            let before = state();
            assert_eq!(before[0].starts_with(b"ref: "), !detached);
            assert!(!before[1].is_empty());
            let (base, mut files) = snapshot(&root, &paths)?;
            files.insert("one.py".into(), "print(3)".into());
            let branch = apply(&root, &base, &files)?;
            assert_eq!(
                local(repo, &["rev-parse", &format!("{branch}^")]).trim(),
                base
            );
            assert!(
                before == state(),
                "HEAD, reflogs or index changed (detached={detached})"
            );
        }
        Ok(())
    }

    #[test]
    fn verification_locks_both_refs_and_releases_on_failure() -> Result<()> {
        let (_dir, root, paths) = fixture()?;
        let repo = Path::new(&root);
        let git = Git::open(&root, &paths)?;
        let (base, _, _) = git.read(&paths)?;
        let locks = [
            repo.join(".git/HEAD.lock"),
            repo.join(".git/refs/heads/main.lock"),
        ];
        let log = fs::read(repo.join(".git/logs/HEAD"))?;
        let failure = git.with_verified_head(&base, || {
            assert!(locks.iter().all(|lock| lock.is_file()));
            anyhow::bail!("publication failed")
        });
        assert_eq!(failure.unwrap_err().to_string(), "publication failed");
        assert!(locks.iter().all(|lock| !lock.exists()));
        assert_eq!(fs::read(repo.join(".git/logs/HEAD"))?, log);

        // Simulate the branch moving after the initial read but before prepare.
        local(repo, &["commit", "--allow-empty", "-m", "advanced"]);
        let stale = git.with_verified_head(&base, || panic!("published stale changes"));
        assert!(stale.is_err());
        assert!(locks.iter().all(|lock| !lock.exists()));
        Ok(())
    }

    #[test]
    fn rejects_stale_base_and_ignores_replacements() -> Result<()> {
        let (_dir, root, paths) = fixture()?;
        let repo = Path::new(&root);
        let (old, mut files) = snapshot(&root, &paths)?;
        fs::write(repo.join("one.py"), "print(3)")?;
        local(repo, &["commit", "-am", "new"]);
        files.insert("_two2.py".into(), "print(4)".into());
        assert!(apply(&root, &old, &files).is_err());
        assert!(apply(&root, "HEAD", &files).is_err());
        assert_eq!(
            local(repo, &["branch", "--format=%(refname:short)"]),
            "main\n"
        );
        local(repo, &["replace", "HEAD", &old]);
        let (current, original) = snapshot(&root, &paths)?;
        assert_eq!(original["one.py"], "print(3)");
        let branch = apply(&root, &current, &files)?;
        for path in paths {
            assert_eq!(
                local(repo, &["show", &format!("{branch}:{path}")]),
                files[&path]
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_invalid_paths_and_content_on_each_boundary() -> Result<()> {
        let (_dir, root, paths) = fixture()?;
        let (base, files) = snapshot(&root, &paths)?;
        assert!(snapshot(&root, &paths[..1]).is_err());
        for name in [
            "../one.py",
            "/one.py",
            "ONE.py",
            "one.py",
            "dir/x.py",
            "1.py",
            "é.py",
            "--x.py",
            ":one.py",
            "foo.PY",
            "test_code.py",
            "unit_test.py",
            "conftest.py",
            "_test_math.py",
            "NUL.py",
            "secrets.py",
            "missing.py",
            &format!("{}.py", "a".repeat(49)),
        ] {
            assert!(
                snapshot(&root, &["one.py".into(), name.into()]).is_err(),
                "{name}"
            );
        }
        let mut updated = files.clone();
        for value in [
            "\0",
            "password = 'example'",
            "-----BEGIN PRIVATE KEY-----",
            &"é".repeat(1025),
        ] {
            updated.insert("one.py".into(), value.into());
            assert!(diff(&files, &updated).is_err());
            assert!(apply(&root, &base, &updated).is_err());
        }
        updated.remove("one.py");
        updated.insert("other.py".into(), "print(1)".into());
        assert!(diff(&files, &updated).is_err());
        assert!(apply(&root, &base, &updated).is_err());
        let repo = Path::new(&root);
        for bytes in [
            vec![0xff],
            vec![b'x'; 2049],
            b"api_key = 'example'".to_vec(),
        ] {
            fs::write(repo.join("one.py"), bytes)?;
            local(repo, &["commit", "-am", "invalid"]);
            assert!(snapshot(&root, &paths).is_err());
        }
        Ok(())
    }

    #[test]
    fn fails_closed_on_malformed_git_and_configuration() -> Result<()> {
        let (_dir, root, paths) = fixture()?;
        let dir = Path::new(&root).join(".git");
        let config = fs::read_to_string(dir.join("config"))?;
        for extra in [
            "[broken",
            "[include]\n path = elsewhere",
            "[core]\n hooksPath = malicious",
            "[filter \"x\"]\n clean = false",
            "[remote \"x\"]\n promisor = true",
            "[core]\n fsmonitor = true",
        ] {
            fs::write(dir.join("config"), format!("{config}\n{extra}\n"))?;
            assert!(snapshot(&root, &paths).is_err(), "{extra}");
        }
        fs::write(dir.join("config"), config)?;
        for name in ["objects/info/alternates", "commondir"] {
            fs::write(dir.join(name), "../elsewhere")?;
            assert!(snapshot(&root, &paths).is_err());
            fs::remove_file(dir.join(name))?;
        }
        fs::write(dir.join("HEAD"), "malformed")?;
        assert!(snapshot(&root, &paths).is_err());
        Ok(())
    }

    #[test]
    fn bounds_git_output_and_deadline() -> Result<()> {
        let mut git = Git::new()?;
        assert!(git.run(&["--version"], &[], 2).is_err());
        git.deadline = Instant::now();
        assert!(git.run(&["--version"], &[], 128).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn no_hooks_or_symlinks() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let (_dir, root, paths) = fixture()?;
        let repo = Path::new(&root);
        let hook = repo.join(".git/hooks/reference-transaction");
        fs::create_dir_all(hook.parent().unwrap())?;
        fs::write(&hook, "#!/bin/sh\nexit 1\n")?;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
        let (base, mut files) = snapshot(&root, &paths)?;
        files.insert("one.py".into(), "print(3)".into());
        apply(&root, &base, &files)?;
        let redirect = repo.join(".git/objects/ab_redirect");
        symlink(repo, &redirect)?;
        assert!(snapshot(&root, &paths).is_err());
        fs::remove_file(redirect)?;
        symlink(repo, repo.join("alias"))?;
        assert!(snapshot(repo.join("alias").to_str().unwrap(), &paths).is_err());
        fs::remove_file(repo.join("one.py"))?;
        symlink("_two2.py", repo.join("one.py"))?;
        assert!(snapshot(&root, &paths).is_err());
        assert!(apply(&root, &base, &files).is_err());
        local(repo, &["commit", "-am", "link"]);
        fs::remove_file(repo.join("one.py"))?;
        fs::write(repo.join("one.py"), "print(1)")?;
        assert!(snapshot(&root, &paths).is_err());
        Ok(())
    }
}
