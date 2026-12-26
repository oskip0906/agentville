//! A serial workflow reserves one turn and its entire team. Queue calculations
//! stay local. Collaboration goes through the separate turn coordinator.
use crate::{
    collaboration::coding,
    engine::{rows, s},
    team::{busy, clean, event, members},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

pub fn active(p: &Value) -> bool {
    p["workflow"]["status"] == "running"
}

pub fn reserved(p: &Value, id: &str) -> bool {
    active(p)
        && rows(&p["workflow"]["brief"], "members")
            .iter()
            .any(|v| v == id)
}

fn roster(p: &Value, c: &Value) -> Result<Vec<Value>> {
    let ids = members(p, c, 32)?;
    let agents = rows(p, "agents");
    ensure!(ids.len() >= 2, "Choose a Chief and at least one teammate.");
    ensure!(
        agents.iter().filter(|a| a["chief"] == true).count() == 1,
        "The project needs exactly one Chief."
    );
    if collaborative(c) {
        ensure!(
            ids.len() >= 3,
            "Choose a Chief and at least two teammates for independent review."
        );
    }
    let mut team = Vec::new();
    for id in ids {
        let a = agents
            .iter()
            .find(|a| a["id"] == id)
            .context("Resident missing.")?;
        if collaborative(c) {
            for field in ["name", "role"] {
                crate::memory::check_credentials(s(a, field))?;
            }
            ensure!(
                local(a),
                "Collaboration requires local identities without T3 bindings."
            );
        }
        team.push(json!({
            "id":id, "name":a["name"], "role":a["role"], "chief":a["chief"],
            "provider":a["provider"], "model":a["model"], "transport":a["transport"]
        }));
    }
    ensure!(
        team.iter().any(|a| a["chief"] == true),
        "Include the project Chief."
    );
    team.sort_by_key(|a| a["chief"] != true);
    Ok(team)
}

// Existing "codex" briefs always use the explicit API-key route.
pub fn live(b: &Value) -> bool {
    matches!(s(b, "mode"), "codex" | "chatgpt")
}

pub fn collaborative(b: &Value) -> bool {
    live(b) || b["mode"] == "scripted"
}

fn fields(c: &Value) -> Result<Value> {
    ensure!(
        matches!(s(c, "mode"), "queue" | "supervised") || collaborative(c),
        "Choose a supported workflow mode."
    );
    let mut value = json!({"mode":c["mode"]});
    if c["mode"] == "queue" {
        for key in ["arrivals", "capacity", "peak"] {
            ensure!(
                !s(c, key).trim().is_empty(),
                "Enter arrivals, capacity and the project peak limit."
            );
            value[key] = json!(clean(s(c, key), 2000, false)?);
        }
    }
    for (key, limit) in [("objective", 1000), ("context", 6000), ("criteria", 2000)] {
        ensure!(
            !s(c, key).trim().is_empty(),
            "Objective, context and success criteria are required."
        );
        if collaborative(c) {
            crate::memory::check_credentials(s(c, key))?;
        }
        value[key] = json!(clean(s(c, key), limit, false)?);
    }
    Ok(value)
}

pub fn save(p: &mut Value, c: &Value) -> Result<()> {
    ensure!(!active(p), "Stop the workflow before changing its brief.");
    ensure!(
        c["revision"] == p["brief"]["revision"],
        "Brief changed. Review it again."
    );
    ensure!(
        !coding::pending_result(&p["workflow"]),
        "Apply or discard the pending coding result first."
    );
    let team = roster(p, c)?;
    let mut brief = fields(c)?;
    brief["revision"] = json!(
        p["brief"]["revision"]
            .as_u64()
            .unwrap_or(0)
            .checked_add(1)
            .context("Revision limit reached.")?
    );
    brief["team"] = json!(team);
    brief["members"] = json!(team.iter().map(|a| &a["id"]).collect::<Vec<_>>());
    if !c["coding"].is_null() {
        brief["coding"] = coding::snapshot(c)?;
    }
    p["brief"] = brief;
    event(p, "Shared brief and team saved · project open", "");
    Ok(())
}

fn local(a: &Value) -> bool {
    a["provider"] == "sim"
        && a["model"] == "local"
        && (a["threadId"].is_null() || a["threadId"] == "")
        && (a["transport"].is_null() || a["transport"] == "sim")
}

pub fn check_team(p: &Value) -> Result<()> {
    let b = &p["brief"];
    let team = roster(p, b)?;
    ensure!(
        b["team"] == json!(team),
        "Team changed. Review and save the brief again."
    );
    for a in rows(p, "agents")
        .iter()
        .filter(|a| rows(b, "members").contains(&a["id"]))
    {
        ensure!(
            local(a),
            "{} cannot run autonomously. Use supervised controls for T3.",
            s(a, "name")
        );
        ensure!(
            !busy(a),
            "Finish or reconcile selected residents' work first."
        );
    }
    Ok(())
}

pub fn start(p: &mut Value, c: &Value) -> Result<()> {
    let b = &p["brief"];
    ensure!(!active(p), "A team workflow is already running.");
    ensure!(
        b["revision"].as_u64().is_some_and(|v| v > 0)
            && b["revision"] == c["revision"]
            && c["previous"] == p["workflow"]["id"],
        "Review the latest saved brief and run before starting."
    );
    ensure!(
        !coding::pending_result(&p["workflow"]),
        "Apply or discard the pending coding result first."
    );
    fields(b)?;
    ensure!(
        b["mode"] == "queue" || collaborative(b),
        "Supervised briefs require direct controls."
    );
    check_team(p)?;
    let chief = b["team"][0]["id"].clone();
    let mut run = json!({
        "id":c["commandId"], "brief":b, "chief":chief, "status":"running",
        "phase":"plan", "projectComplete":false, "steps":[],
        "summary":"Chief is checking the brief and dividing the work."
    });
    if collaborative(b) {
        crate::collaboration::initialize(&mut run);
    }
    if !b["coding"].is_null() {
        coding::initialize(&mut run)?;
    }
    if !p["workflow"].is_null() {
        let mut history = rows(p, "history").to_vec();
        let mut previous = p["workflow"].take();
        coding::repository::hide_changes(&mut previous);
        history.insert(0, previous);
        history.truncate(5);
        p["history"] = json!(history);
    }
    p["workflow"] = run;
    event(
        p,
        "Chief started a team workflow",
        chief.as_str().unwrap_or_default(),
    );
    Ok(())
}

pub fn stop(p: &mut Value, reason: &str) {
    if active(p) {
        let run = &mut p["workflow"];
        run["status"] = json!("stopped");
        run["summary"] = json!(reason);
        if coding::repository::enabled(run) {
            run["coding"]["message"] = json!(reason);
        }
        run["decision"] = json!("Open · stopped before Chief review.");
        event(p, reason, "");
    }
}

pub fn control(p: &mut Value, c: &Value) -> Result<()> {
    let run = &p["workflow"];
    ensure!(
        !s(run, "id").is_empty()
            && run["id"] == c["run"]
            && run["brief"]["revision"] == p["brief"]["revision"],
        "Run changed. Review the current workflow."
    );
    if c["type"] == "stopWorkflow" {
        ensure!(active(p), "Workflow already finished.");
        stop(p, "Workflow stopped by user · project open");
    } else {
        stop(p, "User took over before review");
        p["workflow"]["override"] = json!(true);
        p["workflow"]["projectComplete"] = json!(false);
        event(p, "User took over · project open for manual work", "");
    }
    Ok(())
}

// Only the allowlisted operation with a complete numeric specification can
// execute. Unknown requests (including question tools) cannot yield effects.
struct Queue {
    capacity: u64,
    arrivals: Vec<u64>,
    final_limit: u64,
    peak_limit: u64,
}

fn number(value: &str) -> Option<u64> {
    let n = value.trim().parse().ok()?;
    (n <= 1_000_000).then_some(n)
}

impl Queue {
    fn parse(b: &Value) -> Option<Self> {
        let arrivals: Vec<_> = s(b, "arrivals")
            .split(',')
            .map(number)
            .collect::<Option<_>>()?;
        if arrivals.len() > 120 || arrivals.len() < rows(b, "team").len() - 1 {
            return None;
        }
        Some(Self {
            capacity: number(s(b, "capacity"))?,
            arrivals,
            final_limit: number(s(b, "criteria"))?,
            peak_limit: number(s(b, "peak"))?,
        })
    }

    fn segment(&self, assignment: &Value, mut backlog: u64) -> Result<Value> {
        let start = assignment["start"]
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .context("Missing first period.")? as usize;
        let end = assignment["end"].as_u64().context("Missing last period.")? as usize;
        ensure!(
            start < end && end <= self.arrivals.len(),
            "Invalid period range."
        );
        let incoming = backlog;
        let mut trace = Vec::new();
        for arrival in &self.arrivals[start..end] {
            backlog = (backlog + arrival).saturating_sub(self.capacity);
            trace.push(backlog);
        }
        Ok(
            json!({"agent":assignment["agent"],"start":start+1,"end":end,"incoming":incoming,"trace":trace,"backlog":backlog}),
        )
    }

    // Independent Chief check using cumulative demand above the lowest net
    // demand so far. A missing, reordered or incorrect contribution cannot pass.
    fn review(&self, run: &Value) -> Result<(u64, u64)> {
        let team = rows(&run["brief"], "team");
        let steps = rows(run, "steps");
        ensure!(steps.len() == team.len() - 1, "Missing team output.");
        let (mut net, mut low, mut peak, mut last, mut period) = (0i64, 0, 0, 0, 0);
        for (step, a) in steps.iter().zip(&team[1..]) {
            ensure!(
                step["agent"] == a["id"] && step["incoming"] == last && step["start"] == period + 1,
                "Invalid team handoff."
            );
            for value in rows(step, "trace") {
                let arrival = self.arrivals.get(period).context("Unexpected output.")?;
                net += *arrival as i64 - self.capacity as i64;
                low = low.min(net);
                last = (net - low) as u64;
                peak = peak.max(last);
                ensure!(*value == last, "Backlog verification failed.");
                period += 1;
            }
            ensure!(
                step["end"] == period && step["backlog"] == last && !rows(step, "trace").is_empty(),
                "Invalid segment."
            );
        }
        ensure!(period == self.arrivals.len(), "Incomplete simulation.");
        Ok((last, peak))
    }
}

pub fn advance(p: &mut Value) {
    if !active(p) {
        return;
    }
    let run = &mut p["workflow"];
    let mut actor = s(run, "chief").to_owned();
    let result = advance_run(run, &mut actor);
    if let Err(e) = result {
        run["status"] = json!("blocked");
        actor = s(run, "chief").to_owned();
        run["summary"] = json!(format!("Chief blocked workflow · {e}"));
        run["decision"] = json!("Open · Chief could not verify a full simulation.");
    }
    let message = if s(run, "decision").is_empty() {
        s(run, "summary").to_owned()
    } else {
        format!("{} · {}", s(run, "summary"), s(run, "decision"))
    };
    event(p, &message, &actor);
}

fn advance_run(run: &mut Value, actor: &mut String) -> Result<()> {
    let b = &run["brief"];
    ensure!(
        b["mode"] == "queue"
            && rows(b, "team").len() >= 2
            && b["team"][0]["id"] == run["chief"]
            && b["team"][0]["chief"] == true
            && rows(b, "team").iter().all(local),
        "Unsupported runtime or team. No tools, questions or external work allowed."
    );
    let q = Queue::parse(b).context("Use comma-separated arrivals for 1 to 120 periods, at least one per teammate, and integers from 0 to 1,000,000.")?;
    let workers = &rows(b, "team")[1..];
    let index = rows(run, "steps").len();
    match s(run, "phase") {
        "plan" => {
            let periods = q.arrivals.len();
            let assignments = workers.iter().enumerate().map(|(i,a)| json!({
                "agent":a["id"],"start":i*periods/workers.len()+1,"end":(i+1)*periods/workers.len()
            })).collect::<Vec<_>>();
            run["summary"] = json!(format!(
                "Chief assigned {} periods to {} teammates. {} goes first.",
                q.arrivals.len(),
                workers.len(),
                s(&workers[0], "name")
            ));
            run["assignments"] = json!(assignments);
            run["phase"] = json!("simulate");
        }
        "simulate" => {
            let worker = workers.get(index).context("No matching assignment.")?;
            *actor = s(worker, "id").to_owned();
            let incoming = match rows(run, "steps").last() {
                Some(step) => step["backlog"].as_u64().context("Missing handoff.")?,
                None => 0,
            };
            let assignment = &run["assignments"][index];
            ensure!(
                assignment["agent"] == worker["id"],
                "Assignment outside this team."
            );
            let step = q.segment(assignment, incoming)?;
            let next = workers
                .get(index + 1)
                .map(|a| s(a, "name"))
                .unwrap_or("Chief review");
            let summary = format!(
                "{} · periods {}–{} · backlog {} to {} · next {}",
                s(worker, "name"),
                step["start"],
                step["end"],
                incoming,
                step["backlog"],
                next
            );
            if index + 1 == workers.len() {
                run["phase"] = json!("review");
            }
            run["steps"].as_array_mut().unwrap().push(step);
            run["summary"] = json!(summary);
        }
        "review" => {
            let (end, peak) = q.review(run)?;
            let success = end <= q.final_limit;
            let complete = success && peak <= q.peak_limit;
            run["status"] = json!(if success { "succeeded" } else { "failed" });
            run["projectComplete"] = json!(complete);
            run["result"] = json!({"final":end,"peak":peak,"periods":q.arrivals.len()});
            run["summary"] = json!(format!(
                "Chief verified {} periods · final backlog {end} (limit {})",
                q.arrivals.len(),
                q.final_limit
            ));
            let reason = if !success {
                "Open · final target missed"
            } else if !complete {
                "Open · peak target missed"
            } else {
                "Complete · both simulation targets met"
            };
            run["decision"] = json!(format!(
                "{reason} · peak backlog {peak} (limit {})",
                q.peak_limit
            ));
        }
        _ => anyhow::bail!("Unsupported operation."),
    }
    Ok(())
}

pub fn describe(b: &Value) -> String {
    if b.is_null() {
        return "None".into();
    }
    let criteria = if b["mode"] == "queue" {
        format!(
            "Queue simulation only · capacity {} per period · arrivals {}\nWorkflow requires final backlog ≤ {}. Project also requires peak backlog ≤ {}.",
            s(b, "capacity"),
            s(b, "arrivals"),
            s(b, "criteria"),
            s(b, "peak")
        )
    } else {
        s(b, "criteria").to_owned()
    };
    format!(
        "Revision {} · {}\nContext\n{}\nSuccess criteria\n{}",
        b["revision"],
        s(b, "objective"),
        s(b, "context"),
        criteria
    )
}
