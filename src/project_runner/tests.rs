use super::*;
fn check(project: &[(&str, &str)], cmd: &str, deps: &str) -> Result<(i32, String)> {
    let files = project
        .iter()
        .map(|(p, text)| (p.to_string(), text.to_string()))
        .collect();
    run(&files, cmd, deps, &AtomicBool::new(false))
}

#[test]
#[ignore = "needs Bubblewrap, systemd user scope, stable Rust, Node and Python"]
fn languages() {
    available().unwrap();
    for (cmd, marker, project) in [
        (
            "cargo test",
            "test demo ... ok",
            vec![
                (
                    "Cargo.toml",
                    "[package]\nname='sample'\nversion='1.0.0'\nedition='2021'\n",
                ),
                ("src/lib.rs", "#[test] fn demo() { assert_eq!(1+1,2); }"),
            ],
        ),
        (
            "npm test",
            "node-ok",
            vec![
                ("package.json", r#"{"scripts":{"test":"node run.js"}}"#),
                ("run.js", "console.log('node-ok')"),
            ],
        ),
        (
            "python3 -m unittest discover",
            "Ran 1 test",
            vec![(
                "test_math.py",
                "import unittest\nclass Demo(unittest.TestCase):\n def test_math(self): self.assertEqual(1+1,2)",
            )],
        ),
    ] {
        let (code, text) = check(&project, cmd, "").unwrap();
        assert_eq!(code, 0, "{cmd}: {text}");
        assert!(text.contains(marker), "{text}");
    }
}

#[test]
fn arguments_and_limits() {
    assert_eq!(
        parse("test 'a b' \"\" a\\ b\n cargo test").unwrap(),
        vec![vec!["test", "a b", "", "a b"], vec!["cargo", "test"]]
    );
    for bad in [
        "",
        "''",
        "echo a; rm",
        "echo a | tail",
        "test 'a",
        "a\0b",
        "a\\",
        "test && test",
    ] {
        assert!(validate(bad).is_err(), "{bad}");
    }
    for bad in [
        "/abs",
        "../file",
        "a/../file",
        "a//b",
        "./file",
        "a\\file",
        "a\0file",
    ] {
        assert!(!relative(bad));
    }
    assert!(check(&[("x", &"a".repeat(256 * 1024 + 1))], "test", "").is_err());
    let files = (0..2001).map(|i| (i.to_string(), String::new())).collect();
    assert!(run(&files, "test", "", &AtomicBool::new(false)).is_err());
    assert!(
        run(&Map::new(), "test", "", &AtomicBool::new(true))
            .unwrap_err()
            .to_string()
            .contains("cancelled")
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rejects_unsafe_dependencies() {
    use std::{fs, os::unix::fs::symlink};
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let deps = temp.path().join("packages");
    fs::create_dir(&deps).unwrap();
    let reject = |source: &Path, dest: &str| {
        let error = check(&[], "true", &format!("{} => {dest}", source.display())).unwrap_err();
        assert!(error.to_string().contains("Dependency"), "{error}");
        assert!(!error.to_string().contains(&*source.to_string_lossy()));
    };
    use std::path::Path;
    for dest in ["../x", "/tmp", "a/./b", ".git", "@other"] {
        reject(&deps, dest);
    }
    for name in [
        ".env",
        ".ssh",
        "id_rsa",
        "credentials.toml",
        "private.pem",
        "secret.txt",
    ] {
        fs::write(deps.join(name), "x").unwrap();
        reject(&deps, "vendor");
        fs::remove_file(deps.join(name)).unwrap();
    }
    let file = deps.join("main.js");
    fs::write(&file, "api_key=synthetic-example").unwrap();
    reject(&deps, "vendor");
    fs::remove_file(&file).unwrap();
    for target in ["/etc", "../escape", "a/../../x"] {
        symlink(target, &file).unwrap();
        reject(&deps, "vendor");
        fs::remove_file(&file).unwrap();
    }
    symlink(&deps, temp.path().join("alias")).unwrap();
    reject(&temp.path().join("alias"), "vendor");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires real Linux project isolation and installed tools"]
fn installed_dependencies() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let root = dir.path();
    let python = fs::canonicalize("/usr/bin/python3").unwrap();
    let packages = root
        .join("env/lib")
        .join(python.file_name().unwrap())
        .join("site-packages");
    let modules = root.join("modules");
    let tools = root.join("tools");
    for path in [
        &packages,
        &modules.join("sample"),
        &modules.join(".bin"),
        &tools.join("bin"),
    ] {
        fs::create_dir_all(path).unwrap();
    }
    fs::write(modules.join("sample/index.js"), "module.exports=42").unwrap();
    symlink("../sample/index.js", modules.join(".bin/example")).unwrap();
    fs::write(packages.join("demo.py"), "answer = 42").unwrap();
    let tool = tools.join("bin/check-demo");
    fs::write(&tool, "#!/bin/sh\necho tools-ok\n").unwrap();
    fs::set_permissions(tool, fs::Permissions::from_mode(0o755)).unwrap();
    let deps = format!(
        "{} => node_modules\n{} => @tools\n{} => .venv",
        modules.display(),
        tools.display(),
        root.join("env").display()
    );
    let (code, out) = check(
        &[],
        r#"node -e "console.log(require('sample'))"
python3 -c "import demo; print(demo.answer)"
check-demo"#,
        &deps,
    )
    .unwrap();
    assert_eq!(code, 0, "{out}");
    assert_eq!(out, "42\n42\ntools-ok\n");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires isolation and an installed crates.io cache of anyhow"]
fn offline_registry() {
    use std::fs;
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let registry = dir.path().join("registry");
    let source = std::env::home_dir().unwrap().join(".cargo/registry");
    let index = "index/index.crates.io-1949cf8c6b5b557f";
    let cache = "cache/index.crates.io-1949cf8c6b5b557f";
    let metadata = format!("{index}/.cache/an/yh/anyhow");
    fs::create_dir_all(registry.join(&metadata).parent().unwrap()).unwrap();
    fs::create_dir_all(registry.join(cache)).unwrap();
    fs::copy(source.join(&metadata), registry.join(&metadata)).unwrap();
    fs::write(
        registry.join(index).join("config.json"),
        r#"{"dl":"https://static.crates.io/crates"}"#,
    )
    .unwrap();
    for entry in fs::read_dir(source.join(cache)).unwrap().flatten() {
        if entry.file_name().to_string_lossy().starts_with("anyhow-1.") {
            fs::copy(entry.path(), registry.join(cache).join(entry.file_name())).unwrap();
        }
    }
    fs::write(dir.path().join("credentials.toml"), "do not mount").unwrap();
    fs::write(dir.path().join("config.toml"), "do not mount").unwrap();
    let cmd = r#"python3 -c "import os; assert not {'credentials.toml','config.toml'} & set(os.listdir(os.environ['CARGO_HOME']))"
cargo test"#;
    let (code,out)=check(&[
        ("Cargo.toml","[package]\nname='consumer'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nanyhow='1'"),
        ("src/lib.rs","#[test] fn works() -> anyhow::Result<()> { Ok(()) }")],
        cmd,&format!("{} => @cargo",dir.path().display())).unwrap();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("test works ... ok"), "{out}");
}

#[test]
#[ignore = "requires real Linux project isolation"]
fn isolation_and_status() {
    let code = r#"import os, socket, sys, ctypes
assert os.getcwd() == '/work'
assert os.environ['HOME'] == '/tmp/home'
assert not any(os.path.exists(p) for p in ['/home','/etc/passwd','/proc','/sys','/run','/var','/root','/usr/local'])
for dest in ('input','new','/etc/other','/usr/bin/new'):
    try: open(dest,'w')
    except OSError: pass
    else: raise AssertionError(dest)
for fd in range(3,1024):
    try: os.fstat(fd)
    except OSError: pass
    else: assert not os.get_inheritable(fd) and os.fstat(fd).st_dev == os.stat('/tmp').st_dev
for family in (socket.AF_INET, socket.AF_INET6, socket.AF_UNIX):
    try: socket.socket(family)
    except OSError: pass
    else: raise AssertionError(family)
libc=ctypes.CDLL(None)
assert libc.prctl(39,0,0,0,0)==1 and libc.prctl(21,0,0,0,0)==2
assert libc.unshare(0x10000000)==-1
open('/tmp/marker','w').write('ok')
os.write(1,b'out')
os.write(2,b'err')
"#;
    let files = [("input", "test"), ("check.py", code)];
    let commands = "python3 check.py\npython3 -c \"assert open('/tmp/marker').read() == 'ok'; exit(23)\"\nmissing";
    assert_eq!(check(&files, commands, "").unwrap(), (23, "outerr".into()));
    assert_eq!(
        check(
            &[],
            "python3 -c \"import os; assert not os.path.exists('/tmp/marker')\"",
            ""
        )
        .unwrap()
        .0,
        0
    );
    assert!(
        check(&[], "python3 -V\nmissing-tool", "")
            .unwrap_err()
            .to_string()
            .contains("command 2")
    );
    assert!(
        check(&[], "python3 -c \"print('x'*300000)\"", "")
            .unwrap_err()
            .to_string()
            .contains("output limit")
    );
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "requires isolation, optionally set CHECK_PYTEST_VENV for real pytest"]
fn installed_pytest() {
    use std::fs;
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let (env, marker) = if let Ok(env) = std::env::var("CHECK_PYTEST_VENV") {
        (env, "1 passed")
    } else {
        // Check both entry points without requiring a host pytest install.
        let python = fs::canonicalize("/usr/bin/python3").unwrap();
        let package = dir
            .path()
            .join("lib")
            .join(python.file_name().unwrap())
            .join("site-packages/pytest");
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join("__init__.py"),
            r#"import runpy, sys
def console_main():
    assert sys.argv[1:] == ['-q']
    runpy.run_path('test_demo.py')['test_demo']()
    print('fixture entry point')
"#,
        )
        .unwrap();
        fs::write(
            package.join("__main__.py"),
            "from pytest import console_main\nconsole_main()\n",
        )
        .unwrap();
        (dir.path().display().to_string(), "fixture entry point")
    };
    let (code, out) = check(
        &[("test_demo.py", "def test_demo(): assert 2 + 2 == 4\n")],
        "pytest -q\npython3 -m pytest -q",
        &format!("{env} => .venv"),
    )
    .unwrap();
    assert_eq!(code, 0, "{out}");
    assert_eq!(out.matches(marker).count(), 2, "{out}");
    assert!(!out.contains(&env));
}

#[test]
#[ignore = "requires real Linux project isolation"]
fn nested_scripts() {
    let (code, out) = check(
        &[
            (
                "scripts/grade.sh",
                "#!/bin/sh\nset -e\ntest ! -w \"$0\"\n./scripts/inner/result.py\n",
            ),
            (
                "scripts/inner/result.py",
                "#!/usr/bin/env python3\nprint('nested-ok')\n",
            ),
        ],
        "./scripts/grade.sh",
        "",
    )
    .unwrap();
    assert_eq!((code, out), (0, "nested-ok\n".to_string()));
}
