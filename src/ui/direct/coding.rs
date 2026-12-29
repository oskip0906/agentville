use super::*;
use crate::portable::{self, Proposal, Workspace};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Team {
    ids: [String; 3],
    view: Uuid,
    goal: String,
    paths: String,
    files: Option<Workspace>,
    pub preview: Vec<(String, String)>,
    approved: bool,
    stale: bool,
    pub rejected: bool,
    pub plan: String,
    pub summary: String,
    pub diff: String,
    pub checks: String,
    pub review: String,
    pub proposal: Option<Proposal>,
    pub error: Option<String>,
    folder: String,
    exported: Option<PathBuf>,
    export_error: Option<String>,
}

impl Team {
    pub fn clear_results(&mut self) {
        self.view = Uuid::new_v4();
        self.error = None;
        self.approved = false;
        self.stale = false;
        self.rejected = false;
        self.plan.clear();
        self.summary.clear();
        self.diff.clear();
        self.checks.clear();
        self.review.clear();
        self.proposal = None;
        self.exported = None;
        self.export_error = None;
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
        title(ui, "1   Choose source files");
        hint(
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
        title(ui, "2   Describe the change");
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
        if self.stale {
            ui.label(
                RichText::new("Export blocked · source files changed")
                    .heading()
                    .color(palette(ui.ctx()).danger),
            );
            ui.label("A source changed or is no longer available. Select the files again, preview them and run a fresh review before exporting.");
        } else if self.rejected {
            heading(ui, "Changes requested");
            ui.label(
                "Export is disabled. Read the independent review below before revising the task.",
            );
        } else if let Some(path) = &self.exported {
            heading(ui, "Copy saved");
            ui.add(
                egui::Label::new(path.display().to_string())
                    .selectable(true)
                    .wrap(),
            );
        } else if self.proposal.is_some() {
            heading(ui, "Reviewer approved");
            hint(
                ui,
                "Review the diff and checks, then scroll to approve and export a copy.",
            );
        } else if !self.diff.is_empty() {
            heading(ui, "Proposed changes");
        } else if self.preview.is_empty() {
            heading(ui, "Your files stay in place");
            ui.label("Preview a snapshot to start. The Chief plans the change, a builder proposes edits and a reviewer can block export.");
            hint(
                ui,
                "No code runs. Export creates a separate copy. Switching projects clears files and results.",
            );
            return;
        }
        if !self.diff.is_empty() {
            let changes = self
                .diff
                .lines()
                .filter(|line| line.starts_with("@@ "))
                .count();
            let label = if self.stale {
                "Previous diff"
            } else {
                "Changed files"
            };
            title(ui, &format!("{label}  ·  {changes}"));
            sheet(palette(ui.ctx())).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("diff")
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(diff_text(&self.diff, palette(ui.ctx())))
                                .extend()
                                .selectable(true),
                        );
                    });
            });
        }
        for (label, text) in [
            ("Local checks", &self.checks),
            ("Independent review", &self.review),
        ] {
            if !text.is_empty() {
                title(ui, label);
                ui.label(text);
            }
        }
        if self.proposal.is_some() && self.exported.is_none() {
            ui.separator();
            title(ui, "Export a copy");
            ui.label("Choose a parent folder for a new copy of the selected files. Originals stay in place.");
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.folder)
                        .desired_width(f32::INFINITY)
                        .margin(8.),
                )
                .changed()
            {
                self.export_error = None;
            }
            checkbox(
                ui,
                &mut self.approved,
                "I approve these changes for export.",
            );
            let export = ui
                .add_enabled_ui(self.approved, |ui| primary(ui, "Export to new folder"))
                .inner;
            if export {
                self.export();
            }
            if let Some(error) = &self.export_error {
                let message = ui.colored_label(palette(ui.ctx()).danger, error);
                if export {
                    message.scroll_to_me(None);
                }
            }
        }
        if !self.summary.is_empty() {
            ui.separator();
            evidence(ui, "Reviewed task", &self.summary);
            evidence(ui, "Chief’s plan", &self.plan);
        }
        if !self.preview.is_empty() {
            let source = if self.stale {
                "Previous snapshot"
            } else {
                "Files to share"
            };
            let label = format!("{source}  ·  {}", self.preview.len());
            if self.summary.is_empty() {
                heading(ui, &label);
                file_preview(ui, &self.preview);
            } else {
                egui::CollapsingHeader::new(label).show(ui, |ui| file_preview(ui, &self.preview));
            }
        }
    }

    fn export(&mut self) {
        if self.approved
            && self.exported.is_none()
            && let Some(proposal) = &self.proposal
        {
            self.export_error = None;
            match proposal.export(Path::new(&self.folder)) {
                Ok(path) => self.exported = Some(path),
                // This immutable proposal passed checks before approval. Recheck
                // the source snapshot separately from the destination on failure.
                Err(_) if proposal.check().is_err() => {
                    self.stale = true;
                    self.approved = false;
                    self.proposal = None;
                    self.files = None;
                    self.view = Uuid::new_v4();
                }
                Err(e) => self.export_error = Some(e.to_string()),
            }
        }
    }
}

fn diff_text(diff: &str, c: Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for line in diff.split_inclusive('\n') {
        let background = match line.as_bytes().first() {
            Some(b'+') => c.success.gamma_multiply(0.14),
            Some(b'-') => c.danger.gamma_multiply(0.12),
            _ => Color32::TRANSPARENT,
        };
        job.append(
            line,
            0.,
            egui::TextFormat {
                font_id: egui::FontId::monospace(14.),
                color: c.ink,
                background,
                ..Default::default()
            },
        );
    }
    job
}

pub(super) fn file_preview(ui: &mut Ui, preview: &[(String, String)]) {
    for (name, content) in preview {
        ui.strong(name);
        egui::ScrollArea::horizontal().id_salt(name).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(content).monospace()).extend());
        });
    }
}

impl Desk {
    fn roster(&mut self, ui: &mut Ui, p: &Value) {
        if self.accounts.count() == 0 {
            hint(
                ui,
                "Connect AI above to assign residents and choose models.",
            );
            return;
        }
        title(ui, "3   Assign residents");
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
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(80., ui.spacing().interact_size.y),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(80.);
                            ui.label(RichText::new(*job).heading().size(15.));
                        },
                    );
                    let available = candidates
                        .filter(|a| !ids[..index].iter().any(|id| a["id"] == *id))
                        .map(|a| (s(a, "id"), s(a, "name")));
                    if let (_, Some(id)) = choice(
                        ui,
                        "resident",
                        ids[index].as_str(),
                        name(p, &ids[index]),
                        available,
                    ) {
                        ids[index] = id.to_owned();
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
                if index < 2 {
                    ui.separator();
                }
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
        let compact = ctx.content_rect().width() < 1031.;
        egui::SidePanel::left("coding setup")
            .resizable(false)
            .exact_width((ctx.content_rect().width() * 0.36).clamp(332., 448.))
            .frame(
                egui::Frame::new()
                    .fill(palette(ctx).surface)
                    .inner_margin(16),
            )
            .show(ctx, |ui| {
                let mut coding = !self.written;
                mode_switch(ui, &mut coding, "Written team", "Coding team");
                self.written = !coding;
                let show_actions = self.flight.is_some() || self.accounts.count() > 0;
                let footer = if show_actions { 68. } else { 0. };
                egui::ScrollArea::vertical()
                    .id_salt(("setup", self.written))
                    .auto_shrink([false, false])
                    .max_height((ui.available_height() - footer).max(100.))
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
                                if self.written {
                                    self.clear_history(ui);
                                }
                            })
                        });
                    });
                if !show_actions {
                    return;
                }
                ui.separator();
                if let Some(f) = &self.flight {
                    ui.horizontal(|ui| {
                        if !f.stopping() && danger(ui, "Stop AI") {
                            f.stop();
                        }
                        ui.add(egui::Spinner::new().size(14.));
                        let stage = if f.stopping() {
                            "Stopping…"
                        } else if f.direct.is_some() {
                            "Direct task running"
                        } else {
                            &f.stage
                        };
                        ui.add(egui::Label::new(stage).wrap());
                    });
                } else if !self.written && self.team.stale {
                    hint(ui, "Preview the files again to start a new review.");
                } else if primary(ui, "Review & run team") {
                    match self.prepare_team(p) {
                        Ok(request) => self.open_review(ui, request),
                        Err(e) if self.written => self.writing.error = Some(e.to_string()),
                        Err(e) => self.team.error = Some(e.to_string()),
                    }
                }
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette(ctx).canvas)
                    .inner_margin(if compact { 20 } else { 28 }),
            )
            .show(ctx, |ui| {
                // New runs open at the top even after scrolling an earlier answer or diff.
                let (view, complete) = if self.written {
                    (self.writing.view, !self.writing.answer.is_empty())
                } else {
                    (self.team.view, self.team.exported.is_some())
                };
                let kind = if self.written {
                    Kind::Written
                } else {
                    Kind::Coding
                };
                let active = self
                    .flight
                    .as_ref()
                    .filter(|f| !f.abandoned && f.kind == kind);
                if let Some(f) = active {
                    let stage = if f.stopping() {
                        "Stopping…"
                    } else {
                        &f.stage
                    };
                    heading(ui, &format!("{} · {stage}", name(p, &f.roster[f.index])));
                    ui.separator();
                }
                let running = active.is_some();
                reading_scroll(ui)
                    .id_salt((
                        "review desk",
                        self.edit_session,
                        self.written,
                        view,
                        complete,
                    ))
                    .show(ui, |ui| {
                        ui.set_width(if self.written {
                            ui.available_width().min(680.)
                        } else {
                            ui.available_width()
                        });
                        ui.push_id((self.edit_session, self.written, view), |ui| {
                            if self.written {
                                self.writing.evidence(ui, running);
                            } else {
                                self.team.evidence(ui);
                            }
                        });
                        if !self.modal() && !egui::Popup::is_any_open(ctx) {
                            page_scroll(ui, false);
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_setup_shows_one_inline_hint_instead_of_an_empty_roster() {
        let ctx = egui::Context::default();
        theme(&ctx);
        let mut desk = Desk::default();
        let project = json!({"agents": [{"id":"ada", "name":"Ada", "chief":true}]});
        for written in [false, true] {
            desk.written = written;
            let labels = super::super::tests::frame(&ctx, egui::vec2(900., 590.), None, |ctx| {
                egui::TopBottomPanel::top("navigation")
                    .exact_height(48.)
                    .show(ctx, |_| {});
                desk.workbench(ctx, &project);
            });
            assert!(labels.contains_key("Connect AI above to assign residents and choose models."));
            for absent in [
                "Connect AI",
                "Chief",
                "3   Assign residents",
                "Review & run team",
            ] {
                assert!(!labels.contains_key(absent));
            }
        }
    }

    #[test]
    fn stale_export_revokes_consent_and_requires_a_fresh_preview_and_review() -> Result<()> {
        use super::super::tests::frame;
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        let root = dir.path().canonicalize()?;
        #[cfg(windows)]
        let root = dir.path().to_owned();
        let path = root.join("notes.txt");
        let mut desk = Desk::default();
        let team = &mut desk.team;
        team.paths = path.display().to_string();
        std::fs::write(&path, "original")?;
        team.select()?;
        let proposal = team
            .files
            .as_ref()
            .unwrap()
            .propose(r#"{"files":[{"path":"notes.txt","content":"new"}]}"#)?;
        team.diff = proposal.diff();
        team.proposal = Some(proposal);
        team.approved = true;
        team.summary = "Previous task".into();
        let view = team.view;
        std::fs::write(&path, "changed")?;
        team.export();
        assert!(team.stale && !team.approved && team.proposal.is_none() && team.files.is_none());
        assert_ne!(team.view, view);
        for size in [egui::vec2(900., 590.), egui::vec2(1440., 920.)] {
            let ctx = egui::Context::default();
            theme(&ctx);
            let labels = frame(&ctx, size, None, |ctx| desk.workbench(ctx, &Value::Null));
            assert!(labels.contains_key("Export blocked · source files changed"));
            assert!(labels.contains_key("Previous diff  ·  1"));
            assert!(
                !labels.contains_key("Reviewer approved")
                    && !labels.contains_key("Export to new folder")
            );
        }
        desk.team.select()?;
        assert!(!desk.team.stale && !desk.team.approved && desk.team.proposal.is_none());
        assert_eq!(desk.team.preview[0].1, "changed");
        Ok(())
    }

    #[test]
    fn compact_review_pages_through_the_last_file_without_sending() -> Result<()> {
        use super::super::tests::frame;
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        let root = dir.path().canonicalize()?;
        #[cfg(windows)]
        let root = dir.path().to_owned();
        let mut desk = Desk::default();
        let paths = [root.join("a.txt"), root.join("z.txt")];
        std::fs::write(&paths[0], "first file\n".repeat(25))?;
        std::fs::write(&paths[1], "last file contents")?;
        desk.team.paths = format!("{}\n{}", paths[0].display(), paths[1].display());
        desk.team.select()?;
        desk.review = Some(Request {
            goal: "Review both files".into(),
            context: String::new(),
            files: desk.team.files.clone(),
            residents: ["Ada", "Kit", "Rue"]
                .into_iter()
                .map(|name| Resident {
                    id: name.into(),
                    name: name.into(),
                    instructions: "Review.".into(),
                    model: Model {
                        provider: crate::standalone::CHATGPT.into(),
                        model: "fixture".into(),
                    },
                })
                .collect(),
        });
        let ctx = egui::Context::default();
        theme(&ctx);
        let mut render = |key| {
            frame(&ctx, egui::vec2(900., 590.), key, |ctx| {
                desk.dialog(ctx, &Value::Null)
            })
        };
        render(None);
        let labels = render(None);
        assert!(labels.contains_key("3 roles · 2 files · Scroll to review (Page Down)"));
        assert!(!labels.contains_key("last file contents"));
        assert!(labels.contains_key("Cancel") && labels.contains_key("Send & run team"));
        render(Some(egui::Key::PageDown));
        assert!(!render(None).contains_key("Task and selected context"));
        render(Some(egui::Key::End));
        let labels = render(None);
        assert!(labels.contains_key("last file contents"));
        assert!(labels.contains_key("3 roles · 2 files · End of review (Page Up)"));
        render(Some(egui::Key::Escape));
        assert!(desk.review.is_none() && desk.flight.is_none());
        Ok(())
    }

    #[test]
    fn failed_export_stays_by_the_control_and_keeps_originals() -> Result<()> {
        let dir = tempfile::tempdir()?;
        #[cfg(unix)]
        let root = dir.path().canonicalize()?;
        #[cfg(windows)]
        let root = dir.path().to_owned();
        let path = root.join("note.txt");
        std::fs::write(&path, "before")?;
        let proposal = portable::load(std::slice::from_ref(&path))?
            .propose(r#"{"files":[{"path":"note.txt","content":"after"}]}"#)?;
        let mut team = Team {
            diff: proposal.diff(),
            proposal: Some(proposal),
            folder: path.display().to_string(),
            ..Team::default()
        };
        team.export();
        assert!(team.exported.is_none() && team.export_error.is_none());
        team.approved = true;
        team.export();
        assert!(team.exported.is_none() && team.error.is_none());
        let message = team
            .export_error
            .clone()
            .expect("file is not a parent folder");
        let ctx = egui::Context::default();
        theme(&ctx);
        let labels = super::super::tests::frame(&ctx, egui::vec2(900., 590.), None, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| team.evidence(ui));
        });
        let gap = labels[&message].top() - labels["Export to new folder"].bottom();
        assert!((0.0..36.0).contains(&gap));
        assert_eq!(std::fs::read_to_string(&path)?, "before");
        assert!(team.approved && !team.stale && team.proposal.is_some());
        team.folder = root.display().to_string();
        team.export();
        assert!(team.export_error.is_none());
        assert_eq!(
            std::fs::read_to_string(team.exported.as_ref().unwrap().join("note.txt"))?,
            "after"
        );
        team.clear_results();
        assert!(team.export_error.is_none() && !team.approved);
        Ok(())
    }
}
