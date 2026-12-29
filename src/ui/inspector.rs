use super::*;

pub(super) fn field(ui: &mut Ui, form: &mut Value, key: &str, label: &str, lines: usize) {
    if !label.is_empty() {
        ui.label(label);
    }
    let mut value = s(form, key).to_owned();
    let editor = if lines == 1 {
        egui::TextEdit::singleline(&mut value)
    } else {
        egui::TextEdit::multiline(&mut value).desired_rows(lines)
    };
    if ui
        .add(
            editor
                .id_source(ui.id().with(key))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(8, 5)),
        )
        .changed()
    {
        form[key] = json!(value);
    }
}
pub(super) fn choice(ui: &mut Ui, form: &mut Value, key: &str, options: &[(String, String)]) {
    let selected = s(form, key);
    let text = options
        .iter()
        .find(|(k, _)| k == selected)
        .map(|(_, v)| v.as_str())
        .unwrap_or(selected);
    egui::ComboBox::from_id_salt(key)
        .height(280.)
        .selected_text(text)
        .width(ui.available_width())
        .truncate()
        .show_ui(ui, |ui| {
            for (id, name) in options {
                ui.selectable_value(&mut form[key], json!(id), name);
            }
        });
}
fn members(ui: &mut Ui, p: &Value, form: &mut Value) {
    ui.label("Participants");
    let list = form["members"].as_array_mut().unwrap();
    for a in rows(p, "agents") {
        let mut included = list.contains(&a["id"]);
        if ui.checkbox(&mut included, s(a, "name")).changed() {
            if included {
                list.push(a["id"].clone());
            } else {
                list.retain(|id| *id != a["id"]);
            }
        }
    }
}

impl App {
    fn form(
        &mut self,
        ui: &mut Ui,
        base: Value,
        submit: &str,
        render: impl FnOnce(&mut Ui, &mut Value),
    ) {
        let key = self.key(&format!("{}/{}", s(&base, "type"), s(&base, "id")));
        let mut form = self.drafts.get(&key, base.clone());
        ui.push_id(&key, |ui| {
            render(ui, &mut form);
            self.drafts.edit(&key, &base, &form);
            ui.horizontal_wrapped(|ui| {
                if primary(ui, submit) {
                    self.send(form, &key);
                }
                if self.drafts.edits.contains_key(&key) && ui.button("Discard draft").clicked() {
                    self.drafts.edits.remove(&key);
                }
            });
        });
    }

    pub(super) fn inspect(&mut self, ui: &mut Ui, p: &Value, conn: &Value) {
        match self.selected.as_str() {
            "workflow" => self.workflow_panel(ui, p),
            "settings" => self.settings(ui, p, conn),
            "mail" => self.mail(ui, p),
            "meeting" | "pod" => self.boards(ui, p),
            "new" => {
                heading(ui, "Add an agent");
                self.editor(ui, &Value::Null, conn);
            }
            "events" => {
                heading(ui, "Around town");
                for event in rows(p, "events") {
                    ui.separator();
                    let actor = if event["agent"] == "" {
                        "Town"
                    } else {
                        name(p, s(event, "agent"))
                    };
                    small(ui, format!("{}  ·  {}", actor, s(event, "at")));
                    ui.label(s(event, "text"));
                }
            }
            _ => {
                if let Some(a) = rows(p, "agents").iter().find(|a| a["id"] == self.selected) {
                    self.resident(ui, p, a, conn);
                }
            }
        }
    }
    fn resident(&mut self, ui: &mut Ui, p: &Value, a: &Value, conn: &Value) {
        let sim = a["provider"] == "sim";
        let colors = palette(ui.ctx());
        let direct_status = self.direct.status(s(a, "id"));
        let running = direct_status.is_some();
        let status = direct_status.unwrap_or(s(a, "status"));
        let name = s(a, "name");
        let role = s(a, "role");
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(40., 40.), egui::Sense::hover());
            let painter = ui.painter();
            painter.circle_filled(r.center(), 20., colors.soft);
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                name.chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string(),
                bold(20.),
                colors.accent,
            );
            ui.add_space(4.);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.add(egui::Label::new(RichText::new(name).font(bold(22.))).truncate())
                    .on_hover_text(name);
                let role = if a["chief"] == true && !role.to_lowercase().contains("chief") {
                    format!("Chief · {role}")
                } else {
                    role.to_owned()
                };
                let mut chars = status.chars();
                let state = match chars.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                    None => "Idle".to_owned(),
                };
                let color = if attention(a) {
                    colors.attention
                } else if running || busy(a) {
                    colors.accent
                } else {
                    colors.muted
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(role).size(14.).color(colors.muted));
                    ui.label(RichText::new(format!("· {state}")).size(14.).color(color));
                });
            });
        });
        ui.add_space(4.);
        if let Some(err) = a["roleError"].as_str() {
            ui.colored_label(palette(ui.ctx()).danger, err);
        }
        if !running && a["phase"] != "workflow" && !busy(a) {
            let alternative = if sim { "Simulator" } else { "T3" };
            egui::Frame::new()
                .fill(colors.canvas)
                .corner_radius(10)
                .inner_margin(4)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.;
                        let width = (ui.available_width() - 4.) / 2.;
                        for (legacy, label) in [(false, "Direct AI"), (true, alternative)] {
                            let button = if self.direct.legacy == legacy {
                                egui::Button::selectable(
                                    true,
                                    RichText::new(label).font(bold(15.)).color(colors.ink),
                                )
                                .fill(colors.soft)
                                .stroke(Stroke::new(1.0_f32, colors.accent))
                            } else {
                                egui::Button::selectable(
                                    false,
                                    RichText::new(label).color(colors.muted),
                                )
                            };
                            if ui.add_sized([width, 32.], button).clicked() {
                                self.direct.legacy = legacy;
                            }
                        }
                    });
                });
        }
        if (running || !self.direct.legacy) && !busy(a) && a["phase"] != "workflow" {
            self.direct.controls(ui, p, a);
        } else {
            self.dispatch_panel(ui, p, a);
            if a["phase"] == "workflow" {
                return;
            }
        }
        ui.add_space(8.);
        ui.separator();
        let unread = rows(p, "mail")
            .iter()
            .filter(|m| m["to"] == a["id"] && m["read"] == false)
            .count();
        if ui
            .link(if unread == 0 {
                "Mailroom".into()
            } else {
                format!("Mailroom · {unread} unread")
            })
            .clicked()
        {
            self.selected = "mail".into();
            return;
        }
        ui.collapsing("Edit agent", |ui| {
            small(ui, format!("roles/{}", s(a, "roleFile")));
            if !s(a, "threadId").is_empty() {
                small(ui, format!("Thread  ·  {}", s(a, "threadId")));
            }
            self.editor(ui, a, conn);
            if a["chief"] != true && danger(ui, "Remove resident") {
                self.confirm(
                    json!({"type":"removeAgent","agent":a["id"]}),
                    "",
                    "Remove resident",
                    format!(
                        "Remove {} from the team? Existing records will remain.",
                        s(a, "name")
                    ),
                );
            }
        });
    }
    fn dispatch_panel(&mut self, ui: &mut Ui, p: &Value, a: &Value) {
        let sim = a["provider"] == "sim";
        let mcp = a["transport"] == "mcp";
        if a["phase"] == "workflow" {
            if primary(ui, "View team workflow") {
                self.selected = "workflow".into();
            }
            self.stop_workflow(ui, &p["workflow"]);
            small(
                ui,
                "Direct work and queued items stay separate. Stop the workflow to take over.",
            );
            return;
        }
        let q = rows(a, "queue");
        if busy(a) || attention(a) || !q.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let stop = if sim { "Stop" } else if mcp { "Stop run" } else { "Stop locally" };
                if danger(ui, stop) {
                    self.send(json!({"type":"stop","agent":a["id"],"attempt":a["attempt"]}), "");
                }
                if a["status"] == "unknown" && ui.button("Reconcile").clicked() {
                    let body = format!(
                        "Confirm you checked {} in T3, stopped any remaining work and reviewed side effects. AgentVille will verify the thread is idle.",
                        s(a, "name")
                    );
                    self.confirm(
                        json!({"type":"reconcile","agent":a["id"],"attempt":a["attempt"]}),
                        "", "Reconcile", body,
                    );
                }
            });
            if !q.is_empty() {
                small(ui, "Stopping also clears the queue.");
            }
        }
        if !sim {
            small(ui, format!("{} · {}", s(a, "provider"), s(a, "model")));
        }
        if !s(a, "task").is_empty() {
            if busy(a) {
                egui::ScrollArea::vertical()
                    .id_salt("current-task")
                    .max_height(68.)
                    .show(ui, |ui| {
                        ui.strong(s(a, "task"));
                    });
            } else {
                ui.collapsing("Previous task", |ui| ui.label(s(a, "task")));
            }
        }
        if !s(a, "output").is_empty() {
            let output = s(a, "output");
            if attention(a) {
                ui.colored_label(palette(ui.ctx()).danger, output);
            } else {
                ui.label(RichText::new(output).size(16.));
            }
        }
        small(
            ui,
            if sim {
                "8-second offline simulation. Steer redirects a running task."
            } else if mcp {
                "Supervised MCP. Review approvals and output in T3. Stop targets the active run."
            } else {
                "Supervised CLI. Steer adds a priority item. Interrupt live work directly in T3."
            },
        );
        if self.drafts.edits.contains_key(&self.key("saveAgent/"))
            || self
                .drafts
                .edits
                .contains_key(&format!("{}/settings/saveMemory/", s(p, "id")))
        {
            ui.colored_label(
                palette(ui.ctx()).danger,
                "Unsaved changes. Runs use saved settings and notes.",
            );
        }
        let key = self.key("task");
        let base = json!({"text":""});
        let mut draft = self.drafts.get(&key, base.clone());
        field(ui, &mut draft, "text", "Task or instruction", 3);
        self.drafts.edit(&key, &base, &draft);
        let text = s(&draft, "text");
        ui.horizontal_wrapped(|ui| {
            if !busy(a) && primary(ui, "Run now") {
                self.dispatch(p, a, "run", text, &key);
            }
            if ui
                .button("Queue")
                .on_hover_text("Queued work waits for a manual start.")
                .clicked()
            {
                self.dispatch(p, a, "queue", text, &key);
            }
            if ui
                .button(if sim || mcp { "Steer" } else { "Steer next" })
                .clicked()
            {
                self.dispatch(p, a, "steer", text, &key);
            }
        });
        if !q.is_empty() {
            title(ui, &format!("Queue · {}", q.len()));
            small(ui, "Queued work waits for a manual start.");
        }
        for (i, item) in q.iter().enumerate() {
            ui.label(format!("{}. {}", i + 1, item.as_str().unwrap_or_default()));
            if i == 0 && !busy(a) && ui.button("Start next").clicked() {
                self.dispatch(p, a, "run", item.as_str().unwrap_or_default(), "");
            }
        }
    }
    pub(super) fn dispatch(&mut self, p: &Value, a: &Value, kind: &str, text: &str, key: &str) {
        let cmd = json!({"type":kind,"agent":a["id"],"text":text,"contextId":a["contextId"],"runId":a["runId"]});
        if a["provider"] != "sim"
            && (kind == "run" || (kind == "steer" && a["transport"] == "mcp" && busy(a)))
        {
            let target = if s(a, "threadId").is_empty() {
                "New approval-required thread"
            } else {
                s(a, "threadId")
            };
            let warning = if kind == "steer" {
                "A completion race may start or queue another billable turn."
            } else if a["transport"] == "mcp" {
                "Stop requests interruption. Review all effects in T3."
            } else {
                "Use a dedicated approval-required thread. Stop live work in T3."
            };
            self.confirm(cmd,key,if kind=="steer"{"Steer live run"}else{"Run in T3"},format!(
                "This may cost money. Verify the account, history and tools in T3. {warning}\n\n{} / {}  ·  {}\n{} / {}\n{target}\n\nTask\n{text}\n\nSaved role · {}\n{}\n\nShared brief\n{}\n\nProject notes\n{}\n\nAgent notes\n{}",
                s(p,"name"),s(p,"t3Project"),s(a,"name"),s(a,"provider"),s(a,"model"),s(a,"role"),s(a,"instructions"),crate::workflow::describe(&p["brief"]),s(p,"memory"),s(a,"memory")));
        } else {
            self.send(cmd, key);
        }
    }
    fn editor(&mut self, ui: &mut Ui, a: &Value, conn: &Value) {
        let base = json!({"type":"saveAgent","agent":s(a,"id"),"name":s(a,"name"),"role":s(a,"role"),"instructions":s(a,"instructions"),"memory":s(a,"memory"),
            "chief":a["chief"]==true,"provider":a["provider"].as_str().unwrap_or("sim"),"model":a["model"].as_str().unwrap_or("local")});
        self.form(ui, base, "Save agent", |ui, f| {
            field(ui, f, "name", "Name", 1);
            field(ui, f, "role", "Role", 1);
            let mut chief = f["chief"] == true;
            if ui.checkbox(&mut chief, "Chief of Staff").changed() {
                f["chief"] = json!(chief);
            }
            field(ui, f, "instructions", "Role instructions · Markdown", 5);
            field(ui, f, "memory", "Personal notes", 3);
            let mut providers = vec![("sim".into(), "Offline simulator".into())];
            for provider in rows(conn, "providers")
                .iter()
                .filter(|v| v["supervised"] != false)
            {
                providers.push((s(provider, "id").into(), s(provider, "id").into()));
            }
            ui.label("Simulator or optional T3 provider");
            let before = f["provider"].clone();
            choice(ui, f, "provider", &providers);
            if f["provider"] != "sim" {
                let models = rows(conn, "providers")
                    .iter()
                    .find(|v| v["id"] == f["provider"])
                    .map(|v| rows(v, "models"))
                    .unwrap_or_default();
                let options: Vec<_> = models
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|m| (m.into(), m.into()))
                    .collect();
                if before != f["provider"] {
                    f["model"] = models.first().cloned().unwrap_or_default();
                }
                ui.label("Model");
                choice(ui, f, "model", &options);
            } else {
                f["model"] = json!("local");
            }
        });
    }

    fn memories(&mut self, ui: &mut Ui, p: &Value) {
        let kinds = [
            ("fact".into(), "Fact".into()),
            ("decision".into(), "Decision".into()),
        ];
        let mut owners = vec![("".into(), "Shared with this project".into())];
        for a in rows(p, "agents") {
            owners.push((s(a, "id").into(), format!("Private · {}", s(a, "name"))));
        }
        title(ui, "Facts and decisions");
        small(
            ui,
            "Only you and the named agent can use private entries. Automatic private entries expire after 30 days unless edited. Leave out credentials. Detection can miss them.",
        );
        ui.collapsing("Add a memory", |ui| {
            self.form(
                ui,
                json!({"type":"memorySave","id":"","owner":"","kind":"fact","text":""}),
                "Add memory",
                |ui, f| {
                    ui.label("Visibility");
                    choice(ui, f, "owner", &owners);
                    choice(ui, f, "kind", &kinds);
                    field(ui, f, "text", "What should be remembered?", 3);
                },
            );
        });
        let count = crate::memory::entries(p).count();
        if count == 0 {
            small(ui, "No facts or decisions saved yet.");
            return;
        }
        let saved = egui::CollapsingHeader::new(format!("Saved memories · {count}"))
            .id_salt("saved-memories");
        saved.show(ui, |ui| {
            for m in crate::memory::entries(p) {
                ui.push_id(s(m, "id"), |ui| {
                    ui.separator();
                    let owner = s(m, "owner");
                    let visibility = if owner.is_empty() {
                        "Project".to_owned()
                    } else {
                        format!("Private · {}", name(p, owner))
                    };
                    let kind = if m["kind"] == "decision" { "Decision" } else { "Fact" };
                    ui.strong(format!("{kind} · {visibility}"));
                    ui.label(s(m, "text"));
                    let origin = match s(m, "source") {
                        "manual" => "Added by you".to_owned(),
                        step => format!("Run · {step}"),
                    };
                    let edited = if m["revision"] == 1 { "" } else { " · Edited by you" };
                    small(ui, format!("{origin}{edited}\n{}", s(m, "at")));
                    if owners.iter().any(|(id, _)| id == owner) {
                        ui.collapsing("Edit memory", |ui| {
                            self.form(ui, json!({"type":"memorySave","id":m["id"],"owner":owner,
                                "revision":m["revision"],"kind":m["kind"],"text":m["text"]}),
                                "Save changes", |ui, f| {
                                    choice(ui, f, "kind", &kinds);
                                    field(ui, f, "text", "Memory", 3);
                                });
                        });
                    }
                    if danger(ui, "Delete memory") {
                        self.confirm(
                            json!({"type":"memoryDelete","project":p["id"],"id":m["id"],
                                "owner":owner,"revision":m["revision"]}),
                            &self.key(&format!("memorySave/{}", s(m, "id"))),
                            "Delete memory",
                            format!("Remove this entry from future recall? Previously sent messages will stay unchanged.\n\n{visibility}\n{}", s(m, "text")),
                        );
                    }
                });
            }
        });
    }

    fn settings(&mut self, ui: &mut Ui, p: &Value, conn: &Value) {
        heading(ui, "Project settings");
        small(ui, s(p, "name"));
        title(ui, "Shared memory");
        self.form(
            ui,
            json!({"type":"saveMemory","memory":p["memory"]}),
            "Save memory",
            |ui, f| field(ui, f, "memory", "", 4),
        );
        ui.separator();
        self.memories(ui, p);
        ui.separator();
        ui.collapsing("New project", |ui| {
            self.form(
                ui,
                json!({"type":"createProject","name":""}),
                "Create project",
                |ui, f| field(ui, f, "name", "Town name", 1),
            );
        });
        ui.collapsing("T3 connection", |ui| self.t3_connection(ui, p, conn));
    }
    fn t3_connection(&mut self, ui: &mut Ui, p: &Value, conn: &Value) {
        ui.label(s(conn, "detail"));
        small(
            ui,
            if conn["transport"] == "mcp" {
                "Bind a project and choose a supervised model. The first confirmed run opens a dedicated thread."
            } else {
                "In T3, create a dedicated approval-required thread named AgentVille Ada, substituting the resident’s name. Manage accounts and approvals in T3."
            },
        );
        ui.add_enabled_ui(!self.discovering, |ui| {
            if ui.button("Connect / discover").clicked() {
                self.send(json!({"type":"connect"}), "");
            }
        });
        self.form(
            ui,
            json!({"type":"bind","t3Project":p["t3Project"]}),
            "Bind project",
            |ui, f| {
                let mut projects = vec![("".into(), "Unbound".into())];
                for r in rows(conn, "projects") {
                    projects.push((
                        s(r, "id").into(),
                        format!("{} · {}", s(r, "name"), s(r, "id")),
                    ));
                }
                choice(ui, f, "t3Project", &projects);
            },
        );
        if conn["online"] == true {
            if conn["transport"] == "mcp" {
                self.form(
                    ui,
                    json!({"type":"searchModels","query":""}),
                    "Search catalog",
                    |ui, f| field(ui, f, "query", "Find additional models", 1),
                );
            }
            ui.collapsing("Instances and models", |ui| {
                for v in rows(conn, "providers") {
                    ui.strong(format!("{} · {}", s(v, "name"), s(v, "id")));
                    if v["supervised"] == false {
                        small(ui, "Supervised mode unavailable");
                    }
                    ui.label(
                        rows(v, "models")
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
            });
        }
    }
    fn mail(&mut self, ui: &mut Ui, p: &Value) {
        heading(ui, "Mailroom");
        small(ui, "Local messages only. You choose the sender label.");
        let mut agents: Vec<(String, String)> = rows(p, "agents")
            .iter()
            .map(|a| (s(a, "id").into(), s(a, "name").into()))
            .collect();
        self.form(
            ui,
            json!({"type":"mail","from":"human","to":p["agents"][0]["id"],"text":""}),
            "Send mail",
            |ui, f| {
                ui.label("To");
                choice(ui, f, "to", &agents);
                agents.insert(0, ("human".into(), "You".into()));
                ui.label("From");
                choice(ui, f, "from", &agents);
                field(ui, f, "text", "Message", 3);
            },
        );
        for m in rows(p, "mail") {
            ui.separator();
            ui.strong(format!(
                "{} to {}",
                name(p, s(m, "from")),
                name(p, s(m, "to"))
            ));
            small(ui, s(m, "at"));
            ui.label(s(m, "text"));
            if m["read"] == true {
                small(ui, "Read");
            } else if ui.button("Mark read").clicked() {
                self.send(json!({"type":"read","id":m["id"]}), "");
            }
        }
    }
    fn boards(&mut self, ui: &mut Ui, p: &Value) {
        let pods = self.selected == "pod";
        if pods {
            heading(ui, "Office pods");
            small(
                ui,
                "Two active boards, up to three residents each. Additional boards wait in order.",
            );
            self.form(
                ui,
                json!({"type":"pod","members":[],"name":"","objective":""}),
                "Create pod",
                |ui, f| {
                    field(ui, f, "name", "Pod name", 1);
                    field(ui, f, "objective", "Objective", 3);
                    members(ui, p, f);
                },
            );
        } else {
            heading(ui, "Town center");
            small(
                ui,
                "Local invitations and human decisions. Busy residents stay at work.",
            );
            self.form(
                ui,
                json!({"type":"meeting","members":[],"agenda":""}),
                "Convene meeting",
                |ui, f| {
                    field(ui, f, "agenda", "Agenda", 3);
                    members(ui, p, f);
                },
            );
        }
        for (i, m) in rows(p, if pods { "pods" } else { "meetings" })
            .iter()
            .enumerate()
        {
            ui.separator();
            if pods {
                small(ui, if i < 2 { "Active" } else { "Queued" });
                ui.strong(s(m, "name"));
                ui.label(s(m, "objective"));
            } else {
                ui.strong(s(m, "agenda"));
            }
            let names = rows(m, "members")
                .iter()
                .filter_map(Value::as_str)
                .map(|id| {
                    let suffix = if pods || m["decision"] != "" {
                        ""
                    } else if rows(p, "agents").iter().any(|a| a["id"] == id && busy(a)) {
                        " (busy)"
                    } else {
                        " (invited)"
                    };
                    format!("{}{suffix}", name(p, id))
                })
                .collect::<Vec<_>>();
            small(ui, names.join(", "));
            if pods {
                if ui.button("Release pod").clicked() {
                    self.send(json!({"type":"release","id":m["id"]}), "");
                }
            } else if m["decision"] == "" {
                self.form(
                    ui,
                    json!({"type":"decide","id":m["id"],"decision":""}),
                    "Record decision",
                    |ui, f| field(ui, f, "decision", "Final decision", 3),
                );
            } else {
                ui.label(format!("Decision · {}", s(m, "decision")));
            }
        }
    }
}
