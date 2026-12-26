//! Synthetic workspaces only. Codex-mode jobs receive injected JSON and never
//! execute. The offline exercise also tests the real scripted runtime adapter.
use super::*;
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

fn setup() -> Result<(TempDir, Engine)> {
    let dir = tempdir()?;
    let mut e = Engine::open(
        Store::open(&dir.path().join("town"))?,
        Companion::fixture("sim"),
    )?;
    e.configured = false;
    e.model = "mock-model".into();
    Ok((dir, e))
}
fn project(e: &Engine) -> Value {
    e.state("").unwrap()["project"].take()
}
fn command(e: &mut Engine, mut c: Value) -> Result<()> {
    c["project"] = project(e)["id"].take();
    c["commandId"] = json!(Uuid::new_v4().to_string());
    assert!(e.action(&c)?.1.is_empty());
    Ok(())
}
fn save(e: &mut Engine, mode: &str, count: usize) -> Result<()> {
    let p = project(e);
    let ids = rows(&p, "agents")[..count]
        .iter()
        .map(|a| &a["id"])
        .collect::<Vec<_>>();
    command(
        e,
        json!({"type":"saveBrief","revision":p["brief"]["revision"],"mode":mode,"members":ids,"objective":"Orchard handoff","context":"The orchard opens on Tuesday","criteria":"Name the owner and opening day"}),
    )
}
fn start(e: &mut Engine, model: &str) -> Result<()> {
    command(e, start_command(e, model, collaboration::DEFAULT_TURNS))
}
fn start_command(e: &Engine, model: &str, limit: u64) -> Value {
    let p = project(e);
    let previous = &p["workflow"]["id"];
    json!({"type":"startWorkflow","revision":p["brief"]["revision"],"previous":previous,
        "confirmed":!model.is_empty(),"confirmProvider":p["brief"]["mode"],"confirmModel":model,"turnLimit":limit,
        "reviewId":collaboration::review_id(&p, previous, model, limit)})
}
fn turn(e: &mut Engine) -> Result<Job> {
    let mut jobs = e.tick(now())?;
    assert_eq!(jobs.len(), 1, "{}", project(e)["workflow"]["summary"]);
    assert!(e.tick(now())?.is_empty());
    Ok(jobs.pop().unwrap())
}
fn request(j: &Job) -> &Value {
    match &j.effect {
        Effect::Collaborate(r) => r,
        _ => panic!("Unexpected T3 job"),
    }
}

#[test]
fn offline_mail_meeting_board_replan_and_independent_verdict() -> Result<()> {
    for n in [3, 4, 32] {
        let (_dir, mut e) = setup()?;
        for i in 4..n {
            command(
                &mut e,
                json!({"type":"saveAgent","name":format!("Peer {i}"),"role":"Editor","chief":false,"provider":"sim","instructions":"Edit the checklist","memory":""}),
            )?;
        }
        save(&mut e, "scripted", n)?;
        start(&mut e, "")?;
        let mut actions = vec![];
        for _ in 0..48 {
            let p = project(&e);
            let w = &p["workflow"];
            if !workflow::active(&p) {
                break;
            }
            let job = turn(&mut e)?;
            let req = request(&job);
            assert_eq!(req["mode"], "scripted");
            let input = &req["input"];
            assert_eq!(input["actor"], w["actor"]);
            assert_eq!(input["turn"], w["turn"]);
            let agent = &p["agents"][index(&p, s(w, "actor"))?];
            assert_eq!(input["roleInstructions"], agent["instructions"]);
            assert!(rows(input, "mail").iter().all(|m| m["to"] == w["actor"]));
            if input["actor"] == w["chief"] {
                assert!(!input.to_string().contains("Which detail"));
                assert!(!input.to_string().contains("Verify a named owner"));
            }
            let action = s(input, "action");
            actions.push(action.to_owned());
            match action {
                "contribute" if w["turn"] == 1 => {
                    assert_eq!(w["mail"][0]["status"], "saved");
                    assert_eq!(input["mail"][0], w["mail"][0]);
                }
                "reply" if input["mail"][0]["from"] == w["chief"] => {
                    assert_eq!(w["mail"][0]["status"], "delivered")
                }
                "receive" => {
                    assert_eq!(input["mail"][0]["replyTo"], w["mail"][1]["id"]);
                    assert_eq!(input["actor"], w["mail"][1]["from"]);
                }
                "decide" => {
                    assert_eq!(rows(input, "contributions").len(), n - 1);
                    assert_eq!(input["mail"][0]["replyTo"], w["mail"][0]["id"]);
                }
                "work" => assert!(!s(input, "decision").is_empty()),
                "integrate" => {
                    assert_eq!(input["actor"], input["pod"]["integrator"]);
                    assert!(
                        rows(&input["pod"], "tasks")
                            .iter()
                            .all(|t| !s(t, "artifact").is_empty())
                    );
                }
                "check" => {
                    assert_eq!(input["actor"], input["reviewer"]);
                    assert!(
                        !rows(&input["pod"], "tasks")
                            .iter()
                            .any(|t| t["agent"] == input["actor"])
                    );
                    assert_ne!(input["pod"]["result"], "");
                }
                "replan" => assert_eq!(input["passed"], false),
                "verdict" => assert_eq!(input["passed"], true),
                _ => {}
            }
            let result = job.execute(&e.client)?;
            assert!(job.clone().execute(&e.client).is_err());
            e.reply(job.clone(), Ok(result.clone()))?;
            let accepted = project(&e);
            e.reply(job, Ok(result))?;
            assert_eq!(project(&e), accepted);
        }
        let p = project(&e);
        let w = &p["workflow"];
        assert_eq!(w["status"], "succeeded");
        assert_eq!(w["projectComplete"], true);
        assert_eq!(w["mail"][1]["status"], "answered");
        assert_eq!(w["mail"][3]["status"], "delivered");
        assert_eq!(w["round"], 2);
        let result = s(&w["pod"], "result");
        assert!(result.contains("Owner: Kit."));
        assert!(result.contains("The orchard opens on Tuesday"));
        assert!(result.contains("Checklist: Name the owner and opening day"));
        assert_eq!(actions.iter().filter(|a| *a == "check").count(), 2);
        assert_ne!(w["previousReview"]["pod"]["result"], w["pod"]["result"]);
        assert!(!w["log"].to_string().contains("Which detail"));
        assert!(e.store.get(s(&p, "id"))?.get("collaboration").is_none());
    }
    Ok(())
}

#[test]
fn live_confirmation_and_model_chosen_assignments_without_calling_a_provider() -> Result<()> {
    let (_dir, mut e) = setup()?;
    assert!(save(&mut e, "codex", 2).is_err());
    save(&mut e, "codex", 4)?;
    assert!(start(&mut e, "mock-model").is_err());
    e.configured = true;
    assert!(start(&mut e, "").is_err());
    assert!(start(&mut e, "mock-model ").is_err());
    let saved = project(&e);
    let mut denied = start_command(&e, "mock-model", 20);
    denied.as_object_mut().unwrap().remove("confirmed");
    assert!(command(&mut e, denied.clone()).is_err());
    for flag in [json!(false), json!("true"), json!(1)] {
        denied["confirmed"] = flag;
        assert!(command(&mut e, denied.clone()).is_err());
    }
    denied["confirmed"] = json!(true);
    denied.as_object_mut().unwrap().remove("confirmModel");
    assert!(command(&mut e, denied).is_err());
    assert_eq!(project(&e), saved);
    assert!(e.tick(now())?.is_empty());
    start(&mut e, "mock-model")?;
    e.model = "changed".into();
    let team = &project(&e)["agents"];
    let (a, b, c) = (&team[3]["id"], &team[2]["id"], &team[1]["id"]);
    let replies = [
        json!({"action":"plan","agenda":"Choose a lead","reviewer":c,"to":a,"text":"Propose a lead."}),
        json!({"action":"contribute","text":"Assign Rue."}),
        json!({"action":"reply","replyTo":format!("{}:1",s(&project(&e)["workflow"],"id")),"text":"Rue can lead."}),
        json!({"action":"contribute","text":"Use a checklist."}),
        json!({"action":"contribute","text":"Audit it."}),
        json!({"action":"decide","decision":"Rue leads","goal":"Orchard","integrator":b,"tasks":[{"agent":a,"task":"Schedule"},{"agent":b,"task":"Assign"}]}),
        json!({"action":"work","artifact":"Tuesday","mail":{"to":b,"text":"private schedule"}}),
        json!({"action":"reply","replyTo":format!("{}:3",s(&project(&e)["workflow"],"id")),"text":"private answer"}),
        json!({"action":"receive","message":format!("{}:4",s(&project(&e)["workflow"],"id"))}),
        json!({"action":"work","artifact":"Rue"}),
        json!({"action":"integrate","result":"Rue leads on Tuesday"}),
        json!({"action":"check","revision":1,"pass":true,"text":"Owner present."}),
        json!({"action":"verdict","revision":1,"complete":true,"text":"Accepted Tuesday plan."}),
    ];
    for response in replies {
        let job = turn(&mut e)?;
        let req = request(&job);
        assert_eq!(req["mode"], "codex");
        assert_eq!(req["model"], "mock-model");
        assert!(req.get("script").is_none());
        let input = &req["input"];
        assert_eq!(response["action"], input["action"]);
        if input["action"] == "receive" {
            assert_eq!(input["actor"], *a);
            assert_eq!(input["mail"][0]["text"], "private answer");
        }
        if input["action"] == "verdict" {
            assert_eq!(input["pod"]["result"], "Rue leads on Tuesday");
            assert!(!input.to_string().contains("private answer"));
            assert!(!input.to_string().contains("private schedule"));
        }
        e.reply(job, Ok(response))?;
    }
    assert_eq!(
        project(&e)["workflow"]["decision"],
        "Accepted Tuesday plan."
    );
    Ok(())
}

#[test]
fn exact_model_limit_counts_dispatches_and_preserves_the_last_action() -> Result<()> {
    // Three residents need ten turns with a first-pass review. A replan
    // adds five turns with two tasks. Larger teams contribute once each.
    for (limit, count, complete) in [
        (1, 3, false),
        (9, 3, false),
        (10, 3, true),
        (17, 6, false),
        (17, 5, true),
        (30, 18, true),
    ] {
        let (_dir, mut e) = setup()?;
        e.configured = true;
        for i in 4..count {
            command(
                &mut e,
                json!({"type":"saveAgent","name":format!("Peer {i}"),"role":"Editor","chief":false,"provider":"sim","instructions":"Edit","memory":""}),
            )?;
        }
        save(&mut e, "codex", count)?;
        let start = start_command(&e, "mock-model", limit);
        command(&mut e, start.clone())?;
        for n in 1..=limit {
            let job = turn(&mut e)?;
            let input = &request(&job)["input"];
            let mut p = project(&e);
            let w = &p["workflow"];
            assert_eq!(w["turnLimit"], limit);
            assert_eq!(w["dispatched"], n);
            assert_eq!(w["turn"], n - 1);
            assert!(e.prepare(&p).is_err());
            let mut response = collaboration::fixture_reply(w, input)?;
            if input["action"] == "check" && limit <= 10 {
                response["pass"] = json!(true);
            }
            if n == 2 {
                assert_ne!(input["canSend"], true);
                let mut extra = response.clone();
                extra["mail"] = json!({"to":w["reviewer"],"text":"Extra exchange"});
                assert!(collaboration::accept(&mut p, &extra, e.live.as_ref()).is_err());
            }
            e.reply(job.clone(), Ok(response.clone()))?;
            e.reply(job, Ok(response))?;
        }
        let p = project(&e);
        let w = &p["workflow"];
        assert_eq!(w["turn"], limit);
        assert_eq!(w["projectComplete"], complete);
        assert!(!rows(&p, "memories").is_empty());
        if complete {
            assert_eq!(w["status"], "succeeded");
        } else {
            assert_eq!(w["status"], "blocked");
            assert!(s(w, "summary").contains("Turn limit reached"));
            assert_ne!(w["meeting"]["agenda"], "");
            assert!(!rows(w, "mail").is_empty());
            if limit > 1 {
                assert_ne!(w["pod"]["result"], "");
                assert_ne!(w["check"], "");
            }
        }
        assert!(e.tick(now())?.is_empty());
        assert!(command(&mut e, start).is_err());
        assert!(e.tick(now())?.is_empty());
    }
    Ok(())
}

#[test]
fn live_turns_require_current_consent_and_intact_counters() -> Result<()> {
    let (_dir, mut e) = setup()?;
    e.configured = true;
    save(&mut e, "codex", 3)?;
    let start = start_command(&e, "mock-model", 17);
    for value in [
        Value::Null,
        json!(0),
        json!(-1),
        json!(31),
        json!(1.5),
        json!("17"),
        json!(true),
        json!(18),
    ] {
        let mut invalid = start.clone();
        invalid["turnLimit"] = value;
        assert!(command(&mut e, invalid).is_err());
    }
    for field in ["turnLimit", "reviewId"] {
        let mut missing = start.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(command(&mut e, missing).is_err());
    }
    let mut old = project(&e);
    old["brief"]["context"] = json!("Different brief at the same revision");
    let mut stale = start.clone();
    stale["reviewId"] = json!(collaboration::review_id(
        &old,
        &start["previous"],
        "mock-model",
        17
    ));
    assert!(command(&mut e, stale).is_err());
    assert!(e.tick(now())?.is_empty());

    command(&mut e, start)?;
    let job = turn(&mut e)?;
    let p = project(&e);
    let response = collaboration::fixture_reply(&p["workflow"], &request(&job)["input"])?;
    let mut altered = p.clone();
    altered["workflow"]["turnLimit"] = json!(30);
    assert!(collaboration::accept(&mut altered, &response, e.live.as_ref()).is_err());
    e.reply(job, Ok(response))?;
    let saved = e.store.get(s(&p, "id"))?;
    for (key, value) in [
        ("turnLimit", json!(30)),
        ("turnLimit", Value::Null),
        ("turn", json!(0)),
        ("dispatched", json!(0)),
        ("model", json!("other")),
        ("started", json!(now() + 1000)),
    ] {
        let mut altered = saved.clone();
        altered["workflow"][key] = value;
        assert!(e.prepare(&altered).is_err(), "{key}");
    }
    let mut altered = saved;
    altered["workflow"]["turn"] = json!(0);
    altered["workflow"]["dispatched"] = json!(0);
    e.store.put(&altered)?;
    assert!(e.tick(now())?.is_empty());
    assert_eq!(project(&e)["workflow"]["status"], "blocked");
    Ok(())
}

#[test]
fn failed_last_request_stays_counted_without_retry() -> Result<()> {
    let (_dir, mut e) = setup()?;
    e.configured = true;
    save(&mut e, "codex", 3)?;
    for (result, counted) in [
        (Err(anyhow!("timeout")), 0),
        (Ok(json!({"action":"unknown"})), 0),
        (Ok(json!({"action":"blocked"})), 1),
        (Ok(json!({"action":"blocked","reason":"Need context."})), 1),
    ] {
        let start = start_command(&e, "mock-model", 1);
        command(&mut e, start)?;
        let job = turn(&mut e)?;
        e.reply(job, result)?;
        assert!(e.tick(now())?.is_empty());
        let w = &project(&e)["workflow"];
        assert_eq!(w["dispatched"], 1);
        assert_eq!(w["turn"], counted);
        assert_eq!(w["status"], "blocked");
    }
    Ok(())
}

#[test]
fn adversarial_responses_have_no_partial_effects() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "scripted", 4)?;
    start(&mut e, "")?;
    while workflow::active(&project(&e)) {
        let job = turn(&mut e)?;
        let p = project(&e);
        let w = &p["workflow"];
        let valid = &request(&job)["script"];
        let mut attacks = vec![
            json!({"action":"ask_user"}),
            json!({"action":"write_file"}),
            json!({"action":"verdict","revision":1,"complete":true,"text":"done"}),
        ];
        let mut extra = valid.clone();
        extra["tool"] = json!("request_user_input");
        attacks.push(extra);
        for (key, bad) in [
            ("text", json!("password=example")),
            ("to", json!("outsider")),
            ("revision", json!(0)),
            ("replyTo", json!("unrelated")),
            ("integrator", w["reviewer"].clone()),
        ] {
            let mut invalid = valid.clone();
            invalid[key] = bad;
            attacks.push(invalid);
        }
        if valid.get("tasks").is_some() {
            for id in [
                w["reviewer"].clone(),
                valid["tasks"][0]["agent"].clone(),
                json!("outsider"),
            ] {
                let mut bad = valid.clone();
                bad["tasks"][1]["agent"] = id;
                attacks.push(bad);
            }
        }
        if valid["action"] == "contribute" {
            let mut invalid = valid.clone();
            invalid["mail"] = json!({"to":"outsider","text":"send"});
            attacks.push(invalid);
        }
        for attack in attacks {
            let mut copy = p.clone();
            assert!(
                collaboration::accept(&mut copy, &attack, e.live.as_ref()).is_err(),
                "{attack}"
            );
            assert_eq!(copy, p);
        }
        if valid["action"] == "check" && w["round"] == 2 {
            let mut changed = p.clone();
            changed["workflow"]["pod"]["result"] =
                json!(s(&w["pod"], "result").replace("Tuesday", "Wednesday"));
            let repeat = collaboration::request(&changed, "Review the handoff", e.live.as_ref())?;
            assert_eq!(repeat["script"]["pass"], false);
        }
        if valid["action"] == "verdict" {
            for (key, value) in [
                ("passed", json!(false)),
                ("reviewRevision", json!(1)),
                ("check", json!("")),
            ] {
                let mut copy = p.clone();
                copy["workflow"][key] = value;
                assert!(collaboration::accept(&mut copy, valid, e.live.as_ref()).is_err());
            }
            let mut copy = p.clone();
            copy["workflow"]["pod"]["result"] = json!("Replaced after review");
            assert!(collaboration::accept(&mut copy, valid, e.live.as_ref()).is_err());
        }
        let result = valid.clone();
        e.reply(job, Ok(result))?;
    }
    assert_eq!(project(&e)["workflow"]["status"], "succeeded");
    Ok(())
}

#[test]
fn stop_override_restart_timeout_and_rejection_fence_pending_replies() -> Result<()> {
    let (dir, mut e) = setup()?;
    save(&mut e, "scripted", 3)?;
    for action in [
        "takeOver",
        "stopWorkflow",
        "stopAll",
        "timeout",
        "restart",
        "reject",
        "blocked",
        "runtime error",
    ] {
        start(&mut e, "")?;
        let job = turn(&mut e)?;
        let result = request(&job)["script"].clone();
        let run = project(&e)["workflow"]["id"].take();
        match action {
            "timeout" => assert!(e.tick(now() + 1_800_000)?.is_empty()),
            "restart" => {
                drop(e);
                e = Engine::open(
                    Store::open(&dir.path().join("town"))?,
                    Companion::fixture("sim"),
                )?;
            }
            "reject" | "blocked" | "runtime error" => {
                let result = match action {
                    "reject" => Ok(json!({"action":"ask_user","text":"not recorded"})),
                    "blocked" => Ok(json!({"action":"blocked","reason":"Permission denied."})),
                    _ => Err(anyhow!("not recorded")),
                };
                e.reply(job, result)?;
                let p = project(&e);
                assert_eq!(p["workflow"]["status"], "blocked");
                assert!(!p.to_string().contains("not recorded"));
                continue;
            }
            _ => command(&mut e, json!({"type":action,"run":run}))?,
        }
        assert!(job.flight.cancel.load(Ordering::Acquire));
        start(&mut e, "")?;
        let before = project(&e);
        e.reply(job, Ok(result))?;
        assert_eq!(before, project(&e));
        command(&mut e, json!({"type":"stopAll"}))?;
    }
    Ok(())
}

#[test]
fn admission_rejects_stale_role_and_native_binding() -> Result<()> {
    let (dir, mut e) = setup()?;
    save(&mut e, "scripted", 3)?;
    let p = project(&e);
    let path = dir
        .path()
        .join("town/roles")
        .join(s(&p["agents"][1], "roleFile"));
    std::fs::write(path, "New instructions")?;
    assert!(start(&mut e, "").is_err());
    let mut p = e.store.get(s(&p, "id"))?;
    p["agents"][1]["threadId"] = json!("native");
    e.store.put(&p)?;
    assert!(save(&mut e, "codex", 3).is_err());
    Ok(())
}

#[test]
fn final_failed_review_allows_only_an_open_verdict() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "scripted", 3)?;
    start(&mut e, "")?;
    for _ in 0..48 {
        let job = turn(&mut e)?;
        let req = request(&job);
        let mut r = req["script"].clone();
        if r["action"] == "check" {
            r["pass"] = json!(false);
            r["text"] = json!("Insufficient evidence.");
        }
        if r["action"] == "verdict" {
            let mut p = project(&e);
            assert_eq!(p["workflow"]["round"], 2);
            assert_eq!(p["workflow"]["passed"], false);
            r["complete"] = json!(true);
            assert!(collaboration::accept(&mut p, &r, e.live.as_ref()).is_err());
            r["complete"] = json!(false);
            r["text"] = json!("Unable to verify criteria.");
            e.reply(job, Ok(r))?;
            break;
        }
        e.reply(job, Ok(r))?;
    }
    let p = project(&e);
    assert_eq!(p["workflow"]["status"], "failed");
    assert_eq!(p["workflow"]["projectComplete"], false);
    Ok(())
}

#[test]
fn cancelled_live_job_keeps_its_slot_until_return_and_replayed_stop_is_harmless() -> Result<()> {
    let (_dir, mut e) = setup()?;
    e.configured = true;
    save(&mut e, "codex", 3)?;
    start(&mut e, "mock-model")?;
    let prior = turn(&mut e)?;
    let p = project(&e);
    let stop = json!({"type":"stopWorkflow","project":p["id"],"commandId":Uuid::new_v4().to_string(),"run":p["workflow"]["id"]});
    e.action(&stop)?;
    assert!(prior.flight.cancel.load(Ordering::Acquire));
    assert!(start(&mut e, "mock-model").is_err());
    e.reply(prior, Err(anyhow!("cancelled")))?;
    start(&mut e, "mock-model")?;
    let next = turn(&mut e)?;
    e.action(&stop)?;
    assert!(!next.flight.cancel.load(Ordering::Acquire));
    assert!(workflow::active(&project(&e)));
    Ok(())
}

#[test]
fn turn_memory_is_scoped_and_workflow_memories_are_available_later() -> Result<()> {
    let (_dir, mut e) = setup()?;
    let p = project(&e);
    let chief = s(&p["agents"][0], "id").to_owned();
    let builder = s(&p["agents"][1], "id").to_owned();
    for (owner, text) in [
        ("", "Orchard shared calendar"),
        (chief.as_str(), "Orchard chief convention"),
        (builder.as_str(), "Orchard private builder convention"),
    ] {
        command(
            &mut e,
            json!({"type":"memorySave","owner":owner,"kind":"fact","text":text,"id":""}),
        )?;
    }
    save(&mut e, "scripted", 3)?;
    start(&mut e, "")?;
    let job = turn(&mut e)?;
    let input = &request(&job)["input"];
    let memory = input["memory"].to_string();
    assert!(memory.contains("Orchard shared calendar"));
    assert!(memory.contains("Orchard chief convention"));
    assert!(!input.to_string().contains("private builder"));
    let plan = request(&job)["script"].clone();
    e.reply(job, Ok(plan))?;
    let job = turn(&mut e)?;
    let input = &request(&job)["input"];
    assert_eq!(input["actor"], builder);
    assert!(!input.to_string().contains("chief convention"));
    assert!(input["memory"].to_string().contains("private builder"));
    let agenda = project(&e)["workflow"]["meeting"]["agenda"].take();
    assert!(
        input["memory"]
            .to_string()
            .contains(agenda.as_str().unwrap())
    );
    Ok(())
}

#[test]
fn demo_and_live_recall_are_independent_across_edits_deletions_and_duplicate_facts() -> Result<()> {
    let (_dir, mut e) = setup()?;
    e.configured = true;
    let team = &project(&e)["agents"];
    command(
        &mut e,
        json!({"type":"memorySave","id":"","owner":"","kind":"fact","text":"Orchard manual calendar"}),
    )?;
    command(
        &mut e,
        json!({"type":"memorySave","id":"","owner":team[1]["id"],"kind":"fact","text":"Orchard personal calendar"}),
    )?;

    // Only the mode and first response change. No live job is executed.
    for (mode, agenda, expected, excluded) in [
        (
            "scripted",
            "Orchard sample claim",
            "",
            "Orchard production claim",
        ),
        (
            "codex",
            "Orchard production claim",
            "",
            "Orchard sample claim",
        ),
        (
            "scripted",
            "Orchard identical fact",
            "Orchard sample claim",
            "Orchard production claim",
        ),
        (
            "codex",
            "Orchard identical fact",
            "Orchard production claim",
            "Orchard sample claim",
        ),
    ] {
        save(&mut e, mode, 3)?;
        start(&mut e, "mock-model")?;
        let job = turn(&mut e)?;
        let recall = request(&job)["input"]["memory"].to_string();
        assert!(recall.contains("Orchard manual calendar"));
        assert!(!recall.contains("personal calendar"));
        assert!(!recall.contains(excluded));
        let view = project(&e);
        let recall_from_settings =
            crate::memory::retrieve(&view, s(&view["workflow"], "chief"), "Orchard", 4000)
                .to_string();
        assert!(!recall_from_settings.contains(excluded));
        assert!(recall_from_settings.contains(expected));
        assert!(recall.contains(expected));
        let plan = json!({"action":"plan","agenda":agenda,"reviewer":team[2]["id"],"to":team[1]["id"],"text":"Discuss the plan."});
        e.reply(job, Ok(plan))?;
        let p = project(&e);
        let visible = rows(&p, "memories")
            .iter()
            .find(|m| {
                m["text"] == agenda
                    && m["owner"] == ""
                    && s(m, "source").starts_with("demo:") == (mode == "scripted")
            })
            .unwrap();
        assert!(s(visible, "source").contains(s(&p["workflow"], "id")));
        command(
            &mut e,
            json!({"type":"stopWorkflow","run":p["workflow"]["id"]}),
        )?;
    }

    let p = project(&e);
    let demo = rows(&p, "memories")
        .iter()
        .find(|m| {
            m["text"] == "Orchard identical fact"
                && m["owner"] == ""
                && s(m, "source").starts_with("demo:")
        })
        .unwrap();
    command(
        &mut e,
        json!({"type":"memorySave","id":demo["id"],"owner":"","revision":1,"kind":"fact","text":"Orchard demo correction"}),
    )?;
    let p = project(&e);
    let edited = rows(&p, "memories")
        .iter()
        .find(|m| m["id"] == demo["id"])
        .unwrap();
    assert_eq!(edited["text"], "Orchard demo correction");
    assert_eq!(edited["source"], demo["source"]);
    command(
        &mut e,
        json!({"type":"memoryDelete","id":demo["id"],"owner":"","revision":2,"confirmed":true}),
    )?;
    let stored = e.store.get(s(&p, "id"))?;
    assert!(rows(&stored, "forgotten").is_empty());
    assert!(
        !rows(&stored, "demoMemories")
            .iter()
            .any(|m| m["id"] == demo["id"])
    );
    assert!(
        rows(&stored, "memories")
            .iter()
            .any(|m| m["owner"] == "" && m["text"] == "Orchard identical fact")
    );
    assert!(
        rows(&stored, "memories")
            .iter()
            .all(|m| !s(m, "source").starts_with("demo:"))
    );
    save(&mut e, "codex", 3)?;
    start(&mut e, "mock-model")?;
    let job = turn(&mut e)?;
    let packet = request(&job)["input"].to_string();
    assert!(packet.contains("Orchard identical fact"));
    assert!(!packet.contains("demo:"));
    Ok(())
}

#[test]
fn full_memory_blocks_atomically_and_does_not_consume_other_modes_capacity() -> Result<()> {
    for (mode, key, other) in [
        ("codex", "memories", "scripted"),
        ("scripted", "demoMemories", "codex"),
    ] {
        let (_dir, mut e) = setup()?;
        e.configured = true;
        let mut p = e.store.get(s(&project(&e), "id"))?;
        let item = json!({"id":Uuid::new_v4().to_string(),"project":p["id"],"text":"Placeholder","source":"manual","kind":"fact","owner":""});
        p[key] = Value::Array(vec![item; crate::memory::MAX_RECORDS - 1]);
        e.store.put(&p)?;
        save(&mut e, mode, 3)?;
        start(&mut e, "mock-model")?;
        let job = turn(&mut e)?;
        let plan = json!({"action":"plan","agenda":"Two writes must fit","reviewer":p["agents"][2]["id"],"to":p["agents"][1]["id"],"text":"Discuss the plan."});
        e.reply(job, Ok(plan.clone()))?;
        let blocked = e.store.get(s(&p, "id"))?;
        assert_eq!(blocked[key], p[key]);
        assert!(s(&blocked["workflow"], "summary").contains("Memory full"));
        assert_eq!(blocked["workflow"]["status"], "blocked");
        assert_eq!(blocked["workflow"]["turn"], 0);
        assert!(rows(&blocked["workflow"], "mail").is_empty());
        save(&mut e, other, 3)?;
        start(&mut e, "mock-model")?;
        let job = turn(&mut e)?;
        e.reply(job, Ok(plan))?;
        assert_eq!(project(&e)["workflow"]["turn"], 1);
    }
    Ok(())
}

#[test]
fn credentials_never_enter_shared_inputs_or_evidence() -> Result<()> {
    let (dir, mut e) = setup()?;
    let p = project(&e);
    let ids = rows(&p, "agents")
        .iter()
        .map(|a| &a["id"])
        .collect::<Vec<_>>();
    let forbidden = "DB_PASS=synthetic";
    let bad = json!({"type":"saveBrief","mode":"codex","revision":null,"members":ids,"objective":"Write","context":forbidden,"criteria":"Review"});
    assert!(command(&mut e, bad).is_err());
    let path = dir
        .path()
        .join("town/roles")
        .join(s(&p["agents"][1], "roleFile"));
    std::fs::write(&path, forbidden)?;
    assert!(save(&mut e, "codex", 3).is_err());
    std::fs::write(path, "Draft the handoff")?;
    save(&mut e, "scripted", 3)?;
    start(&mut e, "")?;
    for _ in 0..48 {
        let job = turn(&mut e)?;
        let p = project(&e);
        let valid = request(&job)["script"].clone();
        for key in ["text", "agenda", "artifact", "result", "goal", "decision"] {
            if valid.get(key).is_some() {
                let mut invalid = valid.clone();
                invalid[key] = json!(forbidden);
                let mut copy = p.clone();
                assert!(collaboration::accept(&mut copy, &invalid, e.live.as_ref()).is_err());
                assert_eq!(p, copy);
            }
        }
        if valid["action"] == "integrate" {
            let mut invalid = valid;
            invalid["result"] = json!(forbidden);
            e.reply(job, Ok(invalid))?;
            break;
        }
        e.reply(job, Ok(valid))?;
    }
    let stored = e.store.get(s(&p, "id"))?;
    assert_eq!(stored["workflow"]["status"], "blocked");
    assert!(!stored.to_string().contains(forbidden));
    Ok(())
}

#[test]
fn signed_in_workflow_uses_exact_consent_and_saves_only_verified_counts() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "chatgpt", 3)?;
    assert!(!e.configured);
    assert!(e.tick(now())?.is_empty());
    let model = runtime::signed_in::MODEL;
    for provider in [Value::Null, json!("codex"), json!("scripted")] {
        let mut stale = start_command(&e, model, 20);
        stale["confirmProvider"] = provider;
        assert!(command(&mut e, stale).is_err());
    }
    assert!(start(&mut e, "mock-model").is_err());
    start(&mut e, model)?;
    for n in 1..=20 {
        let job = turn(&mut e)?;
        let req = request(&job);
        assert!(job.flight.live);
        assert_eq!(req["mode"], "chatgpt");
        assert_eq!(req["model"], model);
        assert!(req.get("script").is_none());
        assert!(s(req, "instructions").contains("internal AgentVille records"));
        let p = project(&e);
        let w = &p["workflow"];
        assert_eq!(w["dispatched"], n);
        let answer = collaboration::fixture_reply(w, &req["input"])?;
        let result = json!({"answer":answer,"usage":{"inputTokens":100+n,"cachedInputTokens":20,"outputTokens":12}});
        e.reply(job.clone(), Ok(result.clone()))?;
        e.reply(job, Ok(result))?;
        let p = project(&e);
        let w = &p["workflow"];
        assert_eq!(rows(w, "usage").len(), n);
        assert_eq!(
            w["usage"][n - 1],
            json!({"turn":n,"inputTokens":100+n,"cachedInputTokens":20,"outputTokens":12})
        );
        assert_eq!(w["turn"], n);
        if !workflow::active(&p) {
            assert_eq!(w["projectComplete"], true);
            assert!(e.tick(now())?.is_empty());
            return Ok(());
        }
    }
    panic!("No signed-in verdict");
}

#[test]
fn safety_blocks_and_requests_are_final_even_with_turns_left() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "chatgpt", 4)?;
    for answer in [
        json!({"action":"blocked","reason":"Sandbox unavailable."}),
        json!({"action":"blocked","reason":"Permission required."}),
        json!({"action":"blocked","reason":"Locked test file."}),
        json!({"action":"blocked","reason":"Which file should I edit?"}),
        json!({"action":"blocked","reason":"Need user input."}),
        json!({"action":"blocked","reason":"password=synthetic"}),
        json!({"action":"blocked","questions":[]}),
        json!({"action":"plan","request_user_input":{}}),
        json!({"action":"ask_user"}),
    ] {
        start(&mut e, runtime::signed_in::MODEL)?;
        let job = turn(&mut e)?;
        let result = runtime::signed_in::fixture_record(request(&job), &answer);
        e.reply(job, result)?;
        assert!(e.tick(now())?.is_empty());
        let p = project(&e);
        let w = &p["workflow"];
        assert_eq!(w["status"], "blocked");
        assert_eq!(w["projectComplete"], false);
        assert_eq!(w["dispatched"], 1);
        assert_eq!(w["mail"], json!([]));
        assert!(!p.to_string().contains("password=synthetic"));
    }
    Ok(())
}

#[test]
fn second_block_in_opening_exchange_becomes_a_concern_and_reaches_a_verdict() -> Result<()> {
    let reason = "Blocked by missing test expectations.";
    let fallback = "Teammate blocked again without a valid reason.";
    for (blocked_step, block, expected) in [
        (
            "contribute",
            json!({"action":"blocked","reason":reason}),
            reason,
        ),
        ("reply", json!({"action":"blocked","reason":reason}), reason),
        ("contribute", json!({"action":"blocked"}), fallback),
        ("reply", json!({"action":"blocked","reason":"  "}), fallback),
    ] {
        let (_dir, mut e) = setup()?;
        save(&mut e, "chatgpt", 4)?;
        start(&mut e, runtime::signed_in::MODEL)?;
        let mut blocks = 0;
        let mut decided = false;
        while workflow::active(&project(&e)) {
            let job = turn(&mut e)?;
            let input = &request(&job)["input"];
            let w = &project(&e)["workflow"];
            let mut answer = collaboration::fixture_reply(w, input)?;
            if input["action"] == blocked_step && blocks < 2 {
                if blocks == 1 {
                    let prompt = if expected == reason {
                        reason
                    } else {
                        "supply a short reason"
                    };
                    assert!(s(input, "retry").contains(prompt));
                    assert!(s(w, "summary").contains(prompt));
                }
                blocks += 1;
                let result = runtime::signed_in::fixture_record(request(&job), &block);
                e.reply(job, result)?;
                continue;
            } else if input["action"] == "decide" {
                assert_eq!(w["mail"][0]["status"], "concern");
                assert_eq!(rows(input, "contributions").len(), 3);
                assert_eq!(input["contributions"][0]["concern"], expected);
                assert_eq!(w["turn"], rows(w, "usage").len());
                assert_eq!(w["dispatched"], rows(w, "usage").len() + 1);
                assert!(input["retry"].is_null());
                decided = true;
            } else if input["action"] == "check" {
                answer["pass"] = json!(true);
            }
            e.reply(job, Ok(signed_in_reply(answer)))?;
        }
        assert!(decided);
        assert_eq!(project(&e)["workflow"]["status"], "succeeded");
    }
    Ok(())
}

#[test]
fn exhausted_worker_step_and_failed_review_share_one_replan() -> Result<()> {
    for repeat in [false, true] {
        let (_dir, mut e) = setup()?;
        save(&mut e, "chatgpt", 4)?;
        let cmd = start_command(&e, runtime::signed_in::MODEL, 30);
        command(&mut e, cmd)?;
        let mut replans = 0;
        while workflow::active(&project(&e)) {
            let job = turn(&mut e)?;
            let input = &request(&job)["input"];
            let w = &project(&e)["workflow"];
            let mut answer = collaboration::fixture_reply(w, input)?;
            match s(input, "action") {
                "work" if repeat || w["round"] == 1 => {
                    answer = json!({"action":"blocked","reason":"Missing specs."});
                }
                "replan" => {
                    replans += 1;
                    assert_eq!(input["actor"], input["chief"]);
                    assert_eq!(input["setback"]["action"], "work");
                    assert!(s(&input["setback"], "reason").contains("Missing specs."));
                }
                "check" => answer["pass"] = json!(false),
                _ => {}
            }
            e.reply(job, Ok(signed_in_reply(answer)))?;
        }
        let w = &project(&e)["workflow"];
        assert_eq!(replans, 1);
        assert_eq!(w["round"], 2);
        assert_eq!(w["status"], if repeat { "blocked" } else { "failed" });
        assert_eq!(w["projectComplete"], false);
        assert_eq!(w["dispatched"], rows(w, "usage").len());
        assert!(e.tick(now())?.is_empty());
    }
    Ok(())
}

fn signed_in_reply(answer: Value) -> Value {
    json!({"answer":answer,"usage":{"inputTokens":100,"cachedInputTokens":20,"outputTokens":12}})
}

#[test]
fn opening_mail_and_reasonless_block_recover_on_a_counted_turn() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "chatgpt", 4)?;
    start(&mut e, runtime::signed_in::MODEL)?;
    let plan = turn(&mut e)?;
    let team = &request(&plan)["input"]["team"];
    let answer = json!({
        "action":"plan",
        "agenda":"Implement the two requested operator fixes: line_total multiplies price by units; shipping_fee is 0 at 5000 cents or more, otherwise 450. Keep functions and tests intact; validate both fixes together with the supplied unittest command.",
        "reviewer":team[2]["id"],
        "text":"Please review the completed two-operator changes independently against the objective and criteria. Check that the fixes work together and the three tests pass; report any issue without changing code.",
        "to":team[1]["id"]
    });
    let result = runtime::signed_in::fixture_record(request(&plan), &answer);
    e.reply(plan, result)?;
    let job = turn(&mut e)?;
    let input = &request(&job)["input"];
    assert_eq!(input["action"], "contribute");
    assert_eq!(input["stage"], "meeting");
    assert!(s(request(&job), "instructions").contains("No work exists yet"));
    assert!(s(&input["mail"][0], "text").contains("suggest a plan"));
    assert!(!input.to_string().contains("review the completed"));
    let before = project(&e);
    let response = runtime::signed_in::fixture_record(request(&job), &json!({"action":"blocked"}))?;
    e.reply(job.clone(), Ok(response))?;
    let after = project(&e);
    let w = &after["workflow"];
    assert_eq!(w["status"], "running");
    assert_eq!(w["turn"], 2);
    assert_eq!(w["dispatched"], 2);
    assert_eq!(w["usage"][1]["turn"], 2);
    for field in ["actor", "phase", "mail", "meeting", "pod"] {
        assert_eq!(w[field], before["workflow"][field], "{field}");
    }
    assert_eq!(after["memories"], before["memories"]);
    let retry = turn(&mut e)?;
    let packet = &request(&retry)["input"];
    assert_eq!(packet["action"], input["action"]);
    assert_eq!(packet["actor"], input["actor"]);
    assert!(s(packet, "retry").contains("reason"));
    let corrected =
        json!({"action":"contribute","text":"Plan separate changes and run the supplied tests."});
    let result = runtime::signed_in::fixture_record(request(&retry), &corrected);
    e.reply(retry, result)?;
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(w["turn"], 3);
    assert_eq!(w["dispatched"], 3);
    assert_eq!(rows(w, "usage").len(), 3);
    assert_eq!(w["meeting"]["contributions"][0]["text"], corrected["text"]);
    assert_eq!(w["mail"][0]["status"], "delivered");
    assert_eq!(request(&turn(&mut e)?)["input"]["action"], "reply");
    Ok(())
}

#[test]
fn rejected_contribution_cannot_deliver_or_send_mail() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "chatgpt", 4)?;
    start(&mut e, runtime::signed_in::MODEL)?;
    let plan = turn(&mut e)?;
    let answer = collaboration::fixture_reply(&project(&e)["workflow"], &request(&plan)["input"])?;
    e.reply(plan, Ok(signed_in_reply(answer)))?;
    let job = turn(&mut e)?;
    let input = &request(&job)["input"];
    assert_eq!(input["canSend"], true);
    let before = project(&e);
    let bad = json!({"action":"contribute","mail":{"to":input["reviewer"],"text":"Rejected message."},"text":" "});
    e.reply(job, Ok(signed_in_reply(bad)))?;
    let p = project(&e);
    let w = &p["workflow"];
    assert_eq!(w["status"], "running");
    assert_eq!(w["mail"], before["workflow"]["mail"]);
    assert_eq!(w["meeting"], before["workflow"]["meeting"]);
    assert_eq!(p["memories"], before["memories"]);
    assert!(!p.to_string().contains("Rejected message."));
    let retry = turn(&mut e)?;
    assert!(s(&request(&retry)["input"], "retry").contains("Invalid text"));
    let response = signed_in_reply(crate::tests::orchard_contribution_without_text());
    e.reply(retry, Ok(response))?;
    assert_eq!(project(&e)["workflow"]["status"], "blocked");
    assert!(e.tick(now())?.is_empty());
    Ok(())
}

#[test]
fn signed_in_and_api_share_a_live_slot_even_when_stopping() -> Result<()> {
    for (first, second) in [("chatgpt", "codex"), ("codex", "chatgpt")] {
        let (_dir, mut e) = setup()?;
        e.configured = true;
        let model = |mode| {
            if mode == "chatgpt" {
                runtime::signed_in::MODEL
            } else {
                "mock-model"
            }
        };
        save(&mut e, first, 3)?;
        start(&mut e, model(first))?;
        let other = create_project(&e.store, "Second")?;
        let ids = rows(&other, "agents")[..3]
            .iter()
            .map(|a| &a["id"])
            .collect::<Vec<_>>();
        e.action(&json!({"type":"saveBrief","commandId":Uuid::new_v4().to_string(),"project":other["id"],
            "mode":second,"members":ids,"objective":"Brief","context":"Other project","criteria":"Pass"}))?;
        let other = e.store.get(s(&other, "id"))?;
        let begin = json!({"type":"startWorkflow","project":other["id"],"commandId":Uuid::new_v4().to_string(),
            "revision":other["brief"]["revision"],"previous":null,"confirmed":true,"confirmProvider":second,
            "confirmModel":model(second),"turnLimit":1,"reviewId":collaboration::review_id(&other,&Value::Null,model(second),1)});
        assert!(e.action(&begin).is_err());
        let job = turn(&mut e)?;
        command(
            &mut e,
            json!({"type":"stopWorkflow","run":request(&job)["input"]["run"]}),
        )?;
        assert!(job.execute(&e.client).is_err());
        assert!(e.action(&begin).is_err());
        e.reply(job, Err(anyhow!("cancelled")))?;
        e.action(&begin)?;
        let job = turn(&mut e)?;
        assert_eq!(request(&job)["mode"], second);
        e.reply(job, Err(anyhow!("synthetic private server message")))?;
        assert!(e.tick(now())?.is_empty());
        let stopped = e.store.get(s(&other, "id"))?;
        assert_eq!(stopped["workflow"]["dispatched"], 1);
        assert_eq!(stopped["workflow"]["status"], "blocked");
        assert!(
            !stopped
                .to_string()
                .contains("synthetic private server message")
        );
    }
    Ok(())
}

#[test]
fn signed_in_dispatch_is_single_use_and_cannot_fall_back_to_api() -> Result<()> {
    let (_dir, mut e) = setup()?;
    e.configured = true;
    save(&mut e, "chatgpt", 3)?;
    start(&mut e, runtime::signed_in::MODEL)?;
    let job = turn(&mut e)?;
    // The test build refuses to look up a real CLI or account.
    let result = job.execute(&e.client);
    assert_eq!(
        result.as_ref().unwrap_err().to_string(),
        "Tests require a synthetic app-server."
    );
    assert_eq!(
        job.clone().execute(&e.client).unwrap_err().to_string(),
        "Turn already dispatched."
    );
    e.reply(job, result)?;
    assert!(e.tick(now())?.is_empty());
    assert_eq!(project(&e)["workflow"]["status"], "blocked");
    Ok(())
}

#[test]
fn missing_or_invalid_signed_in_usage_blocks_the_turn_without_delivering_mail() -> Result<()> {
    let (_dir, mut e) = setup()?;
    save(&mut e, "chatgpt", 3)?;
    for usage in [
        Value::Null,
        json!({"inputTokens":4,"cachedInputTokens":5,"outputTokens":1}),
    ] {
        start(&mut e, runtime::signed_in::MODEL)?;
        let job = turn(&mut e)?;
        let answer =
            collaboration::fixture_reply(&project(&e)["workflow"], &request(&job)["input"])?;
        e.reply(job, Ok(json!({"answer":answer,"usage":usage})))?;
        let w = &project(&e)["workflow"];
        assert_eq!(w["status"], "blocked");
        assert_eq!(w["dispatched"], 1);
        assert_eq!(w["usage"], json!([]));
        assert_eq!(w["mail"], json!([]));
        assert!(e.tick(now())?.is_empty());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod coding;
