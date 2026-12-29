mod coding;
pub(crate) mod collaboration;
mod direct;
mod inspector;
#[cfg(all(
    feature = "town3d",
    any(target_os = "linux", target_os = "macos", windows)
))]
pub(crate) mod scene;
mod theme;
mod workflows;
use theme::bold;
pub(crate) use theme::{Palette, palette};

use crate::{
    Backend, Companion, Message,
    engine::{rows, s},
    team::busy,
    town,
};
use eframe::egui::{self, Color32, RichText, Stroke, Ui, vec2};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

// Fixed artwork colors. Native controls use palette(ctx) instead.
pub(crate) const INK: Color32 = Color32::from_rgb(33, 48, 59);
#[allow(dead_code)]
const SLATE: Color32 = Color32::from_rgb(30, 48, 59);
#[allow(dead_code)]
const EDGE: Color32 = Color32::from_rgb(212, 215, 208);
pub(crate) const TEAL: Color32 = Color32::from_rgb(23, 104, 94);
pub(crate) const PAPER: Color32 = Color32::from_rgb(255, 253, 245);
#[allow(dead_code)]
const IVORY: Color32 = Color32::from_rgb(241, 239, 232);
pub(crate) const SOFT: Color32 = Color32::from_rgb(226, 239, 234);
#[allow(dead_code)]
const RUST: Color32 = Color32::from_rgb(160, 62, 41);
pub(crate) const MUTED: Color32 = Color32::from_rgb(84, 101, 111);

pub fn icon() -> egui::IconData {
    let mut rgba = Vec::new();
    for y in 0i32..64 {
        for x in 0i32..64 {
            let d = (x - 32).abs();
            let color = if d <= 23 && y >= 9 + d && y <= 17 + d {
                Color32::from_rgb(255, 176, 101)
            } else if d <= 17 && y >= 17 + d && y <= 51 && !(d <= 5 && y >= 37) {
                PAPER
            } else if (d - 22).max(0).pow(2) + ((y - 32).abs() - 22).max(0).pow(2) < 100 {
                TEAL
            } else {
                Color32::TRANSPARENT
            };
            rgba.extend(color.to_array());
        }
    }
    egui::IconData {
        rgba,
        width: 64,
        height: 64,
    }
}

#[cfg(test)]
fn theme(ctx: &egui::Context) {
    theme::setup(ctx, None);
}

fn houses(ui: &Ui, rect: egui::Rect, c: Palette) {
    let at = |x, y| rect.min + vec2(x, y) * (rect.width() / 26.);
    for (x, y, color) in [
        (0., 9., c.muted),
        (14., 7., c.attention),
        (7., 1., c.accent),
    ] {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                at(x, 24.),
                at(x, y + 6.),
                at(x + 6., y),
                at(x + 12., y + 6.),
                at(x + 12., 24.),
            ],
            color,
            Stroke::new(1.5_f32, c.surface),
        ));
        ui.painter().rect_filled(
            egui::Rect::from_min_max(at(x + 4.5, y + 8.), at(x + 7.5, y + 12.)),
            0.,
            c.surface,
        );
    }
}

fn tab(ui: &mut Ui, label: &str, selected: bool, color: Color32, bottom: f32) -> egui::Response {
    let c = palette(ui.ctx());
    let text = if selected {
        RichText::new(label).heading().size(15.).color(c.accent)
    } else {
        RichText::new(label).color(color)
    };
    let response = ui.add(egui::Button::new(text).frame_when_inactive(false));
    if selected {
        ui.painter().hline(
            response.rect.x_range().shrink(4.),
            bottom - 1.5,
            Stroke::new(3.0_f32, c.accent),
        );
    }
    response
}

fn primary(ui: &mut Ui, name: &str) -> bool {
    let c = palette(ui.ctx());
    ui.add(
        egui::Button::new(RichText::new(name).color(c.on_accent).heading().size(15.))
            .fill(c.accent)
            .stroke(Stroke::NONE),
    )
    .clicked()
}
fn danger(ui: &mut Ui, name: &str) -> bool {
    let c = palette(ui.ctx());
    ui.add(
        egui::Button::new(RichText::new(name).color(c.danger))
            .stroke(Stroke::new(1.0_f32, c.danger)),
    )
    .clicked()
}
fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(palette(ui.ctx()).muted).size(13.));
}
fn heading(ui: &mut Ui, text: &str) {
    ui.heading(text);
}
fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.);
    ui.label(RichText::new(text).heading().size(17.));
}
fn name<'a>(p: &'a Value, id: &str) -> &'a str {
    if id == "human" {
        return "You";
    }
    rows(p, "agents")
        .iter()
        .find(|a| a["id"] == id)
        .map(|a| s(a, "name"))
        .unwrap_or("Former resident")
}
fn attention(a: &Value) -> bool {
    matches!(s(a, "status"), "blocked" | "waiting" | "unknown")
}

#[derive(Default)]
struct Drafts {
    edits: HashMap<String, Value>,
    submitted: HashMap<String, (String, Value)>,
}
impl Drafts {
    fn get(&self, key: &str, mut base: Value) -> Value {
        if let Some(changes) = self.edits.get(key).and_then(Value::as_object) {
            for (field, value) in changes {
                base[field] = value.clone();
            }
        }
        base
    }
    fn edit(&mut self, key: &str, base: &Value, form: &Value) {
        let mut changes = json!({});
        for (field, value) in form.as_object().unwrap() {
            if base[field] != *value {
                changes[field] = value.clone();
            }
        }
        if changes == json!({}) {
            self.edits.remove(key);
        } else {
            self.edits.insert(key.to_owned(), changes);
        }
    }
    fn submit(&mut self, id: &str, key: &str) {
        if let Some(edits) = self.edits.get(key) {
            self.submitted
                .insert(id.into(), (key.into(), edits.clone()));
        }
    }
    fn finish(&mut self, id: &str, success: bool) {
        if let Some((key, sent)) = self.submitted.remove(id)
            && success
            && self.edits.get(&key) == Some(&sent)
        {
            self.edits.remove(&key);
        }
    }
}

struct Confirmation {
    command: Value,
    key: String,
    caption: String,
    body: String,
    scroll_id: Uuid,
    focus_cancel: bool,
    dependency_trust: Option<bool>,
}

pub struct App {
    backend: Backend,
    direct: direct::Desk,
    state: Arc<Value>,
    selected: String,
    operations: bool,
    #[cfg(all(
        feature = "town3d",
        any(target_os = "linux", target_os = "macos", windows)
    ))]
    scene: Option<scene::Scene>,
    motion: town::Motion,
    search: String,
    filter: usize,
    drafts: Drafts,
    confirmation: Option<Confirmation>,
    picker: Option<coding::FolderPicker>,
    appearance_dir: Option<std::path::PathBuf>,
    restore_focus: Option<egui::Id>,
    discovering: bool,
    notice: Option<(String, Instant, bool)>,
}
impl App {
    pub fn new(ctx: &egui::Context, client: Companion) -> Self {
        let dir = crate::home().ok();
        theme::setup(ctx, dir.as_deref());
        let mut app = Self::with_backend(Backend::start(ctx.clone(), client));
        app.appearance_dir = dir;
        app
    }
    fn with_backend(backend: Backend) -> Self {
        Self {
            backend,
            direct: direct::Desk::default(),
            state: Arc::new(Value::Null),
            selected: String::new(),
            operations: false,
            #[cfg(all(
                feature = "town3d",
                any(target_os = "linux", target_os = "macos", windows)
            ))]
            scene: std::env::var_os("AGENTVILLE_2D")
                .is_none()
                .then(scene::Scene::default),
            motion: town::Motion::default(),
            search: String::new(),
            filter: 0,
            drafts: Drafts::default(),
            confirmation: None,
            picker: None,
            appearance_dir: None,
            restore_focus: None,
            discovering: false,
            notice: None,
        }
    }
    fn key(&self, form: &str) -> String {
        format!(
            "{}/{}/{form}",
            s(&self.state["project"], "id"),
            self.selected
        )
    }
    fn send(&mut self, mut c: Value, key: &str) {
        let id = Uuid::new_v4().to_string();
        c["commandId"] = json!(id);
        if c.get("project").is_none() {
            c["project"] = self.state["project"]["id"].clone();
        }
        self.drafts.submit(&id, key);
        if self.backend.tx.send(Message::Command(c)).is_err() {
            self.notice = Some((
                "Workspace closed. Restart AgentVille.".into(),
                Instant::now(),
                true,
            ));
        }
    }
    fn confirm(&mut self, c: Value, key: &str, caption: &str, body: String) {
        self.confirmation = Some(Confirmation {
            scroll_id: Uuid::new_v4(),
            focus_cancel: true,
            dependency_trust: (c["type"] == "startWorkflow"
                && self.state["project"]["dependenciesTrusted"] != true
                && crate::collaboration::coding::repository::scope(&self.state["project"])
                    .is_some())
            .then_some(false),
            command: c,
            key: key.into(),
            caption: caption.into(),
            body,
        });
    }
    fn receive(&mut self) {
        while let Ok(update) = self.backend.rx.try_recv() {
            self.discovering = update.discovering;
            self.drafts.finish(&update.command, update.error.is_none());
            if let Some(error) = update.error {
                self.notice = Some((error, Instant::now(), true));
            } else if !update.command.is_empty() {
                self.notice = Some(("Updated".into(), Instant::now(), false));
            }
            if let Some(v) = update.state {
                let p = &v["project"];
                if p["id"] != self.state["project"]["id"] {
                    self.direct.reset_project();
                    self.picker = None;
                    self.search.clear();
                    self.filter = 0;
                    self.selected.clear();
                    self.confirmation = None;
                }
                if self.selected.is_empty()
                    || (Uuid::parse_str(&self.selected).is_ok()
                        && !rows(p, "agents").iter().any(|a| a["id"] == self.selected))
                {
                    self.selected = s(&p["agents"][0], "id").into();
                }
                if self.selected == "new"
                    && rows(p, "agents").len() > rows(&self.state["project"], "agents").len()
                {
                    self.selected = s(rows(p, "agents").last().unwrap(), "id").into();
                }
                self.state = Arc::new(v);
            }
        }
    }
    fn header(&mut self, ctx: &egui::Context, p: &Value) {
        let c = palette(ctx);
        let compact = ctx.content_rect().width() <= 1030.;
        egui::TopBottomPanel::top("navigation")
            .exact_height(if compact { 48. } else { 56. })
            .frame(
                egui::Frame::new()
                    .fill(c.surface)
                    .inner_margin(egui::Margin::symmetric(if compact { 12 } else { 20 }, 0)),
            )
            .show(ctx, |ui| {
                let bottom = ui.max_rect().bottom();
                ui.painter().hline(
                    ctx.content_rect().x_range(),
                    bottom - 0.5,
                    Stroke::new(1.0_f32, c.border),
                );
                if ctx.content_rect().width() < 1140. {
                    ui.spacing_mut().button_padding.x = 7.;
                    ui.spacing_mut().item_spacing.x = 5.;
                }
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(26., 26.), egui::Sense::hover());
                    houses(ui, r, c);
                    if !compact {
                        ui.label(RichText::new("AgentVille").font(bold(19.)));
                        ui.add_space(6.);
                    }
                    let state = self.state.clone();
                    // ComboBox::width is a minimum. Bound its parent so a long
                    // project name can never push the run controls off screen.
                    let width = if compact { 104. } else { 134. };
                    let project = ui
                        .allocate_ui(vec2(width, ui.spacing().interact_size.y), |ui| {
                            egui::ComboBox::from_id_salt("projects")
                                .width(width)
                                .truncate()
                                .selected_text(s(p, "name"))
                                .show_ui(ui, |ui| {
                                    ui.set_width(300.);
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                    for row in rows(&state, "projects") {
                                        if ui
                                            .selectable_label(p["id"] == row["id"], s(row, "name"))
                                            .clicked()
                                        {
                                            if p["id"] != row["id"] {
                                                self.direct.stop();
                                            }
                                            self.send(
                                                json!({"type":"switch","project":row["id"]}),
                                                "",
                                            );
                                        }
                                    }
                                })
                                .response
                        })
                        .inner;
                    if project.has_focus() && !egui::Popup::is_any_open(ctx) {
                        project.show_tooltip_text(s(p, "name"));
                    } else {
                        project.on_hover_text(s(p, "name"));
                    }
                    ui.add_space(if compact { 3. } else { 12. });
                    for (operations, team, label) in [
                        (false, false, "Town"),
                        (true, false, "Operations"),
                        (false, true, "AI teams"),
                    ] {
                        let active = self.direct.team_open == team
                            && (team || self.operations == operations);
                        if tab(ui, label, active, c.muted, bottom).clicked() {
                            self.operations = operations;
                            self.direct.team_open = team;
                        }
                    }
                    let narrow = ctx.content_rect().width() < 1140.;
                    let actions = if narrow { 307. } else { 346. };
                    let run = if self.direct.activity(p).is_some() {
                        100.
                    } else {
                        0.
                    };
                    ui.add_space((ui.available_width() - actions - run).max(0.));
                    theme::picker(ui, self.appearance_dir.as_deref());
                    self.direct.toolbar(ui, &mut self.selected);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.project_stop(ui, p);
                        ui.separator();
                    });
                });
            });
    }

    fn project_stop(&mut self, ui: &mut Ui, p: &Value) {
        let c = palette(ui.ctx());
        let stop = ui.add(
            egui::Button::new(RichText::new("    Stop project").color(c.danger))
                .frame_when_inactive(false),
        );
        let mark = stop.rect.left_center() + vec2(ui.spacing().button_padding.x + 3., 0.);
        ui.painter().rect_filled(
            egui::Rect::from_center_size(mark, vec2(8., 8.)),
            2.,
            c.danger,
        );
        if stop.clicked() {
            let body = format!(
                "Stop AI tasks, clear queues and stop work in {}? MCP requests interruption. \
                 Stop CLI turns directly in T3 and verify their effects.",
                s(p, "name")
            );
            self.confirm(json!({"type":"stopAll"}), "", "Stop project", body);
        }
    }

    fn local_tools(&mut self, ui: &mut Ui, p: &Value) {
        let compact = ui.available_width() < 700.;
        let c = palette(ui.ctx());
        let width = ui.available_width();
        let height = if compact { 44. } else { 48. };
        ui.allocate_ui_with_layout(
            vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if compact {
                    ui.spacing_mut().button_padding.x = 7.;
                    ui.spacing_mut().item_spacing.x = 6.;
                }
                let hot = self.confirmation.is_none()
                    && !self.direct.modal()
                    && !egui::Popup::is_any_open(ui.ctx())
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K));
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(if cfg!(target_os = "macos") {
                            "Find   ⌘ K"
                        } else {
                            "Find   Ctrl K"
                        })
                        .margin(egui::Margin::symmetric(10, 5))
                        .desired_width(
                            (width - if compact { 390. } else { 480. }).clamp(100., 260.),
                        ),
                );
                if hot {
                    search.request_focus();
                }
                ui.scope(|ui| {
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                    egui::ComboBox::from_id_salt("filter")
                        .width(if compact { 114. } else { 138. })
                        .show_index(ui, &mut self.filter, 4, |i| {
                            ["Everyone", "Active", "Resting", "Needs you"][i]
                        });
                });
                let motion = match (self.motion.paused, compact) {
                    (true, true) => "Resume",
                    (true, false) => "Resume motion",
                    (false, true) => "Pause",
                    (false, false) => "Pause motion",
                };
                if ui
                    .add(egui::Button::new(motion).frame_when_inactive(false))
                    .on_hover_text("Toggle town animation. Tasks keep running.")
                    .clicked()
                {
                    self.motion.paused = !self.motion.paused;
                }
                ui.add_space((ui.available_width() - if compact { 146. } else { 168. }).max(0.));
                if ui
                    .add(egui::Button::new("+ Agent").frame_when_inactive(false))
                    .clicked()
                {
                    self.selected = "new".into();
                }
                if ui
                    .add(egui::Button::new("Settings").frame_when_inactive(false))
                    .clicked()
                {
                    self.selected = "settings".into();
                }
            },
        );
        if (self.filter != 0 || !self.search.is_empty())
            && !rows(p, "agents")
                .iter()
                .any(|a| town::visible(a, town::active_run(p), &self.search, self.filter))
        {
            ui.horizontal(|ui| {
                ui.colored_label(c.muted, "No residents match.");
                if ui.button("Clear filters").clicked() {
                    self.search.clear();
                    self.filter = 0;
                }
            });
        }
    }

    fn footer(&mut self, ctx: &egui::Context, p: &Value) {
        let c = palette(ctx);
        let compact = ctx.content_rect().width() <= 1030.;
        egui::TopBottomPanel::bottom("activity")
            .exact_height(if compact { 36. } else { 40. })
            .frame(
                egui::Frame::new()
                    .fill(c.surface)
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ctx, |ui| {
                let bottom = ui.max_rect().bottom();
                ui.painter().hline(
                    ctx.content_rect().x_range(),
                    ui.max_rect().top() + 0.5,
                    Stroke::new(1.0_f32, c.border),
                );
                ui.spacing_mut().button_padding = vec2(if compact { 6. } else { 9. }, 3.);
                ui.spacing_mut().interact_size.y = 30.;
                ui.horizontal_centered(|ui| {
                    let unread = rows(p, "mail")
                        .iter()
                        .filter(|m| m["read"] == false)
                        .count();
                    let open = rows(p, "meetings")
                        .iter()
                        .filter(|m| m["decision"] == "")
                        .count();
                    let count = rows(p, "agents").iter().filter(|a| attention(a)).count();
                    let labels = if let Some(run) = collaboration::current(p) {
                        collaboration::navigation(run)
                    } else {
                        let [mail, meeting, pods] = if compact {
                            ["Mail", "Meeting", "Pods"]
                        } else {
                            ["Mailroom", "Town center", "Office pods"]
                        };
                        [
                            ("mail", format!("{mail}  {unread}")),
                            ("meeting", format!("{meeting}  {open}")),
                            ("pod", format!("{pods}  {}", rows(p, "pods").len())),
                        ]
                    };
                    for (key, label) in labels {
                        if tab(ui, &label, self.selected == key, c.muted, bottom).clicked() {
                            self.selected = key.into();
                        }
                    }
                    if tab(
                        ui,
                        &format!("Needs you  {count}"),
                        self.operations && self.filter == 3,
                        if count > 0 { c.attention } else { c.muted },
                        bottom,
                    )
                    .clicked()
                    {
                        self.filter = 3;
                        self.search.clear();
                        self.operations = true;
                    }
                    if tab(ui, "Activity", self.selected == "events", c.muted, bottom).clicked() {
                        self.selected = "events".into();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.workflow_banner(ui, p);
                        if ui.available_width() > 140.
                            && (!compact
                                || crate::workflow::active(p)
                                || self.direct.activity(p).is_some())
                        {
                            let activity = self.direct.activity(p).unwrap_or_else(|| {
                                if self.discovering {
                                    "Checking T3…".into()
                                } else if let Some((text, at, false)) = &self.notice
                                    && at.elapsed() < Duration::from_secs(3)
                                {
                                    text.clone()
                                } else if let Some(run) =
                                    collaboration::current(p).filter(|r| r["status"] == "running")
                                {
                                    rows(run, "log")
                                        .last()
                                        .map(|e| s(e, "text"))
                                        .unwrap_or_else(|| s(run, "summary"))
                                        .into()
                                } else if self.state["connection"]["online"] == true {
                                    "T3 discovered".into()
                                } else {
                                    s(&p["events"][0], "text").into()
                                }
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(activity.replace(['\n', '\r'], " "))
                                        .size(13.)
                                        .color(c.muted),
                                )
                                .truncate(),
                            );
                        }
                    });
                });
            });
    }
    fn workspace(&mut self, ui: &mut Ui, p: &Value) {
        #[cfg(all(
            feature = "town3d",
            any(target_os = "linux", target_os = "macos", windows)
        ))]
        if !self.operations
            && let Some(scene) = &mut self.scene
        {
            scene.reserve(ui);
            return;
        }
        town::show(
            ui,
            &self.direct.town(p),
            &mut self.selected,
            self.operations,
            &mut self.motion,
            &self.search,
            self.filter,
        );
    }
    fn modal(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.confirmation else {
            return;
        };
        if !self.review_current(&dialog.command) {
            self.confirmation = None;
            self.notice = Some((
                "Workflow changed. Review the current brief or proposal again.".into(),
                Instant::now(),
                true,
            ));
            return;
        }
        let dialog = self.confirmation.as_mut().unwrap();
        if dialog.focus_cancel && self.restore_focus.is_none() {
            self.restore_focus = ctx.memory(|memory| memory.focused());
        }
        let mut ok = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("confirm"))
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(22)
                    .corner_radius(12),
            )
            .show(ctx, |ui| {
                let diff = dialog.command["type"] == "applyCoding";
                ui.set_width(if diff {
                    (ctx.content_rect().width() - 80.).min(920.)
                } else {
                    470.
                });
                heading(ui, &dialog.caption);
                egui::ScrollArea::vertical()
                    .id_salt(dialog.scroll_id)
                    .max_height(ctx.content_rect().height() * 0.6)
                    .show(ui, |ui| {
                        if diff {
                            ui.monospace(&dialog.body);
                        } else {
                            ui.label(&dialog.body);
                        }
                    });
                if let Some(trusted) = &mut dialog.dependency_trust {
                    ui.checkbox(
                        trusted,
                        "I trust the listed dependencies and allow checks to use them.",
                    );
                }
                ui.horizontal(|ui| {
                    let safe = ui.button("Cancel");
                    if dialog.focus_cancel && ui.is_visible() {
                        safe.request_focus();
                        dialog.focus_cancel = false;
                    }
                    cancel = safe.clicked();
                    ok = ui
                        .add_enabled_ui(dialog.dependency_trust.unwrap_or(true), |ui| {
                            primary(ui, &dialog.caption)
                        })
                        .inner;
                });
            });
        if ok {
            let mut d = self.confirmation.take().unwrap();
            if d.dependency_trust == Some(true)
                && let Some(scope) =
                    crate::collaboration::coding::repository::scope(&self.state["project"])
            {
                d.command["confirmDependencies"] =
                    json!(crate::collaboration::coding::repository::confirmation(
                        &scope,
                        &d.command["reviewId"]
                    ));
            }
            if d.command["type"] == "stopAll" {
                self.direct.stop();
            }
            d.command["confirmed"] = json!(true);
            self.send(d.command, &d.key);
        } else if cancel || response.should_close() {
            self.confirmation = None;
        }
    }
    fn draw(&mut self, ctx: &egui::Context) {
        self.receive();
        self.direct.poll(ctx);
        let state = self.state.clone();
        let p = &state["project"];
        if p.is_null() {
            egui::CentralPanel::default().show(ctx, |ui| {
                heading(ui, "AgentVille");
                if let Some((msg, _, _)) = &self.notice {
                    ui.colored_label(palette(ctx).danger, msg);
                    ui.label("Close other copies and check the data directory before restarting.");
                } else {
                    ui.spinner();
                }
            });
            return;
        }
        let width = ctx.content_rect().width();
        let compact = width <= 1030.;
        let c = palette(ctx);
        let target = if compact { 32. } else { 36. };
        if ctx.style().spacing.interact_size.y != target {
            ctx.style_mut(|style| style.spacing.interact_size.y = target);
        }
        if self.confirmation.is_none()
            && ctx.memory(|m| m.top_modal_layer().is_none())
            && let Some(id) = self.restore_focus.take()
        {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        self.header(ctx, p);
        if let Some((msg, _, true)) = &self.notice {
            let mut close = false;
            egui::TopBottomPanel::bottom("error")
                .max_height(120.)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        close = ui.button("Dismiss").clicked();
                        egui::ScrollArea::vertical().max_height(96.).show(ui, |ui| {
                            ui.colored_label(c.danger, msg);
                        });
                    });
                });
            if close {
                self.notice = None;
            }
        }
        if self.direct.team_open {
            self.direct.workbench(ctx, p);
            self.direct.dialog(ctx, p);
            self.modal(ctx);
            return;
        }
        self.footer(ctx, p);
        let (default, min, max) = if compact {
            (304., 304., 304.)
        } else if width < 1400. {
            (360., 320., 380.)
        } else {
            (384., 320., 420.)
        };
        egui::SidePanel::right(egui::Id::new(("inspector", default as u32)))
            .default_width(default)
            .width_range(min..=max)
            .resizable(!compact)
            .frame(egui::Frame::new().fill(c.surface).inner_margin(16))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt((
                        &self.selected,
                        s(p, "id"),
                        (self.selected == "workflow" || collaboration::current(p).is_some())
                            .then(|| (p["brief"]["revision"].as_u64(), s(&p["workflow"], "id"))),
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if self.selected == "workflow" {
                            ui.spacing_mut().item_spacing.y = 4.;
                            ui.spacing_mut().interact_size.y = 32.;
                            ui.spacing_mut().button_padding.x = 8.;
                        }
                        ui.push_id(self.key("panel"), |ui| {
                            self.project_panel(ui, p, &state["connection"]);
                        });
                    });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(c.canvas)
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 10,
                        top: 0,
                        bottom: 6,
                    }),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                self.local_tools(ui, p);
                ui.spacing_mut().item_spacing.y = 8.;
                self.workspace(ui, p);
            });
        self.direct.dialog(ctx, p);
        self.modal(ctx);
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw(ctx);
        theme::focus_ring(ctx);
        #[cfg(all(
            feature = "town3d",
            any(target_os = "linux", target_os = "macos", windows)
        ))]
        self.sync_scene(ctx, _frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_system_theme_changes_preserve_desktop_styles() {
        let ctx = egui::Context::default();
        theme(&ctx);
        for system_theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            let input = egui::RawInput {
                system_theme: Some(system_theme),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let style = ctx.style();
                assert_eq!(style.spacing.interact_size.y, 36.);
                assert_eq!(style.spacing.button_padding, egui::vec2(12., 5.));
                assert_eq!(
                    style.visuals.widgets.inactive.corner_radius,
                    egui::CornerRadius::same(7)
                );
                assert_eq!(style.visuals.panel_fill, palette(ctx).canvas);
                assert_eq!(ctx.theme(), egui::Theme::Light);
            });
        }
    }
    #[test]
    fn drafts_follow_form_identity_and_preserve_newer_edits() {
        let mut d = Drafts::default();
        let base = json!({"name":"Ada","memory":"old"});
        let key = "garden/ada/saveAgent";
        d.edit(key, &base, &json!({"name":"Ada","memory":"draft"}));
        d.submit("request", key);
        let refreshed = json!({"name":"New name","memory":"old"});
        assert_eq!(
            d.get(key, refreshed),
            json!({"name":"New name","memory":"draft"})
        );
        assert_eq!(d.get("orchard/ada/saveAgent", base.clone()), base);
        d.edit(key, &base, &json!({"name":"Ada","memory":"newer"}));
        d.finish("request", true);
        assert_eq!(d.get(key, base.clone())["memory"], "newer");
        d.submit("second", key);
        d.finish("second", false);
        assert_eq!(d.get(key, base.clone())["memory"], "newer");
        d.submit("third", key);
        d.finish("third", true);
        assert_eq!(d.get(key, base.clone()), base);
    }

    #[test]
    fn shell_keeps_navigation_and_actions_visible_at_breakpoints() {
        let (tx, commands) = std::sync::mpsc::channel();
        let mut app = App::with_backend(Backend {
            tx,
            rx: std::sync::mpsc::channel().1,
            closed: None,
        });
        let ctx = egui::Context::default();
        theme(&ctx);
        let tmp = tempfile::tempdir().unwrap();
        let engine = crate::Engine::open(
            crate::Store::open(&tmp.path().join("data")).unwrap(),
            Companion::fixture("cli"),
        )
        .unwrap();
        let mut state = engine.state("").unwrap();
        state["project"]["name"] = json!("A long project name ".repeat(30));
        app.selected = s(&state["project"]["agents"][0], "id").into();
        app.state = Arc::new(state);
        for (w, h) in [
            (900., 590.),
            (1031., 680.),
            (1140., 700.),
            (1260., 830.),
            (1440., 940.),
            (1600., 1000.),
        ] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h));
            for teams in [false, true] {
                app.direct.team_open = teams;
                let draw = |app: &mut App| {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| app.draw(ctx),
                    )
                };
                draw(&mut app);
                let output = draw(&mut app);
                let positions = |label: &str| {
                    output
                        .shapes
                        .iter()
                        .filter_map(|shape| {
                            if let egui::Shape::Text(t) = &shape.shape
                                && t.galley.text().trim() == label
                            {
                                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                                assert!(
                                    screen.contains_rect(rect)
                                        && shape.clip_rect.contains_rect(rect),
                                    "{label} clipped at {w} {rect:?}"
                                );
                                Some(rect)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                let mut previous = 0.;
                for label in [
                    "Town",
                    "Operations",
                    "AI teams",
                    "Theme",
                    "Connect AI",
                    "Stop project",
                ] {
                    let hits = positions(label);
                    assert_eq!(hits.len(), 1, "{label} at {w}");
                    assert!(
                        hits[0].left() > previous && hits[0].bottom() <= 56.,
                        "{label} at {w}"
                    );
                    previous = hits[0].right();
                }
                for label in [
                    "Everyone",
                    "+ Agent",
                    "Settings",
                    "Activity",
                    "Team workflow",
                ] {
                    assert_eq!(
                        positions(label).len(),
                        usize::from(!teams),
                        "{label} at {w}"
                    );
                }
            }
        }
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn native_views_render_without_dispatching_and_live_actions_wait_for_consent() {
        let (tx, commands) = std::sync::mpsc::channel();
        let (updates, rx) = std::sync::mpsc::channel();
        let mut app = App::with_backend(Backend {
            tx,
            rx,
            closed: None,
        });
        let tmp = tempfile::tempdir().unwrap();
        let engine = crate::Engine::open(
            crate::Store::open(&tmp.path().join("data")).unwrap(),
            Companion::fixture("cli"),
        )
        .unwrap();
        let state = engine.state("").unwrap();
        updates
            .send(crate::Update {
                state: Some(state.clone()),
                command: String::new(),
                error: None,
                discovering: false,
            })
            .unwrap();
        let ctx = egui::Context::default();
        theme(&ctx);
        for panel in [
            "", "workflow", "settings", "mail", "meeting", "pod", "new", "events",
        ] {
            app.selected = panel.into();
            for operations in [true, false] {
                app.operations = operations;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 590.),
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| app.draw(ctx));
                assert!(!output.shapes.is_empty());
            }
        }
        let p = &state["project"];
        let mut a = p["agents"][0].clone();
        a["provider"] = json!("custom");
        app.dispatch(p, &a, "run", "Review the work", "task");
        assert!(app.confirmation.is_some());
        assert!(commands.try_recv().is_err());
    }
}
