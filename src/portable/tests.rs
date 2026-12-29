use super::*;
use std::fs;
use tempfile::TempDir;

fn fixture() -> Result<(TempDir, PathBuf)> {
    let temp = tempfile::tempdir()?;
    // macOS may put the system temp folder beneath a symlink.
    #[cfg(unix)]
    let root = temp.path().canonicalize()?;
    #[cfg(windows)]
    let root = temp.path().to_owned();
    Ok((temp, root))
}

fn edit(name: &str, text: &str) -> String {
    json!({"files":[{"path":name,"content":text}]}).to_string()
}

#[test]
fn explicit_selection_review_and_repeatable_fresh_exports() -> Result<()> {
    fn api<T: Clone + Send + Sync + fmt::Debug>() {}
    api::<Workspace>();
    api::<Proposal>();
    let (_temp, root) = fixture()?;
    let dir = root.join("local-only");
    fs::create_dir(&dir)?;
    let a = dir.join("app.rs");
    let b = root.join("data.json");
    let c = dir.join("config.toml");
    fs::write(&a, "fn main() {}\r\n")?;
    fs::write(&b, "{}")?;
    fs::write(&c, "x = 3\n")?;
    fs::write(dir.join("ignored.txt"), "never share")?;
    let workspace = load(&[c.clone(), b.clone(), a.clone()])?;
    assert_eq!(
        serde_json::from_str::<Value>(&workspace.context())?,
        json!({"files":[
            {"path":"app.rs","content":"fn main() {}\r\n"},
            {"path":"config.toml","content":"x = 3\n"},
            {"path":"data.json","content":"{}"}
        ]})
    );
    let revised = "fn main() { println!(\"x: y\"); }\n";
    let proposal = workspace.propose(
        &json!({"files":[
            {"content":"{\"x\":2}\n","path":"data.json"},
            {"path":"app.rs","content":revised}
        ]})
        .to_string(),
    )?;
    assert_eq!(format!("{workspace:?}"), "Workspace([redacted])");
    assert_eq!(format!("{proposal:?}"), "Proposal([redacted])");
    assert_eq!(
        proposal.diff(),
        format!(
            "--- a/app.rs\n+++ b/app.rs\n@@ -1,1 +1,1 @@\n-fn main() {{}}\r\n+{revised}--- a/data.json\n+++ b/data.json\n@@ -1,1 +1,1 @@\n-{{}}\n\\ No newline at end of file\n+{{\"x\":2}}\n"
        )
    );
    let report = proposal.check()?;
    for expected in [
        "JSON syntax passed",
        "TOML syntax passed",
        "syntax unchecked",
        "No code",
    ] {
        assert!(report.contains(expected));
    }
    assert_eq!(report, proposal.clone().check()?);
    let first = proposal.export(&root)?;
    assert_eq!(first.parent(), Some(root.as_path()));
    assert_eq!(fs::read_dir(&first)?.count(), 3);
    assert_eq!(fs::read_to_string(first.join("app.rs"))?, revised);
    assert_eq!(fs::read_to_string(first.join("data.json"))?, "{\"x\":2}\n");
    assert_eq!(fs::read(first.join("config.toml"))?, fs::read(c)?);
    fs::write(first.join("app.rs"), "keep")?;
    let second = proposal.export(&root)?;
    assert_ne!(first, second);
    assert_eq!(fs::read_to_string(first.join("app.rs"))?, "keep");
    assert_eq!(fs::read_to_string(a)?, "fn main() {}\r\n");
    assert_eq!(fs::read_to_string(b)?, "{}");
    Ok(())
}

#[test]
fn rejects_unsafe_names_types_and_aliases() -> Result<()> {
    let (_temp, root) = fixture()?;
    let a = root.join("a.rs");
    fs::write(&a, "ok")?;
    assert!(load(&[]).is_err());
    for name in [
        "a.exe",
        ".env",
        ".env.json",
        "credentials.json",
        "api-key.txt",
        "service-account.json",
        "private_key.py",
        "COM1.txt",
        "con.rs",
        "-bad.rs",
        "a..rs ",
        "spoof\u{202e}.rs",
        "f:evil.rs",
        #[cfg(unix)]
        "a\\b.rs",
        "a b.rs",
    ] {
        assert!(files::basename(&root.join(name)).is_err(), "{name}");
    }
    for dir in [
        "credentials",
        ".credentials",
        ".ClAuDe",
        ".gemini",
        ".npm",
        ".password-store",
    ] {
        assert!(files::basename(&root.join(dir).join("subdir").join("settings.json")).is_err());
    }
    let dir = root.join("folder.rs");
    fs::create_dir(&dir)?;
    fs::write(dir.join("A.rs"), "other")?;
    for path in [
        dir.clone(),
        dir.join("../a.rs"),
        a.join("."),
        PathBuf::from("a.rs"),
        root.join("missing.rs"),
    ] {
        assert!(load(&[path]).is_err());
    }
    assert!(load(&[a.clone(), dir.join("A.rs")]).is_err());
    assert!(load(&[a.clone(), a.clone()]).is_err());
    fs::hard_link(&a, root.join("alias.rs"))?;
    assert!(load(&[a]).is_err());
    Ok(())
}

#[test]
fn symmetric_content_policy_and_bounded_input() -> Result<()> {
    let (_temp, root) = fixture()?;
    let file = root.join("a.py");
    fs::write(&file, "ok")?;
    let workspace = load(std::slice::from_ref(&file))?;
    for bad in [
        "a\0b",
        "a\rb",
        "\u{1b}hidden",
        "\u{2066}mask",
        "x\u{e0073}\u{e007f}",
        "x\u{00ad}",
        "x\u{180e}",
        "x\u{3164}",
        "x\u{fff9}",
        "x\u{034f}",
        "x\u{e0100}",
        "os.environ[API_TOKEN] = 'synthetic'",
        r#"os.environ["API_TOKEN"] = "synthetic""#,
        r#"os.environ[ 'SERVICE_API_KEY' ]=r"synthetic""#,
        "https://hooks.slack.com/services/T000/B000/synthetic",
        "api_key = 'synthetic'",
        "password=synthetic",
        r#"const API_KEY: &str = "synthetic";"#,
        "accessToken: string = 'synthetic'",
        "https://user:synthetic@example.invalid/",
        "-----BEGIN PRIVATE KEY-----",
        "Bearer synthetic",
        &"x".repeat(MAX_FILE + 1),
    ] {
        fs::write(&file, bad)?;
        let load_error = load(std::slice::from_ref(&file)).unwrap_err();
        let edit_error = workspace.propose(&edit("a.py", bad)).unwrap_err();
        assert!(!format!("{load_error:?} {edit_error:?}").contains("synthetic"));
    }
    files::validate_text("os.environ['API_TOKEN'] = load_token()")?;
    files::validate_text("hello 世界")?;
    fs::write(&file, [0xff, 0xfe])?;
    assert!(load(&[file]).is_err());
    let mut paths = Vec::new();
    for n in 0..=MAX_FILES {
        let path = root.join(format!("a{n}.rs"));
        fs::write(&path, "")?;
        paths.push(path);
    }
    assert!(load(&paths).is_err());
    let text = "x".repeat(MAX_FILE);
    for path in &paths[..3] {
        fs::write(path, &text)?;
    }
    let full = load(&paths[..MAX_FILES])?;
    assert!(full.propose(&edit("a3.rs", "x")).is_err());
    fs::write(&paths[3], "x")?;
    assert!(load(&paths[..4]).is_err());
    assert!(workspace.propose(&" ".repeat(512 * 1024 + 1)).is_err());
    Ok(())
}

#[test]
fn reply_must_be_unambiguous_and_only_edit_exact_selections() -> Result<()> {
    let (_temp, root) = fixture()?;
    let file = root.join("a.rs");
    let other = root.join("b.rs");
    fs::write(&file, "same")?;
    fs::write(&other, "")?;
    let w = load(&[file, other])?;
    for input in [
        "bad",
        "[]",
        "{}",
        r#"{"files":[]}"#,
        r#"{"files":[{}]}"#,
        r#"{"files":[{"path":"a.rs","content":1}]}"#,
        r#"{"files":[{"path":"a.rs","content":"x","run":true}]}"#,
        r#"{"files":[{"path":"a.rs","content":"x"}],"script":"run"}"#,
        r#"{"files":[{"path":"a.rs","content":"x"},{"path":"a.rs","content":"y"}]}"#,
        r#"{"files":[{"path":"b.rs","p\u0061th":"a.rs","content":"x"}]}"#,
        r#"{"files":[],"files":[{"path":"a.rs","content":"x"}]}"#,
        &edit("a.rs", "same"),
        &format!("{}`", edit("a.rs", "x")),
    ] {
        assert!(w.propose(input).is_err(), "{input}");
    }
    for name in [
        "../a.rs",
        "./a.rs",
        "other/a.rs",
        "a.rs:alt",
        "A.rs",
        "a.rs\0",
        "/a.rs",
        "C:\\a.rs",
        "new.rs",
        "a.rs/..",
    ] {
        assert!(w.propose(&edit(name, "x")).is_err());
    }
    Ok(())
}

#[test]
fn invalid_checks_block_export_without_running_sources() -> Result<()> {
    let (_temp, root) = fixture()?;
    let marker = root.join("would-run");
    let mut files = Vec::new();
    for (name, text) in [("a.json", "{}"), ("a.toml", "x = 1"), ("a.py", "pass")] {
        let file = root.join(name);
        fs::write(&file, text)?;
        files.push(file);
    }
    let w = load(&files)?;
    for (name, bad) in [("a.json", "{"), ("a.toml", "x ="), ("a.py", "<<<<<<< HEAD")] {
        let p = w.propose(&edit(name, bad))?;
        assert!(p.check().is_err());
        assert!(p.export(&root).is_err());
    }
    assert_eq!(fs::read_dir(&root)?.count(), 3);
    let body = format!("open({marker:?}, 'w').close()");
    let p = w.propose(&edit("a.py", &body))?;
    p.check()?;
    p.export(&root)?;
    assert!(!marker.exists());
    Ok(())
}

#[test]
fn stale_unchanged_or_edited_sources_block_export() -> Result<()> {
    let (_temp, root) = fixture()?;
    let a = root.join("a.rs");
    let b = root.join("b.rs");
    fs::write(&a, "one")?;
    fs::write(&b, "two")?;
    let proposal = || load(&[a.clone(), b.clone()])?.propose(&edit("a.rs", "new"));
    let p = proposal()?;
    p.check()?;
    fs::write(&b, "TWO")?;
    assert!(p.check().is_err());
    assert!(p.export(&root).is_err());
    let p = proposal()?;
    fs::rename(&a, root.join("old.rs"))?;
    fs::write(&a, "one")?;
    assert!(p.export(&root).is_err());
    let p = proposal()?;
    fs::remove_file(&a)?;
    assert!(p.export(&root).is_err());
    assert_eq!(fs::read_dir(&root)?.count(), 2);
    Ok(())
}

#[test]
fn late_failure_cleans_only_new_files() -> Result<()> {
    let (_temp, root) = fixture()?;
    fs::write(root.join("file.rs"), "existing")?;
    let files = BTreeMap::from([("file.rs".into(), "new".into())]);
    assert!(files::export(&root, &files, || anyhow::bail!(STALE)).is_err());
    assert_eq!(fs::read_dir(&root)?.count(), 1);
    assert_eq!(fs::read_to_string(root.join("file.rs"))?, "existing");
    Ok(())
}

#[cfg(unix)]
#[test]
fn refuses_symlink_components_swaps_and_special_files() -> Result<()> {
    use std::os::unix::{fs::symlink, net::UnixListener};
    let (_temp, root) = fixture()?;
    let dir = root.join("src");
    let link = root.join("alias");
    let path = dir.join("a.rs");
    fs::create_dir(&dir)?;
    fs::write(&path, "old")?;
    symlink(&dir, &link)?;
    symlink(&path, root.join("other.rs"))?;
    assert!(load(&[root.join("other.rs")]).is_err());
    assert!(load(&[link.join("a.rs")]).is_err());
    let _socket = UnixListener::bind(root.join("socket.rs"))?;
    assert!(load(&[root.join("socket.rs")]).is_err());
    let p = load(std::slice::from_ref(&path))?.propose(&edit("a.rs", "new"))?;
    assert!(p.export(&link).is_err());
    assert!(p.export(&link.join("..")).is_err());
    fs::rename(&path, dir.join("moved.rs"))?;
    symlink(dir.join("moved.rs"), path)?;
    assert!(p.export(&root).is_err());
    assert_eq!(fs::read_dir(&dir)?.count(), 2);
    Ok(())
}

#[test]
fn hunks_handle_empty_files_and_context_boundaries() {
    for (old, new, expected) in [
        ("", "x\n", "@@ -0,0 +1,1 @@\n+x\n"),
        ("x\n", "", "@@ -1,1 +0,0 @@\n-x\n"),
        (
            "x",
            "x\n",
            "@@ -1,1 +1,1 @@\n-x\n\\ No newline at end of file\n+x\n",
        ),
        (
            "0\n1\n2\n3\n4\n5\n6\n7\n",
            "0\n1\n2\n3\nX\n4\n5\n6\n7\n",
            "@@ -2,6 +2,7 @@\n 1\n 2\n 3\n+X\n 4\n 5\n 6\n",
        ),
    ] {
        let mut diff = String::new();
        review::append(&mut diff, "a.rs", old, new);
        assert_eq!(diff, format!("--- a/a.rs\n+++ b/a.rs\n{expected}"));
    }
}
