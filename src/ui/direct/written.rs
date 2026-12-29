use super::*;
use std::collections::VecDeque;

/// Only completed user/answer pairs can be selected. Previous context, files,
/// intermediate drafts and model metadata never silently accumulate.
#[derive(Default)]
pub(super) struct History(VecDeque<String>);

fn excerpt(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    format!("{}… [excerpt]", &text[..text.floor_char_boundary(limit)])
}

impl History {
    pub fn record(&mut self, goal: &str, answer: &str) {
        if self.0.len() == 3 {
            self.0.pop_front();
        }
        self.0.push_back(format!(
            "You\n{}\n\nAnswer\n{}",
            excerpt(goal, 1024),
            excerpt(answer, 4096)
        ));
    }

    pub fn available(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn context(&self) -> String {
        self.0.iter().cloned().collect::<Vec<_>>().join("\n\n")
    }
}

#[derive(Default)]
pub(super) struct Writing {
    pub goal: String,
    pub view: Uuid,
    pub history: History,
    pub assignment: String,
    pub draft: String,
    pub review: String,
    pub answer: String,
    pub summary: String,
    pub error: Option<String>,
    include_previous: bool,
    conversation: String,
}

impl Writing {
    pub fn begin(&mut self, summary: String) {
        self.view = Uuid::new_v4();
        self.summary = summary;
        self.error = None;
        self.assignment.clear();
        self.draft.clear();
        self.review.clear();
        self.answer.clear();
        self.include_previous = false;
        self.conversation.clear();
    }

    pub fn evidence(&self, ui: &mut Ui, running: bool) {
        if let Some(e) = &self.error {
            ui.colored_label(palette(ui.ctx()).danger, e);
        }
        if self.summary.is_empty() {
            heading(ui, "From brief to final answer");
            ui.label("Describe the outcome you want. The Chief assigns a writer, a peer reviews the draft and the Chief delivers your answer.");
            hint(ui, "Four text turns · No tools or files · Session only");
            return;
        }
        if !self.answer.is_empty() {
            answer(ui, "Chief’s final answer", &self.answer);
            ui.add_space(12.);
            ui.separator();
        }
        title(
            ui,
            if running {
                "Work in progress"
            } else {
                "How the team worked"
            },
        );
        evidence(ui, "Reviewed brief", &self.summary);
        evidence(ui, "Chief’s assignment", &self.assignment);
        evidence(ui, "Writer’s draft", &self.draft);
        evidence(ui, "Peer review", &self.review);
    }
}

impl Desk {
    pub(super) fn writing_brief(&mut self, ui: &mut Ui, p: &Value) {
        let w = &mut self.writing;
        title(ui, "1   Brief the Chief");
        ui.add(
            egui::TextEdit::multiline(&mut w.goal)
                .desired_rows(4)
                .margin(8.)
                .desired_width(f32::INFINITY)
                .hint_text("Describe the audience, outcome and constraints…"),
        );
        let options: Vec<_> = rows(p, "agents")
            .iter()
            .filter(|a| {
                self.drafts
                    .get(s(a, "id"))
                    .is_some_and(|d| d.history.available())
            })
            .collect();
        if !options.iter().any(|a| a["id"] == w.conversation) {
            w.conversation.clear();
        }
        let selected = usize::from(w.include_previous) + usize::from(!w.conversation.is_empty());
        egui::CollapsingHeader::new(
            RichText::new(format!("2   Optional context ({selected})"))
                .heading()
                .size(17.),
        )
        .id_salt("written context")
        .show(ui, |ui| {
            if options.is_empty() && !w.history.available() {
                hint(
                    ui,
                    "Complete a direct task or written brief to unlock follow-ups.",
                );
                return;
            }
            hint(ui, "Include up to three recent exchanges per conversation.");
            if w.history.available() {
                checkbox(
                    ui,
                    &mut w.include_previous,
                    "Include previous written team answers",
                );
            }
            if !options.is_empty() {
                let none = "No resident conversation";
                let label = if w.conversation.is_empty() {
                    none
                } else {
                    name(p, &w.conversation)
                };
                let sources =
                    std::iter::once(("", none.to_owned())).chain(options.into_iter().map(|a| {
                        (
                            s(a, "id"),
                            format!("Include conversation with {}", s(a, "name")),
                        )
                    }));
                if let (_, Some(id)) = choice(
                    ui,
                    "context source",
                    w.conversation.as_str(),
                    label,
                    sources,
                ) {
                    w.conversation = id.to_owned();
                }
            }
            if w.include_previous {
                evidence(ui, "Preview team answers", &w.history.context());
            }
            if let Some(d) = self.drafts.get(&w.conversation) {
                evidence(ui, "Preview resident conversation", &d.history.context());
            }
        });
    }

    pub(super) fn clear_history(&mut self, ui: &mut Ui) {
        if !self.writing.summary.is_empty() {
            ui.separator();
            if ui.button("Clear written work & history").clicked() {
                self.writing = Writing::default();
                self.edit_session = Uuid::new_v4();
                for draft in self.drafts.values_mut() {
                    draft.include_team = false;
                }
            }
        }
    }

    pub(super) fn written_context(&self) -> String {
        let w = &self.writing;
        let mut parts = vec![];
        if w.include_previous {
            parts.push(format!("Written team\n{}", w.history.context()));
        }
        if let Some(d) = self.drafts.get(&w.conversation) {
            parts.push(format!("Resident conversation\n{}", d.history.context()));
        }
        parts.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follow_ups_are_opt_in_bounded_and_project_local() {
        let mut desk = Desk::default();
        let h = &mut desk.drafts.entry("ada".into()).or_default().history;
        h.record("discarded", "oldest");
        for _ in 0..3 {
            h.record("second", &"語".repeat(9000));
        }
        desk.writing.history.record("brief", "team result");
        assert!(desk.written_context().is_empty());
        desk.writing.conversation = "ada".into();
        assert!(!desk.written_context().contains("oldest"));
        assert!(!desk.written_context().contains("team result"));
        desk.writing.include_previous = true;
        let text = desk.written_context();
        assert!(text.contains("[excerpt]") && text.contains("team result"));
        assert!(text.len() < 32 * 1024);
        desk.reset_project();
        assert!(desk.written_context().is_empty());
    }
}
