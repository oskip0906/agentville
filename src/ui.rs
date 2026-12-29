mod coding;
pub(crate) mod collaboration;
mod direct;
mod inspector;
#[cfg(all(
    feature = "town3d",
    any(target_os = "linux", target_os = "macos", windows)
))]
pub(crate) mod scene;
mod workflows;

use crate::{
    Backend, Companion, Message,
    engine::{rows, s},
    team::busy,
    town,
};
use eframe::egui::{self, Color32, RichText, Stroke, Ui};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(crate) const INK: Color32 = Color32::from_rgb(33, 48, 59);
const SLATE: Color32 = Color32::from_rgb(30, 48, 59);
const EDGE: Color32 = Color32::from_rgb(212, 215, 208);
pub(crate) const TEAL: Color32 = Color32::from_rgb(23, 104, 94);
pub(crate) const PAPER: Color32 = Color32::from_rgb(255, 253, 245);
const IVORY: Color32 = Color32::from_rgb(241, 239, 232);
pub(crate) const SOFT: Color32 = Color32::from_rgb(226, 239, 234);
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

fn theme(ctx: &egui::Context) {
    // The OS theme can arrive after setup. Pin the palette before editing
    // egui's active style so a late notification cannot swap in default widgets.
    ctx.set_theme(egui::Theme::Light);
    let mut v = egui::Visuals::light();
    v.panel_fill = IVORY;
    v.hyperlink_color = TEAL;
    v.window_fill = PAPER;
    v.extreme_bg_color = Color32::WHITE;
    v.override_text_color = Some(INK);
    v.selection.bg_fill = Color32::from_rgb(193, 225, 214);
    v.selection.stroke = Stroke::new(1.0_f32, INK);
    v.widgets.inactive.weak_bg_fill = PAPER;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(216, 235, 228);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(186, 199, 196));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, EDGE);
    ctx.set_visuals(v);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8., 8.);
        style.spacing.button_padding = egui::vec2(11., 7.);
        style.spacing.interact_size.y = 30.;
        for style_id in [egui::TextStyle::Body, egui::TextStyle::Button] {
            style
                .text_styles
                .insert(style_id, egui::FontId::proportional(14.));
        }
        for v in [
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
        ] {
            v.corner_radius = egui::CornerRadius::same(7);
        }
    });
}
fn primary(ui: &mut Ui, name: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(name).color(Color32::WHITE).strong()).fill(TEAL))
        .clicked()
}
fn danger(ui: &mut Ui, name: &str) -> bool {
    ui.add(
        egui::Button::new(RichText::new(name).color(RUST)).fill(Color32::from_rgb(253, 232, 219)),
    )
    .clicked()
}
fn small(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(MUTED).size(12.));
}
fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(22.).strong());
}
fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.);
    ui.label(RichText::new(text).size(16.).strong().color(TEAL));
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
    discovering: bool,
    notice: Option<(String, Instant, bool)>,
}
impl App {
    pub fn new(ctx: &egui::Context, client: Companion) -> Self {
        theme(ctx);
        Self::with_backend(Backend::start(ctx.clone(), client))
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
        egui::TopBottomPanel::top("navigation")
            .frame(
                egui::Frame::new()
                    .fill(SLATE)
                    .inner_margin(egui::Margin::symmetric(16, 11)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // The gables echo the town's roof line at small sizes.
                    let (r, _) = ui.allocate_exact_size(egui::vec2(36., 34.), egui::Sense::hover());
                    let painter = ui.painter();
                    let pt = |x, y| r.min + egui::vec2(x, y);
                    for (x, y, color) in [
                        (1., 13., Color32::from_rgb(116, 185, 169)),
                        (19., 10., Color32::from_rgb(238, 176, 107)),
                        (10., 3., PAPER),
                    ] {
                        painter.add(egui::Shape::convex_polygon(
                            vec![
                                pt(x, 30.),
                                pt(x, y + 7.),
                                pt(x + 8., y),
                                pt(x + 16., y + 7.),
                                pt(x + 16., 30.),
                            ],
                            color,
                            Stroke::new(2.0_f32, SLATE),
                        ));
                        painter.rect_filled(
                            egui::Rect::from_min_max(pt(x + 6., y + 9.), pt(x + 10., y + 14.)),
                            0.,
                            SLATE,
                        );
                    }
                    ui.label(RichText::new("AgentVille").color(PAPER).size(22.).strong());
                    ui.add_space(8.);
                    let state = self.state.clone();
                    egui::ComboBox::from_id_salt("projects")
                        .width(120.)
                        .truncate()
                        .selected_text(s(p, "name"))
                        .show_ui(ui, |ui| {
                            for row in rows(&state, "projects") {
                                if ui
                                    .selectable_label(p["id"] == row["id"], s(row, "name"))
                                    .clicked()
                                {
                                    if p["id"] != row["id"] {
                                        self.direct.stop();
                                    }
                                    self.send(json!({"type":"switch","project":row["id"]}), "");
                                }
                            }
                        });
                    ui.add_space(8.);
                    for (operations,team,label) in [
                        (false,false,"Town"), (true,false,"Operations"), (false,true,"AI teams")
                    ] {
                        let active = self.direct.team_open == team && (team || self.operations == operations);
                        let button = egui::Button::new(RichText::new(label).strong().color(PAPER))
                            .fill(if active { TEAL } else { SLATE })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    Color32::from_rgb(104, 172, 155)
                                } else {
                                    SLATE
                                },
                            ));
                        let response = ui.add(button);
                        if response.hovered() || response.has_focus() {
                            ui.painter().hline(
                                response.rect.x_range(),
                                response.rect.bottom(),
                                Stroke::new(2.0_f32, PAPER),
                            );
                        }
                        if response.clicked() {
                            self.operations = operations;
                            self.direct.team_open = team;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if danger(ui, "Stop project") {
                            let body = format!(
                                "Stop AI tasks, clear queues and stop work in {}? MCP requests interruption. \
                             Stop CLI turns directly in T3 and verify their effects.",
                                s(p, "name")
                            );
                            self.confirm(json!({"type":"stopAll"}), "", "Stop project", body);
                        }
                        self.direct.toolbar(ui, &mut self.selected);
                        if !self.direct.team_open && ui.available_width() > 80. {
                            let motion = if ui.available_width() < 125. {
                                if self.motion.paused { "Resume" } else { "Pause" }
                            } else if self.motion.paused {
                                "Resume motion"
                            } else {
                                "Pause motion"
                            };
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(motion).color(PAPER))
                                        .fill(Color32::from_rgb(52, 72, 83))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(100, 120, 130))),
                                )
                                .clicked()
                            {
                                self.motion.paused = !self.motion.paused;
                            }
                        }
                        if ui.available_width() > 105. && (self.discovering || state["connection"]["online"] == true) {
                            let status = if self.discovering {
                                "Checking T3…"
                            } else {
                                "T3 discovered"
                            };
                            ui.label(
                                RichText::new(status)
                                    .size(12.)
                                    .color(Color32::from_rgb(197, 212, 214)),
                            );
                            let (dot, _) =
                                ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::hover());
                            ui.painter().circle_filled(
                                dot.center(),
                                3.5,
                                if state["connection"]["online"] == true {
                                    Color32::from_rgb(116, 202, 167)
                                } else {
                                    Color32::from_rgb(174, 186, 192)
                                },
                            );
                        }
                    });
                });
            });
        if self.direct.team_open {
            return;
        }
        egui::TopBottomPanel::top("brief")
            .frame(
                egui::Frame::new()
                    .fill(PAPER)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                let compact = ui.available_width() < 1030.;
                ui.horizontal(|ui| {
                    let hot =
                        ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K));
                    let search = ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text(if compact {
                                "Find a resident…"
                            } else if cfg!(target_os = "macos") {
                                "Find a resident…    ⌘ K"
                            } else {
                                "Find a resident…    Ctrl K"
                            })
                            .margin(egui::Margin::symmetric(10, 7))
                            .desired_width(if compact { 134. } else { 212. }),
                    );
                    if hot {
                        search.request_focus();
                    }
                    egui::ComboBox::from_id_salt("filter")
                        .width(if compact { 100. } else { 120. })
                        .show_index(ui, &mut self.filter, 4, |i| {
                            ["Everyone", "Active", "Resting", "Needs you"][i]
                        });
                    if ui
                        .button(if compact {
                            "Settings"
                        } else {
                            "Project settings"
                        })
                        .clicked()
                    {
                        self.selected = "settings".into();
                    }
                    if ui.button("+ Add agent").clicked() {
                        self.selected = "new".into();
                    }
                    ui.separator();
                    self.workflow_banner(ui, p);
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context, p: &Value) {
        egui::TopBottomPanel::bottom("activity")
            .frame(
                egui::Frame::new()
                    .fill(PAPER)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let compact = ui.available_width() < 1030.;
                    let unread = rows(p, "mail")
                        .iter()
                        .filter(|m| m["read"] == false)
                        .count();
                    let open = rows(p, "meetings")
                        .iter()
                        .filter(|m| m["decision"] == "")
                        .count();
                    let labels = if let Some(run) = collaboration::current(p) {
                        collaboration::navigation(run)
                    } else if compact {
                        [
                            ("mail", format!("Mail  ·  {unread} unread")),
                            ("meeting", format!("Center  ·  {open} open")),
                            ("pod", format!("Pods  ·  {}", rows(p, "pods").len())),
                        ]
                    } else {
                        [
                            ("mail", format!("Mailroom  ·  {unread} unread")),
                            ("meeting", format!("Town center  ·  {open} open")),
                            ("pod", format!("Office pods  ·  {}", rows(p, "pods").len())),
                        ]
                    };
                    for (key, label) in labels {
                        if ui
                            .selectable_label(
                                self.selected == key,
                                RichText::new(label).color(if self.selected == key {
                                    TEAL
                                } else {
                                    INK
                                }),
                            )
                            .clicked()
                        {
                            self.selected = key.into();
                        }
                    }
                    ui.separator();
                    let count = rows(p, "agents").iter().filter(|a| attention(a)).count();
                    if ui.button(format!("Needs you  ·  {count}")).clicked() {
                        self.filter = 3;
                        self.search.clear();
                        self.operations = true;
                    }
                    if ui.button("Activity").clicked() {
                        self.selected = "events".into();
                    }
                    ui.separator();
                    if let Some(activity) = self.direct.activity(p) {
                        ui.add(
                            egui::Label::new(RichText::new(activity).color(TEAL).strong())
                                .truncate(),
                        );
                    } else if let Some((text, at, error)) = &self.notice
                        && (*error || at.elapsed() < Duration::from_secs(3))
                    {
                        let close = ui.small_button("×").clicked();
                        ui.add(
                            egui::Label::new(RichText::new(text).color(if *error {
                                RUST
                            } else {
                                TEAL
                            }))
                            .wrap(),
                        );
                        if close {
                            self.notice = None;
                        }
                    } else if (self.filter != 0 || !self.search.is_empty())
                        && !rows(p, "agents").iter().any(|a| {
                            town::visible(a, town::active_run(p), &self.search, self.filter)
                        })
                    {
                        small(ui, "No matches");
                        if ui.button("Clear filters").clicked() {
                            self.search.clear();
                            self.filter = 0;
                        }
                    } else {
                        let activity = if let Some(run) =
                            collaboration::current(p).filter(|r| r["status"] == "running")
                        {
                            rows(run, "log")
                                .last()
                                .map(|e| s(e, "text"))
                                .unwrap_or_else(|| s(run, "summary"))
                        } else {
                            s(&p["events"][0], "text")
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(activity.replace(['\n', '\r'], " ")).color(MUTED),
                            )
                            .truncate(),
                        );
                    }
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
        let mut ok = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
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
                cancel = ui.button("Cancel").clicked();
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
                    ui.colored_label(RUST, msg);
                    ui.label("Close other copies and check the data directory before restarting.");
                } else {
                    ui.spinner();
                }
            });
            return;
        }
        self.header(ctx, p);
        if self.direct.team_open {
            self.direct.workbench(ctx, p);
            self.direct.dialog(ctx, p);
            self.modal(ctx);
            return;
        }
        self.footer(ctx, p);
        egui::SidePanel::right("inspector")
            .default_width(344.)
            .width_range(300.0..=420.0)
            .frame(egui::Frame::new().fill(PAPER).inner_margin(17))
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
                        ui.push_id(self.key("panel"), |ui| {
                            self.project_panel(ui, p, &state["connection"])
                        });
                    });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(IVORY)
                    .inner_margin(egui::Margin::symmetric(10, 10)),
            )
            .show(ctx, |ui| self.workspace(ui, p));
        self.direct.dialog(ctx, p);
        self.modal(ctx);
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw(ctx);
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
                assert_eq!(style.spacing.interact_size.y, 30.);
                assert_eq!(style.spacing.button_padding, egui::vec2(11., 7.));
                assert_eq!(
                    style.visuals.widgets.inactive.corner_radius,
                    egui::CornerRadius::same(7)
                );
                assert_eq!(style.visuals.panel_fill, IVORY);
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
