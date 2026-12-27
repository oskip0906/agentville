use super::*;

#[test]
fn image_names_cannot_supply_options_hosts_or_credentials() {
    for name in [
        "--privileged",
        "tcp://example",
        "a b",
        "../dir",
        "x\ny",
        "a@b",
        "ghp_abcdefghijk",
    ] {
        assert!(validate_image(name).is_err(), "{name}");
    }
    validate_image("local/checks:python-3.13").unwrap();
    assert!(!valid_id("sha256:abc"));
}

#[test]
fn transport_preserves_committed_binary_modes_and_exact_proposals() -> Result<()> {
    use crate::coding_repo::{
        project,
        tests::{fixture, local},
    };
    let (dir, root, _) = fixture()?;
    let path = dir.path().join("docs/a b.bin");
    std::fs::write(&path, [0, 255, 10, 32])?;
    local(dir.path(), &["add", "docs/a b.bin"]);
    local(dir.path(), &["commit", "-m", "asset"]);
    let (_, mut files, assets) = project::snapshot(&root)?;
    std::fs::write(&path, b"uncommitted data")?;
    files.insert("one.py".into(), "print(3)\r\n".into());
    let mut data = Vec::new();
    assets.write_snapshot(&files, &mut data, || Ok(()))?;
    let mut input = data.as_slice();
    for (name, body) in &files {
        let expected = format!("{}\n{body}", json!([name, body.len(), name == "one.py"]));
        input = input.strip_prefix(expected.as_bytes()).unwrap();
    }
    assert_eq!(input, b"[\"docs/a b.bin\",4,false]\n\x00\xff\n []\n");
    files.insert("../outside".into(), "invalid".into());
    assert!(
        assets
            .write_snapshot(&files, &mut Vec::new(), || Ok(()))
            .is_err()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) use stub_cli::stub;
#[cfg(target_os = "linux")]
pub(crate) use stub_cli::with_stub;

#[cfg(target_os = "linux")]
mod stub_cli {
    use super::*;
    use std::{cell::RefCell, fs, os::unix::fs::PermissionsExt, thread};

    #[test]
    fn supervisor_allows_only_inactive_unrouted_extra_interfaces() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let status =
            crate::desktop_cli::isolated(std::path::Path::new("/usr/bin/python3"), dir.path())
                .args([
                    "-I",
                    "-S",
                    "-B",
                    "-c",
                    concat!(
                        include_str!("network.py"),
                        "\n",
                        include_str!("network_test.py")
                    ),
                ])
                .status()?;
        assert!(status.success());
        Ok(())
    }

    thread_local! {
        static EXE: RefCell<Option<PathBuf>> = const {RefCell::new(None)};
    }

    pub(in crate::project_runner::docker) fn stub() -> Option<Result<Client>> {
        EXE.with_borrow(|path| {
            path.as_ref().map(|path| {
                Ok(Client {
                    exe: path.clone(),
                    host: "unix:///var/run/docker.sock".into(),
                    config: tempfile::tempdir()?,
                })
            })
        })
    }

    pub(crate) fn with_stub(f: impl FnOnce() -> Result<()>) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fake docker");
        fs::write(&path, include_str!("stub.py"))?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        EXE.set(Some(path));
        let result = f();
        EXE.set(None);
        result
    }

    #[test]
    fn lifecycle_checks_exit_bounds_cleanup_stop_and_timeout() -> Result<()> {
        with_stub(|| {
            let cli = stub().unwrap()?;
            let dir = cli.config.path();
            let id = format!("sha256:{}", "a".repeat(64));
            let mode = dir.join("mode");
            let cancel = AtomicBool::new(false);
            let run = |scenario: &str, seconds| {
                fs::write(&mode, scenario)?;
                let _ = fs::remove_file(dir.join("removed"));
                let budget = Budget {
                    cancel: &cancel,
                    deadline: Instant::now() + Duration::from_secs(seconds),
                };
                let result = container(
                    &cli,
                    &id,
                    Some(tempfile::tempfile()?),
                    &["test".into()],
                    &budget,
                );
                assert!(dir.join("removed").exists(), "{scenario}");
                result
            };
            assert_eq!(run("fail", 5)?, (7, "diagnostic".into()));
            fs::remove_file(dir.join("snapshot"))?;
            assert_eq!(run("network-rejected", 5).unwrap_err().to_string(), NETWORK);
            assert!(!dir.join("snapshot").exists());
            for scenario in ["bridge", "bad-mode", "missing-mode", "inspect-error"] {
                assert_eq!(run(scenario, 5).unwrap_err().to_string(), NETWORK);
                assert!(!dir.join("started").exists(), "{scenario}");
            }
            for scenario in [
                "oom",
                "disconnect",
                "wrong-exit",
                "no-ack",
                "cleanup",
                "create-error",
            ] {
                assert!(run(scenario, 5).is_err(), "{scenario}");
            }
            assert!(
                run("flood", 5)
                    .unwrap_err()
                    .to_string()
                    .contains("output limit")
            );
            assert!(
                run("hang", 1)
                    .unwrap_err()
                    .to_string()
                    .contains("timed out")
            );
            thread::scope(|scope| {
                scope.spawn(|| {
                    thread::sleep(Duration::from_millis(250));
                    cancel.store(true, Ordering::Release);
                });
                assert!(
                    run("hang", 5)
                        .unwrap_err()
                        .to_string()
                        .contains("cancelled")
                );
            });
            Ok(())
        })
    }

    #[test]
    fn docker_29_accepts_empty_config_but_rejects_declared_volumes() -> Result<()> {
        with_stub(|| {
            let id = probe("agentville:local", None, "python3 check.py")?;
            assert!(valid_id(&id));
            let error = probe("test:volume", None, "python3 check.py").unwrap_err();
            assert_eq!(error.to_string(), IMAGE);
            Ok(())
        })
    }

    #[test]
    fn probe_rejects_retagging_and_missing_tools() -> Result<()> {
        with_stub(|| {
            let id = probe("test:v1", None, "python3 check.py")?;
            assert!(valid_id(&id));
            assert!(probe("test:v1", Some("stale"), "python3 check.py").is_err());
            assert!(
                probe("test:v1", None, "python3 a\nabsent")
                    .unwrap_err()
                    .to_string()
                    .contains("check 2")
            );
            Ok(())
        })
    }
}

// Opt-in proof for a preinstalled image. No provider turns, pulls or host mounts.
#[test]
#[ignore = "requires an approved local Docker Linux engine and Python image"]
fn local_container() -> Result<()> {
    let image = env::var("AGENTVILLE_TEST_IMAGE").unwrap_or_else(|_| "python:3.13-slim".into());
    let id = probe(&image, None, "python3 check.py")?;
    let files = Map::from([(
        "check.py".into(),
        concat!(
            include_str!("network.py"),
            r#"
import os, sys
assert os.getuid() == 65534 and os.getcwd() == '/work'
assert not os.access('check.py', os.W_OK) and not os.access('.', os.W_OK)
assert not os.path.exists('/var/run/docker.sock') and not os.path.exists('.git')
assert isolated_network('/sys/class/net', '/proc/net')
assert not os.path.exists('/tmp/ran')
open('/tmp/ran', 'w').close()
print('real check')
sys.exit(int(sys.argv[1]))
"#
        )
        .into(),
    )]);
    for exit in [7, 0] {
        let command = format!("python3 check.py {exit}");
        assert_eq!(
            run(
                &files,
                &Assets::default(),
                &command,
                &id,
                &AtomicBool::new(false)
            )?,
            (exit, "real check\n".into())
        );
    }
    Ok(())
}
