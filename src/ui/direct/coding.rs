use super::*;
use crate::portable::{self, Proposal, Workspace};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Team {
    ids: [String; 3],
    goal: String,
    paths: String,
    files: Option<Workspace>,
    pub preview: Vec<(String, String)>,
    approved: bool,
    pub plan: String,
    pub summary: String,
    pub diff: String,
    pub checks: String,
    pub review: String,
    pub proposal: Option<Proposal>,
    pub error: Option<String>,
    folder: String,
    exported: Option<PathBuf>,
}

impl Team {
    pub fn clear_results(&mut self) {
        self.error = None;
        self.approved = false;
        self.plan.clear();
        self.summary.clear();
        self.diff.clear();
        self.checks.clear();
        self.review.clear();
        self.proposal = None;
        self.exported = None;
    }

    fn clear_selection(&mut self) {
        self.clear_results();
        self.files = None;
        self.preview.clear();
    }

    fn select(&mut self) -> Result<()> {
        self.clear_selection();
        let paths: Vec<_> = self
            .paths
            .lines()
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect();
        let files = portable::load(&paths)?;
        let context: Value = serde_json::from_str(&files.context())?;
        self.preview = rows(&context, "files")
            .iter()
            .map(|f| (s(f, "path").into(), s(f, "content").into()))
            .collect();
        self.files = Some(files);
        if let Some(dir) = paths[0].parent() {
            self.folder = dir.display().to_string();
        }
        Ok(())
    }

    fn selection(&mut self, ui: &mut Ui) {
        title(ui, "1   ·   Choose source files");
        small(
            ui,
            "Drop up to 16 text files or paste full paths, one per line. Review for secrets. Filters can miss them.",
        );
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() && ui.is_enabled() && ui.memory(|m| m.top_modal_layer().is_none()) {
            self.clear_selection();
            for file in dropped {
                if let Some(path) = file
                    .path
                    .as_ref()
                    .and_then(|p| p.to_str())
                    .filter(|p| !p.chars().any(char::is_control))
                {
                    if !self.paths.is_empty() {
                        self.paths.push('\n');
                    }
                    self.paths.push_str(path);
                } else {
                    self.error = Some("Unsupported path. Use local text files.".into());
                }
            }
        }
        if ui
            .add(
                egui::TextEdit::multiline(&mut self.paths)
                    .desired_width(f32::INFINITY)
                    .hint_text(if cfg!(windows) {
                        r"C:\Projects\sample.rs"
                    } else {
                        "/path/to/sample.rs"
                    })
                    .desired_rows(2)
                    .margin(8.),
            )
            .changed()
        {
            self.clear_selection();
        }
        ui.horizontal(|ui| {
            if ui.button("Preview files").clicked()
                && let Err(e) = self.select()
            {
                self.error = Some(e.to_string());
            }
            if !self.paths.is_empty() && ui.button("Clear").clicked() {
                self.paths.clear();
                self.folder.clear();
                self.clear_selection();
            }
        });
        title(ui, "2   ·   Describe the change");
        ui.add(
            egui::TextEdit::multiline(&mut self.goal)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("What should change? How will you know it works?")
                .margin(8.),
        );
    }

    fn evidence(&mut self, ui: &mut Ui) {
        if let Some(error) = &self.error {
            ui.colored_label(palette(ui.ctx()).danger, error);
        }
        if !self.summary.is_empty() {
            title(ui, "Reviewed task");
            ui.label(&self.summary);
        }
        if !self.plan.is_empty() {
            title(ui, "Chief’s plan");
            ui.label(&self.plan);
        }
        if !self.diff.is_empty() {
            title(ui, "Proposed changes");
            egui::Frame::new()
                .fill(palette(ui.ctx()).surface)
                .corner_radius(8)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.monospace(&self.diff);
                });
        }
        if !self.checks.is_empty() {
            title(ui, "Local checks");
            ui.label(&self.checks);
        }
        if !self.review.is_empty() {
            title(ui, "Independent review");
            ui.label(&self.review);
        }
        if let Some(proposal) = &self.proposal {
            ui.separator();
            title(ui, "Reviewer approved");
            if let Some(path) = &self.exported {
                ui.label(format!("Saved a copy in {}", path.display()));
            } else {
                ui.label("Review the diff before exporting. Choose a parent folder for a new copy of the selected files.");
                ui.add(egui::TextEdit::singleline(&mut self.folder).desired_width(f32::INFINITY));
                ui.checkbox(&mut self.approved, "I approve these changes for export.");
                if ui
                    .add_enabled_ui(self.approved, |ui| primary(ui, "Export to new folder"))
                    .inner
                {
                    self.error = None;
                    match proposal.export(Path::new(&self.folder)) {
                        Ok(path) => self.exported = Some(path),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
        }
        if !self.preview.is_empty() {
            title(ui, &format!("Files to share  ·  {}", self.preview.len()));
            for (name, content) in &self.preview {
                ui.strong(name);
                ui.monospace(content);
            }
        } else {
            title(ui, "Your files stay in place");
            ui.label("Preview a snapshot here before sending anything. The team can propose changes to these files only.");
            for (job, text) in [
                ("01    Chief", "Plans a focused change."),
                (
                    "02    Builder",
                    "Proposes edits for local validation and text checks.",
                ),
                (
                    "03    Reviewer",
                    "Independently checks the diff and can block export.",
                ),
            ] {
                ui.add_space(8.);
                egui::Frame::new()
                    .fill(palette(ui.ctx()).surface)
                    .inner_margin(12)
                    .corner_radius(9)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(job).color(palette(ui.ctx()).accent).strong());
                        ui.label(text);
                    });
            }
            ui.separator();
            small(
                ui,
                "No code runs. You decide whether to export an approved copy. Switching projects clears this session’s files and results.",
            );
        }
    }
}

impl Desk {
    fn roster(&mut self, ui: &mut Ui, p: &Value) {
        title(ui, "3   ·   Assign residents");
        if self.accounts.count() == 0 {
            small(ui, "Use Connect AI above to choose models for the team.");
            return;
        }
        let agents = rows(p, "agents");
        let jobs = if self.written {
            Kind::Written.jobs()
        } else {
            Kind::Coding.jobs()
        };
        for (index, job) in jobs.iter().take(3).enumerate() {
            ui.push_id(job, |ui| {
                let candidates = agents
                    .iter()
                    .filter(|a| (a["chief"] == true) == (index == 0));
                let ids = &mut self.team.ids;
                if !candidates.clone().any(|a| a["id"] == ids[index])
                    || ids[..index].contains(&ids[index])
                {
                    ids[index] = candidates
                        .clone()
                        .find(|a| !ids[..index].iter().any(|id| a["id"] == *id))
                        .map(|a| s(a, "id").into())
                        .unwrap_or_default();
                }
                ui.strong(*job);
                egui::ComboBox::from_id_salt("resident")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(name(p, &ids[index]))
                    .show_ui(ui, |ui| {
                        for a in candidates {
                            if !ids[..index].iter().any(|id| a["id"] == *id) {
                                ui.selectable_value(
                                    &mut ids[index],
                                    s(a, "id").into(),
                                    s(a, "name"),
                                );
                            }
                        }
                    });
                if ids[index].is_empty() {
                    ui.colored_label(palette(ui.ctx()).danger, "Add a resident in Town.");
                } else {
                    self.accounts.choose(
                        ui,
                        &mut self.drafts.entry(ids[index].clone()).or_default().model,
                    );
                }
                ui.separator();
            });
        }
    }

    fn prepare_team(&self, p: &Value) -> Result<Request> {
        let residents = self
            .team
            .ids
            .iter()
            .map(|id| self.resident(p, id))
            .collect::<Result<Vec<_>>>()?;
        if self.written {
            return Request::new(p, residents, &self.writing.goal, None)?
                .sharing(self.written_context());
        }
        let files = self
            .team
            .files
            .clone()
            .context("Preview your files before running.")?;
        Request::new(p, residents, &self.team.goal, Some(files))
    }

    pub fn workbench(&mut self, ctx: &egui::Context, p: &Value) {
        egui::SidePanel::left("coding setup")
            .resizable(false)
            .exact_width((ctx.content_rect().width() * 0.38).clamp(340., 470.))
            .frame(
                egui::Frame::new()
                    .fill(palette(ctx).surface)
                    .inner_margin(18),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.written, true, "Written team");
                    ui.selectable_value(&mut self.written, false, "Coding team");
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("setup", self.written))
                    .max_height((ui.available_height() - 50.).max(100.))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.push_id((self.edit_session, self.written), |ui| {
                            ui.add_enabled_ui(self.flight.is_none(), |ui| {
                                if self.written {
                                    self.writing_brief(ui, p);
                                } else {
                                    self.team.selection(ui);
                                }
                                self.roster(ui, p);
                            })
                        });
                    });
                ui.add_enabled_ui(self.flight.is_none(), |ui| {
                    if self.accounts.count() > 0 && primary(ui, "Review & run team") {
                        match self.prepare_team(p) {
                            Ok(request) => self.review = Some(request),
                            Err(e) if self.written => self.writing.error = Some(e.to_string()),
                            Err(e) => self.team.error = Some(e.to_string()),
                        }
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette(ctx).canvas)
                    .inner_margin(20),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    heading(
                        ui,
                        if self.written {
                            "Written team"
                        } else {
                            "Coding team"
                        },
                    );
                    if let Some(f) = &self.flight {
                        ui.spinner();
                        ui.label(if f.direct.is_some() {
                            "A resident is busy"
                        } else {
                            &f.stage
                        });
                        if danger(ui, "Stop") {
                            f.stop();
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(("review desk", self.written))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.push_id((self.edit_session, self.written), |ui| {
                            if self.written {
                                self.writing.evidence(ui);
                            } else {
                                self.team.evidence(ui);
                            }
                        });
                    });
            });
    }
}
