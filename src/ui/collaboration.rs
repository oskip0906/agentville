//! Project-local views over a single workflow snapshot. Resolve names from the
//! signed-off roster even if a resident was later renamed or removed.
use super::*;

pub(crate) use crate::workflow::collaborative;
use crate::workflow::live;

pub(crate) fn current(p: &Value) -> Option<&Value> {
    let r = &p["workflow"];
    (collaborative(&r["brief"]) && r["brief"]["revision"] == p["brief"]["revision"]).then_some(r)
}

pub(crate) fn runtime(b: &Value) -> &'static str {
    match s(b, "mode") {
        "chatgpt" if coding::repository(b) => "Repository team · Codex ChatGPT",
        "chatgpt" if coding::selected(b) => "Python · Codex ChatGPT",
        "chatgpt" => "Codex · ChatGPT sign-in",
        "codex" => "Codex · OpenAI API key",
        _ => "Offline demo",
    }
}

pub(crate) fn who<'a>(run: &'a Value, id: &str) -> &'a str {
    rows(&run["brief"], "team")
        .iter()
        .find(|a| a["id"] == id)
        .map(|a| s(a, "name"))
        .unwrap_or("Team")
}

pub(crate) fn member(run: &Value, id: &str) -> bool {
    run["status"] == "running" && rows(&run["brief"], "members").iter().any(|x| x == id)
}

pub(crate) fn assignment<'a>(run: &'a Value, id: &str) -> &'a str {
    match s(run, "phase") {
        "meeting" if attending(run, id) => s(&run["meeting"], "agenda"),
        "pod" if run["pod"]["integrator"] == id => s(&run["pod"], "goal"),
        "pod" => rows(&run["pod"], "tasks")
            .iter()
            .find(|t| t["agent"] == id)
            .map(|task| s(task, "task"))
            .unwrap_or_else(|| s(&run["brief"], "objective")),
        _ => s(&run["brief"], "objective"),
    }
}

pub(crate) fn attending(run: &Value, id: &str) -> bool {
    run["chief"] == id
        || rows(&run["brief"], "team")
            .iter()
            .any(|a| a["id"] == id && a["chief"] == true)
        || rows(&run["meeting"], "required").iter().any(|a| a == id)
}

pub(crate) fn at_pod(run: &Value, id: &str) -> bool {
    run["pod"]["integrator"] == id || rows(&run["pod"], "tasks").iter().any(|t| t["agent"] == id)
}

pub(crate) fn progress(run: &Value) -> String {
    let used = if live(&run["brief"]) {
        run["dispatched"].as_u64()
    } else {
        run["turn"].as_u64()
    };
    match (used, crate::collaboration::turn_limit(run)) {
        (Some(n), Some(limit)) if n <= limit => {
            format!("Turns {n}/{limit} · {} remaining", limit - n)
        }
        _ => format!("{} accepted turns · limit unavailable", run["turn"]),
    }
}

pub(crate) fn turn(run: &Value) -> String {
    format!(
        "{} · {} · {}",
        progress(run),
        s(run, "phase"),
        who(run, s(run, "actor"))
    )
}

fn receipt(m: &Value, live: bool) -> &'static str {
    match s(m, "status") {
        "saved" => "Saved",
        "delivered" if live => "Delivered to model",
        "delivered" => "Delivered to demo",
        "answered" => "Answered",
        "concern" => "Meeting concern recorded",
        "skipped" => "Skipped during replanning",
        _ => "Unconfirmed",
    }
}

fn mail(ui: &mut Ui, run: &Value) {
    let letters = rows(run, "mail");
    if letters.is_empty() {
        small(ui, "No workflow mail yet.");
        return;
    }
    small(
        ui,
        "Saved mail awaits the recipient’s turn. A reply marks the original as answered.",
    );
    for (i, m) in letters.iter().enumerate() {
        ui.separator();
        ui.strong(format!(
            "#{}   {} to {}",
            i + 1,
            who(run, s(m, "from")),
            who(run, s(m, "to"))
        ));
        let mut label = receipt(m, live(&run["brief"])).to_owned();
        if !s(m, "replyTo").is_empty() {
            if let Some(j) = letters[..i]
                .iter()
                .position(|prior| prior["id"] == m["replyTo"])
            {
                label.push_str(&format!("  ·  Reply to #{}", j + 1));
            } else {
                label.push_str("  ·  Reply to earlier mail");
            }
        }
        ui.colored_label(
            if m["status"] == "saved" {
                palette(ui.ctx()).muted
            } else {
                palette(ui.ctx()).accent
            },
            label,
        );
        ui.label(s(m, "text"));
    }
}

fn meeting(ui: &mut Ui, run: &Value) {
    let m = &run["meeting"];
    if s(m, "agenda").is_empty() {
        small(ui, "No meeting called.");
        return;
    }
    ui.strong(s(m, "agenda"));
    let notes = rows(m, "contributions");
    let required = rows(m, "required");
    let missing: Vec<_> = required
        .iter()
        .filter(|id| !notes.iter().any(|n| n["agent"] == **id))
        .map(|id| who(run, id.as_str().unwrap_or_default()))
        .collect();
    small(
        ui,
        format!(
            "{} of {} required contributions",
            required.len() - missing.len(),
            required.len()
        ),
    );
    if !missing.is_empty() {
        ui.colored_label(
            palette(ui.ctx()).danger,
            format!("Missing · {}", missing.join(", ")),
        );
    }
    for n in notes {
        ui.separator();
        ui.strong(who(run, s(n, "agent")));
        if let Some(text) = n["text"].as_str() {
            ui.label(text);
        }
        if let Some(reason) = n["concern"].as_str() {
            ui.colored_label(palette(ui.ctx()).danger, format!("Concern · {reason}"));
        }
    }
    title(ui, "Chief’s meeting decision");
    ui.label(
        m["decision"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("No decision recorded."),
    );
}

fn pod(ui: &mut Ui, run: &Value) {
    let board = &run["pod"];
    if s(board, "goal").is_empty() {
        small(ui, "No pod assigned.");
        return;
    }
    ui.strong(s(board, "goal"));
    small(
        ui,
        format!("Integrator · {}", who(run, s(board, "integrator"))),
    );
    for t in rows(board, "tasks") {
        ui.separator();
        ui.strong(who(run, s(t, "agent")));
        ui.label(s(t, "task"));
        if s(t, "artifact").is_empty() {
            small(ui, "No artifact submitted");
        } else {
            small(ui, "Artifact");
            ui.label(s(t, "artifact"));
        }
    }
    title(ui, "Integrated result");
    ui.label(
        board["result"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("No result recorded."),
    );
}

fn log(ui: &mut Ui, run: &Value) {
    let entries = rows(run, "log");
    if entries.is_empty() {
        small(ui, "No turns recorded yet.");
    }
    for e in entries.iter().rev() {
        ui.separator();
        ui.strong(who(run, s(e, "agent")));
        ui.label(s(e, "text"));
    }
}

pub(super) fn evidence(ui: &mut Ui, run: &Value, current: Option<&mut App>) {
    let b = &run["brief"];
    let running = run["status"] == "running";
    if running {
        ui.strong(turn(run));
    } else if run["override"] == true {
        ui.colored_label(
            palette(ui.ctx()).danger,
            "Manual override · project open. Original verdict retained.",
        );
    } else {
        ui.strong(if run["projectComplete"] == true {
            "Project complete"
        } else {
            "Project open"
        });
    }
    small(ui, format!("{} · {}", runtime(b), s(run, "status")));
    if !s(run, "summary").is_empty() {
        ui.label(s(run, "summary"));
    }
    // The board holds the team's work. A log entry only describes the last turn.
    let result = s(&run["pod"], "result");
    if !running && !result.is_empty() && !coding::selected(b) {
        title(
            ui,
            if !live(b) {
                "Simulated result"
            } else if run["projectComplete"] == true && run["override"] != true {
                "Team result"
            } else {
                "Proposed result"
            },
        );
        ui.label(RichText::new(result).size(16.));
    }
    if coding::selected(b) {
        ui.push_id(s(run, "id"), |ui| {
            coding::evidence(ui, run);
            if let Some(app) = current {
                app.coding_actions(ui, run);
            }
        });
    }
    for (key, caption) in [
        ("decision", "Chief’s verdict"),
        ("check", "Independent check"),
    ] {
        if !s(run, key).is_empty() {
            title(ui, caption);
            ui.label(s(run, key));
        }
    }
    if !running {
        if s(run, "check").is_empty() {
            small(ui, "No independent check recorded.");
        }
        small(ui, progress(run));
    }
    ui.separator();
    ui.push_id(s(run, "id"), |ui| {
        ui.collapsing("Chief & team log", |ui| log(ui, run));
        ui.collapsing("Mail & replies", |ui| mail(ui, run));
        ui.collapsing("Town meeting", |ui| meeting(ui, run));
        ui.collapsing("Pod board & artifacts", |ui| pod(ui, run));
        ui.collapsing("Run details", |ui| {
            ui.label(crate::workflow::describe(b));
            coding::saved(ui, b);
            small(ui, super::workflows::team(b));
            small(ui, format!("Run {}", s(run, "id")));
            if live(b) {
                small(ui, format!("{} · {}", runtime(b), s(run, "model")));
            }
            if b["mode"] == "chatgpt" {
                small(ui, "Verified token counts include cached input. Interrupted or failed turns may have no counts.");
                for usage in rows(run, "usage") {
                    ui.label(format!("Turn {} · {} input ({} cached) · {} output",
                        usage["turn"], usage["inputTokens"], usage["cachedInputTokens"], usage["outputTokens"]));
                }
            }
        });
    });
}

pub(super) fn navigation(run: &Value) -> [(&'static str, String); 3] {
    let m = &run["meeting"];
    let tasks = rows(&run["pod"], "tasks");
    [
        ("mail", format!("Mail  ·  {}", rows(run, "mail").len())),
        (
            "meeting",
            format!(
                "Meeting  ·  {}",
                if !s(m, "decision").is_empty() {
                    "decided".into()
                } else {
                    format!(
                        "{}/{}",
                        rows(m, "contributions").len(),
                        rows(m, "required").len()
                    )
                }
            ),
        ),
        (
            "pod",
            format!(
                "Pod  ·  {}/{}",
                tasks
                    .iter()
                    .filter(|t| !s(t, "artifact").is_empty())
                    .count(),
                tasks.len()
            ),
        ),
    ]
}

pub(crate) fn operations(ui: &mut Ui, run: &Value, selected: &mut String) {
    if run["status"] == "running" {
        ui.strong(turn(run));
    } else {
        small(ui, format!("Last workflow · {}", s(run, "status")));
    }
    let mut link = |id: &str, label: String| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(label.replace(['\n', '\r'], " ")).color(palette(ui.ctx()).accent),
                )
                .frame(false)
                .truncate(),
            )
            .clicked()
        {
            *selected = id.to_owned();
        }
    };
    if let Some(m) = rows(run, "mail").last() {
        link(
            "mail",
            format!(
                "{} · {} to {}",
                receipt(m, live(&run["brief"])),
                who(run, s(m, "from")),
                who(run, s(m, "to"))
            ),
        );
    }
    if let Some(e) = rows(run, "log").last() {
        link(
            "events",
            format!("Latest · {} · {}", who(run, s(e, "agent")), s(e, "text")),
        );
    }
}

type Section = (&'static str, fn(&mut Ui, &Value));

impl App {
    /// Keep human-authored local records accessible, separate from team evidence.
    pub(super) fn project_panel(&mut self, ui: &mut Ui, p: &Value, conn: &Value) {
        if let Some(run) = current(p) {
            let panel = self.selected.clone();
            if member(run, &panel) {
                heading(ui, who(run, &panel));
                title(
                    ui,
                    &format!(
                        "{} · {}",
                        runtime(&run["brief"]),
                        if run["actor"] == panel {
                            "Taking a turn"
                        } else {
                            "On team"
                        }
                    ),
                );
                small(ui, turn(run));
                ui.horizontal_wrapped(|ui| {
                    self.stop_workflow(ui, run);
                    if ui.button("View team workflow").clicked() {
                        self.selected = "workflow".into();
                    }
                });
                ui.label(assignment(run, &panel));
                if let Some(entry) = rows(run, "log").iter().rev().find(|e| e["agent"] == panel) {
                    title(ui, "Latest workflow activity");
                    ui.label(s(entry, "text"));
                }
                small(
                    ui,
                    "Direct tasks and resident history are separate. Stop the workflow to take over.",
                );
                return;
            }
            let section: Option<Section> = match panel.as_str() {
                "mail" => Some(("Mail & replies", mail)),
                "meeting" => Some(("Town meeting", meeting)),
                "pod" => Some(("Pod board", pod)),
                "events" => Some(("Chief & team log", log)),
                _ => None,
            };
            if let Some((caption, show)) = section {
                heading(ui, caption);
                small(
                    ui,
                    format!(
                        "{} · r{} · {}",
                        runtime(&run["brief"]),
                        run["brief"]["revision"],
                        s(run, "status")
                    ),
                );
                if ui.button("View team workflow").clicked() {
                    self.selected = "workflow".into();
                    return;
                }
                ui.collapsing("Local records & controls", |ui| self.inspect(ui, p, conn));
                ui.separator();
                show(ui, run);
                return;
            }
        }
        self.inspect(ui, p, conn);
    }
}
