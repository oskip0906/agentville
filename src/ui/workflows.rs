use super::{
    inspector::{choice, field},
    *,
};
use crate::collaboration::{DEFAULT_TURNS, MAX_MODEL_TURNS, review_id};
use crate::runtime::signed_in::MODEL as SIGNED_IN_MODEL;
use crate::workflow::{active, check_team, describe, live};

pub(super) fn team(b: &Value) -> String {
    rows(b, "team")
        .iter()
        .map(|a| {
            let role = if a["chief"] == true {
                "Chief"
            } else {
                s(a, "role")
            };
            format!("{} ({role})", s(a, "name"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn evidence(ui: &mut Ui, run: &Value, current: Option<&mut App>) {
    let b = &run["brief"];
    if collaboration::collaborative(b) {
        collaboration::evidence(ui, run, current);
        return;
    }
    title(ui, &format!("Queue workflow · {}", s(run, "status")));
    ui.label(s(run, "summary"));
    if !s(run, "decision").is_empty() {
        ui.strong("Simulation project");
        ui.label(s(run, "decision"));
    }
    if run["override"] == true {
        ui.colored_label(
            palette(ui.ctx()).danger,
            "User override · project open for manual work. Original result retained.",
        );
    }
    ui.collapsing("Assignments & backlog", |ui| {
        small(ui, format!("Revision {} · {}", b["revision"], team(b)));
        for (i, assignment) in rows(run, "assignments").iter().enumerate() {
            ui.label(format!(
                "{} · periods {}–{}",
                s(&b["team"][i + 1], "name"),
                assignment["start"],
                assignment["end"]
            ));
            if let Some(step) = rows(run, "steps").get(i) {
                small(
                    ui,
                    format!(
                        "Starting backlog {} · after each period {}",
                        step["incoming"], step["trace"]
                    ),
                );
            } else {
                small(ui, "No result yet");
            }
        }
    });
    ui.collapsing("Run details", |ui| {
        ui.label(describe(b));
        small(ui, format!("Run {}", s(run, "id")));
    });
}

fn available(p: &Value) -> bool {
    p["collaboration"]["available"] == true
}

fn validate(p: &Value, f: &Value) -> Result<(), String> {
    if !available(p) {
        return Err("Collaboration is unavailable in this workspace.".into());
    }
    let mut chief = 0;
    let mut residents = 0;
    for id in rows(f, "members") {
        let Some(a) = rows(p, "agents").iter().find(|a| a["id"] == *id) else {
            return Err("Team changed. Review and save again.".into());
        };
        if a["provider"] != "sim"
            || a["model"] != "local"
            || !(a["transport"].is_null() || a["transport"] == "sim")
            || !s(a, "threadId").is_empty()
        {
            return Err(format!(
                "{} needs a local simulator identity. Deselect them or change their provider. T3 requires supervised work.",
                s(a, "name")
            ));
        }
        if a["chief"] == true {
            chief += 1;
        } else {
            residents += 1;
        }
    }
    if coding::selected(f) {
        coding::validate(f, residents)?;
    }
    if chief != 1 || residents < 2 {
        return Err("Choose one local Chief and at least two other local residents.".into());
    }
    if ["objective", "context", "criteria"]
        .iter()
        .any(|k| s(f, k).trim().is_empty())
    {
        return Err("Complete the objective, context and success criteria.".into());
    }
    Ok(())
}

fn parse_limit(text: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .ok()
        .filter(|n| (1..=MAX_MODEL_TURNS).contains(n) && text.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| format!("Enter a whole number from 1 to {MAX_MODEL_TURNS}."))
}

fn limit_warning(b: &Value, limit: u64) -> String {
    // Plan, one contribution per teammate, reply, decision, two tasks,
    // integration, independent check and Chief verdict.
    let minimum = rows(b, "members").len() as u64 + 7;
    if limit < minimum {
        format!(
            "This team cannot finish at this limit. A Chief verdict needs at least {minimum} turns. Only partial evidence can be saved."
        )
    } else if coding::selected(b) && limit < MAX_MODEL_TURNS {
        format!("Choose {MAX_MODEL_TURNS} turns to leave room for one replan.")
    } else {
        String::new()
    }
}

fn default_limit(b: &Value) -> Value {
    let turns = if coding::selected(b) {
        MAX_MODEL_TURNS
    } else {
        DEFAULT_TURNS
    };
    json!({"turnLimit":turns.to_string()})
}

fn live_model(p: &Value) -> &str {
    if p["brief"]["mode"] == "chatgpt" {
        SIGNED_IN_MODEL
    } else {
        s(&p["collaboration"], "model")
    }
}

fn start_command(p: &Value, dirty: bool, turns: &str) -> Result<Value, String> {
    let b = &p["brief"];
    if active(p) || b["revision"].as_u64().unwrap_or_default() == 0 || dirty {
        return Err("Save or discard changes before starting.".into());
    }
    let mut command =
        json!({"type":"startWorkflow","revision":b["revision"],"previous":p["workflow"]["id"]});
    if coding::selected(b) && b["mode"] != "chatgpt" {
        return Err("Coding requires Codex with ChatGPT sign-in.".into());
    }
    if collaboration::collaborative(b) {
        validate(p, b)?;
        if coding::repository(b) {
            let spec = &b["coding"];
            if s(spec, "base").is_empty()
                || !spec["fileCount"].is_u64()
                || !spec["locked"].is_array()
                || spec["runner"] == "docker"
                    && !crate::project_runner::docker::valid_id(s(spec, "imageId"))
                || rows(spec, "locked").iter().any(|path| !path.is_string())
            {
                return Err(
                    "Repository scope is incomplete. Save the brief again before authorizing."
                        .into(),
                );
            }
        }
        if live(b) {
            let model = live_model(p);
            if b["mode"] == "codex"
                && (p["collaboration"]["codex"] != true || model.trim().is_empty())
            {
                return Err(
                    "Configure the OpenAI API key and Codex model or choose another runtime."
                        .into(),
                );
            }
            command["confirmModel"] = json!(model);
            command["confirmProvider"] = b["mode"].clone();
            let limit = parse_limit(turns)?;
            command["turnLimit"] = json!(limit);
            command["reviewId"] = json!(review_id(p, &command["previous"], model, limit));
        }
    } else if b["mode"] != "queue" {
        return Err("Choose a supported workflow.".into());
    }
    check_team(p).map_err(|error| error.to_string())?;
    Ok(command)
}

impl App {
    fn limit_key(&self, p: &Value) -> String {
        self.key(&format!(
            "limit/{}/{}",
            p["brief"]["revision"],
            s(&p["workflow"], "id")
        ))
    }

    fn limit_form(&self, p: &Value) -> Value {
        self.drafts
            .get(&self.limit_key(p), default_limit(&p["brief"]))
    }

    fn start_saved(&mut self, p: &Value, command: Value) {
        if command["confirmModel"].is_string() {
            let b = &p["brief"];
            let Some(limit) = command["turnLimit"].as_u64() else {
                return;
            };
            let mut warning = limit_warning(b, limit);
            if coding::repository(b) {
                warning.push_str(" Only authorize a repository you trust. Checks are only as good as the tests. Exit 0 can hide skipped tests or early exits.");
                if p["dependenciesTrusted"] == true {
                    warning.push_str(
                        " Using the dependency choices you trusted for this project and folder.",
                    );
                }
            }
            let limits = if b["mode"] == "chatgpt" {
                "Codex CLI 0.180.0 uses your existing ChatGPT session. One turn can involve multiple provider requests. AgentVille sets no output token cap."
            } else {
                "The OpenAI Responses API receives one request for up to 4096 output tokens per turn."
            };
            self.confirm(
                command,
                &self.limit_key(p),
                "Authorize Codex run",
                format!(
                    "{} · {}\nProject · {} · revision {}\n\n\
                    Turn limit · {limit} · 30 minutes maximum · 90 seconds per turn. \
                    {limits} Failed turns count. A blocked or invalid reply may trigger one automatic correction turn within this limit. {warning}\n\n\
                    The team works without asking for input. Turns may incur charges or use account quota. There is no dollar cap. \
                    Stop prevents further turns but cannot undo requests already sent or their charges.\n\n\
                    Codex receives the saved brief, roles, relevant memory and team outputs, including mail and artifacts. \
                    All selected identities use this model for this run. Their direct providers stay unchanged.\n\n\
                    {}\n\n{}{}",
                    collaboration::runtime(b), live_model(p),
                    s(p,"name"),
                    b["revision"],
                    s(b,"objective"),
                    team(b), coding::consent(b)
                ),
            );
        } else {
            self.send(command, "");
        }
    }

    pub(super) fn review_current(&self, command: &Value) -> bool {
        let kind = s(command, "type");
        if matches!(kind, "applyCoding" | "discardCoding") {
            return collaboration::current(&self.state["project"])
                .and_then(|run| coding::action(run, kind))
                .as_ref()
                == Some(command);
        }
        kind != "startWorkflow"
            || start_command(
                &self.state["project"],
                self.drafts.edits.contains_key(&self.key("brief")),
                s(&self.limit_form(&self.state["project"]), "turnLimit"),
            )
            .is_ok_and(|current| current == *command)
    }

    pub(super) fn workflow_banner(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        let run = &p["workflow"];
        ui.horizontal(|ui| {
            let c = palette(ui.ctx());
            let button = tab(
                ui,
                "Team workflow",
                self.selected == "workflow" || active(p),
                c.ink,
                ui.max_rect().bottom(),
            );
            if button.clicked() {
                self.selected = "workflow".into();
            }
            if b.is_null() {
                button.on_hover_text("Set the objective and choose a team");
                return;
            }
            if active(p) {
                self.stop_workflow(ui, run);
            }
            let current = b["revision"] == run["brief"]["revision"];
            let status = if !current {
                "Ready for review".into()
            } else if run["override"] == true {
                "Manual · open".into()
            } else if collaboration::collaborative(b) {
                let state = if active(p) {
                    collaboration::turn(run)
                } else {
                    format!(
                        "{} · {} · project {}",
                        s(run, "status"),
                        collaboration::progress(run),
                        if run["projectComplete"] == true {
                            "complete"
                        } else {
                            "open"
                        }
                    )
                };
                format!("{} · {state}", collaboration::runtime(b))
            } else if active(p) {
                format!(
                    "{} · {}/{}",
                    s(run, "phase"),
                    rows(run, "steps").len(),
                    rows(b, "team").len() - 1
                )
            } else {
                format!(
                    "{} · simulation {}",
                    s(run, "status"),
                    if run["projectComplete"] == true {
                        "complete"
                    } else {
                        "open"
                    }
                )
            };
            let summary = format!("r{} · {status}", b["revision"]);
            let objective = s(b, "objective").replace(['\n', '\r'], " ");
            button.on_hover_text(format!(
                "{summary}\n{objective}\n{}\n{}",
                describe(b),
                team(b)
            ));
        });
    }

    pub(super) fn stop_workflow(&mut self, ui: &mut Ui, run: &Value) {
        if danger(ui, "Stop workflow") {
            self.send(json!({"type":"stopWorkflow","run":run["id"]}), "");
        }
    }

    fn take_over(&mut self, ui: &mut Ui, run: &Value) {
        if run["override"] != true
            && ui
                .button("Take over")
                .on_hover_text("Stop this workflow and keep the project open for manual work.")
                .clicked()
        {
            self.send(json!({"type":"takeOver","run":run["id"]}), "");
        }
    }

    pub(super) fn workflow_panel(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        let run = &p["workflow"];
        heading(ui, "Team workflow");
        if !run.is_null() && run["brief"]["revision"] == b["revision"] {
            if active(p) {
                ui.horizontal_wrapped(|ui| {
                    self.stop_workflow(ui, run);
                    self.take_over(ui, run);
                });
            }
            evidence(ui, run, Some(self));
            if !active(p) {
                self.take_over(ui, run);
            }
            ui.separator();
        }
        if !active(p) {
            if !b.is_null() {
                title(ui, "Saved brief");
                if collaboration::collaborative(b) {
                    ui.strong(if live(b) {
                        format!("{} · {}", collaboration::runtime(b), live_model(p))
                    } else {
                        "Scripted demo · offline, no model calls".into()
                    });
                }
                ui.label(s(b, "objective"));
                ui.collapsing("Scope & team", |ui| {
                    ui.label(describe(b));
                    coding::saved(ui, b);
                    small(ui, team(b));
                });
                if b["mode"] == "supervised" {
                    small(
                        ui,
                        "Use resident controls for supervised work. Each live turn requires confirmation.",
                    );
                } else {
                    let mut form = self.limit_form(p);
                    if live(b) {
                        ui.horizontal(|ui| {
                            ui.label(format!("Turn limit (1–{MAX_MODEL_TURNS})"));
                            field(ui, &mut form, "turnLimit", "", 1);
                        });
                        self.drafts
                            .edit(&self.limit_key(p), &default_limit(&p["brief"]), &form);
                        if let Ok(limit) = parse_limit(s(&form, "turnLimit")) {
                            let warning = limit_warning(b, limit);
                            if !warning.is_empty() {
                                ui.colored_label(palette(ui.ctx()).danger, warning);
                            }
                        }
                    }
                    match start_command(
                        p,
                        self.drafts.edits.contains_key(&self.key("brief")),
                        s(&form, "turnLimit"),
                    ) {
                        Err(error) => {
                            ui.colored_label(palette(ui.ctx()).danger, error);
                        }
                        Ok(command) => {
                            let label = match s(b, "mode") {
                                "codex" | "chatgpt" => "Review Codex run & cost",
                                "scripted" => "Start offline demo",
                                _ => "Start queue simulation",
                            };
                            if primary(ui, label) {
                                self.start_saved(p, command);
                            }
                        }
                    }
                }
                ui.separator();
            }
            if b.is_null() {
                self.brief_editor(ui, p);
            } else {
                ui.collapsing("Revise brief and team", |ui| self.brief_editor(ui, p));
            }
        }
        for prior in std::iter::once(run).chain(rows(p, "history")).filter(|r| {
            !r.is_null() && (r["id"] != run["id"] || r["brief"]["revision"] != b["revision"])
        }) {
            ui.push_id(s(prior, "id"), |ui| {
                ui.collapsing(
                    format!(
                        "Previous · r{} · {}",
                        prior["brief"]["revision"],
                        s(prior, "status")
                    ),
                    |ui| evidence(ui, prior, None),
                );
            });
        }
    }

    fn brief_editor(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        let key = self.key("brief");
        let mut base = json!({"type":"saveBrief","revision":b["revision"],"mode":b["mode"].as_str().unwrap_or("supervised"),
            "members":rows(p,"agents").iter().filter(|a| b.is_null() || rows(b,"members").contains(&a["id"]) || a["chief"]==true).map(|a| &a["id"]).collect::<Vec<_>>()});
        for k in [
            "objective",
            "context",
            "criteria",
            "capacity",
            "arrivals",
            "peak",
        ] {
            base[k] = json!(s(b, k));
        }
        base["coding"] = coding::request(&b["coding"]);
        let mut f = self.drafts.get(&key, base.clone());
        let before = f["mode"].clone();
        ui.label("Runtime");
        let mut options = vec![
            ("supervised".into(), "Supervised work".into()),
            ("queue".into(), "Offline queue simulation".into()),
        ];
        if available(p) {
            options.extend([
                ("scripted".into(), "Team demo · scripted offline".into()),
                ("chatgpt".into(), "Codex · ChatGPT sign-in".into()),
                ("repository".into(), "Repository team".into()),
                ("coding".into(), "Coding team · Python (Linux)".into()),
                ("codex".into(), "Codex · OpenAI API key".into()),
            ]);
        }
        // Both coding variants use the same signed-in runtime on the wire.
        if coding::repository(&f) {
            f["mode"] = json!("repository");
        } else if coding::selected(&f) {
            f["mode"] = json!("coding");
        }
        choice(ui, &mut f, "mode", &options);
        match s(&f, "mode") {
            "repository" => {
                if !coding::repository(&f) {
                    f["coding"] =
                        json!({"kind":"repository","root":"","checks":"","locks":"","deps":""});
                }
                f["mode"] = json!("chatgpt");
            }
            "coding" => {
                if !coding::selected(&f) || coding::repository(&f) {
                    f["coding"] = json!({"root":"", "files":["",""], "checks":""});
                }
                f["mode"] = json!("chatgpt");
            }
            _ => f["coding"] = Value::Null,
        }
        if (f["mode"] == "queue") != (before == "queue") {
            f["criteria"] = json!("");
        }
        if coding::selected(&f) {
            coding::requirements(ui, coding::repository(&f));
        } else if f["mode"] == "queue" && ui.button("Load queue example").clicked() {
            f["mode"] = json!("queue");
            f["objective"] = json!("Check lunch-hour service capacity");
            f["context"] = json!("Six ten-minute periods at a café, starting with an empty line.");
            f["arrivals"] = json!("4, 8, 2, 6, 3, 5");
            f["capacity"] = json!("5");
            f["criteria"] = json!("0");
            f["peak"] = json!("3");
        }
        field(ui, &mut f, "objective", "Shared objective", 2);
        field(ui, &mut f, "context", "Context", 3);
        if f["mode"] == "queue" {
            small(
                ui,
                "The simulator only checks these numeric targets. It cannot interpret prose, edit files, call tools or ask questions.",
            );
            field(
                ui,
                &mut f,
                "arrivals",
                "Arrivals per period · comma-separated",
                2,
            );
            field(ui, &mut f, "capacity", "Capacity per period", 1);
            title(ui, "Success criteria");
            field(
                ui,
                &mut f,
                "criteria",
                "Workflow · maximum final backlog",
                1,
            );
            field(
                ui,
                &mut f,
                "peak",
                "Project also requires peak backlog at most",
                1,
            );
        } else {
            field(ui, &mut f, "criteria", "Success criteria", 3);
            match s(&f, "mode") {
                "chatgpt" => {
                    ui.colored_label(palette(ui.ctx()).danger, format!("Uses your existing Codex CLI 0.180.0 sign-in and account quota for {SIGNED_IN_MODEL}. No API key or fallback. The session is checked only after you authorize the run."));
                }
                "codex" => {
                    ui.colored_label(
                        palette(ui.ctx()).danger,
                        "Automatic model turns may cost money. Review data sharing and confirm before starting.",
                    );
                    if p["collaboration"]["codex"] != true {
                        small(
                            ui,
                            "Set OPENAI_API_KEY and AGENTVILLE_CODEX_MODEL before launch, or choose another runtime.",
                        );
                    }
                }
                "scripted" => small(
                    ui,
                    "Offline rehearsal with scripted replies and sample results. No model calls or real project work.",
                ),
                _ => small(
                    ui,
                    "Use direct controls for supervised work. T3 requires supervision.",
                ),
            }
        }
        if coding::repository(&f) || coding::SUPPORTED && coding::selected(&f) {
            coding::editor(ui, &mut f["coding"], &mut self.picker);
        }
        title(ui, "Team");
        let shared = collaboration::collaborative(&f);
        if coding::repository(&f) {
            small(
                ui,
                "Choose the Chief and three or four local teammates. One reviews independently and two or three own changes.",
            );
        } else if coding::selected(&f) {
            small(
                ui,
                "Select the Chief and exactly three local teammates for two file owners and an independent reviewer.",
            );
        } else if shared {
            small(
                ui,
                format!(
                    "Use {} for the Chief and at least two local teammates. Direct providers stay unchanged.",
                    collaboration::runtime(&f)
                ),
            );
        }
        let mut ids = vec![];
        for a in rows(p, "agents") {
            let chief = a["chief"] == true;
            let mut include = chief || rows(&f, "members").contains(&a["id"]);
            ui.add_enabled_ui(!chief, |ui| {
                ui.checkbox(
                    &mut include,
                    format!(
                        "{} · {} · {}",
                        s(a, "name"),
                        if chief { "Chief" } else { s(a, "role") },
                        if shared && a["provider"] == "sim" {
                            "Local"
                        } else {
                            s(a, "provider")
                        }
                    ),
                );
            });
            if include {
                ids.push(&a["id"]);
            }
        }
        f["members"] = json!(ids);
        self.drafts.edit(&key, &base, &f);
        let error = if shared { validate(p, &f).err() } else { None };
        if let Some(message) = &error {
            ui.colored_label(palette(ui.ctx()).danger, message);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(error.is_none(), |ui| primary(ui, "Save brief and team"))
                .inner
            {
                self.send(f, &key);
            }
            if self.drafts.edits.contains_key(&key) && ui.button("Discard draft").clicked() {
                self.drafts.edits.remove(&key);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(mode: &str) -> Value {
        let agents = ["Ari", "Bee", "Cal"].map(|name| {
            json!({
                "id":name, "name":name, "role":"Writer", "chief":name=="Ari",
                "model":"local","provider":"sim","transport":"sim"
            })
        });
        json!({
            "id":"town","name":"Garden","agents":agents,
            "collaboration":{"available":true,"codex":true,"model":"mock-123"},
            "brief":{"mode":mode,"revision":4,"objective":"Make a map",
                "context":"Test town","criteria":"Includes paths",
                "members":["Ari","Bee","Cal"],"team":agents},
            "workflow":{"id":"previous","brief":{"revision":3}}
        })
    }

    #[test]
    fn launch_requires_capability_saved_revision_and_local_team() {
        let p = project("scripted");
        assert_eq!(
            start_command(&p, false, "20").unwrap(),
            json!({"type":"startWorkflow","revision":4,"previous":"previous"})
        );
        assert!(start_command(&p, true, "20").is_err());
        for (pointer, value) in [
            ("/brief/revision", Value::Null),
            ("/brief/members", json!(["Ari", "Bee"])),
            ("/brief/context", json!("  ")),
            ("/collaboration", Value::Null),
            ("/collaboration/available", json!(false)),
            ("/agents/1/transport", json!("mcp")),
            ("/agents/2/provider", json!("custom")),
            ("/agents/0/name", json!("Renamed")),
        ] {
            let mut changed = p.clone();
            *changed.pointer_mut(pointer).unwrap() = value;
            assert!(start_command(&changed, false, "20").is_err(), "{pointer}");
        }
        let mut changed = p.clone();
        changed["agents"][2]["threadId"] = json!("thread");
        assert!(
            start_command(&changed, false, "20")
                .unwrap_err()
                .contains("T3")
        );
        changed = p;
        changed["collaboration"] = Value::Null;
        changed["brief"]["mode"] = json!("queue");
        assert!(start_command(&changed, false, "20").is_ok());
        changed["brief"]["mode"] = json!("supervised");
        assert!(start_command(&changed, false, "20").is_err());
    }

    fn app_for_render(p: &Value) -> (App, std::sync::mpsc::Receiver<Message>) {
        let (tx, commands) = std::sync::mpsc::channel();
        let (_, rx) = std::sync::mpsc::channel();
        let mut app = App::with_backend(Backend {
            tx,
            rx,
            closed: None,
        });
        app.state = Arc::new(json!({"project":p}));
        (app, commands)
    }

    #[test]
    fn codex_review_binds_exact_model_without_sending_a_command() {
        let mut p = project("codex");
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        app.start_saved(&p, start_command(&p, false, "20").unwrap());
        assert!(commands.try_recv().is_err());
        let dialog = app.confirmation.as_ref().unwrap();
        for label in [
            "mock-123",
            "charges",
            "Turn limit · 20",
            "90 seconds",
            "30 minutes",
            "4096 output tokens per turn",
            "no dollar cap",
            "cannot undo requests already sent",
            "saved brief",
            "roles",
            "relevant memory",
            "team outputs",
            "Ari",
            "Bee",
            "Cal",
        ] {
            assert!(dialog.body.contains(label), "{label}");
        }
        assert_eq!(
            dialog.command,
            json!({"type":"startWorkflow","revision":4,"previous":"previous","confirmProvider":"codex","confirmModel":"mock-123","turnLimit":20,"reviewId":review_id(&p, &json!("previous"), "mock-123", 20)})
        );
        assert!(app.review_current(&dialog.command));
        let mut replaced = p.clone();
        replaced["collaboration"]["model"] = json!("mock-456");
        app.state = Arc::new(json!({"project":replaced}));
        assert!(!app.review_current(&dialog.command));
        p["collaboration"]["codex"] = json!(false);
        assert!(start_command(&p, false, "20").is_err());
        p["collaboration"]["codex"] = json!(true);
        p["collaboration"]["model"] = json!(" ");
        assert!(start_command(&p, false, "20").is_err());
    }

    #[test]
    fn signed_in_consent_is_distinct_from_api_and_requires_no_key() {
        let mut p = project("chatgpt");
        p["collaboration"]["codex"] = json!(false);
        p["collaboration"]["model"] = json!("");
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        let command = start_command(&p, false, "20").unwrap();
        assert_eq!(command["confirmProvider"], "chatgpt");
        assert_eq!(command["confirmModel"], "gpt-6-luna");
        app.start_saved(&p, command.clone());
        let dialog = app.confirmation.as_ref().unwrap();
        for label in [
            "ChatGPT sign-in",
            "gpt-6-luna",
            "multiple provider requests",
            "no output token cap",
            "90 seconds",
            "Turn limit · 20",
            "30 minutes",
        ] {
            assert!(dialog.body.contains(label), "{label}");
        }
        assert!(!dialog.body.contains("4096"));
        assert!(app.review_current(&command));
        p["brief"]["mode"] = json!("codex");
        p["collaboration"]["codex"] = json!(true);
        p["collaboration"]["model"] = json!(SIGNED_IN_MODEL);
        app.state = Arc::new(json!({"project":p}));
        assert!(!app.review_current(&command));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn older_codex_runs_show_saved_evidence_without_assuming_a_budget() {
        let mut p = project("codex");
        p["workflow"] = json!({"id":"legacy", "brief":p["brief"], "status":"stopped",
            "turn":34, "summary":"Earlier evidence"});
        let (mut app, commands) = app_for_render(&p);
        let text = render(&mut app, "workflow", false);
        assert!(text.contains("34 accepted turns · limit unavailable"));
        assert!(text.contains("Earlier evidence"));
        assert_eq!(app.limit_form(&p)["turnLimit"], "20");
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn limit_is_per_run_and_stale_review_cannot_authorize() {
        let mut p = project("codex");
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        for invalid in ["", "0", "31", "1.5", "-1", "lots", "+17"] {
            assert!(start_command(&p, false, invalid).is_err());
        }
        for valid in [1, 17, 30] {
            let cmd = start_command(&p, false, &valid.to_string()).unwrap();
            assert_eq!(cmd["turnLimit"], valid);
        }
        assert!(limit_warning(&p["brief"], 10).is_empty());
        let key = app.limit_key(&p);
        app.drafts
            .edits
            .insert(key.clone(), json!({"turnLimit":"1"}));
        let text = render(&mut app, "workflow", false);
        assert!(text.contains("cannot finish"));
        app.start_saved(&p, start_command(&p, false, "1").unwrap());
        let dialog = app.confirmation.as_ref().unwrap();
        assert!(dialog.body.contains("at least 10 turns"));
        let command = dialog.command.clone();
        assert!(app.review_current(&command));
        app.drafts
            .edits
            .insert(key.clone(), json!({"turnLimit":"17"}));
        assert!(!app.review_current(&command));
        app.drafts.edits.insert(key, json!({"turnLimit":"1"}));
        for path in [
            "/brief/objective",
            "/brief/context",
            "/brief/team/1/name",
            "/workflow/id",
        ] {
            let mut changed = p.clone();
            *changed.pointer_mut(path).unwrap() = json!("changed");
            app.state = Arc::new(json!({"project":changed}));
            assert!(!app.review_current(&command));
        }
        p["workflow"]["id"] = json!("new run");
        assert_eq!(app.limit_form(&p)["turnLimit"], "20");
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn only_explicit_authorization_dispatches_the_saved_run_at_minimum_window_size() {
        for mode in ["chatgpt", "codex"] {
            authorize_at_minimum_size(mode);
        }
    }

    fn controls(app: &mut App, size: egui::Vec2) -> impl FnMut(&str, Option<&str>) + '_ {
        let ctx = egui::Context::default();
        theme(&ctx);
        let mut draw = move |events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            )
        };
        move |caption, edit| {
            draw(vec![]);
            let frame = draw(vec![]);
            let pos = frame
                .shapes
                .iter()
                .rev()
                .find_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape
                        && t.galley.text() == caption
                    {
                        assert!(
                            shape.clip_rect.contains(t.pos),
                            "{caption} at {:?} outside {:?}",
                            t.pos,
                            shape.clip_rect
                        );
                        assert!(
                            shape.clip_rect.contains(t.pos + t.galley.size()),
                            "{caption} ends at {:?} outside {:?}",
                            t.pos + t.galley.size(),
                            shape.clip_rect
                        );
                        Some(t.pos + t.galley.size() * 0.5)
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| panic!("Missing {caption}"));
            for pressed in [true, false] {
                draw(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            if let Some(text) = edit {
                draw(vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Text(text.into()),
                ]);
            }
        }
    }

    fn authorize_at_minimum_size(mode: &str) {
        let p = project(mode);
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        let mut click = controls(&mut app, egui::vec2(900., 590.));
        click("20", Some("1"));
        click("Review Codex run & cost", None);
        click("Cancel", None);
        assert!(commands.try_recv().is_err());
        click("1", Some("17"));
        click("Review Codex run & cost", None);
        assert!(commands.try_recv().is_err());
        click("Authorize Codex run", None);
        let Message::Command(cmd) = commands.try_recv().unwrap() else {
            panic!("Expected start")
        };
        assert_eq!(cmd["type"], "startWorkflow");
        assert_eq!(cmd["confirmed"], true);
        assert_eq!(cmd["confirmModel"], live_model(&p));
        assert_eq!(cmd["confirmProvider"], mode);
        assert_eq!(cmd["turnLimit"], 17);
        assert_eq!(cmd["previous"], "previous");
        assert_eq!(cmd["revision"], 4);
        assert_eq!(cmd["project"], "town");
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn resident_mode_switch_is_local_in_both_views() {
        for (operations, provider, label, size) in [
            (false, "sim", "Simulator", egui::vec2(900., 590.)),
            (true, "t3", "T3", egui::vec2(1500., 950.)),
        ] {
            let mut p = project("supervised");
            p["agents"][1]["provider"] = json!(provider);
            let (mut app, commands) = app_for_render(&p);
            app.operations = operations;
            app.selected = "Bee".into();
            controls(&mut app, size)(label, None);
            assert!(app.direct.legacy);
            controls(&mut app, size)("Direct AI", None);
            assert!(!app.direct.legacy);
            assert!(commands.try_recv().is_err());
        }
    }

    #[test]
    fn stop_targets_the_current_attempt_even_with_a_long_task_and_output() {
        let mut p = project("supervised");
        let a = &mut p["agents"][1];
        a["status"] = json!("running");
        a["task"] = json!("A long task. ".repeat(400));
        a["output"] = json!("Working. ".repeat(400));
        a["attempt"] = json!("current-attempt");
        for operations in [false, true] {
            let (mut app, commands) = app_for_render(&p);
            app.operations = operations;
            app.selected = "Bee".into();
            controls(&mut app, egui::vec2(900., 590.))("Stop", None);
            let Message::Command(command) = commands.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(command["type"], "stop");
            assert_eq!(command["attempt"], "current-attempt");
            assert_eq!(command["agent"], "Bee");
            assert!(commands.try_recv().is_err());
        }
    }

    fn render(app: &mut App, panel: &str, operations: bool) -> String {
        let ctx = egui::Context::default();
        theme(&ctx);
        app.selected = panel.to_owned();
        app.operations = operations;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1260., 1000.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| app.draw(ctx))
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    mod coding;

    #[test]
    fn roster_uses_one_dash_only_when_neither_task_nor_activity_exists() {
        let mut p = project("supervised");
        p["agents"][1]["task"] = json!("Inspect the footbridge");
        p["events"] = json!([{"agent":"Cal", "text":"Review completed"}]);
        let (mut app, commands) = app_for_render(&p);
        let text = render(&mut app, "Ari", true);
        assert_eq!(text.lines().filter(|line| *line == "—").count(), 1);
        assert!(text.contains("Inspect the footbridge"));
        assert!(text.contains("Review completed"));
        assert!(!text.contains("No current task"));
        assert!(!text.contains("No activity yet"));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn town_and_operations_show_only_current_turns_and_match_receipts_to_replies() {
        let mut p = project("codex");
        p["agents"][1]["task"] = json!("Previous task");
        p["agents"][1]["output"] = json!("Previous output");
        p["events"] = json!([{"agent":"Bee","text":"Old direct event"}]);
        p["workflow"] = json!({
            "id":"this-run","brief":p["brief"],"turn":5,"turnLimit":17,"dispatched":6,"phase":"pod","actor":"Bee",
            "status":"running","chief":"Ari","summary":"Making map",
            "log":[{"agent":"Bee","text":"Sketching paths"}],
            "meeting":{"agenda":"Pick route","required":["Bee","Cal"],
                "contributions":[{"agent":"Bee","text":"Take bridge","concern":"Missing map key"}]},
            "pod":{"goal":"Draft map","integrator":"Cal",
                "tasks":[{"agent":"Bee","task":"Draw bridge","artifact":"Blue ink"}],"result":"River crossing"},
            "mail":[{"id":"a","from":"Bee","to":"Cal","status":"answered","text":"Color?"},
                {"id":"b","from":"Cal","to":"Bee","status":"delivered","replyTo":"a","text":"Blue"},
                {"id":"c","from":"Ari","to":"Cal","status":"saved","text":"Review"}]
        });
        let (mut app, commands) = app_for_render(&p);
        for operations in [false, true] {
            for (panel, expected) in [
                ("Bee", &["Draw bridge", "Sketching paths"][..]),
                (
                    "mail",
                    &[
                        "Bee to Cal",
                        "Cal to Bee",
                        "Answered",
                        "Reply to #1",
                        "Delivered to model",
                        "Saved",
                        "Color?",
                    ],
                ),
                (
                    "meeting",
                    &[
                        "Pick route",
                        "Missing · Cal",
                        "Take bridge",
                        "Concern · Missing map key",
                    ],
                ),
                ("pod", &["Integrator · Cal", "Blue ink", "River crossing"]),
                (
                    "workflow",
                    &[
                        "Turns 6/17 · 11 remaining · pod · Bee",
                        "Stop workflow",
                        "Take over",
                    ],
                ),
            ] {
                let text = render(&mut app, panel, operations);
                if operations {
                    assert!(text.contains("Saved · Ari to Cal"));
                }
                for word in expected {
                    assert!(text.contains(word), "{panel} missing {word} in {text}");
                }
                for old in [
                    "Previous task",
                    "Previous output",
                    "Old direct event",
                    "Start offline demo",
                ] {
                    assert!(!text.contains(old), "{panel} showed {old}");
                }
            }
        }
        assert!(commands.try_recv().is_err());
        p["workflow"]["status"] = json!("succeeded");
        p["workflow"]["check"] = json!("Paths verified");
        p["workflow"]["decision"] = json!("Accept map");
        p["workflow"]["projectComplete"] = json!(true);
        let (mut done, _) = app_for_render(&p);
        let text = render(&mut done, "workflow", false);
        for word in [
            "Project complete",
            "Paths verified",
            "Accept map",
            "Team result",
            "River crossing",
        ] {
            assert!(text.contains(word));
        }
        assert!(text.find("River crossing").unwrap() < text.find("Chief & team log").unwrap());
        p["brief"]["revision"] = json!(5);
        assert!(collaboration::current(&p).is_none());
        let (mut revised, _) = app_for_render(&p);
        assert!(render(&mut revised, "workflow", false).contains("Previous · r4 · succeeded"));
    }
}
