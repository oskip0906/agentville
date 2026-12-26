//! The database has a single owner. Each network effect starts only after its
//! intent commits. Replies must still match the resident, attempt and phase.
use crate::collaboration::coding;
use crate::companion::{Companion, available};
use crate::store::Store;
use crate::team::{busy, clean, create_project, edit_team, event, label};
use crate::{collaboration, runtime, workflow};
use anyhow::{Result, anyhow, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
pub fn rows<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map(Vec::as_slice).unwrap_or_default()
}
pub(crate) fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s))
}
fn context(p: &Value, a: &Value, role: &str) -> String {
    digest(
        &json!([
            p["id"],
            p["t3Project"],
            a["threadId"],
            a["transport"],
            a["provider"],
            a["model"],
            a["id"],
            a["name"],
            a["role"],
            a["chief"],
            role,
            p["brief"],
            p["memory"],
            a["memory"]
        ])
        .to_string(),
    )
}
fn prompt(p: &Value, a: &Value, role: &str) -> String {
    fn notes(v: &Value) -> &str {
        match s(v, "memory") {
            "" => "None",
            x => x,
        }
    }
    [
        "Human task",
        s(a, "task"),
        "Role",
        s(a, "role"),
        role,
        "Shared brief (context only)",
        &workflow::describe(&p["brief"]),
        "Project notes (context only)",
        notes(p),
        "Personal notes (context only)",
        notes(a),
    ]
    .join("\n\n")
}
fn index(p: &Value, id: &str) -> Result<usize> {
    rows(p, "agents")
        .iter()
        .position(|a| a["id"] == id)
        .ok_or_else(|| anyhow!("Select a resident in this project."))
}
fn active(a: &Value) -> bool {
    matches!(s(a, "status"), "running" | "waiting")
}
fn report(p: &mut Value, i: usize, status: &str, msg: &str) {
    let a = &mut p["agents"][i];
    a["status"] = json!(status);
    a["output"] = json!(msg);
    let id = s(a, "id").to_owned();
    event(p, msg, &id);
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Collaborate(Box<Value>),
    Verify(Box<coding::Verification>),
    Check(String),
    Deliver(String),
    Poll,
    Interrupt,
    CheckSteer(String, String),
    Steer(String, String),
    Reconcile,
}
#[derive(Clone, Debug)]
pub struct Job {
    project: String,
    target: String,
    agent: Value,
    pub(crate) effect: Effect,
    flight: Arc<Flight>,
}
impl Job {
    fn new(p: &Value, i: usize, effect: Effect) -> Self {
        Self {
            project: s(p, "id").into(),
            target: s(p, "t3Project").into(),
            agent: p["agents"][i].clone(),
            flight: Arc::new(Flight {
                live: matches!(&effect, Effect::Verify(_))
                    || matches!(&effect, Effect::Collaborate(request) if workflow::live(request)),
                cancel: Arc::default(),
                claimed: AtomicBool::default(),
                verification: OnceLock::new(),
            }),
            effect,
        }
    }
    fn workflow_id(&self) -> Option<&str> {
        match &self.effect {
            Effect::Collaborate(request) => Some(s(&request["input"], "run")),
            Effect::Verify(check) => Some(&check.run),
            _ => None,
        }
    }

    pub fn execute(&self, client: &Companion) -> Result<Value> {
        let a = &self.agent;
        if self.workflow_id().is_some() {
            ensure!(!self.flight.cancel.load(Ordering::Acquire), "Cancelled.");
            ensure!(
                !self.flight.claimed.swap(true, Ordering::AcqRel),
                "Turn already dispatched."
            );
        }
        match &self.effect {
            Effect::Collaborate(request) => runtime::invoke(request, &self.flight.cancel),
            Effect::Verify(check) => {
                let result = check.execute(&self.flight.cancel)?;
                self.flight
                    .verification
                    .set(digest(&result.to_string()))
                    .map_err(|_| anyhow!("Check already executed."))?;
                Ok(result)
            }
            Effect::Check(_) | Effect::CheckSteer(..) | Effect::Poll | Effect::Reconcile => {
                client.inspect(&self.target, a)
            }
            Effect::Deliver(message) if s(a, "threadId").is_empty() => {
                client.launch(&self.target, a, message)
            }
            Effect::Deliver(message) => {
                Ok(json!({"threadId":a["threadId"],"runId":client.send(a,message)?}))
            }
            Effect::Steer(text, id) => Ok(json!(client.steer(a, text, id)?)),
            Effect::Interrupt => {
                client.interrupt(a, s(a, "stopId"))?;
                Ok(json!(true))
            }
        }
    }
}

#[derive(Debug)]
struct Flight {
    cancel: Arc<AtomicBool>,
    claimed: AtomicBool,
    // Only a completed local sandbox job can supply verification evidence.
    verification: OnceLock<String>,
    live: bool,
}

pub struct Engine {
    flights: HashMap<String, Arc<Flight>>,
    live: Option<collaboration::LiveRun>,
    configured: bool,
    model: String,
    store: Store,
    pub client: Companion,
    // A pending call can outlive Stop. Do not reconcile until all replies arrive.
    pending: HashSet<(String, String, String)>,
    ticking: HashSet<String>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        for flight in self.flights.values() {
            flight.cancel.store(true, Ordering::Release);
        }
    }
}
impl Engine {
    pub fn open(store: Store, client: Companion) -> Result<Self> {
        store.transaction(|| {
            if store.list()?.is_empty() {
                create_project(&store, "Garden")?;
            }
            for row in store.list()? {
                let mut p = store.get(s(&row, "id"))?;
                ensure!(
                    !rows(&p, "agents").is_empty()
                        && rows(&p, "agents").iter().all(|a| a["queue"].is_array()),
                    "Invalid project. Check your backup."
                );
                let mut changed = workflow::active(&p);
                workflow::stop(
                    &mut p,
                    "Restart interrupted the team workflow · review and start manually",
                );
                for i in 0..rows(&p, "agents").len() {
                    let a = &p["agents"][i];
                    if active(a) {
                        changed = true;
                        if a["provider"] == "sim" || a["phase"] == "checking" {
                            report(
                                &mut p,
                                i,
                                "stopped",
                                "Interrupted before delivery · start manually",
                            );
                        } else {
                            report(
                                &mut p,
                                i,
                                "unknown",
                                "App restarted · review this thread in T3. No automatic resend.",
                            );
                        }
                    }
                }
                if changed {
                    store.put(&p)?;
                }
            }
            Ok(())
        })?;
        Ok(Self {
            store,
            client,
            flights: HashMap::new(),
            live: None,
            configured: runtime::configured(),
            model: runtime::model(),
            pending: HashSet::new(),
            ticking: HashSet::new(),
        })
    }

    pub fn state(&self, id: &str) -> Result<Value> {
        let projects = self.store.list()?;
        let mut p = self.store.get(if id.is_empty() {
            s(&projects[0], "id")
        } else {
            id
        })?;
        for i in 0..rows(&p, "agents").len() {
            let a = &p["agents"][i];
            if let Ok(role) = self.store.read_role(a) {
                let key = context(&p, a, &role);
                p["agents"][i]["instructions"] = json!(role);
                p["agents"][i]["contextId"] = json!(key);
            } else {
                p["agents"][i]["roleError"] =
                    json!("Cannot read the role safely. Check its Markdown file and permissions.");
            }
        }
        // Project workflow activity onto both views without replacing saved
        // direct tasks, queues, results or native attempt IDs.
        if workflow::active(&p) {
            let run = &p["workflow"];
            let members = rows(&run["brief"], "members").to_vec();
            let objective = run["brief"]["objective"].clone();
            let summary = run["summary"].clone();
            for a in p["agents"].as_array_mut().unwrap() {
                if members.contains(&a["id"]) {
                    a["phase"] = json!("workflow");
                    a["status"] = json!("running");
                    a["task"] = objective.clone();
                    a["output"] = summary.clone();
                }
            }
        }
        collaboration::recall::project_settings(&mut p);
        coding::project_controls(&mut p);
        if let Some(scope) = coding::repository::scope(&p) {
            p["dependenciesTrusted"] =
                json!(self.store.dependency_trust(s(&p, "id"))? == Some(scope));
        }
        p["collaboration"] = json!({"available":true,"codex":self.configured,"model":self.model});
        let connection = self.client.connection(s(&p, "t3Project"));
        Ok(json!({"projects":projects,"project":p,"connection":connection}))
    }
    fn track(&mut self, jobs: &[Job]) {
        for j in jobs {
            if let Some(run) = j.workflow_id() {
                self.flights.insert(run.into(), j.flight.clone());
                continue;
            }
            self.pending.insert((
                s(&j.agent, "id").into(),
                s(&j.agent, "attempt").into(),
                s(&j.agent, "phase").into(),
            ));
        }
    }
    fn outstanding(&self, a: &Value) -> bool {
        self.pending.iter().any(|(id, _, _)| a["id"] == *id)
    }

    pub fn action(&mut self, c: &Value) -> Result<(String, Vec<Job>)> {
        let id = s(c, "commandId");
        ensure!(uuid::Uuid::parse_str(id).is_ok(), "Missing command ID.");
        let hash = digest(&c.to_string());
        let mut jobs = Vec::new();
        let mut stopped = None;
        let mut authorized = None;
        let mut export = None;
        let project = self.store.transaction(|| {
            if let Some(prior) = self.store.receipt(id)? {
                ensure!(prior["hash"] == hash, "Command ID already used.");
                return Ok(s(&prior, "project").to_owned());
            }
            let mut p = self.store.get(s(c, "project"))?;
            let kind = s(c, "type");
            if workflow::active(&p) {
                let reserved = workflow::reserved(&p, s(c, "agent"));
                ensure!(
                    !matches!(kind, "bind")
                        && !(reserved
                            && matches!(
                                kind,
                                "run" | "steer" | "stop" | "saveAgent" | "removeAgent"
                            ))
                        && !(kind == "saveAgent" && c["chief"] == true),
                    "Stop the team workflow before changing its participants or work."
                );
            }
            match kind {
                "applyCoding" | "discardCoding" => {
                    if kind == "applyCoding" {
                        for member in rows(&p["brief"], "team") {
                            self.role(&p, s(member, "id"))?;
                        }
                    }
                    export = coding::control(&mut p, c)?;
                }
                "saveBrief" => {
                    let old_scope = coding::repository::scope(&p);
                    workflow::save(&mut p, c)?;
                    if coding::repository::scope(&p) != old_scope {
                        self.store.clear_dependency_trust(s(&p, "id"))?;
                    }
                    if workflow::collaborative(&p["brief"]) {
                        let mut hashes = json!({});
                        for member in rows(&p["brief"], "team") {
                            let id = s(member, "id");
                            let role = self.store.read_role(&p["agents"][index(&p, id)?])?;
                            crate::memory::check_credentials(&role)?;
                            hashes[id] = json!(digest(&role));
                        }
                        p["brief"]["roleDigests"] = hashes;
                    }
                }
                "startWorkflow" => {
                    workflow::start(&mut p, c)?;
                    ensure!(
                        !rows(&p, "agents")
                            .iter()
                            .any(|a| workflow::reserved(&p, s(a, "id")) && self.outstanding(a)),
                        "Wait for outstanding checks."
                    );
                    let live = workflow::live(&p["brief"]);
                    self.capacity(live)?;
                    if workflow::collaborative(&p["brief"]) {
                        for member in rows(&p["brief"], "team") {
                            self.role(&p, s(member, "id"))?;
                        }
                        if live {
                            let model = if p["brief"]["mode"] == "chatgpt" {
                                runtime::signed_in::MODEL
                            } else {
                                ensure!(
                                    self.configured && !self.model.is_empty(),
                                    "Configure the OpenAI API key and Codex model before starting."
                                );
                                &self.model
                            };
                            let mut auth = collaboration::LiveRun::authorize(&mut p, c, model)?;
                            if let Some(scope) = coding::repository::scope(&p) {
                                let id = s(&p, "id");
                                if self.store.dependency_trust(id)?.as_ref() != Some(&scope) {
                                    ensure!(
                                        c["confirmDependencies"]
                                            == coding::repository::confirmation(
                                                &scope,
                                                &c["reviewId"]
                                            ),
                                        "Review and trust these dependency folders before starting."
                                    );
                                    self.store.trust_dependencies(id, &scope)?;
                                }
                            }
                            auth.checkpoint(&p["workflow"]);
                            authorized = Some(auth);
                        } else {
                            p["workflow"]["model"] = json!("scripted");
                        }
                    }
                }
                "stopWorkflow" | "takeOver" => workflow::control(&mut p, c)?,
                "createProject" => p = create_project(&self.store, &label(s(c, "name"), 64)?)?,
                "memorySave" | "memoryDelete" => collaboration::recall::edit(&mut p, c)?,
                "stopAll" => {
                    workflow::stop(&mut p, "Project stopped by user");
                    for i in 0..rows(&p, "agents").len() {
                        let a = &p["agents"][i];
                        if busy(a) || !rows(a, "queue").is_empty() {
                            stop(&mut p, i, id, &mut jobs);
                        }
                    }
                }
                "run" | "steer" | "queue" | "stop" | "reconcile" => {
                    let i = index(&p, s(c, "agent"))?;
                    let a = &p["agents"][i];
                    match kind {
                        "run" => self.admit(&mut p, i, c, &mut jobs)?,
                        "stop" => {
                            ensure!(
                                !busy(a) || a["attempt"] == c["attempt"],
                                "Run changed. Review it first."
                            );
                            stop(&mut p, i, id, &mut jobs);
                        }
                        "reconcile" => {
                            ensure!(
                                a["status"] == "unknown"
                                    && a["attempt"] == c["attempt"]
                                    && c["confirmed"] == true
                                    && !self.outstanding(a),
                                "Review the current outcome and wait for outstanding checks."
                            );
                            self.verify_transport(&p, a)?;
                            jobs.push(Job::new(&p, i, Effect::Reconcile));
                        }
                        _ => enqueue(&mut p, i, c, &mut jobs)?,
                    }
                }
                _ => edit_team(&mut p, c, &self.store, &self.client)?,
            }
            if matches!(kind, "stopWorkflow" | "takeOver" | "stopAll") {
                stopped = Some(s(&p["workflow"], "id").to_owned());
            }
            self.store.put(&p)?;
            self.store.record(id, &hash, s(&p, "id"))?;
            Ok(s(&p, "id").into())
        })?;
        if let Some(export) = export {
            let mut p = self.store.get(&project)?;
            export.execute(&mut p)?;
            self.store.put(&p)?;
        }
        if let Some(run) = stopped {
            self.cancel(&run);
        }
        if authorized.is_some() {
            self.live = authorized;
        }
        if matches!(s(c, "type"), "run" | "startWorkflow") {
            self.ticking.insert(project.clone());
        }
        self.track(&jobs);
        Ok((project, jobs))
    }
    fn cancel(&mut self, run: &str) {
        if self.live.as_ref().is_some_and(|auth| auth.id == run) {
            self.live = None;
        }
        if let Some(flight) = self.flights.get(run) {
            flight.cancel.store(true, Ordering::Release);
        }
    }
    fn role(&self, p: &Value, id: &str) -> Result<String> {
        let role = self.store.read_role(&p["agents"][index(p, id)?])?;
        ensure!(
            p["brief"]["roleDigests"][id] == digest(&role),
            "Role changed. Review and save the brief again."
        );
        Ok(role)
    }
    fn verify_transport(&self, p: &Value, a: &Value) -> Result<()> {
        ensure!(
            a["transport"].as_str().unwrap_or("cli") == self.client.transport,
            "Review the original T3 transport."
        );
        let conn = self.client.connection(s(p, "t3Project"));
        ensure!(
            rows(&conn, "projects")
                .iter()
                .any(|r| r["id"] == p["t3Project"]),
            "Reconnect to the original T3 project first."
        );
        Ok(())
    }
    fn capacity(&self, live: bool) -> Result<()> {
        let mut count = 0;
        if live {
            ensure!(
                !self.flights.values().any(|f| f.live),
                "Wait for the live turn to finish."
            );
        }
        for row in self.store.list()? {
            let other = self.store.get(s(&row, "id"))?;
            if workflow::active(&other) {
                ensure!(
                    !live || !workflow::live(&other["workflow"]["brief"]),
                    "One live turn at a time across all projects."
                );
                count += 1;
            }
            for work in rows(&other, "agents").iter().filter(|x| busy(x)) {
                count += 1;
                ensure!(
                    !live || work["provider"] == "sim",
                    "One live turn at a time across all projects."
                );
            }
        }
        ensure!(
            count < 2,
            "Two turns reserved. Queue this task or release a turn."
        );
        Ok(())
    }
    fn admit(&self, p: &mut Value, i: usize, c: &Value, jobs: &mut Vec<Job>) -> Result<()> {
        let a = &p["agents"][i];
        ensure!(
            !busy(a) && !self.outstanding(a),
            "Finish or reconcile active work first."
        );
        let live = a["provider"] != "sim";
        self.capacity(live)?;
        let role = self.store.read_role(a)?;
        let key = context(p, a, &role);
        if live {
            ensure!(
                c["confirmed"] == true && c["contextId"] == key,
                "Review the saved target and context again."
            );
            self.verify_transport(p, a)?;
            ensure!(
                self.client.route(s(p, "t3Project"), a)? == s(a, "threadId"),
                "Reconnect and review this binding."
            );
        }
        let memory = digest(s(p, "memory"));
        let a = &mut p["agents"][i];
        a["task"] = json!(clean(s(c, "text"), 4000, false)?);
        if a["queue"][0] == a["task"] {
            a["queue"].as_array_mut().unwrap().remove(0);
        }
        a["started"] = json!(now());
        a["attempt"] = c["commandId"].clone();
        a["pinnedContext"] = json!(key);
        a["memoryVersion"] = json!(memory);
        a["stopId"] = json!("");
        a["runId"] = json!("");
        if live {
            let launch = a["transport"] == "mcp" && s(a, "threadId").is_empty();
            a["phase"] = json!(if launch { "sending" } else { "checking" });
            report(
                p,
                i,
                "running",
                if launch {
                    "Launching supervised T3 thread"
                } else {
                    "Checking native thread before send"
                },
            );
            let message = prompt(p, &p["agents"][i], &role);
            jobs.push(Job::new(
                p,
                i,
                if launch {
                    Effect::Deliver(message)
                } else {
                    Effect::Check(message)
                },
            ));
        } else {
            a["phase"] = json!("simulating");
            report(p, i, "running", "Simulating locally · no provider or tools");
        }
        Ok(())
    }

    pub fn reply(&mut self, j: Job, result: Result<Value>) -> Result<Vec<Job>> {
        if let Some(run) = j.workflow_id() {
            if !self
                .flights
                .get(run)
                .is_some_and(|f| Arc::ptr_eq(f, &j.flight))
            {
                return Ok(vec![]);
            }
            if !j.flight.cancel.load(Ordering::Acquire) {
                let mut p = self.store.get(&j.project)?;
                let w = &p["workflow"];
                if workflow::active(&p) && w["id"] == run {
                    match &j.effect {
                        Effect::Verify(check) => {
                            if let Err(error) = result.and_then(|v| {
                                ensure!(
                                    j.flight.verification.get() == Some(&digest(&v.to_string())),
                                    "Unverified results."
                                );
                                check.accept(&mut p, self.live.as_ref(), v)
                            }) {
                                let reason = error.to_string();
                                let message = if coding::repository::enabled(&p["workflow"])
                                    && crate::memory::check_credentials(&reason).is_ok()
                                {
                                    &reason
                                } else {
                                    "Sandbox verification failed or expired · project open"
                                };
                                collaboration::block(&mut p, message);
                            }
                        }
                        Effect::Collaborate(request)
                            if w["turn"] == request["input"]["turn"]
                                && w["actor"] == request["input"]["actor"] =>
                        {
                            match result {
                                Err(error) => {
                                    let reason = if request["mode"] == "chatgpt" {
                                        runtime::signed_in::failure(&error)
                                    } else {
                                        "Runtime failed or timed out · no automatic retry"
                                    };
                                    collaboration::block(&mut p, reason);
                                }
                                Ok(response) => {
                                    if let Err(error) =
                                        collaboration::accept(&mut p, &response, self.live.as_ref())
                                    {
                                        let reason =
                                            collaboration::rejection(&p["workflow"], &error);
                                        collaboration::block(&mut p, reason);
                                    }
                                }
                            }
                        }
                        _ => collaboration::block(&mut p, "Stale workflow reply · project open"),
                    }
                    if !workflow::active(&p) {
                        self.cancel(run);
                    } else if let Some(auth) = self.live.as_mut().filter(|a| a.id == run) {
                        auth.checkpoint(&p["workflow"]);
                    }
                    self.store.put(&p)?;
                }
            }
            self.flights.remove(run);
            return Ok(vec![]);
        }
        let id = s(&j.agent, "id");
        self.pending.remove(&(
            id.into(),
            s(&j.agent, "attempt").into(),
            s(&j.agent, "phase").into(),
        ));
        let mut jobs = Vec::new();
        self.store.transaction(|| {
            let mut p = self.store.get(&j.project)?;
            let Ok(i) = index(&p, id) else { return Ok(()) };
            let a = &p["agents"][i];
            if a["attempt"] != j.agent["attempt"] {
                return Ok(());
            }
            if a["phase"] != j.agent["phase"] {
                // Stop raced with an already sent steer. A mismatched receipt may
                // represent new work outside the exact run we interrupted.
                if matches!(j.effect, Effect::Steer(..))
                    && result.is_err()
                    && !s(a, "stopId").is_empty()
                {
                    report(
                        &mut p,
                        i,
                        "unknown",
                        "Steer uncertain during Stop · check for additional turns in T3",
                    );
                    self.store.put(&p)?;
                }
                return Ok(());
            }
            let r = result.unwrap_or_default();
            if j.effect == Effect::Reconcile {
                ensure!(
                    a["status"] == "unknown" && available(&r),
                    "T3 has not confirmed an idle matching thread."
                );
                self.store.claim(s(&r, "threadId"), id)?;
                p["agents"][i]["threadId"] = r["threadId"].clone();
                report(
                    &mut p,
                    i,
                    "idle",
                    "Native thread idle · human reviewed outcome",
                );
            } else if active(a) {
                match j.effect {
                    Effect::Check(message) => {
                        if available(&r) {
                            p["agents"][i]["phase"] = json!("sending");
                            event(&mut p, "Dispatching to supervised T3 thread", id);
                            jobs.push(Job::new(&p, i, Effect::Deliver(message)));
                        } else {
                            report(
                                &mut p,
                                i,
                                "blocked",
                                "No send · check permissions, thread and pending work in T3",
                            );
                        }
                    }
                    Effect::Deliver(_) => {
                        if s(&r, "runId").is_empty()
                            || s(&r, "threadId").is_empty()
                            || self.store.claim(s(&r, "threadId"), id).is_err()
                        {
                            report(
                                &mut p,
                                i,
                                "unknown",
                                "Delivery uncertain · inspect T3 before retrying",
                            );
                        } else {
                            let a = &mut p["agents"][i];
                            a["threadId"] = r["threadId"].clone();
                            a["runId"] = r["runId"].clone();
                            if s(a, "stopId").is_empty() {
                                a["phase"] = json!("sent");
                                report(
                                    &mut p,
                                    i,
                                    "running",
                                    "Started in T3 · inspect output and approvals there",
                                );
                            } else {
                                a["phase"] = json!("interrupting");
                                jobs.push(Job::new(&p, i, Effect::Interrupt));
                            }
                        }
                    }
                    Effect::CheckSteer(text, cmd) => {
                        if r["activeRunId"] == a["runId"]
                            && r["latestRunId"] == a["runId"]
                            && r["status"] == "running"
                            && r["pendingRequestCount"] == 0
                        {
                            p["agents"][i]["phase"] = json!("steering");
                            jobs.push(Job::new(&p, i, Effect::Steer(text, cmd)));
                        } else {
                            report(
                                &mut p,
                                i,
                                "unknown",
                                "Run changed or unreachable · steer was not sent",
                            );
                        }
                    }
                    Effect::Steer(text, _) => {
                        if let Some(read) = r.as_bool() {
                            p["agents"][i]["phase"] = json!("sent");
                            p["agents"][i]["task"] = json!(text);
                            report(
                                &mut p,
                                i,
                                "running",
                                if read {
                                    "T3 reports steer read"
                                } else {
                                    "Steer delivered · read unconfirmed"
                                },
                            );
                        } else {
                            report(
                                &mut p,
                                i,
                                "unknown",
                                "Steer uncertain · check for additional turns in T3",
                            );
                        }
                    }
                    Effect::Interrupt => {
                        if r == true {
                            p["agents"][i]["phase"] = json!("stopping");
                            p["agents"][i]["stopAt"] = json!(now());
                            report(
                                &mut p,
                                i,
                                "waiting",
                                "T3 interrupt acknowledged · verifying final state",
                            );
                        } else {
                            report(
                                &mut p,
                                i,
                                "unknown",
                                "Interrupt unconfirmed · check and stop in T3",
                            );
                        }
                    }
                    Effect::Poll => monitor(&mut p, i, &r),
                    Effect::Reconcile | Effect::Collaborate(_) | Effect::Verify(_) => {
                        unreachable!()
                    }
                }
            }
            self.store.put(&p)
        })?;
        self.track(&jobs);
        Ok(jobs)
    }

    fn prepare(&self, p: &Value) -> Result<Job> {
        let w = &p["workflow"];
        ensure!(w["brief"] == p["brief"], "Brief changed.");
        workflow::check_team(p)?;
        let actor = s(w, "actor");
        let role = self.role(p, actor)?;
        if let Some(check) = coding::Verification::pending(p, self.live.as_ref())? {
            return Ok(Job::new(
                p,
                index(p, actor)?,
                Effect::Verify(Box::new(check)),
            ));
        }
        let request = collaboration::request(p, &role, self.live.as_ref())?;
        Ok(Job::new(
            p,
            index(p, actor)?,
            Effect::Collaborate(Box::new(request)),
        ))
    }

    pub fn tick(&mut self, at: u64) -> Result<Vec<Job>> {
        let mut jobs = vec![];
        for id in self.ticking.clone() {
            let mut p = self.store.get(&id)?;
            let mut changed = workflow::active(&p);
            if changed && workflow::collaborative(&p["workflow"]["brief"]) {
                let run = s(&p["workflow"], "id");
                if !collaboration::within_limits(&p["workflow"], at) {
                    self.cancel(run);
                    collaboration::block(&mut p, "Time or turn limit reached");
                } else if self.flights.contains_key(run) {
                    changed = false;
                } else {
                    match self.prepare(&p) {
                        Ok(job) => {
                            // Reserve before handing the job to the runtime. Failed,
                            // cancelled and rejected requests still use a turn.
                            if workflow::live(&p["brief"])
                                && matches!(job.effect, Effect::Collaborate(_))
                            {
                                let auth = self
                                    .live
                                    .as_mut()
                                    .ok_or_else(|| anyhow!("Missing run authorization."))?;
                                auth.dispatched += 1;
                                p["workflow"]["dispatched"] = json!(auth.dispatched);
                                auth.checkpoint(&p["workflow"]);
                            } else {
                                changed = false;
                            }
                            jobs.push(job);
                        }
                        Err(_) => {
                            self.cancel(run);
                            collaboration::block(
                                &mut p,
                                "Cannot prepare turn · review roles, team, brief and run limits",
                            );
                        }
                    }
                }
            } else if changed {
                workflow::advance(&mut p);
            }
            for i in 0..rows(&p, "agents").len() {
                let a = &p["agents"][i];
                if !active(a) || self.outstanding(a) {
                    continue;
                }
                if a["provider"] == "sim" {
                    if at.saturating_sub(a["started"].as_u64().unwrap_or(at)) < 8000 {
                        continue;
                    }
                    let memory = if a["memoryVersion"] != digest(s(&p, "memory")) {
                        "Changed since start. Review current notes."
                    } else {
                        s(&p, "memory")
                    };
                    let show = |s: &str| {
                        if s.is_empty() {
                            "No facts recorded".to_owned()
                        } else {
                            s.to_owned()
                        }
                    };
                    let summary = format!(
                        "{} · {}\nProject memory · {}\nPersonal memory · {}",
                        s(a, "role"),
                        s(a, "task"),
                        show(memory),
                        show(s(a, "memory"))
                    );
                    let next = if rows(a, "queue").is_empty() {
                        "idle"
                    } else {
                        "queued"
                    };
                    report(&mut p, i, next, "Simulation complete · no files changed");
                    p["agents"][i]["output"] =
                        json!(format!("Simulation complete · no files changed\n{summary}"));
                    changed = true;
                } else if matches!(s(a, "phase"), "sent" | "stopping") {
                    jobs.push(Job::new(&p, i, Effect::Poll));
                }
            }
            if changed {
                self.store.put(&p)?;
            }
            if !workflow::active(&p) && !rows(&p, "agents").iter().any(active) {
                self.ticking.remove(&id);
            }
        }
        self.track(&jobs);
        Ok(jobs)
    }
}

fn stop(p: &mut Value, i: usize, id: &str, jobs: &mut Vec<Job>) {
    let a = &mut p["agents"][i];
    a["queue"] = json!([]);
    if a["transport"] == "mcp" && active(a) && a["phase"] != "checking" {
        if !s(a, "stopId").is_empty() {
            return;
        }
        a["stopId"] = json!(id);
        let interrupt = !s(a, "runId").is_empty();
        if interrupt {
            a["phase"] = json!("interrupting");
        }
        report(
            p,
            i,
            "waiting",
            "Stop requested · waiting for the exact T3 run to end",
        );
        if interrupt {
            jobs.push(Job::new(p, i, Effect::Interrupt));
        }
    } else if a["status"] == "unknown"
        || (busy(a) && a["provider"] != "sim" && a["phase"] != "checking")
    {
        report(
            p,
            i,
            "unknown",
            "Queue cleared · stop in T3 and review effects before reconciliation",
        );
    } else {
        report(p, i, "stopped", "Stopped locally · queue cleared");
    }
}

fn enqueue(p: &mut Value, i: usize, c: &Value, jobs: &mut Vec<Job>) -> Result<()> {
    let a = &mut p["agents"][i];
    let steer = c["type"] == "steer";
    let text = clean(s(c, "text"), 4000, false)?;
    if steer && a["transport"] == "mcp" && busy(a) {
        ensure!(
            a["status"] == "running"
                && a["phase"] == "sent"
                && !s(a, "runId").is_empty()
                && a["runId"] == c["runId"]
                && c["confirmed"] == true
                && s(a, "stopId").is_empty(),
            "Review the active run or queue locally."
        );
        a["phase"] = json!("checkingSteer");
        report(p, i, "running", "Checking current run before steering");
        jobs.push(Job::new(
            p,
            i,
            Effect::CheckSteer(text, s(c, "commandId").into()),
        ));
    } else if steer && a["provider"] == "sim" && a["status"] == "running" {
        a["task"] = json!(text);
        a["started"] = json!(now());
        event(
            p,
            "Simulator redirected · previous objective superseded",
            s(c, "agent"),
        );
    } else {
        let q = a["queue"]
            .as_array_mut()
            .ok_or_else(|| anyhow!("Invalid queue."))?;
        ensure!(q.len() < 100, "Queue full.");
        q.insert(if steer { 0 } else { q.len() }, json!(text));
        if !busy(a) {
            a["status"] = json!("queued");
        }
        event(
            p,
            if steer {
                "Priority item saved · start manually"
            } else {
                "Queued locally · start manually"
            },
            s(c, "agent"),
        );
    }
    Ok(())
}

fn monitor(p: &mut Value, i: usize, r: &Value) {
    let a = &p["agents"][i];
    let status = s(r, "status");
    let (next, message) = if s(a, "runId").is_empty()
        || r["latestRunId"] != a["runId"]
        || (!s(r, "activeRunId").is_empty() && r["activeRunId"] != a["runId"])
    {
        ("unknown", "Lost verified contact · inspect T3")
    } else if a["phase"] == "stopping" {
        if available(r) && matches!(status, "interrupted" | "cancelled") {
            (
                "stopped",
                "T3 confirmed interruption · review any earlier effects",
            )
        } else if available(r)
            || now().saturating_sub(a["stopAt"].as_u64().unwrap_or_default()) > 30000
        {
            (
                "unknown",
                "Stop could not be verified · review T3 and any completed work",
            )
        } else {
            return;
        }
    } else if available(r) && status != "idle" {
        let next = if status != "completed" {
            "blocked"
        } else if rows(a, "queue").is_empty() {
            "idle"
        } else {
            "queued"
        };
        report(
            p,
            i,
            next,
            &format!("T3 reported {status} · review output and effects in T3"),
        );
        return;
    } else if r["pendingRequestCount"].as_u64().unwrap_or_default() > 0 || status == "waiting" {
        ("waiting", "Review questions or approvals in T3")
    } else if matches!(status, "running" | "preparing" | "queued" | "starting") {
        ("running", "Continuing in T3")
    } else {
        ("unknown", "Check native run and background work in T3")
    };
    if a["status"] != next {
        report(p, i, next, message);
    }
}

#[cfg(test)]
mod collaboration_tests;
