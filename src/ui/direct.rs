//! Session-only controls. A single foreground request owns its cancellation
//! token and reply channel. Account changes wait for it to drain.
use super::*;
use crate::standalone::{Kind, Model, Output, Request, Resident, Update};
use anyhow::{Context, Result, ensure};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};

mod accounts;
mod coding;
mod written;
use accounts::Accounts;
use coding::Team;
use written::{History, Writing};

#[derive(Default)]
struct Draft {
    model: Option<Model>,
    task: String,
    history: History,
    include_previous: bool,
    include_team: bool,
    steering: bool,
    output: String,
    error: Option<String>,
}

enum Event {
    Progress(Update),
    Done(Result<Output>),
}

struct Flight {
    direct: Option<String>,
    kind: Kind,
    goal: String,
    cancel: Arc<AtomicBool>,
    events: Receiver<Event>,
    started: Instant,
    stage: String,
    roster: Vec<String>,
    index: usize,
    abandoned: bool,
}

impl Flight {
    fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }
    fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
pub(super) struct Desk {
    accounts: Accounts,
    drafts: HashMap<String, Draft>,
    team: Team,
    writing: Writing,
    written: bool,
    review: Option<Request>,
    flight: Option<Flight>,
    edit_session: Uuid,
    pub team_open: bool,
    pub legacy: bool,
}

impl Desk {
    pub fn modal(&self) -> bool {
        self.accounts.open || self.review.is_some()
    }

    pub fn reset_project(&mut self) {
        self.stop();
        if let Some(f) = &mut self.flight {
            f.abandoned = true;
            f.roster.clear();
            f.direct = None;
            f.goal.clear();
        }
        self.edit_session = Uuid::new_v4();
        self.review = None;
        self.team = Team::default();
        self.writing = Writing::default();
        self.drafts.clear();
        self.team_open = false;
        self.legacy = false;
    }

    pub fn stop(&mut self) {
        if let Some(f) = &self.flight {
            f.stop();
        }
    }

    pub fn status(&self, id: &str) -> Option<&str> {
        let f = self
            .flight
            .as_ref()
            .filter(|f| !f.abandoned && f.roster[f.index] == id)?;
        Some(if f.stopping() {
            "Stopping…"
        } else if f.direct.is_some() {
            "Direct AI · running"
        } else {
            &f.stage
        })
    }

    pub fn activity(&self, p: &Value) -> Option<String> {
        let f = self.flight.as_ref().filter(|f| !f.abandoned)?;
        let id = &f.roster[f.index];
        Some(format!("{}  ·  {}", name(p, id), self.status(id)?))
    }

    pub fn town<'a>(&self, p: &'a Value) -> std::borrow::Cow<'a, Value> {
        let Some(f) = self.flight.as_ref().filter(|f| !f.abandoned) else {
            return std::borrow::Cow::Borrowed(p);
        };
        let mut view = p.clone();
        if let Some(a) = view["agents"]
            .as_array_mut()
            .and_then(|list| list.iter_mut().find(|a| a["id"] == f.roster[f.index]))
        {
            a["status"] = json!("running");
            a["task"] = json!(if f.direct.is_some() {
                "Direct AI task"
            } else {
                &f.stage
            });
            a["output"] = Value::Null;
            if let Some(model) = self
                .drafts
                .get(&f.roster[f.index])
                .and_then(|d| d.model.as_ref())
            {
                a["provider"] = json!(model.provider);
                a["model"] = json!(model.model);
            }
        }
        std::borrow::Cow::Owned(view)
    }

    pub fn toolbar(&mut self, ui: &mut Ui, selected: &mut String) {
        if let Some(f) = &self.flight {
            if f.stopping() {
                ui.label(RichText::new("Stopping…").color(PAPER));
            } else {
                if danger(ui, "Stop AI") {
                    f.stop();
                }
                if primary(
                    ui,
                    if f.direct.is_some() {
                        "View task"
                    } else {
                        "View team"
                    },
                ) {
                    self.team_open = f.direct.is_none();
                    self.written = f.kind == Kind::Written;
                    self.legacy = false;
                    *selected = f.roster[f.index].clone();
                }
            }
        } else {
            let count = self.accounts.count();
            let label = if self.accounts.needs_login() {
                "Sign in again".into()
            } else if count == 0 {
                "Connect AI".into()
            } else {
                format!("Accounts · {count}")
            };
            if primary(ui, &label) {
                self.accounts.open = true;
            }
        }
    }

    fn resident(&self, p: &Value, id: &str) -> Result<Resident> {
        let model = self
            .drafts
            .get(id)
            .and_then(|d| d.model.clone())
            .context("Connect a provider and choose a model.")?;
        self.accounts.destination(&model)?;
        Resident::read(p, id, model)
    }

    pub fn controls(&mut self, ui: &mut Ui, p: &Value, a: &Value) {
        let id = s(a, "id");
        if self.accounts.count() == 0 && !self.drafts.contains_key(id) {
            egui::Frame::new()
                .fill(SOFT)
                .inner_margin(12)
                .corner_radius(9)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    title(ui, &format!("Work with {}", s(a, "name")));
                    ui.label("Connect a model for individual tasks, team writing or code changes.");
                    if self.flight.is_none() && primary(ui, "Connect AI") {
                        self.accounts.open = true;
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.link("Written team").clicked() {
                            self.team_open = true;
                            self.written = true;
                        }
                        if ui.link("Coding team").clicked() {
                            self.team_open = true;
                            self.written = false;
                        }
                    });
                    small(ui, "No setup needed to explore the simulator.");
                });
        } else {
            if self.flight.is_none() && self.accounts.count() == 0 && primary(ui, "Connect AI") {
                self.accounts.open = true;
            }
            let draft = self.drafts.entry(id.into()).or_default();
            title(ui, "Direct task");
            let mine = self
                .flight
                .as_ref()
                .filter(|f| f.direct.as_deref() == Some(id));
            ui.add_enabled_ui(self.flight.is_none(), |ui| {
                self.accounts.choose(ui, &mut draft.model);
            });
            let editor = ui.add(
                egui::TextEdit::multiline(&mut draft.task)
                    .id_salt((self.edit_session, id))
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .hint_text("Give this resident a task…")
                    .margin(8.),
            );
            if self.flight.is_none() {
                if draft.history.available() {
                    ui.checkbox(&mut draft.include_previous, "Include recent conversation");
                }
                if self.writing.history.available() {
                    ui.checkbox(
                        &mut draft.include_team,
                        "Include recent written team results",
                    );
                }
            }
            let mut review = false;
            if let Some(f) = mine {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    if f.stopping() {
                        ui.label("Stopping…");
                    } else if danger(ui, "Stop") {
                        f.stop();
                    }
                    if !f.stopping() && ui.button("Steer").clicked() {
                        f.stop();
                        editor.request_focus();
                        draft.steering = true;
                        draft.error = Some("Revise the task and review a replacement turn.".into());
                    }
                });
            } else if self.flight.is_some() {
                small(ui, "Finish or stop the current AI task first.");
            } else {
                ui.horizontal_wrapped(|ui| {
                    if self.accounts.count() > 0 {
                        review = primary(
                            ui,
                            if draft.steering {
                                "Review replacement"
                            } else if draft.output.is_empty() {
                                "Review & run"
                            } else {
                                "Run again"
                            },
                        );
                    }
                    if draft.history.available() && ui.button("Clear conversation").clicked() {
                        draft.history = History::default();
                        draft.output.clear();
                        draft.task.clear();
                        draft.error = None;
                        draft.include_previous = false;
                        draft.include_team = false;
                        self.edit_session = Uuid::new_v4();
                    }
                });
            }
            if let Some(error) = &draft.error {
                ui.colored_label(RUST, error);
            }
            if !draft.output.is_empty() {
                title(ui, "Last reply");
                ui.label(&draft.output);
            }
            small(
                ui,
                "Session only · one text reply per run. Edit saved role instructions below.",
            );
            if review {
                let goal = draft.task.clone();
                let mut parts = vec![];
                if draft.include_previous {
                    parts.push(format!(
                        "Resident conversation\n{}",
                        draft.history.context()
                    ));
                }
                if draft.include_team {
                    parts.push(format!("Written team\n{}", self.writing.history.context()));
                }
                match self.resident(p, id).and_then(|a| {
                    Request::new(p, vec![a], &goal, None)?.sharing(parts.join("\n\n"))
                }) {
                    Ok(r) => self.review = Some(r),
                    Err(e) => self.drafts.get_mut(id).unwrap().error = Some(e.to_string()),
                }
            }
        }
    }

    fn launch(&mut self, ctx: &egui::Context, request: Request) {
        let kind = request.kind();
        let direct = if kind != Kind::Direct {
            let summary = format!(
                "{}\n{}",
                request.goal,
                request
                    .residents
                    .iter()
                    .map(|a| format!("{} · {}", a.name, a.model.model))
                    .collect::<Vec<_>>()
                    .join("   /   ")
            );
            if kind == Kind::Written {
                self.writing.begin(summary);
            } else {
                self.team.clear_results();
                self.team.summary = summary;
            }
            None
        } else {
            let id = request.residents[0].id.clone();
            let draft = self.drafts.get_mut(&id).unwrap();
            draft.error = None;
            draft.steering = false;
            draft.include_previous = false;
            draft.include_team = false;
            draft.output.clear();
            Some(id)
        };
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.flight = Some(Flight {
            kind,
            goal: request.goal.clone(),
            roster: request.residents.iter().map(|a| a.id.clone()).collect(),
            index: 0,
            abandoned: false,
            direct,
            cancel: cancel.clone(),
            events,
            started: Instant::now(),
            stage: "Starting…".into(),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = request.execute(
                &cancel,
                |step| {
                    let _ = tx.send(Event::Progress(step));
                    ctx.request_repaint();
                },
                Model::complete,
            );
            let _ = tx.send(Event::Done(result));
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.accounts.refresh();
        let Some(f) = &mut self.flight else { return };
        let limit = if f.direct.is_some() { 150 } else { 450 };
        if f.started.elapsed() >= Duration::from_secs(limit) {
            f.stop();
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let result = loop {
            match f.events.try_recv() {
                Ok(Event::Done(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err(anyhow::anyhow!("Turn interrupted."));
                }
                Ok(Event::Progress(_)) if f.stopping() => continue,
                Ok(Event::Progress(step)) => match step {
                    Update::Stage(n) => {
                        f.index = n % f.roster.len();
                        let jobs = f.kind.jobs();
                        f.stage = format!("{} of {}  ·  {}", n + 1, jobs.len(), jobs[n]);
                    }
                    Update::Plan(t) if f.kind == Kind::Written => self.writing.assignment = t,
                    Update::Draft(t) => self.writing.draft = t,
                    Update::Review(t) if f.kind == Kind::Written => self.writing.review = t,
                    Update::Plan(t) => self.team.plan = t,
                    Update::Diff(t) => self.team.diff = t,
                    Update::Checks(t) => self.team.checks = t,
                    Update::Review(t) => self.team.review = t,
                },
            }
        };
        let f = self.flight.take().unwrap();
        if f.abandoned {
            return;
        }
        if let Some(id) = &f.direct {
            let Some(draft) = self.drafts.get_mut(id) else {
                return;
            };
            if f.stopping() {
                draft.error.get_or_insert_with(|| {
                    "Stopped. Edit the task to steer, then review a new run.".into()
                });
            } else {
                match result {
                    Ok(Output::Text(text)) => {
                        draft.history.record(&f.goal, &text);
                        draft.output = text;
                    }
                    Err(e) => draft.error = Some(e.to_string()),
                    _ => unreachable!(),
                }
            }
        } else if f.kind == Kind::Written {
            if f.stopping() {
                self.writing.error = Some("Stopped. Review before starting again.".into());
            } else {
                match result {
                    Ok(Output::Text(text)) => {
                        self.writing.history.record(&f.goal, &text);
                        self.writing.answer = text;
                    }
                    Err(e) => self.writing.error = Some(format!("{} · {e}", f.stage)),
                    _ => unreachable!(),
                }
            }
        } else if f.stopping() {
            self.team.error = Some("Stopped. Review before starting again.".into());
        } else {
            match result {
                Ok(Output::Approved(proposal)) => self.team.proposal = Some(proposal),
                Err(e) => self.team.error = Some(format!("{} · {e}", f.stage)),
                _ => unreachable!(),
            }
        }
    }

    fn review_body(&self, ui: &mut Ui, p: &Value, request: &Request) -> bool {
        let kind = request.kind();
        let mut valid = true;
        egui::ScrollArea::vertical()
            .id_salt("consent")
            .max_height(ui.ctx().content_rect().height() * 0.45)
            .show(ui, |ui| {
                title(ui, "Task");
                ui.label(request.input());
                for (i, a) in request.residents.iter().enumerate() {
                    title(
                        ui,
                        &if kind != Kind::Direct {
                            format!("{}  ·  {}", kind.jobs()[i], a.name)
                        } else {
                            a.name.clone()
                        },
                    );
                    match self.resident(p, &a.id).and_then(|current| {
                        ensure!(current == *a, "The resident changed.");
                        self.accounts.destination(&a.model)
                    }) {
                        Ok(destination) => {
                            ui.strong(destination);
                        }
                        _ => {
                            valid = false;
                            ui.colored_label(
                                RUST,
                                "Resident or connection changed. Cancel and review again.",
                            );
                        }
                    }
                    ui.label(&a.instructions);
                }
                if request.files.is_some() {
                    title(ui, "Selected files");
                    for (name, content) in &self.team.preview {
                        ui.strong(name);
                        ui.monospace(content);
                    }
                }
            });
        valid
    }

    pub fn dialog(&mut self, ctx: &egui::Context, p: &Value) {
        if !self.modal() {
            return;
        }
        if self.accounts.open {
            self.accounts.dialog(ctx);
            return;
        }
        let Some(request) = &self.review else { return };
        let kind = request.kind();
        let mut ok = false;
        let mut cancel = false;
        let response=egui::Modal::new(egui::Id::new("send_ai")).show(ctx,|ui|{
            ui.set_width(590.);
            heading(ui,match kind{Kind::Written=>"Review written team",Kind::Coding=>"Review coding team",Kind::Direct=>"Review direct task"});
            ui.label(match kind{
                Kind::Written=>"Up to four billable turns. All three models see the task and context below, team names and their own role. The writer sees the Chief’s assignment. The reviewer also sees the draft. The Chief sees all three steps to write the final answer.",
                Kind::Coding=>
                "Up to three billable turns. Each model receives the objective, selected files and its own role instructions. The builder sees the plan. The reviewer sees the diff and checks.",
                Kind::Direct=>"One billable turn. Only the task, selected context and saved role instructions below go to this model.",
            });
            small(ui,"Review for secrets. Filters can miss them. Stop prevents further turns. The provider may still process a sent request.");
            if request.residents.iter().any(|a|a.model.provider==crate::standalone::CHATGPT) {
                small(ui,"A failed or interrupted ChatGPT turn discards the sign-in. Reconnect before retrying.");
            }
            let valid = self.review_body(ui,p,request);
            ui.horizontal(|ui|{
                cancel=ui.button("Cancel").clicked();
                ok=ui.add_enabled_ui(valid,|ui|primary(ui,if kind!=Kind::Direct {"Send & run team"} else {"Send & run"})).inner;
            });
        });
        if ok {
            let request = self.review.take().unwrap();
            self.launch(ctx, request);
        } else if cancel || response.should_close() {
            self.review = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portable;

    fn fixture(direct: bool) -> (Desk, mpsc::Sender<Event>) {
        let (tx, events) = mpsc::channel();
        let mut desk = Desk::default();
        desk.drafts.entry("a".into()).or_default().task = "private".into();
        desk.flight = Some(Flight {
            kind: if direct { Kind::Direct } else { Kind::Coding },
            goal: "sample".into(),
            direct: direct.then(|| "a".into()),
            cancel: Arc::new(AtomicBool::new(false)),
            events,
            started: Instant::now(),
            stage: "Starting".into(),
            roster: vec!["a".into(), "b".into(), "c".into()],
            index: 0,
            abandoned: false,
        });
        (desk, tx)
    }

    #[test]
    fn switching_projects_clears_files_export_drafts_and_late_events() -> Result<()> {
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        let root = dir.path().canonicalize()?;
        #[cfg(windows)]
        let root = dir.path().to_owned();
        let path = root.join("sample.json");
        std::fs::write(&path, "{}")?;
        let proposal = portable::load(&[path])?
            .propose(r#"{"files":[{"path":"sample.json","content":"[]"}]}"#)?;
        let ctx = egui::Context::default();
        for kind in [Kind::Direct, Kind::Written, Kind::Coding] {
            let (mut desk, tx) = fixture(kind == Kind::Direct);
            desk.flight.as_mut().unwrap().kind = kind;
            desk.writing.history.record("brief", "answer");
            desk.writing.answer = "private".into();
            desk.team
                .preview
                .push(("sample.json".into(), "private".into()));
            desk.team.plan = "private".into();
            desk.team.proposal = Some(proposal.clone());
            let old = desk.edit_session;
            desk.reset_project();
            assert!(desk.flight.as_ref().unwrap().stopping());
            assert_ne!(desk.edit_session, old);
            for step in [
                Update::Stage(1),
                Update::Plan("late".into()),
                Update::Draft("late".into()),
                Update::Diff("late".into()),
                Update::Checks("late".into()),
                Update::Review("late".into()),
            ] {
                tx.send(Event::Progress(step)).unwrap();
            }
            let output = if kind != Kind::Coding {
                Output::Text("late".into())
            } else {
                Output::Approved(proposal.clone())
            };
            tx.send(Event::Done(Ok(output))).unwrap();
            desk.poll(&ctx);
            assert!(desk.flight.is_none() && desk.drafts.is_empty());
            assert!(desk.team.preview.is_empty() && desk.team.proposal.is_none());
            assert!(
                desk.team.plan.is_empty()
                    && desk.team.diff.is_empty()
                    && desk.team.checks.is_empty()
                    && desk.team.review.is_empty()
            );
            assert!(desk.team.error.is_none());
            assert!(!desk.writing.history.available());
            assert!(
                desk.writing.answer.is_empty()
                    && desk.writing.assignment.is_empty()
                    && desk.writing.draft.is_empty()
                    && desk.writing.review.is_empty()
            );
        }
        Ok(())
    }

    #[test]
    fn projection_never_changes_saved_residents_and_stop_discards_late_text() {
        let ctx = egui::Context::default();
        let project = json!({"agents":[{"id":"a","name":"Ada","status":"idle","task":"saved"},{"id":"b","name":"Kit","status":"idle"}]});
        let (mut desk, tx) = fixture(false);
        tx.send(Event::Progress(Update::Stage(1))).unwrap();
        desk.poll(&ctx);
        assert_eq!(desk.town(&project)["agents"][1]["status"], "running");
        assert_eq!(project["agents"][1]["status"], "idle");
        assert!(desk.activity(&project).unwrap().contains("Builder"));
        let (mut desk, tx) = fixture(true);
        assert_eq!(desk.town(&project)["agents"][0]["task"], "Direct AI task");
        assert_eq!(project["agents"][0]["task"], "saved");
        tx.send(Event::Done(Ok(Output::Text("late".into()))))
            .unwrap();
        desk.stop();
        desk.poll(&ctx);
        assert!(desk.drafts["a"].output.is_empty());
        assert!(desk.drafts["a"].error.is_some());
        assert!(desk.activity(&project).is_none());
    }
}
