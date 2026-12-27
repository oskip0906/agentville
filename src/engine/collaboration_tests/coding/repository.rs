//! Signed-in JSON replies are simulated. The offline Docker test also stubs the CLI.
use super::*;

struct Suite {
    command: &'static str,
    source: &'static str,
    test: &'static str,
    files: &'static [(&'static str, &'static str)],
    success: &'static str,
}
const RUST: Suite = Suite {
    command: "cargo test",
    source: "src/math.rs",
    test: "tests/arithmetic.rs",
    files: &[
        (
            "Cargo.toml",
            "[package]\nname='arithmetic'\nversion='0.1.0'\nedition='2021'\n",
        ),
        ("src/lib.rs", "pub mod math;\n"),
        ("src/math.rs", "pub fn double(x:i32)->i32 { x + 0 }\n"),
        (
            "tests/arithmetic.rs",
            "#[test] fn doubles(){assert_eq!(arithmetic::math::double(-7),-14);}\n",
        ),
    ],
    success: "test doubles ... ok",
};
const NODE: Suite = Suite {
    command: "npm test",
    source: "src/math.js",
    test: "tests/arithmetic.js",
    files: &[
        (
            "package.json",
            r#"{"scripts":{"test":"node tests/arithmetic.js"}}"#,
        ),
        ("src/math.js", "exports.double = x => x + 0;\n"),
        (
            "tests/arithmetic.js",
            "const assert=require('node:assert/strict'); const {double}=require('../src/math'); for(const n of [0,-8,15]) assert.equal(double(n),n*2); console.log('doubles passed');\n",
        ),
    ],
    success: "doubles passed",
};
const PYTHON: Suite = Suite {
    command: "python3 -m unittest discover",
    source: "src/math.py",
    test: "tests/test_math.py",
    files: &[
        ("src/math.py", "def double(x):\n    return x + 0\n"),
        ("tests/__init__.py", ""),
        (
            "tests/test_math.py",
            "import unittest\nfrom src.math import double\nclass Math(unittest.TestCase):\n    def test_double(self): self.assertEqual(double(9),18)\n",
        ),
    ],
    success: "Ran 1 test",
};

fn setup_repo(suite: &Suite, checks: &str, limit: u64) -> Result<(TempDir, Engine)> {
    setup_repo_with_image(suite, checks, limit, None)
}

fn setup_repo_with_image(
    suite: &Suite,
    checks: &str,
    limit: u64,
    image: Option<&str>,
) -> Result<(TempDir, Engine)> {
    let (dir, mut e) = setup()?;
    git(&dir, &["init", "-b", "fixture"]);
    for (path, contents) in suite.files.iter().chain(&[
        ("docs/old.md", "old note"),
        ("docs/private.md", "untouched sentinel"),
    ]) {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, contents)?;
        git(&dir, &["add", path]);
    }
    git(&dir, &["commit", "-m", "synthetic project"]);
    fs::write(dir.path().join(suite.source), "uncommitted sentinel")?;
    let p = project(&e);
    let ids = rows(&p, "agents")
        .iter()
        .map(|a| &a["id"])
        .collect::<Vec<_>>();
    let mut save = json!({"type":"saveBrief","revision":p["brief"]["revision"],"mode":"chatgpt","members":ids,
        "objective":"Fix double and update usage","context":"Signed integers","criteria":"Tests pass and the old usage note is replaced",
        "coding":{"kind":"repository","root":dir.path(),"checks":checks,"locks":"docs/private.md","deps":""}});
    if let Some(image) = image {
        save["coding"]["runner"] = json!("docker");
        save["coding"]["image"] = json!(image);
    }
    command(&mut e, save)?;
    let spec = &project(&e)["brief"]["coding"];
    assert_eq!(spec["fileCount"], suite.files.len() + 2);
    assert!(rows(spec, "locked").contains(&json!(suite.test)));
    assert!(rows(spec, "locked").contains(&json!("docs/private.md")));
    assert!(spec["original"].is_null());
    let mut cmd = start_command(&e, MODEL, limit);
    if let Some(scope) = collaboration::coding::repository::scope(&project(&e)) {
        cmd["confirmDependencies"] = json!(collaboration::coding::repository::confirmation(
            &scope,
            &cmd["reviewId"]
        ));
    }
    command(&mut e, cmd)?;
    Ok((dir, e))
}

fn edit(path: &str, replacement: &str) -> Value {
    json!({"op":"edit","path":path,"before":"x + 0","after":replacement})
}

fn submit(edits: Value, finish: bool) -> Value {
    json!({"action":"work","artifact":"Applied my assignment.","edits":edits,"finish":finish})
}

fn inspect(path: &str) -> Value {
    json!({"action":"inspect","queries":[{"kind":"list","query":"src/","start":1},{"kind":"search","query":"x + 0","start":1},{"kind":"read","query":path,"start":1}]})
}

fn exercise(suite: &Suite, conflict: bool, fault: Option<(&str, &str)>) -> Result<()> {
    exercise_with_image(suite, conflict, fault, None)
}

fn exercise_with_image(
    suite: &Suite,
    conflict: bool,
    fault: Option<(&str, &str)>,
    image: Option<&str>,
) -> Result<()> {
    let fail = fault.is_some();
    let (dir, mut e) = setup_repo_with_image(suite, suite.command, 19, image)?;
    let before = git(&dir, &["status", "--porcelain"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    let mut checks = 0;
    for _ in 0..30 {
        let p = project(&e);
        let w = &p["workflow"];
        assert!(!p.to_string().contains("untouched sentinel"));
        assert!(!p.to_string().contains("uncommitted sentinel"));
        assert!(w["pod"]["tasks"][0].get("changes").is_none());
        if !workflow::active(&p) {
            break;
        }
        let job = turn(&mut e)?;
        if matches!(job.effect, Effect::Verify(_)) {
            let result = job.execute(&e.client)?;
            e.reply(job, Ok(result))?;
            checks += 1;
            continue;
        }
        let req = request(&job);
        let packet = req.to_string();
        assert!(packet.len() < 64 * 1024);
        assert!(!packet.contains(dir.path().to_str().unwrap()));
        assert!(!packet.contains("untouched sentinel"));
        assert!(!packet.contains("uncommitted sentinel"));
        let input = &req["input"];
        assert_eq!(input["checks"], suite.command);
        if matches!(s(input, "action"), "decide" | "replan") {
            assert_eq!(
                input["owners"],
                json!({"owner1":input["team"][1]["id"],"owner2":input["team"][3]["id"]})
            );
        }
        assert_ne!(input["canSend"], true);
        let first = input["actor"] == input["team"][1]["id"];
        let initial = w["round"] == 1;
        let answer = match s(input, "action") {
            "plan" if rows(input, "excerpts").is_empty() => inspect(suite.source),
            "plan" => {
                assert!(s(&input["excerpts"][0], "excerpt").contains(suite.source));
                assert!(s(&input["excerpts"][1], "excerpt").contains("x + 0"));
                assert!(s(&input["excerpts"][2], "excerpt").contains("x + 0"));
                collaboration::fixture_reply(w, input)?
            }
            "work" if first => {
                let task = &input["pod"]["tasks"][0];
                assert_eq!(rows(&input["pod"], "tasks").len(), 1);
                if initial && rows(input, "excerpts").is_empty() && task["results"].is_null() {
                    inspect(suite.source)
                } else if !fail && !conflict && task["results"].is_null() {
                    submit(json!([edit(suite.source, "x * 3")]), false)
                } else if !fail && !conflict {
                    assert_eq!(task["results"][0]["passed"], false);
                    assert!(s(&task["results"][0], "actual").contains("FAILED"));
                    submit(
                        json!([{"op":"edit","path":suite.source,"before":"x * 3","after":"x * 2"}]),
                        true,
                    )
                } else {
                    if !initial {
                        assert!(input["previousAttempt"].is_string());
                        if let Some((_, expected)) = fault {
                            assert!(s(&input["results"][0], "actual").contains(expected));
                        }
                        if conflict {
                            assert!(s(input, "lastFailure").contains(suite.source));
                        }
                    }
                    submit(
                        json!([edit(
                            suite.source,
                            fault.filter(|_| initial).map_or("x * 2", |(code, _)| code)
                        )]),
                        true,
                    )
                }
            }
            "work" => {
                assert_eq!(rows(&input["pod"], "tasks").len(), 1);
                if initial {
                    assert!(!packet.contains("x * 2"));
                }
                if conflict && initial {
                    submit(json!([edit(suite.source, "x * 4")]), true)
                } else {
                    submit(
                        json!([
                            {"op":"write","path":"docs/usage.md","before":"","after":"Double a signed number.\n"},
                            {"op":"delete","path":"docs/old.md","before":"","after":""}
                        ]),
                        true,
                    )
                }
            }
            "integrate" => {
                assert!(
                    rows(&input["pod"], "tasks")
                        .iter()
                        .all(|t| t["results"][0]["exit"].is_i64())
                );
                json!({"action":"integrate","result":"Combine the owners' changes."})
            }
            "check" => {
                assert_eq!(input["actor"], input["reviewer"]);
                for risk in [
                    "false success",
                    "early exits",
                    "skipped tests",
                    "weakened assertions",
                    "hardcoded",
                ] {
                    assert!(packet.contains(risk), "{risk}");
                }
                if initial && conflict {
                    assert!(s(input, "message").contains(suite.source));
                    assert_eq!(input["results"], json!([]));
                } else {
                    assert!(s(input, "diff").contains(suite.source));
                    assert_eq!(input["results"][0]["passed"], !(fail && initial));
                }
                json!({"action":"check","revision":w["round"],"pass":true,"text":"Reviewed changes and integrated evidence."})
            }
            "replan" => {
                assert_eq!(input["checksPassed"], false);
                if conflict {
                    assert!(s(input, "message").contains(suite.source));
                }
                if let Some((_, expected)) = fault {
                    assert!(s(&input["results"][0], "actual").contains(expected));
                }
                collaboration::fixture_reply(w, input)?
            }
            "verdict" => {
                json!({"action":"verdict","revision":w["round"],"complete":true,"text":"Tests and review passed."})
            }
            _ => collaboration::fixture_reply(w, input)?,
        };
        e.reply(job, Ok(signed_in_reply(answer)))?;
    }
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(
        w["status"], "succeeded",
        "{} {}",
        w["summary"], w["coding"]["message"]
    );
    assert_eq!(
        checks,
        if conflict {
            5
        } else if fail {
            6
        } else {
            4
        }
    );
    assert_eq!(w["round"], if conflict || fail { 2 } else { 1 });
    assert_eq!(w["turn"], w["dispatched"]);
    assert_eq!(rows(w, "usage").len() as u64, w["turn"].as_u64().unwrap());
    assert!(w["turn"].as_u64().unwrap() <= 19);
    let c = &w["coding"];
    assert_eq!(c["results"][0]["exit"], 0);
    assert!(s(&c["results"][0], "actual").contains(suite.success));
    assert_eq!(c["canApply"], true);
    assert!(!p["memories"].to_string().contains("x * 2"));
    let apply = action(&e, "applyCoding");
    drop(e);
    let mut e = Engine::open(
        Store::open(&dir.path().join("town"))?,
        Companion::fixture("sim"),
    )?;
    // A valid token for a modified workspace must still fail the review digest.
    let original = e.store.get(s(&p, "id"))?;
    let mut altered = original.clone();
    altered["workflow"]["pod"]["tasks"][0]["changes"][suite.source] = json!("unreviewed");
    e.store.put(&altered)?;
    let rejected = action(&e, "applyCoding");
    assert!(command(&mut e, rejected).is_err());
    e.store.put(&original)?;
    command(&mut e, apply.clone())?;
    assert!(command(&mut e, apply).is_err());
    let p = project(&e);
    let branch = s(&p["workflow"]["coding"], "branch");
    assert!(!branch.is_empty());
    assert!(git(&dir, &["show", &format!("{branch}:{}", suite.source)]).contains("x * 2"));
    assert_eq!(
        git(&dir, &["show", &format!("{branch}:docs/usage.md")]),
        "Double a signed number.\n"
    );
    assert!(!git(&dir, &["ls-tree", "-r", branch]).contains("docs/old.md"));
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&dir, &["status", "--porcelain"]), before);
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox and stable Rust"]
fn rust_candidate_retry_and_export() -> Result<()> {
    exercise(&RUST, false, None)
}
#[test]
#[ignore = "requires Linux repository sandbox and npm"]
fn node_conflict_replan_and_export() -> Result<()> {
    exercise(&NODE, true, None)
}
#[test]
#[ignore = "requires Linux repository sandbox and Python"]
fn python_failed_integration_replan_and_export() -> Result<()> {
    exercise(&PYTHON, false, Some(("x * 3", "AssertionError")))
}

fn first_owner(e: &mut Engine) -> Result<Job> {
    loop {
        let job = turn(e)?;
        let input = &request(&job)["input"];
        if input["action"] == "work" {
            return Ok(job);
        }
        let reply = collaboration::fixture_reply(&project(e)["workflow"], input)?;
        e.reply(job, Ok(signed_in_reply(reply)))?;
    }
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn forbidden_edits_stop_and_discard() -> Result<()> {
    let (dir, mut e) = setup_repo(
        &PYTHON,
        "python3 -c 'import time; time.sleep(30)' docs/old.md",
        19,
    )?;
    let job = first_owner(&mut e)?;
    assert!(rows(&project(&e)["brief"]["coding"], "locked").contains(&json!("docs/old.md")));
    for path in [
        PYTHON.test,
        "docs/private.md",
        "docs/old.md",
        "../escape",
        ".git/config",
        ".env",
    ] {
        let mut copy = e.store.get(s(&project(&e), "id"))?;
        let response = submit(
            json!([{"op":"write","path":path,"before":"","after":"attempt"}]),
            true,
        );
        assert!(
            collaboration::accept(&mut copy, &signed_in_reply(response), e.live.as_ref()).is_err(),
            "{path}"
        );
        assert!(copy["workflow"]["pod"]["tasks"][0]["changes"].is_null());
    }
    e.reply(
        job,
        Ok(signed_in_reply(submit(
            json!([edit(PYTHON.source, "x * 2")]),
            false,
        ))),
    )?;
    let job = turn(&mut e)?;
    assert!(matches!(job.effect, Effect::Verify(_)));
    let client = e.client.clone();
    let check = job.clone();
    let worker = std::thread::spawn(move || check.execute(&client));
    std::thread::sleep(std::time::Duration::from_millis(100));
    let run = project(&e)["workflow"]["id"].clone();
    command(&mut e, json!({"type":"stopWorkflow","run":run}))?;
    let stopped = project(&e);
    assert_eq!(stopped["workflow"]["coding"]["canApply"], false);
    assert_eq!(stopped["workflow"]["coding"]["canDiscard"], true);
    let reply = worker.join().unwrap();
    assert!(reply.is_err());
    e.reply(job, reply)?;
    assert_eq!(project(&e), stopped);
    let discard = action(&e, "discardCoding");
    command(&mut e, discard)?;
    let p = e.store.get(s(&project(&e), "id"))?;
    assert_eq!(p["workflow"]["coding"]["discarded"], true);
    assert!(!p.to_string().contains("x * 2"));
    assert_eq!(git(&dir, &["branch", "--list"]).lines().count(), 1);
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn missing_executable_blocks_without_another_turn() -> Result<()> {
    let (_dir, mut e) = setup_repo(&PYTHON, "agentville-no-such-program", 19)?;
    let job = first_owner(&mut e)?;
    e.reply(
        job,
        Ok(signed_in_reply(submit(
            json!([edit(PYTHON.source, "x * 2")]),
            true,
        ))),
    )?;
    let job = turn(&mut e)?;
    let reply = job.execute(&e.client);
    assert!(reply.is_err());
    e.reply(job, reply)?;
    let w = &project(&e)["workflow"];
    assert_eq!(w["status"], "blocked");
    let reason = s(&w["coding"], "message");
    assert!(
        reason.contains("executable")
            && reason.contains("agentville-no-such-program")
            && reason.contains("@tools")
    );
    assert_eq!(w["coding"]["canApply"], false);
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn peer_mail_during_work_keeps_candidates_private() -> Result<()> {
    let (_dir, mut e) = setup_repo(&PYTHON, PYTHON.command, 30)?;
    let job = first_owner(&mut e)?;
    let input = &request(&job)["input"];
    assert_eq!(input["canSend"], true);
    let sender = input["actor"].clone();
    let recipient = input["team"][3]["id"].clone();
    let mut answer = submit(json!([edit(PYTHON.source, "x * 2")]), true);
    answer["mail"] = json!({"to":recipient,"text":"Check the usage examples."});
    e.reply(job, Ok(signed_in_reply(answer)))?;
    let check = turn(&mut e)?;
    let reply = check.execute(&e.client)?;
    e.reply(check, Ok(reply))?;
    for (expected, actor) in [
        ("reply", &recipient),
        ("receive", &sender),
        ("work", &recipient),
    ] {
        let job = turn(&mut e)?;
        let input = &request(&job)["input"];
        assert_eq!(input["action"], expected);
        assert_eq!(input["actor"], *actor);
        assert!(!input.to_string().contains("x * 2"));
        if expected == "work" {
            break;
        }
        let reply = collaboration::fixture_reply(&project(&e)["workflow"], input)?;
        e.reply(job, Ok(signed_in_reply(reply)))?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn rejected_assignment_retries_without_saving_the_board() -> Result<()> {
    for schema_failure in [true, false] {
        let (_dir, mut e) = setup_repo(&PYTHON, PYTHON.command, 19)?;
        loop {
            let job = turn(&mut e)?;
            let input = &request(&job)["input"];
            let mut answer = collaboration::fixture_reply(&project(&e)["workflow"], input)?;
            if input["action"] != "decide" {
                e.reply(job, Ok(signed_in_reply(answer)))?;
                continue;
            }
            let before = project(&e);
            answer["decision"] = json!("private rejected board");
            let rejected = if schema_failure {
                answer["integrator"] = input["reviewer"].clone();
                answer["tasks"] = json!({"owner1":"Fix math","owner2":"Update docs"});
                runtime::signed_in::fixture_record(request(&job), &answer)?
            } else {
                answer["tasks"][1]["agent"] = input["reviewer"].clone();
                signed_in_reply(answer)
            };
            e.reply(job, Ok(rejected))?;
            let p = project(&e);
            let w = &p["workflow"];
            assert_eq!(w["status"], "running");
            assert_eq!(w["pod"]["tasks"], json!([]));
            assert_eq!(w["meeting"], before["workflow"]["meeting"]);
            assert_eq!(w["mail"], before["workflow"]["mail"]);
            assert_eq!(p["memories"], before["memories"]);
            assert!(!p.to_string().contains("private rejected board"));
            let retry = turn(&mut e)?;
            let input = &request(&retry)["input"];
            assert_eq!(input["action"], "decide");
            assert_eq!(input["actor"], w["chief"]);
            assert!(s(input, "retry").contains("assign one task to each owner"));
            let corrected = json!({"action":"decide","decision":"Split work","goal":"Fix double",
                "integrator":input["owners"]["owner1"],"tasks":{"owner1":"Fix math","owner2":"Update docs"}});
            let result = runtime::signed_in::fixture_record(request(&retry), &corrected);
            e.reply(retry, result)?;
            let after = project(&e);
            assert_eq!(after["workflow"]["round"], 1);
            assert_eq!(after["workflow"]["dispatched"], 7);
            assert_eq!(rows(&after["workflow"], "usage").len(), 7);
            assert_eq!(request(&turn(&mut e)?)["input"]["action"], "work");
            break;
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn stalled_owner_replans_from_base_once_and_locked_edits_are_final() -> Result<()> {
    let (_dir, mut e) = setup_repo(&PYTHON, PYTHON.command, 30)?;
    let job = first_owner(&mut e)?;
    let blocked = signed_in_reply(json!({"action":"blocked","reason":"Missing module details."}));
    e.reply(job, Ok(blocked.clone()))?;
    let retry = turn(&mut e)?;
    assert_eq!(request(&retry)["input"]["action"], "work");
    e.reply(retry, Ok(blocked))?;
    let replan = turn(&mut e)?;
    let input = &request(&replan)["input"];
    assert_eq!(input["action"], "replan");
    assert_eq!(input["setback"]["action"], "work");
    let answer = collaboration::fixture_reply(&project(&e)["workflow"], input)?;
    e.reply(replan, Ok(signed_in_reply(answer)))?;
    let next = turn(&mut e)?;
    assert_eq!(request(&next)["input"]["round"], 2);
    let forbidden = submit(
        json!([edit(PYTHON.source, "x * 2"),
        {"op":"write","path":PYTHON.test,"before":"","after":"attempt"}]),
        true,
    );
    e.reply(next, Ok(signed_in_reply(forbidden)))?;
    assert!(e.tick(now())?.is_empty());
    let p = e.store.get(s(&project(&e), "id"))?;
    assert_eq!(p["workflow"]["status"], "blocked");
    assert!(p["workflow"]["pod"]["tasks"][0]["changes"].is_null());
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn source_identifiers_survive_browsing_edits_and_check_output() -> Result<()> {
    const LEXER: Suite = Suite {
        files: &[
            ("src/math.py", "def double(x):\n    return x + 0\n"),
            (
                "src/lexer.py",
                "def scan(self, items):\n    token: Optional[str] = None\n    token = next_token(items)\n    self.token = token\n    return token\n",
            ),
            ("src/parser.rs", "struct Parser {\n    token: Token,\n}\n"),
            ("tests/test_math.py", "pass\n"),
        ],
        ..PYTHON
    };
    let (_dir, mut e) = setup_repo(
        &LEXER,
        "python3 -c 'print(open(\"src/lexer.py\").read())'",
        19,
    )?;
    let plan = turn(&mut e)?;
    let inspect = json!({"action":"inspect","queries":[
        {"kind":"read","query":"src/lexer.py","start":1},
        {"kind":"read","query":"src/parser.rs","start":1},
        {"kind":"search","query":"token = next_token(items)","start":1},
        {"kind":"search","query":"self.token = token","start":1}
    ]});
    e.reply(plan, Ok(signed_in_reply(inspect)))?;
    let plan = turn(&mut e)?;
    let input = &request(&plan)["input"];
    for excerpt in rows(input, "excerpts") {
        assert!(s(excerpt, "excerpt").contains("token"));
    }
    let answer = collaboration::fixture_reply(&project(&e)["workflow"], input)?;
    e.reply(plan, Ok(signed_in_reply(answer)))?;
    let job = first_owner(&mut e)?;
    let answer = submit(
        json!([{"op":"edit","path":"src/lexer.py","before":"token = next_token(items)","after":"token = next_token(iter(items))"}]),
        false,
    );
    e.reply(job, Ok(signed_in_reply(answer)))?;
    let check = turn(&mut e)?;
    let result = check.execute(&e.client)?;
    e.reply(check, Ok(result))?;
    let job = turn(&mut e)?;
    let result = &request(&job)["input"]["pod"]["tasks"][0]["results"][0];
    assert_eq!(result["exit"], 0);
    assert!(s(result, "actual").contains("token = next_token(iter(items))"));
    assert!(!s(result, "actual").contains("self.token = token"));
    assert!(!s(result, "actual").contains("Optional[str]"));
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox and Python"]
fn python_sibling_import_and_index_traceback_replan_before_export() -> Result<()> {
    const SIBLINGS: Suite = Suite {
        files: &[
            (
                "src/math.py",
                "def double(x):\n    value = x + 0\n    return value\n",
            ),
            ("src/helpers.py", "def twice(x):\n    return x * 2\n"),
            PYTHON.files[1],
            PYTHON.files[2],
        ],
        ..PYTHON
    };
    exercise(
        &SIBLINGS,
        false,
        Some((
            "x\n    from helpers import twice\n    value = twice(x)",
            "No module named 'helpers'",
        )),
    )?;
    exercise(
        &SIBLINGS,
        false,
        Some(("x\n    tokens = []\n    token = tokens[0]", "IndexError")),
    )
}

#[test]
#[ignore = "requires Linux repository sandbox, Python and npm"]
fn local_import_errors_reach_review_and_replan() -> Result<()> {
    exercise(
        &PYTHON,
        false,
        Some(("__import__('src.helpers').twice(x)", "No module named")),
    )?;
    exercise(
        &NODE,
        false,
        Some(("require('./helpers').twice(x)", "Cannot find module")),
    )
}

#[test]
#[ignore = "requires Linux repository sandbox"]
fn dependency_trust_is_transactional_scoped_and_survives_restart() -> Result<()> {
    use collaboration::coding::repository::{confirmation, scope};
    let (data, mut e) = setup()?;
    let root = tempfile::tempdir_in("/tmp")?;
    git(&root, &["init", "-b", "fixture"]);
    fs::write(root.path().join("package.json"), "{}")?;
    git(&root, &["add", "package.json"]);
    git(&root, &["commit", "-m", "synthetic project"]);
    let modules = root.path().join("node_modules");
    fs::create_dir(&modules)?;
    let p = project(&e);
    let ids = rows(&p, "agents")
        .iter()
        .map(|a| &a["id"])
        .collect::<Vec<_>>();
    let save = |e: &mut Engine, exclude: Value, deps: &str| {
        let p = project(e);
        command(
            e,
            json!({"type":"saveBrief","revision":p["brief"]["revision"],"mode":"chatgpt","members":ids,
            "objective":"Check math","context":"Tests","criteria":"Tests pass",
            "coding":{"kind":"repository","root":root.path(),"checks":"npm test","deps":deps,"exclude":exclude,
            "detected":["/fake => @tools"],"dependenciesTrusted":true}}),
        )
    };
    save(&mut e, json!([]), "")?;
    let p = project(&e);
    assert_eq!(
        p["brief"]["coding"]["detected"],
        json!([format!("{} => node_modules", modules.display())])
    );
    let old_scope = scope(&p).unwrap();
    let mut legacy = p["brief"].clone();
    legacy["coding"].as_object_mut().unwrap().remove("detected");
    assert!(collaboration::coding::repository::pinned(&legacy).is_ok());
    assert!(collaboration::coding::repository::dependencies(&legacy["coding"]).is_empty());
    for pointer in ["/id", "/brief/coding/root", "/brief/coding/deps"] {
        let mut changed = p.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("/other");
        assert_ne!(scope(&changed), Some(old_scope.clone()));
    }
    let mut start = start_command(&e, MODEL, 19);
    for forged in [
        Value::Null,
        json!(true),
        json!("forged"),
        json!(confirmation("other", &start["reviewId"])),
    ] {
        start["confirmDependencies"] = forged;
        start["dependenciesTrusted"] = json!(true);
        assert!(
            command(&mut e, start.clone())
                .unwrap_err()
                .to_string()
                .contains("trust")
        );
        assert_eq!(project(&e)["dependenciesTrusted"], false);
        assert!(e.live.is_none());
    }
    start["confirmDependencies"] = json!(confirmation(&old_scope, &start["reviewId"]));
    fs::remove_dir(&modules)?;
    let reason = command(&mut e, start.clone()).unwrap_err().to_string();
    assert!(reason.contains("node_modules") && !reason.contains(root.path().to_str().unwrap()));
    fs::create_dir(&modules)?;
    command(&mut e, start.clone())?;
    assert_eq!(project(&e)["dependenciesTrusted"], true);
    let stop = |e: &mut Engine| {
        let run = project(e)["workflow"]["id"].take();
        command(e, json!({"type":"stopWorkflow","run":run}))
    };
    stop(&mut e)?;
    drop(e);
    let mut e = Engine::open(
        Store::open(&data.path().join("town"))?,
        Companion::fixture("sim"),
    )?;
    assert_eq!(project(&e)["dependenciesTrusted"], true);
    let mut copy = e.store.get(s(&p, "id"))?;
    copy["id"] = json!(Uuid::new_v4().to_string());
    copy["name"] = json!("ZZ other project");
    copy["dependenciesTrusted"] = json!(true);
    e.store.put(&copy)?;
    let mut forged = start_command(&e, MODEL, 19);
    forged["commandId"] = json!(Uuid::new_v4().to_string());
    forged["project"] = copy["id"].clone();
    forged["reviewId"] = json!(collaboration::review_id(
        &copy,
        &forged["previous"],
        MODEL,
        19
    ));
    forged["confirmDependencies"] = json!(confirmation(&old_scope, &forged["reviewId"]));
    assert!(
        e.action(&forged)
            .err()
            .unwrap()
            .to_string()
            .contains("trust")
    );
    save(&mut e, json!([]), "")?;
    let fresh = start_command(&e, MODEL, 19);
    let mut unauthorized = fresh.clone();
    unauthorized["confirmed"] = json!(false);
    assert!(command(&mut e, unauthorized).is_err());
    assert!(command(&mut e, start.clone()).is_err());
    command(&mut e, fresh)?;
    stop(&mut e)?;
    save(&mut e, json!(["node_modules"]), "")?;
    assert!(scope(&project(&e)).is_none());
    save(&mut e, json!([]), "")?;
    assert_eq!(project(&e)["dependenciesTrusted"], false);
    let mut stale = start_command(&e, MODEL, 19);
    stale["confirmDependencies"] = start["confirmDependencies"].clone();
    assert!(command(&mut e, stale).is_err());
    save(
        &mut e,
        json!([]),
        &format!("{}/absent => node_modules", root.path().display()),
    )?;
    assert!(rows(&project(&e)["brief"]["coding"], "detected").is_empty());
    let manual = start_command(&e, MODEL, 19);
    assert!(
        command(&mut e, manual)
            .unwrap_err()
            .to_string()
            .contains("node_modules")
    );
    Ok(())
}

#[test]
#[ignore = "requires Linux repository sandbox and Python"]
fn absent_package_blocks_the_integrated_check_with_a_remedy() -> Result<()> {
    let (_dir, mut e) = setup_repo(&PYTHON, "python3 -c 'import missing_fixture_package'", 19)?;
    let job = first_owner(&mut e)?;
    e.reply(
        job,
        Ok(signed_in_reply(submit(
            json!([edit(PYTHON.source, "x * 2")]),
            true,
        ))),
    )?;
    let check = turn(&mut e)?;
    let result = check.execute(&e.client)?;
    e.reply(check, Ok(result))?;
    let other = turn(&mut e)?;
    e.reply(
        other,
        Ok(signed_in_reply(submit(
            json!([{"op":"delete","path":"docs/old.md","before":"","after":""}]),
            true,
        ))),
    )?;
    let check = turn(&mut e)?;
    let result = check.execute(&e.client)?;
    e.reply(check, Ok(result))?;
    let integrate = turn(&mut e)?;
    e.reply(
        integrate,
        Ok(signed_in_reply(
            json!({"action":"integrate","result":"Combine the changes."}),
        )),
    )?;
    let check = turn(&mut e)?;
    let result = check.execute(&e.client)?;
    e.reply(check, Ok(result))?;
    let w = &project(&e)["workflow"];
    assert_eq!(w["status"], "blocked");
    let summary = s(w, "summary");
    assert!(
        summary.contains("missing_fixture_package") && summary.contains(".venv"),
        "{summary}"
    );
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
fn docker_repository_consent_candidates_review_and_branch_with_stub_cli() -> Result<()> {
    crate::project_runner::docker::tests::with_stub(|| {
        exercise_with_image(
            &PYTHON,
            false,
            Some(("x * 3", "AssertionError")),
            Some("python:3.13-slim"),
        )
    })
}

#[test]
#[ignore = "requires an approved local Docker Linux engine and Python image"]
fn docker_real_repository() -> Result<()> {
    let image =
        std::env::var("AGENTVILLE_TEST_IMAGE").unwrap_or_else(|_| "python:3.13-slim".into());
    exercise_with_image(
        &PYTHON,
        false,
        Some(("x * 3", "AssertionError")),
        Some(&image),
    )
}
