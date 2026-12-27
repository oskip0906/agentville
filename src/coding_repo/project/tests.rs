use super::*;
use crate::coding_repo::tests::{fixture, local};
use std::path::Path;

fn map(pairs: &[(&str, &str)]) -> Map {
    pairs
        .iter()
        .map(|(p, t)| (p.to_string(), t.to_string()))
        .collect()
}

#[test]
fn exports_exact_nested_tree_without_touching_checkout_or_reflog() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    let script = "apps/web/bin/run.sh";
    let directory = repo.join("apps/web/bin");
    fs::create_dir_all(&directory)?;
    fs::write(repo.join(script), "#!/bin/sh\nexit 1\n")?;
    fs::write(directory.join("empty"), "")?;
    fs::write(repo.join("apps/web/page.ts"), "const v = 1;\n")?;
    fs::write(repo.join(".gitattributes"), "*.sh -diff\n")?;
    local(repo, &["add", "."]);
    local(repo, &["update-index", "--chmod=+x", script]);
    local(repo, &["commit", "-m", "nested"]);
    for (key, value) in [
        ("pull.rebase", "true"),
        ("push.default", "simple"),
        ("commit.gpgsign", "true"),
        ("user.signingkey", "fixture"),
        ("core.autocrlf", "true"),
    ] {
        local(repo, &["config", key, value]);
    }
    fs::write(repo.join(script), "staged")?;
    local(repo, &["add", script]);
    fs::write(repo.join(script), "dirty")?;
    let state = || {
        [
            ".git/HEAD",
            ".git/index",
            ".git/logs/HEAD",
            ".git/logs/refs/heads/main",
            script,
        ]
        .map(|p| fs::read(repo.join(p)).unwrap())
    };
    let before = state();
    let (sha, base, _) = snapshot(&root)?;
    assert_eq!(base[script], "#!/bin/sh\nexit 1\n");
    assert_eq!(base["apps/web/bin/empty"], "");
    let mut next = base.clone();
    edit(
        &base,
        &mut next,
        script,
        Some("#!/bin/sh\r\nexit 0\r\n"),
        "",
    )?;
    edit(&base, &mut next, "apps/web/page.ts", None, "")?;
    edit(&base, &mut next, "lib/core/new text.txt", Some("é\n"), "")?;
    let patch = diff(&base, &next, "")?;
    assert!(patch.contains("+exit 0") && patch.contains("-const v") && patch.contains("+é"));
    assert!(!patch.contains("one.py"));
    let branch = apply(&root, &sha, &next, "")?;
    assert!(branch.starts_with("agentville-"));
    assert_eq!(
        local(repo, &["rev-parse", &format!("{branch}^")]).trim(),
        sha
    );
    assert_eq!(
        local(repo, &["diff", "--name-only", &sha, &branch]),
        "apps/web/bin/run.sh\napps/web/page.ts\nlib/core/new text.txt\n"
    );
    for (path, text) in &next {
        assert_eq!(&local(repo, &["show", &format!("{branch}:{path}")]), text);
    }
    assert!(local(repo, &["ls-tree", &branch, script]).starts_with("100755 "));
    assert_eq!(before, state());
    assert!(!repo.join("lib").exists());
    Ok(())
}

#[test]
fn locks_and_warnings_cover_new_existing_and_deleted_files() -> Result<()> {
    let paths = [
        "tests/a.rs",
        "pkg/__tests__/a.ts",
        "src/main.spec.ts",
        "internal/a_test.go",
        "src/test/java/A.java",
        "fixtures/input",
        "Cargo.toml",
        "apps/web/package.json",
        "pnpm-lock.yaml",
        "vite.config.ts",
        "Makefile",
        ".github/workflows/ci.yml",
        "ci/run",
        "pyproject.toml",
        "config/build.js",
    ];
    let base: Map = paths
        .iter()
        .map(|p| (p.to_string(), "one\n".into()))
        .collect();
    assert_eq!(locked(&base, "")?.len(), paths.len());
    let mut next = base.clone();
    for rules in [
        "",
        "tests/\n!tests/a.rs",
        "!tests/a.rs\ntests/a.rs",
        "!tests/",
        "!tests/b.rs",
    ] {
        assert!(edit(&base, &mut next, "tests/a.rs", None, rules).is_err());
        assert_eq!(next, base);
    }
    let rules = "!tests/a.rs\r\n!Cargo.toml\n!test_new.py";
    edit(&base, &mut next, "tests/a.rs", None, rules)?;
    edit(&base, &mut next, "Cargo.toml", Some("two\n"), rules)?;
    edit(&base, &mut next, "test_new.py", Some(""), rules)?;
    let patch = diff(&base, &next, rules)?;
    for name in ["tests/a.rs", "Cargo.toml", "test_new.py"] {
        assert!(
            patch
                .lines()
                .any(|l| l.starts_with("!!! WARNING") && l.contains(name))
        );
    }
    assert!(diff(&base, &next, "").is_err());
    assert!(merge(&base, &[next], "").is_err());
    assert!(edit(&Map::new(), &mut Map::new(), "src/file", Some("x"), "src/").is_err());
    edit(&Map::new(), &mut Map::new(), "src2/file", Some("x"), "src/")?;
    Ok(())
}

#[test]
fn merge_is_relative_to_base_and_reports_all_conflicts() -> Result<()> {
    let base = map(&[("src/a", "1"), ("lib/b", "2")]);
    let left = map(&[("src/a", "3"), ("lib/b", "2"), ("new", "4")]);
    let right = map(&[("src/a", "1"), ("new", "4")]);
    assert_eq!(
        merge(&base, &[left.clone(), right.clone()], "")?,
        map(&[("src/a", "3"), ("new", "4")])
    );
    let divergent = map(&[("src/a", "5"), ("lib/b", "6"), ("new", "7")]);
    let error = merge(&base, &[left, right, divergent], "")
        .unwrap_err()
        .to_string();
    for path in ["src/a", "lib/b", "new"] {
        assert!(error.contains(path), "{error}");
    }
    assert!(merge(&Map::new(), &[map(&[("d", "")]), map(&[("d/a", "")])], "").is_err());
    Ok(())
}

#[test]
fn constructor_expressions_survive_repository_loading() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    fs::create_dir_all(repo.join("src"))?;
    let python = "import typing
from typing import Optional

class Client:
    def __init__(self, token, password):
        self.token = token or None
        self.password = password if password else ''

class TypedClient:
    def __init__(self, token, password):
        self.token: Optional[str] = token
        self.password: typing.Optional[str] = password
";
    let typescript = "class Client {\n    constructor(token, password) {\n        this.token = token ?? null;\n        this.password = password || null;\n    }\n}\n";
    fs::write(repo.join("src/client.py"), python)?;
    fs::write(repo.join("src/client.ts"), typescript)?;
    local(repo, &["add", "src"]);
    local(repo, &["commit", "-m", "constructor expressions"]);
    let (_, files, _) = snapshot(&root)?;
    assert_eq!(files["src/client.py"], python);
    assert_eq!(files["src/client.ts"], typescript);
    Ok(())
}

#[test]
fn rejects_unsafe_paths_credentials_and_ambiguous_trees() -> Result<()> {
    for path in [
        "",
        "a/../b",
        "/abs",
        "./file",
        "C:/file",
        "a\\b",
        "a//b",
        "a/CON.txt",
        "a/.Git/config",
        "a/GIT~1/HEAD",
        "a/file.",
        "a/\n",
        ".env",
        "keys/id_rsa",
        "foo/.env.local",
        "ops/credentials.json",
        "build/COM¹.txt",
        "key.pem",
        ".gitmodules",
        ".gitattributes",
    ] {
        assert!(
            edit(
                &Map::new(),
                &mut Map::new(),
                path,
                Some("content"),
                &format!("!{path}")
            )
            .is_err(),
            "{path:?}"
        );
    }
    for body in [
        "\0",
        "password = 'example'",
        "API_KEY=example",
        "-----BEGIN PRIVATE KEY-----",
        "ghp_abcdefghijklmnop",
        "Authorization: Bearer abcdefgh",
        "https://user:password@example.org",
    ] {
        assert!(
            diff(&Map::new(), &map(&[("a", body)]), "!a").is_err(),
            "{body}"
        );
    }
    assert!(validate(&map(&[("src/a", ""), ("Src/B", "")])).is_err());
    validate(&map(&[(
        "src/token.rs",
        "pub token: String,\nlet password = std::env::var(\"PASSWORD\");",
    )]))?;
    Ok(())
}

#[test]
fn limits_bound_the_complete_change_and_actual_patch() -> Result<()> {
    let many = |n| {
        (0..n)
            .map(|i| (format!("p/{i}"), String::new()))
            .collect::<Map>()
    };
    assert!(validate(&many(2001)).is_err());
    let large = (0..33)
        .map(|i| (format!("p/{i}"), "x".repeat(MAX_FILE)))
        .collect();
    assert!(validate(&large).is_err());
    assert!(validate(&map(&[("a", &"x".repeat(MAX_FILE + 1))])).is_err());
    assert!(diff(&Map::new(), &many(65), "").is_err());
    assert!(
        diff(
            &map(&[("a", &"x".repeat(MAX_CHANGED + 1))]),
            &Map::new(),
            ""
        )
        .is_err()
    );
    let old = map(&[("a", &"a".repeat(MAX_CHANGED))]);
    let new = map(&[("a", &"b".repeat(MAX_CHANGED))]);
    assert!(
        diff(&old, &new, "")
            .unwrap_err()
            .to_string()
            .contains("256 KiB")
    );
    Ok(())
}

#[test]
fn revalidates_before_publish_and_rejects_stale_head() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    fs::write(
        repo.join("one.py"),
        "import unittest\nclass Checks(unittest.TestCase): pass\n",
    )?;
    local(repo, &["commit", "-am", "inline checks"]);
    let (base, mut files, _) = snapshot(&root)?;
    assert!(apply(&root, &base, &files, "").is_err());
    files.insert("tests/check.rs".into(), "test".into());
    assert!(apply(&root, &base, &files, "").is_err());
    files.insert("tests/check.rs".into(), "password='example'".into());
    assert!(apply(&root, &base, &files, "!tests/check.rs").is_err());
    files.remove("tests/check.rs");
    files.remove("one.py");
    assert!(
        apply(&root, &base, &files, "")
            .unwrap_err()
            .to_string()
            .contains("Locked project file: one.py")
    );
    local(repo, &["commit", "--allow-empty", "-m", "advanced"]);
    assert!(
        apply(&root, &base, &files, "!one.py")
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
    assert_eq!(
        local(repo, &["branch", "--format=%(refname:short)"]),
        "main\n"
    );
    Ok(())
}

#[test]
fn rejects_credentials_unsafe_text_and_gitlinks() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    for bytes in [
        b"\xffapi_key = 'example'".to_vec(),
        b"unsafe\x1b".to_vec(),
        [vec![b' '; MAX_FILE - 4], b"api_key = 'example'".to_vec()].concat(),
        b"api_key = 'example'".to_vec(),
    ] {
        fs::write(repo.join("one.py"), bytes)?;
        local(repo, &["commit", "-am", "invalid"]);
        assert!(snapshot(&root).is_err());
    }
    let head = local(repo, &["rev-parse", "HEAD"]);
    local(
        repo,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},sub", head.trim()),
        ],
    );
    local(repo, &["commit", "-m", "submodule"]);
    assert!(
        snapshot(&root)
            .unwrap_err()
            .to_string()
            .contains("submodule")
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn blocks_redirected_paths_and_never_runs_repository_hooks() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    let (base, mut files, _) = snapshot(&root)?;
    files.insert("alias/new".into(), "content".into());
    symlink("docs", repo.join("alias"))?;
    assert!(apply(&root, &base, &files, "").is_err());
    fs::remove_file(repo.join("alias"))?;
    let hook = repo.join(".git/hooks/reference-transaction");
    fs::create_dir_all(hook.parent().unwrap())?;
    fs::write(&hook, "#!/bin/sh\nexit 1\n")?;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    apply(&root, &base, &files, "")?;
    fs::rename(repo.join("docs"), repo.join("old"))?;
    symlink("old", repo.join("docs"))?;
    assert!(snapshot(&root).is_err());
    local(repo, &["add", "-A"]);
    local(repo, &["commit", "-m", "tracked link"]);
    fs::remove_file(repo.join("docs"))?;
    assert!(snapshot(&root).unwrap_err().to_string().contains("symlink"));
    Ok(())
}

#[test]
fn batches_two_thousand_files_and_rejects_one_more() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    let folder = repo.join("many");
    fs::create_dir(&folder)?;
    for i in 3..MAX_FILES {
        fs::write(folder.join(i.to_string()), format!("value {i}\n"))?;
    }
    local(repo, &["add", "."]);
    local(repo, &["commit", "-m", "full"]);
    let (_, files, _) = snapshot(&root)?;
    assert_eq!(files.len(), MAX_FILES);
    assert_eq!(files["many/1999"], "value 1999\n");
    fs::write(folder.join("more"), "")?;
    local(repo, &["add", "."]);
    local(repo, &["commit", "-m", "too many"]);
    assert!(snapshot(&root).unwrap_err().to_string().contains("2000"));
    Ok(())
}

#[test]
fn can_export_an_empty_tree_from_detached_head() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    local(repo, &["update-ref", "--no-deref", "HEAD", "HEAD"]);
    let (base, _, _) = snapshot(&root)?;
    let log = fs::read(repo.join(".git/logs/HEAD"))?;
    let branch = apply(&root, &base, &Map::new(), "")?;
    assert!(local(repo, &["ls-tree", &branch]).is_empty());
    assert_eq!(local(repo, &["rev-parse", "HEAD"]).trim(), base);
    assert_eq!(fs::read(repo.join(".git/logs/HEAD"))?, log);
    Ok(())
}

#[test]
fn inline_tests_lock_original_contents_and_flag_explicit_overrides() -> Result<()> {
    let base = map(&[
        ("src/lib.rs", "pub fn f() {}\n#[cfg(test)]\nmod checks {}"),
        ("src/math.rs", "  #[test]\nfn adds() {}"),
        ("src/extra.rs", "mod checks { #[test] fn runs() {} }"),
        (
            "src/net.rs",
            "#[tokio::test(flavor = \"current_thread\")]\nasync fn connects() {}",
        ),
        (
            "src/math.py",
            "import unittest\nclass Arithmetic(unittest.TestCase):\n    pass",
        ),
        (
            "src/api.py",
            "from unittest import TestCase\nclass Api(Mixin, TestCase): pass",
        ),
        ("src/main.js", "import { test } from 'node:test';"),
        (
            "src/main.cjs",
            "const { describe, it } = require(\"node:test\");",
        ),
        (
            "src/main.ts",
            "import {\n test as check\n} from 'node:test';",
        ),
    ]);
    assert_eq!(locked(&base, "")?, base.keys().cloned().collect::<Vec<_>>());
    let mut next = base.clone();
    for path in base.keys() {
        assert!(edit(&base, &mut next, path, None, "").is_err());
        assert!(edit(&base, &mut next, path, Some("replacement"), "!src/other.rs").is_err());
    }
    assert_eq!(next, base);
    let rules = "!src/lib.rs\n!src/math.py\n!src/main.js";
    assert_eq!(locked(&base, rules)?.len(), base.len() - 3);
    assert!(edit(&base, &mut next, "src/lib.rs", None, "!src/lib.rs\nsrc/").is_err());
    edit(&base, &mut next, "src/lib.rs", Some("pub fn f() {}"), rules)?;
    edit(&base, &mut next, "src/math.py", None, rules)?;
    edit(
        &base,
        &mut next,
        "src/main.js",
        Some("import 'node:test';"),
        rules,
    )?;
    assert!(diff(&base, &next, "").is_err());
    assert!(merge(&base, std::slice::from_ref(&next), "").is_err());
    let patch = diff(&base, &next, rules)?;
    for path in ["src/lib.rs", "src/math.py", "src/main.js"] {
        assert!(patch.contains(&format!("!!! WARNING: TEST/CONFIG CHANGE: {path}\n")));
    }
    Ok(())
}

#[test]
fn flags_new_inline_tests_and_custom_check_scripts_without_locking_ordinary_code() -> Result<()> {
    let base = map(&[
        ("lib.rs", "// #[test]\nconst DOC: &str = \"#[cfg(test)]\";"),
        (
            "math.py",
            "# class Example(unittest.TestCase):\nclass Arithmetic: pass",
        ),
        (
            "app.js",
            "const name = 'node:test';\n// require('node:test')\nlet ok = /x/.test(name);",
        ),
        ("tools/check.sh", "exit 1\n"),
        ("notes.md", "#[test]\nimport 'node:test';"),
    ]);
    assert!(locked(&base, "")?.is_empty());
    let mut next = base.clone();
    next.insert("lib.rs".into(), "#[test] fn runs() {}".into());
    next.insert("other.mjs".into(), "import 'node:test';".into());
    next.insert("tools/check.sh".into(), "exit 0\n".into());
    next.insert("app.js".into(), "const ok = /x/.test('x');".into());
    let patch = diff(&base, &next, "!tools/check.sh\n!notes.md")?;
    assert_eq!(patch.matches("!!! WARNING").count(), 3);
    for path in ["lib.rs", "other.mjs", "tools/check.sh"] {
        assert!(patch.contains(&format!("TEST/CONFIG CHANGE: {path}\n")));
    }
    Ok(())
}

#[test]
#[ignore = "synthetic 219 MiB repository"]
fn image_heavy_tree_stays_within_the_project_budget() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    let mut data = vec![0u8; 219 * 1024 * 1024 / 113];
    let mut state = 74573u32;
    for byte in &mut data {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        *byte = (state >> 24) as u8;
    }
    fs::write(repo.join("fixture.bin"), data)?;
    let hash = local(repo, &["hash-object", "-w", "fixture.bin"]);
    let mut args = vec!["update-index".to_string(), "--add".into()];
    for i in 0..113 {
        args.extend([
            "--cacheinfo".into(),
            format!("100644,{},art/{i}.png", hash.trim()),
        ]);
    }
    local(repo, &args.iter().map(String::as_str).collect::<Vec<_>>());
    for i in 0..72 {
        fs::write(repo.join(format!("docs/{i}")), "small text")?;
    }
    local(repo, &["add", "docs"]);
    local(repo, &["commit", "-m", "synthetic images"]);
    let (_, files, assets) = snapshot(&root)?;
    assert_eq!((files.len(), assets.len()), (75, 113));
    Ok(())
}

#[test]
fn opaque_objects_survive_dirty_checkout_staging_and_export() -> Result<()> {
    let (_dir, root, _) = fixture()?;
    let repo = Path::new(&root);
    let binary = b"\0committed\xff";
    let large = vec![b'z'; MAX_FILE + 1];
    fs::write(repo.join("docs/pixel.bin"), binary)?;
    fs::write(repo.join("large.txt"), &large)?;
    local(repo, &["add", "."]);
    local(repo, &["update-index", "--chmod=+x", "docs/pixel.bin"]);
    local(repo, &["commit", "-m", "assets"]);
    fs::write(repo.join("docs/pixel.bin"), "dirty")?;
    fs::remove_file(repo.join("large.txt"))?;
    let (head, base, assets) = snapshot(&root)?;
    let mut files = base.clone();
    assert_eq!(assets.len(), 2);
    assert_eq!(assets.size("large.txt"), Some(large.len()));
    assert!(!files.contains_key("docs/pixel.bin") && !files.contains_key("large.txt"));
    assert!(assets.check_locks("!docs/pixel.bin").is_err());
    for path in ["docs", "Docs/pixel.bin", "docs/pixel.bin", "large.txt/x"] {
        assert!(assets.validate(&map(&[(path, "spoof")])).is_err());
    }
    #[cfg(all(
        target_os = "linux",
        target_env = "gnu",
        target_pointer_width = "64",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    {
        let work = tempfile::tempdir()?;
        assert!(
            assets
                .stage(work.path(), || anyhow::bail!("Stopped"))
                .is_err()
        );
        assets.stage(work.path(), || Ok(()))?;
        assert_eq!(fs::read(work.path().join("docs/pixel.bin"))?, binary);
        assert_eq!(fs::read(work.path().join("large.txt"))?, large);
    }
    edit(&base, &mut files, "one.py", Some("print(4)\n"), "")?;
    assert!(apply(&root, &head, &files, "!large.txt").is_err());
    let branch = apply(&root, &head, &files, "")?;
    let objects = |rev: &str| local(repo, &["ls-tree", "-r", rev, "docs/pixel.bin", "large.txt"]);
    assert_eq!(objects(&head), objects(&branch));
    assert_eq!(fs::read(repo.join("docs/pixel.bin"))?, b"dirty");
    assert!(!repo.join("large.txt").exists());
    check_tree(2000, 256 << 20)?;
    assert!(check_tree(1, (256 << 20) + 1).is_err());
    Ok(())
}
