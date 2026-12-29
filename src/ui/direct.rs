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

// egui schedules window-wide focus changes before drawing the popup. Keep
// navigation in list order, including rows outside the visible scroll area.
fn choice_keys(ui: &Ui) -> (isize, bool) {
    use egui::Key;
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    ui.input_mut(|input| {
        let mut step = 0;
        let mut activate = false;
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            match key {
                Key::Tab if modifiers.shift => step -= 1,
                Key::Tab | Key::ArrowDown | Key::ArrowRight => step += 1,
                Key::ArrowUp | Key::ArrowLeft => step -= 1,
                Key::Enter | Key::Space => activate = true,
                _ => return true,
            }
            false
        });
        (step, activate)
    })
}

fn choice<T: PartialEq, L: AsRef<str>>(
    ui: &mut Ui,
    id: &str,
    current: T,
    label: &str,
    options: impl IntoIterator<Item = (T, L)>,
) -> (egui::Response, Option<T>) {
    let was_open = egui::ComboBox::is_open(ui.ctx(), ui.make_persistent_id(egui::Id::new(id)));
    let mut chosen = None;
    let menu = egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .height((ui.ctx().content_rect().height() * 0.45).min(385.))
        .truncate()
        .selected_text(label)
        .show_ui(ui, |ui| {
            ui.set_width(ui.available_width().max(220.));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            // The keystroke that opened the menu must not select an option.
            let (step, activate) = if was_open {
                choice_keys(ui)
            } else {
                (0, false)
            };
            let mut rows: Vec<_> = options
                .into_iter()
                .map(|(value, text)| {
                    let row = ui.selectable_label(value == current, text.as_ref());
                    (value, row)
                })
                .collect();
            if rows.is_empty() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                ui.close();
                return;
            }
            let focused = rows.iter().position(|(_, row)| row.has_focus());
            let start = focused
                .or_else(|| rows.iter().position(|(value, _)| *value == current))
                .unwrap_or(0);
            let index = (start as isize + step).rem_euclid(rows.len() as isize) as usize;
            let row = &rows[index].1;
            if focused != Some(index) {
                row.request_focus();
            }
            if !was_open || step != 0 {
                row.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
            }
            if let Some(i) = rows
                .iter()
                .position(|(_, r)| r.clicked())
                .or(activate.then_some(index))
            {
                chosen = Some(rows.swap_remove(i).0);
                ui.close();
            }
        });
    let response = menu.response;
    if menu.inner.is_some() {
        if chosen.is_some() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            response.request_focus();
        }
    } else if !egui::Popup::is_any_open(ui.ctx()) && (response.has_focus() || response.hovered()) {
        let spacing = ui.spacing();
        let space = response.rect.width()
            - 2. * spacing.button_padding.x
            - spacing.icon_width
            - spacing.icon_spacing;
        let text = ui.painter().layout_no_wrap(
            label.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()),
            palette(ui.ctx()).ink,
        );
        if text.size().x > space {
            // A response's default popup ID belongs to the combo list. Use a
            // separate tooltip area so its cached size never constrains the menu.
            let tooltip = if response.has_focus() {
                egui::Tooltip::for_widget(&response)
            } else {
                egui::Tooltip::for_enabled(&response)
            };
            tooltip.show(|ui| {
                ui.label(label);
            });
        }
    }
    (response, chosen)
}

fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) {
    // The theme's button radius makes a small checkbox look like a radio button.
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.corner_radius = 3.into();
        }
        ui.checkbox(checked, label);
    });
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(palette(ui.ctx()).muted));
}

fn sheet(c: Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(c.surface)
        .stroke(Stroke::new(1.0_f32, c.border))
        .inner_margin(16)
        .corner_radius(10)
}

fn answer(ui: &mut Ui, label: &str, text: &str) {
    let c = palette(ui.ctx());
    sheet(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        heading(ui, label);
        ui.label(RichText::new(text).color(c.ink).size(16.));
    });
}

fn evidence(ui: &mut Ui, label: &str, text: &str) {
    if !text.is_empty() {
        egui::CollapsingHeader::new(RichText::new(label).heading().size(15.)).show(ui, |ui| {
            ui.label(text);
        });
    }
}

pub(super) fn mode_switch(ui: &mut Ui, value: &mut bool, first: &str, second: &str) {
    let c = palette(ui.ctx());
    egui::Frame::new()
        .fill(c.canvas)
        .corner_radius(10)
        .inner_margin(4)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let width = (ui.available_width() - 4.) * 0.5;
                for (mode, label) in [(false, first), (true, second)] {
                    let button = if *value == mode {
                        egui::Button::selectable(
                            true,
                            RichText::new(label).heading().size(15.).color(c.ink),
                        )
                        .fill(c.soft)
                        .stroke(Stroke::new(1.0_f32, c.accent))
                    } else {
                        egui::Button::selectable(false, RichText::new(label).color(c.muted))
                    };
                    if ui.add_sized([width, 32.], button).clicked() {
                        *value = mode;
                    }
                }
            });
        });
}

fn reading_scroll(ui: &mut Ui) -> egui::ScrollArea {
    let style = &mut ui.spacing_mut().scroll;
    *style = egui::style::ScrollStyle::solid();
    style.foreground_color = true;
    egui::ScrollArea::vertical().animated(false)
}

// Run after the nested horizontal file viewers so only the reading pane moves.
fn page_scroll(ui: &Ui, modal: bool) {
    let page = ui.clip_rect().height() * 0.85;
    let distance = ui.input_mut(|i| {
        let key = |i: &mut egui::InputState, key| i.consume_key(egui::Modifiers::NONE, key);
        if key(i, egui::Key::PageDown) {
            -page
        } else if key(i, egui::Key::PageUp) {
            page
        } else if modal && key(i, egui::Key::Home) {
            ui.min_rect().height()
        } else if modal && key(i, egui::Key::End) {
            -ui.min_rect().height()
        } else {
            0.
        }
    });
    if distance != 0. {
        ui.scroll_with_delta(egui::vec2(0., distance));
    }
}

fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .inner_margin(24)
        .corner_radius(12)
}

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
    return_focus: Option<egui::Id>,
    review_id: Uuid,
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
        self.return_focus = None;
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
                ui.strong("Stopping…");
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
            let open = if count > 0 && !self.accounts.needs_login() {
                ui.add(egui::Button::new(label).frame_when_inactive(false))
                    .clicked()
            } else {
                primary(ui, &label)
            };
            if open {
                self.return_focus = ui.memory(|m| m.focused());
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
            let alternative = if a["provider"] == "sim" {
                "try Simulator"
            } else {
                "use T3"
            };
            hint(
                ui,
                &format!(
                    "Connect AI above to give {} a task, or {alternative}.",
                    s(a, "name")
                ),
            );
        } else {
            let draft = self.drafts.entry(id.into()).or_default();
            let mine = self
                .flight
                .as_ref()
                .filter(|f| f.direct.as_deref() == Some(id));
            let mut steer = false;
            if let Some(f) = mine {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::Spinner::new().size(14.));
                    if f.stopping() {
                        ui.strong("Stopping…");
                    } else {
                        ui.strong("Running");
                        if danger(ui, "Stop") {
                            f.stop();
                        }
                        if !f.stopping() && primary(ui, "Steer") {
                            f.stop();
                            steer = true;
                            draft.steering = true;
                            draft.error =
                                Some("Revise the task and review a replacement turn.".into());
                        }
                    }
                });
            } else if self.flight.is_some() {
                hint(ui, "Finish or stop the current AI task first.");
            } else if self.accounts.count() == 0 {
                hint(ui, "Reconnect in the top bar to run another task.");
            }
            ui.strong("Task");
            let editor = ui.add(
                egui::TextEdit::multiline(&mut draft.task)
                    .id_salt((self.edit_session, id))
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .hint_text("Give this resident a task…")
                    .margin(8.),
            );
            if steer {
                editor.request_focus();
            }
            ui.add_enabled_ui(self.flight.is_none(), |ui| {
                self.accounts.choose(ui, &mut draft.model);
            });
            if self.flight.is_none() {
                if draft.history.available() {
                    checkbox(
                        ui,
                        &mut draft.include_previous,
                        "Include recent conversation",
                    );
                }
                if self.writing.history.available() {
                    checkbox(
                        ui,
                        &mut draft.include_team,
                        "Include recent written team results",
                    );
                }
            }
            let mut review = false;
            if self.flight.is_none() {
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
                ui.colored_label(palette(ui.ctx()).danger, error);
            }
            if !draft.output.is_empty() {
                answer(ui, "Last reply", &draft.output);
            }
            hint(ui, "One reply per run · Session only");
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
                    Ok(r) => self.open_review(ui, r),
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
                Err(_) if !self.team.review.is_empty() => self.team.rejected = true,
                Err(e) => self.team.error = Some(format!("{} · {e}", f.stage)),
                _ => unreachable!(),
            }
        }
    }

    fn open_review(&mut self, ui: &Ui, request: Request) {
        self.return_focus = ui.memory(|m| m.focused());
        self.review_id = Uuid::new_v4();
        self.review = Some(request);
    }

    fn review_body(&self, ui: &mut Ui, p: &Value, request: &Request, sharing: &str) -> bool {
        let kind = request.kind();
        let mut valid = true;
        let body = reading_scroll(ui)
            .id_salt(("consent", self.review_id))
            .max_height((ui.ctx().content_rect().height() - 348.).clamp(120., 540.))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(sharing);
                title(ui, "Task and selected context");
                ui.label(request.input());
                for (i, a) in request.residents.iter().enumerate() {
                    ui.separator();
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
                                palette(ui.ctx()).danger,
                                "Resident or connection changed. Cancel and review again.",
                            );
                        }
                    }
                    ui.label(&a.instructions);
                }
                if request.files.is_some() {
                    title(ui, "Selected files");
                    coding::file_preview(ui, &self.team.preview);
                }
                page_scroll(ui, true);
            });
        if body.content_size.y > body.inner_rect.height() + 1. {
            let roles = request.residents.len();
            let mut summary = format!("{roles} role{}", if roles == 1 { "" } else { "s" });
            if request.files.is_some() {
                let files = self.team.preview.len();
                summary.push_str(&format!(
                    " · {files} file{}",
                    if files == 1 { "" } else { "s" }
                ));
            }
            let more = body.state.offset.y + body.inner_rect.height() + 1. < body.content_size.y;
            let cue = if more {
                "Scroll to review (Page Down)"
            } else {
                "End of review (Page Up)"
            };
            ui.label(
                RichText::new(format!("{summary} · {cue}"))
                    .heading()
                    .size(15.)
                    .color(palette(ui.ctx()).accent),
            );
        }
        valid
    }

    pub fn dialog(&mut self, ctx: &egui::Context, p: &Value) {
        if !self.modal() {
            // Underlying widgets surrender focus while the last modal layer is active.
            if let Some(id) = self.return_focus.take() {
                ctx.memory_mut(|m| m.request_focus(id));
                ctx.request_repaint();
            }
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
        let opening = ctx.memory(|m| m.top_modal_layer().is_none());
        let response = egui::Modal::new(egui::Id::new("send_ai"))
            .frame(dialog_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(620.);
                let (label, cost, sharing) = match kind {
                    Kind::Written => (
                        "Review written team", "Up to 4 billable turns",
                        "All three models see the task, selected context, team names and their own instructions. The writer sees the Chief’s assignment. The reviewer also sees the draft. The Chief uses all three steps for the final answer.",
                    ),
                    Kind::Coding => (
                        "Review coding team", "Up to 3 billable turns",
                        "Each model sees the task, selected files and its own instructions. The builder sees the plan. The reviewer sees the diff and checks.",
                    ),
                    Kind::Direct => (
                        "Review direct task", "1 billable turn",
                        "Only the task, selected context and saved role instructions below go to this model.",
                    ),
                };
                heading(ui, label);
                ui.strong(cost);
                let c = palette(ctx);
                let valid = sheet(c)
                    .fill(c.canvas)
                    .show(ui, |ui| self.review_body(ui, p, request, sharing))
                    .inner;
                ui.strong("Check for secrets. Filters can miss them.");
                hint(ui, "Stop prevents further turns. The provider may still process a sent request.");
                if request.residents.iter().any(|a| a.model.provider == crate::standalone::CHATGPT) {
                    hint(ui, "Failed or interrupted ChatGPT turns end sign-in. Reconnect before retrying.");
                }
                ui.horizontal(|ui| {
                    let back = ui.button("Cancel");
                    if opening {
                        back.request_focus();
                    }
                    cancel = back.clicked();
                    ok = ui.add_enabled_ui(valid, |ui| {
                        primary(ui, if kind == Kind::Direct { "Send & run" } else { "Send & run team" })
                    }).inner;
                });
            });
        if ok {
            let request = self.review.take().unwrap();
            self.return_focus = None;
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

    pub(super) fn frame(
        ctx: &egui::Context,
        size: egui::Vec2,
        key: Option<egui::Key>,
        mut draw: impl FnMut(&egui::Context),
    ) -> HashMap<String, egui::Rect> {
        let events = key
            .into_iter()
            .map(|key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            })
            .collect();
        draw_events(ctx, size, events, &mut draw)
    }

    pub(super) fn draw_events(
        ctx: &egui::Context,
        size: egui::Vec2,
        events: Vec<egui::Event>,
        mut draw: impl FnMut(&egui::Context),
    ) -> HashMap<String, egui::Rect> {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| {
                draw(ctx);
                theme::focus_ring(ctx);
            },
        );
        output
            .shapes
            .into_iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = shape.shape {
                    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                    if shape.clip_rect.contains_rect(rect) {
                        return Some((t.galley.text().to_owned(), rect));
                    }
                }
                None
            })
            .collect()
    }

    pub(super) fn click(
        ctx: &egui::Context,
        pos: egui::Pos2,
        mut draw: impl FnMut(&egui::Context),
    ) {
        for pressed in [true, false] {
            draw_events(
                ctx,
                egui::vec2(900., 590.),
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
                &mut draw,
            );
        }
    }

    #[test]
    fn clicking_steer_focuses_the_task_for_typing() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let size = egui::vec2(900., 590.);
        let (mut desk, _tx) = fixture(true);
        let mut draw = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(272.);
                desk.controls(ui, &Value::Null, &json!({"id":"a"}));
            });
        };
        let labels = frame(&ctx, size, None, &mut draw);
        click(&ctx, labels["Steer"].center(), &mut draw);
        draw_events(
            &ctx,
            size,
            vec![egui::Event::Text("revised".into())],
            &mut draw,
        );
        assert!(desk.flight.as_ref().unwrap().stopping());
        assert!(desk.drafts["a"].task.contains("revised"));
    }

    #[test]
    fn active_controls_fit_compact_inspector_and_team_footer() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let size = egui::vec2(900., 590.);
        let project = json!({"agents":[{"id":"a","name":"Ada"}]});
        let (mut desk, _tx) = fixture(true);
        let labels = frame(&ctx, size, None, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(272.);
                desk.controls(ui, &project, &project["agents"][0]);
            });
        });
        assert!(labels.contains_key("Stop") && labels.contains_key("Steer"));
        let (mut desk, tx) = fixture(false);
        desk.written = true;
        desk.writing.begin("Brief".into());
        desk.flight.as_mut().unwrap().kind = Kind::Written;
        tx.send(Event::Progress(Update::Stage(3))).unwrap();
        desk.poll(&ctx);
        let labels = frame(&ctx, size, None, |ctx| {
            egui::TopBottomPanel::top("navigation")
                .exact_height(48.)
                .show(ctx, |_| {});
            desk.workbench(ctx, &project);
        });
        let stage = &desk.flight.as_ref().unwrap().stage;
        assert!(labels.contains_key("Stop AI") && labels.contains_key(stage));
        assert!(labels[stage].right() < 332. && labels[stage].bottom() < 590.);
        assert!(labels.contains_key(&format!("Ada · {stage}")));
        assert!(labels.contains_key("Work in progress"));
        assert!(!labels.contains_key("How the team worked"));
    }

    #[test]
    fn rejected_proposal_shows_the_review_without_export_controls() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let (mut desk, tx) = fixture(false);
        desk.written = false;
        desk.team.summary = "Edit example".into();
        desk.team.diff = "@@ example\n-old\n+new".into();
        tx.send(Event::Progress(Update::Review("Missing case".into())))
            .unwrap();
        tx.send(Event::Done(Err(anyhow::anyhow!(
            "Reviewer did not approve. Export disabled."
        ))))
        .unwrap();
        desk.poll(&ctx);
        let labels = frame(&ctx, egui::vec2(900., 590.), None, |ctx| {
            desk.workbench(ctx, &Value::Null);
        });
        assert!(labels.contains_key("Changes requested"));
        assert!(labels.contains_key("Missing case"));
        assert!(!labels.contains_key("Export to new folder"));
        assert!(desk.team.error.is_none());
    }

    #[test]
    fn long_review_keeps_cancel_visible_and_escape_never_sends() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let size = egui::vec2(900., 590.);
        let mut desk = Desk {
            review: Some(Request {
                goal: "Brief ".repeat(500),
                context: "Previous answer ".repeat(500),
                files: None,
                residents: vec![
                    Resident {
                        id: "a".into(),
                        name: "Ada".into(),
                        instructions: "Review.".into(),
                        model: Model {
                            provider: crate::standalone::CHATGPT.into(),
                            model: "fixture".into()
                        },
                    };
                    3
                ],
            }),
            ..Default::default()
        };
        let mut draw = |ctx: &egui::Context| desk.dialog(ctx, &Value::Null);
        frame(&ctx, size, None, &mut draw);
        let labels = frame(&ctx, size, None, &mut draw);
        for text in [
            "Review written team",
            "Cancel",
            "Send & run team",
            "Up to 4 billable turns",
        ] {
            assert!(labels.contains_key(text), "{text} clipped or missing");
        }
        frame(&ctx, size, Some(egui::Key::Escape), &mut draw);
        assert!(desk.review.is_none() && desk.flight.is_none());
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
