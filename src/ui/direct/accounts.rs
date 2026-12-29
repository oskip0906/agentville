use super::*;
use crate::{runtime::account, standalone::CHATGPT};
use agentville::providers;

const ENDED: &str = "ChatGPT session ended. Sign in again.";

pub(super) struct Session {
    id: String,
    name: String,
    endpoint: String,
    models: Vec<String>,
}

impl Session {
    fn default_model(&self) -> Model {
        Model {
            provider: self.id.clone(),
            model: self.models[0].clone(),
        }
    }
}

enum Event {
    Login(String),
    Finished(Result<Vec<String>>),
}

struct Pending {
    cancel: Arc<AtomicBool>,
    events: Receiver<Event>,
    url: Option<String>,
    logout: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Accounts {
    pub open: bool,
    catalog: Vec<Value>,
    selected: usize,
    endpoint: String,
    key: String,
    pending: Option<Pending>,
    sessions: Vec<Session>,
    error: Option<String>,
}

impl Accounts {
    pub fn refresh(&mut self) {
        if self.pending.is_none() && self.session(CHATGPT).is_some() && !account::connected() {
            self.sessions.retain(|session| session.id != CHATGPT);
            self.error = Some(ENDED.into());
            if !self.open
                && let Some(index) = self.catalog.iter().position(|row| row["id"] == CHATGPT)
            {
                self.selected = index;
                self.endpoint = s(&self.catalog[index], "baseUrl").into();
            }
        }
    }

    pub fn needs_login(&self) -> bool {
        self.error.as_deref() == Some(ENDED)
    }

    pub fn count(&self) -> usize {
        self.sessions.len()
    }

    fn session(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn destination(&self, model: &Model) -> Result<String> {
        let session = self
            .session(&model.provider)
            .filter(|session| session.models.contains(&model.model))
            .context("Choose a connected model.")?;
        ensure!(
            model.connected(),
            "Connection ended. Sign out and reconnect."
        );
        Ok(format!(
            "{} · {}\n{}",
            session.name, model.model, session.endpoint
        ))
    }

    pub fn choose(&self, ui: &mut Ui, selection: &mut Option<Model>) {
        let Some(first) = self.sessions.first() else {
            return;
        };
        let model = selection.get_or_insert_with(|| first.default_model());
        let current = self.session(&model.provider);
        if let Some(session) = current
            && !session.models.contains(&model.model)
        {
            *model = session.default_model();
        }
        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            ui.strong("Provider");
            let provider = current.map_or("Select provider", |s| &s.name);
            if let (_, Some(id)) = choice(
                ui,
                "provider",
                model.provider.as_str(),
                provider,
                self.sessions.iter().map(|s| (s.id.as_str(), &s.name)),
            ) && id != model.provider
                && let Some(session) = self.session(id)
            {
                *model = session.default_model();
            }
            if let Some(session) = self.session(&model.provider) {
                let ui = &mut columns[1];
                ui.strong("Model");
                if let (_, Some(id)) = choice(
                    ui,
                    "model",
                    &model.model,
                    &model.model,
                    session.models.iter().map(|id| (id, id)),
                ) {
                    model.model = id.clone();
                }
            }
        });
    }

    fn start(&mut self, ctx: &egui::Context, logout: bool) {
        let row = &self.catalog[self.selected];
        let id = s(row, "id").to_owned();
        let endpoint = self.endpoint.clone();
        let key = std::mem::take(&mut self.key);
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.pending = Some(Pending {
            cancel: cancel.clone(),
            events,
            url: None,
            logout,
        });
        self.error = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = if logout {
                if id == CHATGPT {
                    account::disconnect().map(|_| vec![])
                } else {
                    providers::disconnect(&id);
                    Ok(vec![])
                }
            } else if id == CHATGPT {
                account::connect(
                    |url| {
                        let _ = tx.send(Event::Login(url));
                        ctx.request_repaint();
                    },
                    &cancel,
                )
            } else {
                providers::connect(&id, &endpoint, &key, &cancel)
            };
            let _ = tx.send(Event::Finished(result));
            ctx.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(pending) = &mut self.pending else {
            return;
        };
        let result = loop {
            match pending.events.try_recv() {
                Ok(Event::Login(url)) => pending.url = Some(url),
                Ok(Event::Finished(result)) => break result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    break Err(anyhow::anyhow!("Connection interrupted."));
                }
            }
        };
        let cancelled = pending.cancel.load(Ordering::Acquire);
        let logout = pending.logout;
        self.pending = None;
        let row = &self.catalog[self.selected];
        let id = s(row, "id");
        if cancelled {
            // Even a successful login racing Cancel must be torn down before reuse.
            self.start(ctx, true);
            return;
        }
        match result {
            Err(e) => self.error = Some(e.to_string()),
            Ok(_) if logout => self.sessions.retain(|session| session.id != id),
            Ok(mut models) => {
                if models.is_empty() {
                    self.start(ctx, true);
                    self.error = Some("No models offered. Check the account or endpoint.".into());
                    return;
                }
                if let Some(index) = models.iter().position(|m| m == s(row, "defaultModel")) {
                    models.swap(0, index);
                }
                self.sessions.push(Session {
                    id: id.into(),
                    name: s(row, "name").into(),
                    endpoint: self.endpoint.clone(),
                    models,
                });
            }
        }
    }

    fn panel(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.strong("Provider");
        let before = self.selected;
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            let label = |row: &Value| {
                let suffix = if self.session(s(row, "id")).is_some() {
                    "   ·   Connected"
                } else {
                    ""
                };
                format!("{}{suffix}", s(row, "name"))
            };
            let (selector, chosen) = choice(
                ui,
                "provider",
                self.selected,
                &label(&self.catalog[self.selected]),
                self.catalog
                    .iter()
                    .enumerate()
                    .map(|(i, row)| (i, label(row))),
            );
            if let Some(index) = chosen {
                self.selected = index;
            }
            if ui.memory(|m| m.top_modal_layer().is_none()) {
                selector.request_focus();
            }
        });
        let row = &self.catalog[self.selected];
        if before != self.selected {
            self.endpoint = self
                .session(s(row, "id"))
                .map_or_else(|| s(row, "baseUrl").into(), |s| s.endpoint.clone());
            self.key = String::new();
            self.error = None;
        }
        let id = s(row, "id");
        if let Some(pending) = &self.pending {
            let stopping = pending.cancel.load(Ordering::Acquire);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(if pending.logout {
                    "Signing out…"
                } else if stopping {
                    "Cancelling…"
                } else {
                    "Waiting for provider…"
                });
            });
            if !pending.logout && !stopping {
                if let Some(url) = &pending.url
                    && ui.link("Open ChatGPT sign-in in browser").clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
                if danger(ui, "Cancel") {
                    pending.cancel.store(true, Ordering::Release);
                }
            }
        } else if let Some(session) = self.session(id) {
            egui::Frame::new()
                .fill(palette(ctx).soft)
                .inner_margin(12)
                .corner_radius(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.strong(format!("Connected  ·  {} models", session.models.len()));
                    ui.label(&session.endpoint);
                });
            hint(
                ui,
                "Pick a model on a resident or in AI teams. Sign out to switch accounts.",
            );
            if danger(ui, "Sign out") {
                self.start(ctx, true);
            }
        } else if id == CHATGPT {
            if account::available() {
                ui.label("Use your ChatGPT account for text replies and coding teams.");
                hint(
                    ui,
                    "Sign in through your browser for this session. An interrupted or failed ChatGPT turn discards the sign-in. Reconnect before retrying.",
                );
                if primary(ui, "Sign in with ChatGPT") {
                    self.start(ctx, false);
                }
            } else {
                ui.label("This build is missing the ChatGPT helper. Use a packaged build or choose an API provider.");
            }
        } else {
            let custom = row["custom"] == true;
            if custom {
                ui.strong("OpenAI-compatible base URL");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.endpoint)
                            .id_salt("base_url")
                            .margin(8.)
                            .desired_width(f32::INFINITY)
                            .hint_text("http://localhost:8080/v1"),
                    )
                    .changed()
                {
                    self.key = String::new();
                }
                hint(
                    ui,
                    "Use a trusted HTTPS endpoint or local server. Changing it clears your key.",
                );
            } else {
                ui.strong("Endpoint");
                ui.label(&self.endpoint);
            }
            ui.strong(if custom {
                "API key · leave blank for keyless local servers"
            } else {
                "API key"
            });
            let mut edit = egui::TextEdit::singleline(&mut self.key)
                .id_salt("masked_api_key")
                .password(true)
                .margin(8.)
                .desired_width(f32::INFINITY)
                .hint_text("Paste key")
                .show(ui);
            edit.state.clear_undoer();
            edit.state.store(ctx, edit.response.id);
            hint(
                ui,
                "Your key stays in memory until sign-out or exit. Connect sends it to this endpoint to list models.",
            );
            if primary(ui, "Connect & find models") {
                self.start(ctx, false);
            }
        }
        if let Some(error) = &self.error {
            ui.colored_label(palette(ui.ctx()).danger, error);
        }
    }

    pub fn dialog(&mut self, ctx: &egui::Context) {
        if self.catalog.is_empty() {
            self.catalog = providers::catalog().as_array().cloned().unwrap_or_default();
            let chat = json!({"id":CHATGPT,"name":"ChatGPT · browser sign-in","baseUrl":"ChatGPT"});
            if account::available() || self.catalog.is_empty() {
                self.catalog.insert(0, chat);
            } else {
                self.catalog.push(chat);
            }
            self.endpoint = s(&self.catalog[0], "baseUrl").into();
        }
        self.poll(ctx);
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("accounts"))
            .frame(dialog_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(480.);
                heading(
                    ui,
                    if self.sessions.is_empty() {
                        "Connect AI"
                    } else {
                        "AI accounts"
                    },
                );
                hint(ui, "Connect one or more providers for this session.");
                ui.add_space(4.);
                egui::ScrollArea::vertical()
                    .id_salt("account setup")
                    .max_height((ctx.content_rect().height() - 210.).max(120.))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.panel(ui, ctx);
                    });
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        close = ui
                            .add_enabled(self.pending.is_none(), egui::Button::new("Done"))
                            .clicked();
                    },
                );
            });
        if self.pending.is_none() && (close || response.should_close()) {
            self.key = String::new();
            self.error = None;
            self.open = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_answer_leads_collapsed_evidence_and_follow_up_starts_clean() {
        let project = json!({"agents":[
            {"id":"a","name":"Ada","chief":true},
            {"id":"b","name":"Kit"},
            {"id":"c","name":"Rue"}
        ]});
        for size in [egui::vec2(900., 590.), egui::vec2(1440., 920.)] {
            let ctx = egui::Context::default();
            theme(&ctx);
            let mut desk = Desk {
                written: true,
                ..Default::default()
            };
            desk.accounts.sessions.push(Session {
                id: "fixture".into(),
                name: "Local account".repeat(8),
                endpoint: String::new(),
                models: vec!["example-model".repeat(16)],
            });
            desk.writing.begin("Original brief".into());
            desk.writing.assignment = "Intermediate assignment".into();
            desk.writing.draft = "Intermediate draft".into();
            desk.writing.review = "Intermediate review".into();
            desk.writing.answer = "Completed answer".into();
            let mut draw = |ctx: &egui::Context| {
                egui::TopBottomPanel::top("navigation")
                    .exact_height(56.)
                    .show(ctx, |_| {});
                desk.workbench(ctx, &project);
            };
            super::super::tests::frame(&ctx, size, None, &mut draw);
            let labels = super::super::tests::frame(&ctx, size, None, &mut draw);
            assert!(labels.contains_key("Review & run team"));
            assert!(labels["Chief’s final answer"].bottom() < labels["Completed answer"].top());
            assert!(labels["Completed answer"].bottom() < labels["How the team worked"].top());
            for label in [
                "Reviewed brief",
                "Chief’s assignment",
                "Writer’s draft",
                "Peer review",
            ] {
                assert!(labels.contains_key(label), "{label} missing");
            }
            assert!(!labels.keys().any(|text| text.starts_with("Intermediate")));
            desk.writing.begin("Follow-up".into());
            assert!(desk.writing.answer.is_empty() && desk.writing.draft.is_empty());
        }
    }

    fn sample_session() -> Session {
        Session {
            id: "fixture".into(),
            name: "A long local provider name".into(),
            endpoint: "Offline".into(),
            models: (1..=4).map(|n| format!("Local model number {n}")).collect(),
        }
    }

    #[test]
    fn focused_provider_and_model_open_full_lists_by_keyboard() {
        use egui::Key;
        for tabs in [1, 2] {
            let ctx = egui::Context::default();
            theme(&ctx);
            let mut accounts = Accounts::default();
            accounts.sessions.push(sample_session());
            let mut model = None;
            let mut render = |key| {
                super::super::tests::frame(&ctx, egui::vec2(900., 590.), key, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(272.);
                        accounts.choose(ui, &mut model);
                    });
                })
            };
            render(None);
            for _ in 0..tabs {
                render(Some(Key::Tab));
                render(None);
            }
            render(Some(Key::Enter));
            let labels = render(None);
            assert!(egui::Popup::is_any_open(&ctx));
            if tabs == 2 {
                assert!(labels.contains_key("Local model number 4"));
                render(Some(Key::Tab));
                render(None);
                render(Some(Key::Enter));
                assert_eq!(model.unwrap().model, "Local model number 2");
            } else {
                render(Some(Key::Escape));
            }
            assert!(!egui::Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn long_choices_keep_focus_visible_and_never_activate_the_background() {
        use super::super::tests::{draw_events, frame};
        use egui::{Key, Modifiers};
        let size = egui::vec2(900., 590.);
        for provider in [true, false] {
            let ctx = egui::Context::default();
            theme(&ctx);
            let mut accounts = Accounts::default();
            let mut model = None;
            let label = |n| format!("Offline choice {n:02}");
            if provider {
                accounts.open = true;
                accounts.catalog = (1..=40)
                    .map(|n| json!({"name":label(n),"id":n.to_string(),"custom":true}))
                    .collect();
            } else {
                accounts.sessions.push(Session {
                    models: (1..=40).map(label).collect(),
                    ..sample_session()
                });
            }
            let mut draw = |ctx: &egui::Context| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(272.);
                    if !provider {
                        accounts.choose(ui, &mut model);
                    }
                    assert!(!ui.button("Simulator").clicked());
                });
                if provider {
                    accounts.dialog(ctx);
                }
            };
            let mut render = |keys: &[(Key, Modifiers)]| {
                let events = keys
                    .iter()
                    .map(|&(key, modifiers)| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    })
                    .collect();
                draw_events(&ctx, size, events, &mut draw);
                // Allow the scroll target and the cached response rect to settle.
                for _ in 0..2 {
                    frame(&ctx, size, None, &mut draw);
                }
                frame(&ctx, size, None, &mut draw)
            };
            let key = |key| (key, Modifiers::NONE);
            render(&[]);
            if !provider {
                render(&[key(Key::Tab)]);
                render(&[key(Key::Tab)]);
            }
            let opener = ctx.memory(|m| m.focused()).unwrap();
            let visible = |labels: &HashMap<String, egui::Rect>, n| {
                assert!(egui::Popup::is_any_open(&ctx));
                let id = ctx.memory(|m| m.focused()).expect("menu focus");
                let row = ctx.read_response(id).unwrap();
                assert_ne!(id, opener);
                let text = label(n);
                assert!(
                    labels
                        .get(&text)
                        .is_some_and(|r| row.interact_rect.contains_rect(*r)),
                    "focus missing or clipped at {text} (provider={provider})"
                );
            };
            visible(&render(&[key(Key::Enter)]), 1);
            for n in 2..=13 {
                visible(&render(&[key(Key::ArrowDown)]), n);
            }
            visible(&render(&[key(Key::Tab)]), 14);
            visible(&render(&[key(Key::Tab)]), 15);
            render(&[key(Key::Enter)]);
            assert!(!egui::Popup::is_any_open(&ctx));
            assert_eq!(ctx.memory(|m| m.focused()), Some(opener));
            visible(&render(&[key(Key::Enter)]), 15);
            visible(&render(&[(Key::Tab, Modifiers::SHIFT); 15]), 40);
            visible(&render(&[key(Key::Tab)]), 1);
            visible(&render(&[key(Key::ArrowUp)]), 40);
            render(&[key(Key::Escape)]);
            assert!(!egui::Popup::is_any_open(&ctx));
            assert_eq!(ctx.memory(|m| m.focused()), Some(opener));
            visible(&render(&[key(Key::Enter)]), 15);
            render(&[key(Key::Tab), key(Key::Tab), key(Key::Enter)]);
            assert!(!egui::Popup::is_any_open(&ctx));
            if provider {
                assert!(accounts.open);
                assert_eq!(accounts.selected, 16);
            } else {
                assert_eq!(model.unwrap().model, label(17));
            }
        }
    }

    #[test]
    fn keyboard_can_open_and_cancel_team_resident_and_context_lists() {
        use super::super::tests::{click, frame};
        use egui::Key;
        let ctx = egui::Context::default();
        theme(&ctx);
        let size = egui::vec2(900., 590.);
        let project = json!({"agents":[
            {"id":"a","name":"Ada","chief":true},
            {"id":"b","name":"Kit"},
            {"id":"c","name":"Rue"}
        ]});
        let mut desk = Desk {
            written: true,
            ..Default::default()
        };
        desk.accounts.sessions.push(sample_session());
        desk.drafts
            .entry("a".into())
            .or_default()
            .history
            .record("brief", "result");
        let mut draw = |ctx: &egui::Context| desk.workbench(ctx, &project);
        let labels = frame(&ctx, size, None, &mut draw);
        click(&ctx, labels["2   Optional context (0)"].center(), &mut draw);
        for _ in 0..12 {
            frame(&ctx, size, None, &mut draw);
        }
        for label in ["No resident conversation", "Ada"] {
            let mut focused = false;
            for _ in 0..12 {
                frame(&ctx, size, Some(Key::Tab), &mut draw);
                let labels = frame(&ctx, size, None, &mut draw);
                if let Some(r) = ctx
                    .memory(|m| m.focused())
                    .and_then(|id| ctx.read_response(id))
                    && r.rect.height() < 50.
                    && r.rect.contains(labels[label].center())
                {
                    focused = true;
                    break;
                }
            }
            assert!(focused, "missing focus on {label}");
            frame(&ctx, size, Some(Key::Enter), &mut draw);
            frame(&ctx, size, None, &mut draw);
            assert!(egui::Popup::is_any_open(&ctx), "{label}");
            frame(&ctx, size, Some(Key::Escape), &mut draw);
            assert!(!egui::Popup::is_any_open(&ctx));
        }
        assert!(desk.written_context().is_empty());
    }

    #[test]
    fn mouse_setup_focuses_provider_and_connected_footer_shrinks() {
        use super::super::tests::{click, frame};
        let ctx = egui::Context::default();
        theme(&ctx);
        let size = egui::vec2(900., 590.);
        let mut desk = Desk::default();
        desk.accounts.catalog = vec![json!({"id":"fixture","name":"Fixture","custom":true})];
        let mut draw = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| desk.toolbar(ui, &mut String::new()));
            desk.dialog(ctx, &Value::Null);
        };
        let labels = frame(&ctx, size, None, &mut draw);
        click(&ctx, labels["Connect AI"].center(), &mut draw);
        frame(&ctx, size, None, &mut draw);
        assert!(ctx.memory(|m| m.focused()).is_some());
        desk.accounts.sessions.push(sample_session());
        let mut draw = |ctx: &egui::Context| desk.dialog(ctx, &Value::Null);
        frame(&ctx, size, None, &mut draw);
        let labels = frame(&ctx, size, None, &mut draw);
        assert!(labels["Done"].top() - labels["Sign out"].bottom() < 64.);
    }

    #[test]
    fn keyboard_setup_returns_to_toolbar_without_connecting() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let mut desk = Desk::default();
        desk.accounts.catalog = vec![json!({"id":"custom","name":"Fixture","custom":true})];
        let mut render = |key| {
            super::super::tests::frame(&ctx, egui::vec2(900., 590.), key, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| desk.toolbar(ui, &mut String::new()));
                desk.dialog(ctx, &Value::Null);
            })
        };
        render(None);
        render(Some(egui::Key::Tab));
        let opener = ctx.memory(|m| m.focused()).expect("toolbar receives focus");
        render(Some(egui::Key::Enter));
        let labels = render(None);
        assert!(labels.contains_key("Provider") && labels.contains_key("Done"));
        assert_ne!(ctx.memory(|m| m.focused()), Some(opener));
        render(Some(egui::Key::Enter));
        assert!(egui::Popup::is_any_open(&ctx));
        render(Some(egui::Key::Escape));
        assert!(!egui::Popup::is_any_open(&ctx));
        assert!(render(None).contains_key("Done"));
        render(Some(egui::Key::Tab));
        render(Some(egui::Key::Escape));
        render(None);
        assert_eq!(ctx.memory(|m| m.focused()), Some(opener));
        assert!(!desk.accounts.open && desk.accounts.pending.is_none());
    }

    #[test]
    fn synthetic_browser_link_waits_for_a_click_and_cancel_hides_it() {
        let (tx, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut accounts = Accounts {
            open: true,
            catalog: vec![json!({"id":CHATGPT,"name":"ChatGPT"})],
            pending: Some(Pending {
                events,
                cancel: cancel.clone(),
                url: None,
                logout: false,
            }),
            ..Accounts::default()
        };
        let ctx = egui::Context::default();
        let url = "https://auth.openai.com/oauth/authorize?state=synthetic";
        tx.send(Event::Login(url.into())).unwrap();
        for cancelled in [false, true] {
            cancel.store(cancelled, Ordering::Release);
            let output = ctx.run(egui::RawInput::default(), |ctx| accounts.dialog(ctx));
            assert!(output.platform_output.commands.is_empty());
            assert!(accounts.sessions.is_empty());
            assert!(!format!("{:?}", output.shapes).contains(url));
        }
    }

    #[test]
    fn account_form_neither_sends_nor_paints_key() {
        let ctx = egui::Context::default();
        let mut accounts = Accounts {
            open: true,
            key: "synthetic-masked-value".into(),
            catalog: vec![json!({"id":"custom","name":"Fixture","custom":true})],
            ..Accounts::default()
        };
        for _ in 0..2 {
            let output = ctx.run(egui::RawInput::default(), |ctx| accounts.dialog(ctx));
            assert!(!format!("{:?}", output.shapes).contains(&accounts.key));
            assert!(accounts.pending.is_none());
            assert!(output.platform_output.commands.is_empty());
        }
    }
}
