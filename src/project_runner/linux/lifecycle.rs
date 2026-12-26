use super::*;
use std::{io::BufRead, thread};

const MODE: &str = "AV_PROJECT_RUNNER_TEST_MODE";
const COMMAND: &str =
    r#"python3 -c "import subprocess; subprocess.run(['sleep','30'], start_new_session=True)""#;

// Run the actual launcher in a disposable app process so the test can kill
// the app too. The outer test owns the temporary directory across crashes.
fn app(mode: &str) {
    let mut child = launch(
        &std::env::current_dir().unwrap(),
        &parse(COMMAND).unwrap(),
        &dependencies::Mounts::default(),
    )
    .unwrap()
    .spawn()
    .unwrap();
    println!("launcher={}", child.id());
    io::stdout().flush().unwrap();
    if mode == "startup" {
        let mut ready = [0];
        child
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut ready)
            .unwrap();
        assert_eq!(ready, *b"R");
        println!("ready");
        io::stdout().flush().unwrap();
        thread::sleep(Duration::from_secs(10));
        panic!("app should be dead");
    }
    let cancel = AtomicBool::new(false);
    thread::scope(|scope| {
        if mode == "cancel" {
            scope.spawn(|| {
                io::stdin().read_exact(&mut [0]).unwrap();
                cancel.store(true, Ordering::Release);
            });
        }
        let budget = Budget {
            cancel: &cancel,
            deadline: Instant::now() + Duration::from_secs(if mode == "timeout" { 2 } else { 8 }),
        };
        let err = supervise(&mut child, &budget, &parse(COMMAND).unwrap()).unwrap_err();
        assert!(
            err.to_string().contains(if mode == "cancel" {
                "cancelled"
            } else {
                "timed out"
            }),
            "{err}"
        );
    });
}

fn descendants(pid: u32) -> Vec<u32> {
    let mut pids = vec![pid];
    if let Ok(children) = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")) {
        for id in children.split_whitespace() {
            pids.extend(descendants(id.parse().unwrap()));
        }
    }
    pids
}

#[test]
#[ignore = "requires real Linux project isolation"]
fn teardown() {
    if let Ok(mode) = std::env::var(MODE) {
        return app(&mode);
    }
    for mode in ["startup", "running", "cancel", "timeout"] {
        let root = tempfile::tempdir_in("/tmp").unwrap();
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "project_runner::linux::lifecycle::teardown",
                "--ignored",
                "--nocapture",
            ])
            .current_dir(root.path())
            .env(MODE, mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = io::BufReader::new(process.stdout.take().unwrap())
            .lines()
            .map(Result::unwrap);
        let pid = lines
            .find_map(|line| line.strip_prefix("launcher=")?.parse().ok())
            .unwrap();
        if mode == "startup" {
            assert!(lines.any(|line| line == "ready"));
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let tree = loop {
            let tree = descendants(pid);
            if mode == "startup"
                || tree.iter().any(|p| {
                    fs::read_to_string(format!("/proc/{p}/comm")).is_ok_and(|s| s.trim() == "sleep")
                })
            {
                break tree;
            }
            assert!(
                Instant::now() < deadline && process.try_wait().unwrap().is_none(),
                "did not start {mode}"
            );
            thread::sleep(Duration::from_millis(5));
        };
        assert!(tree.len() >= 3);
        if mode == "cancel" {
            process.stdin.take().unwrap().write_all(b"x").unwrap();
        }
        if matches!(mode, "startup" | "running") {
            process.kill().unwrap();
        }
        assert_eq!(
            process.wait().unwrap().success(),
            matches!(mode, "cancel" | "timeout")
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        for pid in tree {
            while fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.contains(") Z "))
            {
                assert!(Instant::now() < deadline, "survivor in {mode}: {pid}");
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}
