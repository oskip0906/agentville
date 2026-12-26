//! Inject signed-in answers. Only local checks run, against synthetic Git blobs.
use super::*;
use crate::runtime::signed_in::MODEL;
use std::{fs, process::Command};

const CHECKS: &str = "python3 double.py 5 => 10\npython3 double.py -6 => -12\npython3 square.py 4 => 16\npython3 square.py -5 => 25";
const DOUBLE: &str =
    "\nimport sys\nif __name__ == '__main__':\n    print(int(sys.argv[1]) * 2)  \n\n";
const SQUARE: &str = "import sys\nprint(int(sys.argv[1]) ** 2, end='')";

fn git(dir: &TempDir, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir.path())
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=mock@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn fixture() -> Result<(TempDir, Engine, Value)> {
    let (dir, e) = setup()?;
    git(&dir, &["init", "-b", "fixture"]);
    for name in ["double.py", "square.py"] {
        fs::write(
            dir.path().join(name),
            format!("# original {name}\nprint(0)\n#{}", "x".repeat(2000)),
        )?;
    }
    git(&dir, &["add", "double.py", "square.py"]);
    git(&dir, &["commit", "-m", "fixture"]);
    fs::write(dir.path().join("double.py"), "# uncommitted private work")?;
    let p = project(&e);
    let ids = rows(&p, "agents")
        .iter()
        .map(|a| &a["id"])
        .collect::<Vec<_>>();
    let save = json!({"type":"saveBrief","revision":p["brief"]["revision"],"mode":"chatgpt","members":ids,
        "objective":"Fix CLI arithmetic","context":"Integer inputs","criteria":"Double and square the CLI argument",
        "coding":{"root":dir.path(),"files":["double.py","square.py"],"checks":CHECKS}});
    Ok((dir, e, save))
}

fn launch() -> Result<(TempDir, Engine)> {
    let (dir, mut e, save) = fixture()?;
    command(&mut e, save)?;
    let cmd = start_command(&e, MODEL, 30);
    command(&mut e, cmd)?;
    Ok((dir, e))
}

fn action(e: &Engine, kind: &str) -> Value {
    let w = &project(e)["workflow"];
    json!({"type":kind,"id":w["id"],"token":w["coding"]["token"]})
}

fn model(e: &mut Engine, job: Job, double: &str) -> Result<()> {
    let req = request(&job);
    let input = &req["input"];
    let w = &project(e)["workflow"];
    let packet = req.to_string();
    assert!(packet.len() < 64 * 1024);
    assert!(!packet.contains("uncommitted private work"));
    assert!(!packet.contains(s(&w["brief"]["coding"], "root")));
    assert_eq!(input["checks"], CHECKS);
    assert_eq!(req["mode"], "chatgpt");
    assert!(req.get("script").is_none());
    let answer = match s(input, "action") {
        "work" => {
            let tasks = rows(&input["pod"], "tasks");
            assert_eq!(tasks.len(), 1);
            assert_eq!(tasks[0]["agent"], input["actor"]);
            let file = s(&tasks[0], "file");
            assert!(s(&tasks[0], "original").contains(&format!("# original {file}")));
            if w["round"] == 1 {
                assert!(!packet.contains("import sys"));
            } else {
                assert_eq!(
                    tasks[0]["previousArtifact"],
                    w["previousReview"]["pod"]["tasks"][usize::from(file == "square.py")]["artifact"]
                );
            }
            json!({"action":"work","artifact":if file=="double.py" {double} else {SQUARE}})
        }
        "integrate" => {
            for task in rows(&input["pod"], "tasks") {
                assert_eq!(rows(task, "results").len(), 2);
            }
            json!({"action":"integrate","result":"Combine both programs."})
        }
        "check" => {
            assert_eq!(input["actor"], input["reviewer"]);
            assert_eq!(input["pod"]["tasks"][0]["artifact"], double);
            assert_eq!(input["pod"]["tasks"][1]["artifact"], SQUARE);
            assert_eq!(rows(input, "results").len(), 4);
            assert!(s(req, "instructions").contains("hardcoded"));
            // Even an unconditional approval must not override a failed check.
            json!({"action":"check","pass":true,"revision":w["round"],"text":"Reviewed import sys and both formulas."})
        }
        "verdict" => {
            json!({"action":"verdict","revision":w["round"],"complete":input["passed"],"text":"Reviewed import sys and test evidence."})
        }
        _ => collaboration::fixture_reply(w, input)?,
    };
    e.reply(job, Ok(signed_in_reply(answer)))?;
    Ok(())
}

fn finish(e: &mut Engine, first: &str, second: &str) -> Result<()> {
    let mut verified = 0;
    for _ in 0..36 {
        let p = project(e);
        let w = &p["workflow"];
        if !workflow::active(&p) {
            assert_eq!(verified, 3 * w["round"].as_u64().unwrap());
            assert_eq!(w["turn"], w["dispatched"]);
            assert_eq!(rows(w, "usage").len() as u64, w["turn"]);
            assert!(!p["memories"].to_string().contains("import sys"));
            return Ok(());
        }
        let job = turn(e)?;
        if matches!(job.effect, Effect::Verify(_)) {
            let result = job.execute(&e.client)?;
            assert!(job.execute(&e.client).is_err());
            e.reply(job.clone(), Ok(result.clone()))?;
            let accepted = project(e);
            assert_eq!(accepted["workflow"]["turn"], w["turn"]);
            e.reply(job, Ok(result))?;
            assert_eq!(project(e), accepted);
            verified += 1;
        } else {
            model(e, job, if w["round"] == 2 { second } else { first })?;
        }
    }
    panic!("Coding run did not finish")
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn pinned_brief_checks_team_and_consent() -> Result<()> {
    let (dir, mut e, save) = fixture()?;
    for checks in [
        "python3 double.py 1 => 2",
        "python3 double.py; whoami => bad\npython3 square.py => 1",
        "python3 double.py => token=private\npython3 square.py => 1",
        &format!("{CHECKS}\n{CHECKS}\n{CHECKS}"),
    ] {
        let mut bad = save.clone();
        bad["coding"]["checks"] = json!(checks);
        assert!(command(&mut e, bad).is_err());
    }
    let mut bad = save.clone();
    bad["members"].as_array_mut().unwrap().pop();
    assert!(command(&mut e, bad).is_err());
    for mode in ["codex", "scripted", "supervised"] {
        let mut bad = save.clone();
        bad["mode"] = json!(mode);
        assert!(command(&mut e, bad).is_err());
    }
    command(&mut e, save)?;
    let mut cmd = start_command(&e, MODEL, 30);
    let p = project(&e);
    let mut altered = p.clone();
    altered["brief"]["coding"]["original"]["double.py"] = json!("print(9)");
    cmd["reviewId"] = json!(collaboration::review_id(
        &altered,
        &cmd["previous"],
        MODEL,
        30
    ));
    assert!(command(&mut e, cmd).is_err());
    git(&dir, &["commit", "--allow-empty", "-m", "move HEAD"]);
    assert!(start(&mut e, MODEL).is_err());
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn real_checks_replan_review_and_export_exact_files_once() -> Result<()> {
    let (dir, mut e) = launch()?;
    let head = git(&dir, &["rev-parse", "HEAD"]);
    let before = git(&dir, &["status", "--porcelain"]);
    finish(&mut e, "print('10 ')", DOUBLE)?;
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(w["status"], "succeeded");
    assert_eq!(w["round"], 2);
    assert_eq!(w["previousReview"]["results"][0]["passed"], false);
    assert_eq!(w["previousReview"]["results"][0]["actual"], "10 \n");
    assert_eq!(w["coding"]["results"][0]["actual"], "10\n");
    assert_eq!(w["coding"]["results"][3]["actual"], "25");
    assert_eq!(w["coding"]["canApply"], true);
    assert!(s(&w["coding"], "diff").contains("sys.argv"));
    assert!(start(&mut e, MODEL).is_err());
    assert!(save(&mut e, "scripted", 3).is_err());
    let apply = action(&e, "applyCoding");
    let discard = action(&e, "discardCoding");
    for field in ["token", "id"] {
        let mut stale = apply.clone();
        stale[field] = json!("stale");
        assert!(command(&mut e, stale).is_err());
    }
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 1);
    command(&mut e, apply.clone())?;
    let p = project(&e);
    let branch = s(&p["workflow"]["coding"], "branch");
    assert!(!branch.is_empty());
    assert_eq!(git(&dir, &["show", &format!("{branch}:double.py")]), DOUBLE);
    assert_eq!(git(&dir, &["show", &format!("{branch}:square.py")]), SQUARE);
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&dir, &["status", "--porcelain"]), before);
    assert!(command(&mut e, apply).is_err());
    assert!(command(&mut e, discard).is_err());
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 2);
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn failed_checks_cannot_be_approved_and_discard_releases_the_run() -> Result<()> {
    let (dir, mut e) = launch()?;
    finish(&mut e, "print('10\\n')", "raise SystemExit(1)")?;
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(w["round"], 2);
    assert_eq!(w["status"], "failed");
    assert_eq!(w["coding"]["canApply"], false);
    assert_eq!(w["coding"]["canDiscard"], true);
    let apply = action(&e, "applyCoding");
    let discard = action(&e, "discardCoding");
    assert!(command(&mut e, apply).is_err());
    command(&mut e, discard.clone())?;
    assert!(command(&mut e, discard).is_err());
    assert_eq!(project(&e)["workflow"]["coding"]["discarded"], true);
    assert!(
        !project(&e)["workflow"]
            .to_string()
            .contains("raise SystemExit")
    );
    save(&mut e, "scripted", 3)?;
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 1);
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn stop_during_sandbox_cancels_and_fences_reply() -> Result<()> {
    let (_dir, mut e) = launch()?;
    let job = loop {
        let job = turn(&mut e)?;
        if matches!(job.effect, Effect::Verify(_)) {
            break job;
        }
        model(&mut e, job, "while True: pass")?;
    };
    let run = project(&e)["workflow"]["id"].clone();
    let client = e.client.clone();
    let check = job.clone();
    let worker = std::thread::spawn(move || check.execute(&client));
    std::thread::sleep(std::time::Duration::from_millis(100));
    command(&mut e, json!({"type":"stopWorkflow","run":run}))?;
    let stopped = project(&e);
    assert_eq!(stopped["workflow"]["status"], "stopped");
    assert!(job.flight.cancel.load(Ordering::Acquire));
    let result = worker.join().unwrap();
    assert!(result.is_err());
    e.reply(job, result)?;
    assert_eq!(project(&e), stopped);
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn changed_head_or_evidence_blocks_export_after_restart() -> Result<()> {
    let (dir, mut e) = launch()?;
    finish(&mut e, DOUBLE, SQUARE)?;
    let apply = action(&e, "applyCoding");
    drop(e);
    let mut e = Engine::open(
        Store::open(&dir.path().join("town"))?,
        Companion::fixture("sim"),
    )?;
    let p = e.store.get(s(&project(&e), "id"))?;
    let mut altered = p.clone();
    altered["workflow"]["pod"]["tasks"][0]["artifact"] = json!("print(1)");
    e.store.put(&altered)?;
    let fresh = action(&e, "applyCoding");
    assert!(command(&mut e, fresh).is_err());
    e.store.put(&p)?;
    assert_eq!(project(&e)["workflow"]["coding"]["canApply"], true);
    git(&dir, &["commit", "--allow-empty", "-m", "moved"]);
    assert!(command(&mut e, apply).is_err());
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 1);
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn interrupted_export_cannot_create_another_branch() -> Result<()> {
    let (dir, mut e) = launch()?;
    finish(&mut e, DOUBLE, SQUARE)?;
    let mut p = e.store.get(s(&project(&e), "id"))?;
    let apply = action(&e, "applyCoding");
    let export = collaboration::coding::control(&mut p, &apply)?.unwrap();
    e.store.put(&p)?;
    export.execute(&mut p)?;
    // Simulate losing the final SQLite update after Git created its ref.
    drop(e);
    let mut e = Engine::open(
        Store::open(&dir.path().join("town"))?,
        Companion::fixture("sim"),
    )?;
    assert!(command(&mut e, apply).is_err());
    let fresh = action(&e, "applyCoding");
    assert!(command(&mut e, fresh).is_err());
    let discard = action(&e, "discardCoding");
    command(&mut e, discard)?;
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 2);
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn secret_like_output_blocks_without_persisting_diagnostics() -> Result<()> {
    let (_dir, mut e) = launch()?;
    loop {
        let job = turn(&mut e)?;
        if matches!(job.effect, Effect::Verify(_)) {
            let result = job.execute(&e.client);
            assert!(result.is_err());
            e.reply(job, result)?;
            break;
        }
        model(&mut e, job, "print('token' + '=example')")?;
    }
    let p = project(&e);
    assert_eq!(p["workflow"]["status"], "blocked");
    assert!(!p.to_string().contains("token=example"));
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires real Bubblewrap, user namespaces, Git and distro CPython"]
fn integrated_copy_is_checked_again_even_when_candidates_passed() -> Result<()> {
    let (_dir, mut e) = launch()?;
    let coupled = "import sys\nprint(int(sys.argv[1])*2 if open('square.py').read().startswith('# original') else 0)";
    finish(&mut e, coupled, coupled)?;
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(w["status"], "failed");
    assert_eq!(w["round"], 2);
    for task in rows(&w["pod"], "tasks") {
        assert!(rows(task, "results").iter().all(|r| r["passed"] == true));
    }
    assert_eq!(w["coding"]["results"][0]["passed"], false);
    assert_eq!(w["coding"]["results"][0]["actual"], "0\n");
    assert_eq!(w["coding"]["canApply"], false);
    Ok(())
}

mod repository;
