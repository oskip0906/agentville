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
        self.summary = summary;
        self.error = None;
        self.assignment.clear();
        self.draft.clear();
        self.review.clear();
        self.answer.clear();
        self.include_previous = false;
        self.conversation.clear();
    }

    pub fn evidence(&self, ui: &mut Ui) {
        if let Some(e) = &self.error {
            ui.colored_label(palette(ui.ctx()).danger, e);
        }
        if self.summary.is_empty() {
            title(ui, "From brief to final answer");
            ui.label("The Chief assigns the work to a writer. A peer reviews their draft before the Chief prepares the final answer.");
            small(
                ui,
                "Four text turns. No source files or tools. Keep the app open to retain this work.",
            );
        }
        for (label, text) in [
            ("Chief’s final answer", &self.answer),
            ("Reviewed brief", &self.summary),
            ("Chief’s assignment", &self.assignment),
            ("Writer’s draft", &self.draft),
            ("Peer review", &self.review),
        ] {
            if !text.is_empty() {
                egui::Frame::new()
                    .fill(palette(ui.ctx()).surface)
                    .corner_radius(9)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        title(ui, label);
                        ui.label(text);
                    });
            }
        }
    }
}

impl Desk {
    pub(super) fn writing_brief(&mut self, ui: &mut Ui, p: &Value) {
        let w = &mut self.writing;
        title(ui, "1   ·   Brief the Chief");
        ui.add(
            egui::TextEdit::multiline(&mut w.goal)
                .desired_rows(4)
                .margin(8.)
                .desired_width(f32::INFINITY)
                .hint_text("Describe the audience, outcome and constraints…"),
        );
        title(ui, "2   ·   Choose context");
        small(
            ui,
            "Optional · up to three recent exchanges per conversation. Preview exact excerpts before sending.",
        );
        if w.history.available() {
            ui.checkbox(
                &mut w.include_previous,
                "Include previous written team answers",
            );
        }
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
        if options.is_empty() && !w.history.available() {
            small(
                ui,
                "Complete a direct task or written brief to unlock follow-ups.",
            );
        }
        if !options.is_empty() {
            let none = "No resident conversation";
            egui::ComboBox::from_id_salt("context source")
                .width(ui.available_width())
                .truncate()
                .selected_text(if w.conversation.is_empty() {
                    none
                } else {
                    name(p, &w.conversation)
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut w.conversation, String::new(), none);
                    for a in options {
                        ui.selectable_value(
                            &mut w.conversation,
                            s(a, "id").into(),
                            format!("Include conversation with {}", s(a, "name")),
                        );
                    }
                });
        }
        if !w.summary.is_empty() && ui.button("Clear written work & history").clicked() {
            self.writing = Writing::default();
            self.edit_session = Uuid::new_v4();
            for draft in self.drafts.values_mut() {
                draft.include_team = false;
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
