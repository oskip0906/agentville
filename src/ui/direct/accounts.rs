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

    pub fn choose(&self, ui: &mut Ui, choice: &mut Option<Model>) {
        let Some(first) = self.sessions.first() else {
            return;
        };
        let model = choice.get_or_insert_with(|| first.default_model());
        let current = self.session(&model.provider);
        if let Some(session) = current
            && !session.models.contains(&model.model)
        {
            *model = session.default_model();
        }
        egui::ComboBox::from_id_salt("provider")
            .width(ui.available_width())
            .truncate()
            .selected_text(current.map_or("Select another provider", |s| &s.name))
            .show_ui(ui, |ui| {
                for s in &self.sessions {
                    let selected = model.provider == s.id;
                    if ui.selectable_label(selected, &s.name).clicked() && !selected {
                        *model = s.default_model();
                    }
                }
            });
        if let Some(session) = self.session(&model.provider) {
            egui::ComboBox::from_id_salt("model")
                .width(ui.available_width())
                .truncate()
                .selected_text(&model.model)
                .show_ui(ui, |ui| {
                    for id in &session.models {
                        ui.selectable_value(&mut model.model, id.clone(), id);
                    }
                });
        }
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
        let before = self.selected;
        ui.add_enabled_ui(self.pending.is_none(), |ui| {
            egui::ComboBox::from_id_salt("provider")
                .height(385.)
                .width(ui.available_width())
                .show_index(ui, &mut self.selected, self.catalog.len(), |i| {
                    let row = &self.catalog[i];
                    let suffix = if self
                        .sessions
                        .iter()
                        .any(|session| session.id == s(row, "id"))
                    {
                        "   ·   Connected"
                    } else {
                        ""
                    };
                    format!("{}{suffix}", s(row, "name"))
                });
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
            title(
                ui,
                &format!("Connected  ·  {} models", session.models.len()),
            );
            ui.label(&session.endpoint);
            small(
                ui,
                "Pick a model on a resident or in AI teams. Sign out to switch accounts.",
            );
            if danger(ui, "Sign out") {
                self.start(ctx, true);
            }
        } else if id == CHATGPT {
            if account::available() {
                ui.label("Use your ChatGPT account for text replies and coding teams.");
                small(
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
                ui.label("OpenAI-compatible base URL");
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
                small(
                    ui,
                    "Use a trusted HTTPS endpoint or local server. Changing it clears your key.",
                );
            } else {
                ui.label(&self.endpoint);
            }
            ui.label(if custom {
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
            small(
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
        let response = egui::Modal::new(egui::Id::new("accounts")).show(ctx, |ui| {
            ui.set_width(460.);
            ui.add_space(4.);
            heading(ui, "Connect AI");
            small(
                ui,
                "Choose a provider for your residents. You can connect more than one.",
            );
            egui::ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.59)
                .show(ui, |ui| {
                    self.panel(ui, ctx);
                });
            ui.separator();
            close = ui
                .add_enabled(self.pending.is_none(), egui::Button::new("Done"))
                .clicked();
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
