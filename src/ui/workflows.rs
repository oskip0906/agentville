use super::{
    inspector::{choice, field},
    *,
};
use crate::workflow::{active, check_team, describe};

fn team(b: &Value) -> String {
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

fn evidence(ui: &mut Ui, run: &Value) {
    let b = &run["brief"];
    title(ui, &format!("Queue workflow · {}", s(run, "status")));
    ui.label(s(run, "summary"));
    if !s(run, "decision").is_empty() {
        ui.strong("Simulation project");
        ui.label(s(run, "decision"));
    }
    if run["override"] == true {
        ui.colored_label(
            RUST,
            "User override · project open for manual work. Original result retained.",
        );
    }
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
    ui.collapsing("Run details", |ui| {
        ui.label(describe(b));
        small(ui, format!("Run {}", s(run, "id")));
    });
}

impl App {
    pub(super) fn workflow_banner(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        let run = &p["workflow"];
        ui.horizontal(|ui| {
            if primary(ui, "Team workflow") {
                self.selected = "workflow".into();
            }
            if b.is_null() {
                ui.strong("Set a shared objective and choose your team");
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
            small(ui, format!("r{} · {status}", b["revision"]));
            ui.add(
                egui::Label::new(
                    RichText::new(s(b, "objective").replace(['\n', '\r'], " ")).strong(),
                )
                .truncate(),
            )
            .on_hover_text(format!("{}\n{}", describe(b), team(b)));
        });
    }

    pub(super) fn stop_workflow(&mut self, ui: &mut Ui, run: &Value) {
        if danger(ui, "Stop workflow") {
            self.send(json!({"type":"stopWorkflow","run":run["id"]}), "");
        }
    }

    pub(super) fn workflow_panel(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        let run = &p["workflow"];
        heading(ui, "Team workflow");
        if !run.is_null() && run["brief"]["revision"] == b["revision"] {
            ui.horizontal_wrapped(|ui| {
                if active(p) {
                    self.stop_workflow(ui, run);
                }
                if run["override"] != true
                    && ui
                        .button("Take over")
                        .on_hover_text(
                            "Stop this workflow and keep the project open for manual work.",
                        )
                        .clicked()
                {
                    self.send(json!({"type":"takeOver","run":run["id"]}), "");
                }
            });
            evidence(ui, run);
            ui.separator();
        }
        if !active(p) {
            if !b.is_null() {
                title(ui, "Saved brief");
                ui.label(describe(b));
                small(ui, team(b));
                if b["mode"] == "supervised" {
                    small(
                        ui,
                        "Use resident controls for supervised work. Each live turn requires confirmation.",
                    );
                } else if let Err(error) = check_team(p) {
                    ui.colored_label(RUST, error.to_string());
                } else if self.drafts.edits.contains_key(&self.key("brief")) {
                    ui.colored_label(RUST, "Save or discard changes before starting.");
                } else if primary(ui, "Start queue simulation") {
                    self.send(json!({"type":"startWorkflow","revision":b["revision"],"previous":run["id"]}),"");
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
                    |ui| evidence(ui, prior),
                );
            });
        }
    }

    fn brief_editor(&mut self, ui: &mut Ui, p: &Value) {
        let b = &p["brief"];
        if b.is_null() {
            title(ui, "Shared brief");
        }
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
        let mut f = self.drafts.get(&key, base.clone());
        if ui.button("Load queue example").clicked() {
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
        let before = f["mode"].clone();
        choice(
            ui,
            &mut f,
            "mode",
            &[
                ("supervised".into(), "Supervised work".into()),
                ("queue".into(), "Offline queue simulation".into()),
            ],
        );
        if f["mode"] != before {
            f["criteria"] = json!("");
        }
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
            small(
                ui,
                "Coding and other work use direct controls. T3 requires supervision.",
            );
        }
        title(ui, "Team");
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
                        s(a, "provider")
                    ),
                );
            });
            if include {
                ids.push(&a["id"]);
            }
        }
        f["members"] = json!(ids);
        self.drafts.edit(&key, &base, &f);
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Save brief and team") {
                self.send(f, &key);
            }
            if self.drafts.edits.contains_key(&key) && ui.button("Discard draft").clicked() {
                self.drafts.edits.remove(&key);
            }
        });
    }
}
