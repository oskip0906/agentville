//! Drive the same committed state machine used by the desktop. Native work is
//! never executed here. The tests supply receipts at explicit race boundaries.
use super::*;
use engine::Effect;
use serde_json::json;
use tempfile::{TempDir, tempdir};
use uuid::Uuid;

pub(crate) fn orchard_contribution_without_text() -> Value {
    json!({
        "action":"contribute",
        "agenda":"Owner line — Marlow. Opening day line — Tuesday.",
        "goal":"Create exactly two distinct lines: one naming Marlow as owner, one stating Tuesday as opening day.",
        "artifact":"Owner: Marlow.\nOpens: Tuesday.",
        "result":"The two-line handoff names Marlow as owner and Tuesday as opening day, with no additional facts."
    })
}

fn setup(mode: &'static str) -> Result<(TempDir, Engine, Value)> {
    let dir = tempdir()?;
    let mut e = Engine::open(
        Store::open(&dir.path().join("data"))?,
        Companion::fixture(mode),
    )?;
    let mut p = e.state("")?["project"].take();
    if mode != "sim" {
        apply(&mut e, &p, json!({"type":"bind","t3Project":"native"}))?;
        apply(
            &mut e,
            &p,
            json!({"type":"saveAgent","agent":p["agents"][0]["id"],"name":"Ada","chief":true,"role":"Lead","instructions":"Review","memory":"private","provider":"custom","model":"model"}),
        )?;
        p = e.state("")?["project"].take();
    }
    Ok((dir, e, p))
}
fn command(p: &Value, mut c: Value) -> Value {
    c["commandId"] = json!(Uuid::new_v4().to_string());
    c["project"] = p["id"].clone();
    if c.get("agent").is_none() {
        c["agent"] = p["agents"][0]["id"].clone();
    }
    c
}
fn apply(e: &mut Engine, p: &Value, c: Value) -> Result<Vec<Job>> {
    Ok(e.action(&command(p, c))?.1)
}
fn run(p: &Value) -> Value {
    command(
        p,
        json!({"type":"run","text":"Organize","confirmed":true,"contextId":p["agents"][0]["contextId"]}),
    )
}
fn agent(e: &Engine) -> Value {
    e.state("").unwrap()["project"]["agents"][0].take()
}
fn one(mut jobs: Vec<Job>) -> Job {
    assert_eq!(jobs.len(), 1);
    jobs.pop().unwrap()
}
fn idle() -> Value {
    json!({"status":"completed","threadId":"thread","latestRunId":"run","pendingRequestCount":0})
}
fn receipt() -> Value {
    json!({"threadId":"thread","runId":"run"})
}

#[test]
fn projects_reopen_with_versioned_roles_and_exclusive_ownership() -> Result<()> {
    let (dir, mut e, p) = setup("sim")?;
    let base = dir.path().join("data");
    let original = base.join("roles").join(s(&p["agents"][1], "roleFile"));
    std::fs::write(&original, "External note")?;
    assert_eq!(
        e.state("")?["project"]["agents"][1]["instructions"],
        "External note"
    );
    apply(
        &mut e,
        &p,
        json!({"type":"saveAgent","agent":p["agents"][1]["id"],"chief":true,"name":"Kit","role":"Lead","provider":"sim","memory":"private","instructions":"New note"}),
    )?;
    assert_eq!(std::fs::read_to_string(original)?, "External note");
    apply(&mut e, &p, json!({"type":"saveMemory","memory":"common"}))?;
    apply(&mut e, &p, json!({"type":"createProject","name":"Orchard"}))?;
    drop(e);
    let e = Engine::open(Store::open(&base)?, Companion::fixture("sim"))?;
    let state = e.state("")?;
    let a = rows(&state["project"], "agents");
    assert_eq!(a.iter().filter(|v| v["chief"] == true).count(), 1);
    assert_eq!(a[1]["instructions"], "New note");
    assert_eq!(a[1]["memory"], "private");
    assert_eq!(a[1]["chief"], true);
    assert_eq!(state["project"]["memory"], "common");
    let other = e.state(s(&state["projects"][1], "id"))?;
    assert_eq!(other["project"]["memory"], "");
    assert_ne!(other["project"]["agents"][0]["id"], a[0]["id"]);
    Ok(())
}
#[test]
fn receipts_mail_decisions_and_fifo_pods() -> Result<()> {
    let (_dir, mut e, p) = setup("sim")?;
    let id = &p["agents"][0]["id"];
    let mut c = command(
        &p,
        json!({"type":"mail","from":"human","to":id,"text":"Hello"}),
    );
    e.action(&c)?;
    e.action(&c)?;
    c["text"] = json!("Different");
    assert!(e.action(&c).is_err());
    let mail = e.state("")?["project"]["mail"].take();
    assert_eq!(mail.as_array().unwrap().len(), 1);
    apply(&mut e, &p, json!({"type":"read","id":mail[0]["id"]}))?;
    apply(
        &mut e,
        &p,
        json!({"type":"meeting","agenda":"Plan","members":[id]}),
    )?;
    let decision =
        json!({"type":"decide","id":e.state("")?["project"]["meetings"][0]["id"],"decision":"Yes"});
    apply(&mut e, &p, decision.clone())?;
    assert!(apply(&mut e, &p, decision).is_err());
    for name in ["A", "B", "C"] {
        apply(
            &mut e,
            &p,
            json!({"type":"pod","name":name,"members":[id],"objective":"Build"}),
        )?;
    }
    let first = e.state("")?["project"]["pods"][0]["id"].take();
    apply(&mut e, &p, json!({"type":"release","id":first}))?;
    let p = e.state("")?["project"].take();
    assert_eq!(p["pods"][1]["name"], "C");
    assert_eq!(p["mail"][0]["read"], true);
    Ok(())
}
#[test]
fn offline_capacity_redirect_queue_and_stop() -> Result<()> {
    let (_dir, mut e, p) = setup("sim")?;
    for i in 0..3 {
        let result = apply(
            &mut e,
            &p,
            json!({"type":"run","text":"Sim","agent":p["agents"][i]["id"]}),
        );
        assert_eq!(result.is_ok(), i < 2);
    }
    apply(&mut e, &p, json!({"type":"queue","text":"Later"}))?;
    apply(&mut e, &p, json!({"type":"steer","text":"Instead"}))?;
    let started = agent(&e)["started"].as_u64().unwrap();
    assert!(e.tick(started + 7999)?.is_empty());
    assert_eq!(agent(&e)["status"], "running");
    e.tick(started + 8000)?;
    assert_eq!(agent(&e)["status"], "queued");
    assert!(s(&agent(&e), "output").contains("Instead"));
    apply(&mut e, &p, json!({"type":"steer","text":"Earlier"}))?;
    assert_eq!(agent(&e)["queue"], json!(["Earlier", "Later"]));
    apply(&mut e, &p, json!({"type":"stopAll"}))?;
    assert_eq!(agent(&e)["queue"], json!([]));
    Ok(())
}
#[test]
fn consent_pins_external_role_and_blocks_changed_context() -> Result<()> {
    let (dir, mut e, p) = setup("cli")?;
    let mut no = run(&p);
    no["confirmed"] = json!(false);
    assert!(e.action(&no).is_err());
    std::fs::write(
        dir.path()
            .join("data/roles")
            .join(s(&agent(&e), "roleFile")),
        "Different instructions",
    )?;
    assert!(e.action(&run(&p)).is_err());
    Ok(())
}
#[test]
fn stop_before_preflight_fences_delivery() -> Result<()> {
    let (_dir, mut e, p) = setup("cli")?;
    let c = run(&p);
    let check = one(e.action(&c)?.1);
    apply(&mut e, &p, json!({"type":"stop","attempt":c["commandId"]}))?;
    assert!(e.reply(check, Ok(idle()))?.is_empty());
    assert_eq!(agent(&e)["status"], "stopped");
    assert!(e.action(&c)?.1.is_empty());
    Ok(())
}
#[test]
fn cli_pending_work_and_late_receipt_fail_closed() -> Result<()> {
    let (_dir, mut e, p) = setup("cli")?;
    let check = one(e.action(&run(&p))?.1);
    let mut busy = idle();
    busy["pendingRequestCount"] = json!(1);
    assert!(e.reply(check, Ok(busy))?.is_empty());
    assert_eq!(agent(&e)["status"], "blocked");
    let c = run(&p);
    let check = one(e.action(&c)?.1);
    let send = one(e.reply(check, Ok(idle()))?);
    assert!(
        matches!(&send.effect,Effect::Deliver(prompt) if prompt.contains("Organize")&&prompt.contains("private"))
    );
    apply(&mut e, &p, json!({"type":"stop","attempt":c["commandId"]}))?;
    let reconcile = json!({"type":"reconcile","attempt":c["commandId"],"confirmed":true});
    assert!(apply(&mut e, &p, reconcile.clone()).is_err());
    e.reply(send, Ok(receipt()))?;
    assert_eq!(agent(&e)["status"], "unknown");
    let check = one(apply(&mut e, &p, reconcile)?);
    e.reply(check, Ok(idle()))?;
    assert_eq!(agent(&e)["status"], "idle");
    Ok(())
}
#[test]
fn stop_during_launch_interrupts_once_and_waits_for_matching_terminal_state() -> Result<()> {
    let (_dir, mut e, p) = setup("mcp")?;
    let c = run(&p);
    let launch = one(e.action(&c)?.1);
    let stop = json!({"type":"stop","attempt":c["commandId"]});
    assert!(apply(&mut e, &p, stop.clone())?.is_empty());
    let interrupt = one(e.reply(launch, Ok(receipt()))?);
    assert_eq!(interrupt.effect, Effect::Interrupt);
    assert!(apply(&mut e, &p, stop)?.is_empty());
    e.reply(interrupt, Ok(json!(true)))?;
    assert_eq!(agent(&e)["status"], "waiting");
    let poll = one(e.tick(now())?);
    let mut value = idle();
    value["status"] = json!("interrupted");
    e.reply(poll, Ok(value))?;
    assert_eq!(agent(&e)["status"], "stopped");
    Ok(())
}
#[test]
fn uncertain_launch_never_replayed_on_restart() -> Result<()> {
    let (dir, mut e, p) = setup("mcp")?;
    let c = run(&p);
    one(e.action(&c)?.1);
    drop(e);
    let mut e = Engine::open(
        Store::open(&dir.path().join("data"))?,
        Companion::fixture("mcp"),
    )?;
    assert!(e.tick(now())?.is_empty());
    assert_eq!(agent(&e)["status"], "unknown");
    assert!(e.action(&c)?.1.is_empty());
    assert!(e.action(&run(&p)).is_err());
    let lookup = one(apply(
        &mut e,
        &p,
        json!({"type":"reconcile","confirmed":true,"attempt":c["commandId"]}),
    )?);
    assert_eq!(lookup.effect, Effect::Reconcile);
    e.reply(lookup, Ok(idle()))?;
    assert_eq!(agent(&e)["threadId"], "thread");
    Ok(())
}
#[test]
fn monitor_rejects_unrelated_run() -> Result<()> {
    let (_dir, mut e, p) = setup("mcp")?;
    let launch = one(e.action(&run(&p))?.1);
    e.reply(launch, Ok(receipt()))?;
    let poll = one(e.tick(now())?);
    let mut other = idle();
    other["latestRunId"] = json!("unrelated");
    e.reply(poll, Ok(other))?;
    assert_eq!(agent(&e)["status"], "unknown");
    Ok(())
}
#[test]
fn uncertain_steer_during_stop_holds_live_slot() -> Result<()> {
    let (_dir, mut e, p) = setup("mcp")?;
    let c = run(&p);
    let launch = one(e.action(&c)?.1);
    e.reply(launch, Ok(receipt()))?;
    let check = one(apply(
        &mut e,
        &p,
        json!({"type":"steer","text":"Shift","confirmed":true,"runId":"run"}),
    )?);
    let send=one(e.reply(check,Ok(json!({"latestRunId":"run","activeRunId":"run","status":"running","pendingRequestCount":0})))?);
    let interrupt = one(apply(
        &mut e,
        &p,
        json!({"type":"stop","attempt":c["commandId"]}),
    )?);
    e.reply(interrupt, Ok(json!(true)))?;
    assert!(e.tick(now())?.is_empty());
    e.reply(send, Err(anyhow::anyhow!("wrong receipt")))?;
    assert_eq!(agent(&e)["status"], "unknown");
    Ok(())
}

mod workflows;
