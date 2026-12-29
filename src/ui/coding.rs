//! Coding is an opt-in variant of the signed-in Codex workflow. The UI only
//! edits the request and displays evidence. Git and check execution stay in the engine.
use super::{inspector::field, *};

mod repository;
pub(super) use repository::FolderPicker;

pub(super) const SUPPORTED: bool = cfg!(all(
    target_os = "linux",
    target_env = "gnu",
    target_pointer_width = "64",
    any(target_arch = "x86_64", target_arch = "aarch64")
));
const LINUX_ONLY: &str = "The two-program Python team requires GNU/Linux with bubblewrap. Choose Repository team to check Python with Docker.";
const PRIVACY: &str = "Codex receives the selected source files, checks and outputs. AgentVille stores work locally. Keep secrets out of all files and inputs.";

pub(super) fn selected(b: &Value) -> bool {
    b["coding"].is_object()
}

pub(super) fn repository(b: &Value) -> bool {
    b["coding"]["kind"] == "repository"
}

pub(super) fn request(c: &Value) -> Value {
    if c["kind"] == "repository" {
        let mut draft = json!({"kind":"repository", "root":c["root"], "checks":c["checks"], "locks":c["locks"], "deps":c["deps"]});
        if c["runner"] == "docker" {
            draft["runner"] = json!("docker");
            draft["image"] = c["image"].clone();
        } else if c["exclude"].is_array() {
            draft["exclude"] = c["exclude"].clone();
        }
        draft
    } else if c.is_object() {
        // Saving a revision always asks the engine to resolve HEAD again.
        json!({"root":c["root"], "files":c["files"], "checks":c["checks"]})
    } else {
        Value::Null
    }
}

pub(super) fn requirements(ui: &mut Ui, repository: bool) {
    if !SUPPORTED && !repository {
        ui.colored_label(palette(ui.ctx()).danger, LINUX_ONLY);
        return;
    }
    small(
        ui,
        "Uses Codex with ChatGPT sign-in. Allow 30 turns for one replan.",
    );
    if repository {
        small(
            ui,
            "Use a local Git checkout. Save to verify HEAD, check isolation and review protected files.",
        );
        return;
    }
    ui.collapsing("Linux & Git requirements", |ui| {
        small(ui, "64-bit GNU/Linux (x86_64 or aarch64), Debian layout, Git on PATH, /usr/bin/python3 and /usr/bin/bwrap. Requires user and cgroup namespaces, seccomp, close_range with CLOEXEC, and bubblewrap with --disable-userns and --assert-userns-disabled.");
        small(ui, "Use a plain local repository without linked worktrees, config includes, filters or alternate object stores. Avoid secret or test filenames. Only standard CPython is available, with some extensions omitted.");
    });
}

pub(super) fn editor(ui: &mut Ui, c: &mut Value, picker: &mut Option<FolderPicker>) {
    if c["kind"] == "repository" {
        return repository::editor(ui, c, picker);
    }
    title(ui, "Python coding team");
    small(
        ui,
        "Choose two standalone programs tracked at HEAD in the repository root, up to 2,048 bytes each.",
    );
    field(ui, c, "root", "Local Git repository · absolute path", 1);
    let mut files = json!({"first":c["files"][0], "second":c["files"][1]});
    field(ui, &mut files, "first", "First file · e.g. double.py", 1);
    field(ui, &mut files, "second", "Second file · e.g. triple.py", 1);
    c["files"] = json!([files["first"], files["second"]]);
    field(ui, c, "checks", "Checks · one per line, up to 8", 3);
    ui.monospace("python3 double.py 5 => 10\npython3 triple.py -4 => -12");
    small(
        ui,
        "Check each file at least once. Put one space on each side of =>. Match one exact line of output. A final newline is allowed. No shell.",
    );
    ui.colored_label(palette(ui.ctx()).danger, PRIVACY);
}

pub(super) fn validate(f: &Value, teammates: usize) -> Result<(), String> {
    if !SUPPORTED && !repository(f) {
        return Err(LINUX_ONLY.into());
    }
    if f["mode"] != "chatgpt" {
        return Err("Choose Coding team with ChatGPT sign-in.".into());
    }
    if repository(f) {
        if !(3..=4).contains(&teammates) {
            return Err(
                "Choose one independent reviewer and two or three owners alongside the Chief."
                    .into(),
            );
        }
    } else if teammates != 3 {
        return Err("Choose exactly three local teammates alongside the Chief.".into());
    }
    let c = &f["coding"];
    if !std::path::Path::new(s(c, "root")).is_absolute() {
        return Err("Enter the absolute path to your local Git repository.".into());
    }
    if repository(f) {
        return repository::validate(c);
    }
    let files = rows(c, "files");
    if files.len() != 2
        || files[0] == files[1]
        || files.iter().any(|v| {
            let name = v
                .as_str()
                .and_then(|n| n.strip_suffix(".py"))
                .unwrap_or_default();
            !(1..=48).contains(&name.len())
                || name.as_bytes()[0].is_ascii_digit()
                || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return Err("Use two distinct .py filenames. Before .py use 1–48 letters, digits or underscores and start with a letter or underscore.".into());
    }
    let checks = s(c, "checks");
    if checks.lines().count() > 8 {
        return Err("Use at most 8 checks.".into());
    }
    let mut covered = [false; 2];
    for line in checks.lines() {
        let Some((command, _)) = line.split_once(" => ") else {
            return Err("Separate each command and expected output with ‘ => ’.".into());
        };
        let mut args = command.split_whitespace();
        let Some(i) = args
            .next()
            .filter(|&arg| arg == "python3")
            .and_then(|_| args.next())
            .and_then(|file| files.iter().position(|f| f == file))
        else {
            return Err("Start each check with python3 and a selected filename.".into());
        };
        covered[i] = true;
    }
    if !covered.iter().all(|v| *v) {
        return Err("Add at least one check for each file.".into());
    }
    Ok(())
}

fn scope(c: &Value) -> String {
    if c["kind"] == "repository" {
        return repository::scope(c);
    }
    format!(
        "{}\nBase · {}\n{} and {}\n\n{}",
        s(c, "root"),
        s(c, "base"),
        c["files"][0].as_str().unwrap_or_default(),
        c["files"][1].as_str().unwrap_or_default(),
        s(c, "checks")
    )
}

pub(super) fn consent(b: &Value) -> String {
    if !selected(b) {
        return String::new();
    }
    if repository(b) {
        let isolation = if b["coding"]["runner"] == "docker" {
            "Checks run offline in the selected local Docker image. Code can read the image and expose its contents in output. Only use a trusted image without secrets."
        } else {
            "Checks run proposed code locally in an offline bubblewrap sandbox. Mounted dependencies can be read and executed. Their contents could appear in output. Keep secrets out."
        };
        return format!(
            "\n\n{} {isolation} Review the diff separately before creating a local branch. Your checkout stays unchanged. Nothing is pushed or merged.\n\n{}",
            repository::PRIVACY,
            scope(&b["coding"])
        );
    }
    format!(
        "\n\n{PRIVACY} Proposed Python code runs locally in bubblewrap. Review the diff before creating a local branch. Your checkout stays unchanged. Nothing is pushed or merged.\n\n{}",
        scope(&b["coding"])
    )
}

pub(super) fn saved(ui: &mut Ui, b: &Value) {
    if selected(b) {
        ui.collapsing("Repository, files & checks", |ui| {
            ui.monospace(scope(&b["coding"]));
        });
    }
}

fn check_results(ui: &mut Ui, results: &[Value]) {
    for (index, r) in results.iter().enumerate() {
        let (label, color) = if r["passed"] == true {
            ("Pass", palette(ui.ctx()).success)
        } else {
            ("Fail", palette(ui.ctx()).danger)
        };
        if r["exit"].is_number() {
            ui.colored_label(
                color,
                format!("{label} · exit {} · {}", r["exit"], s(r, "command")),
            );
            let output = s(r, "actual");
            if output.len() > 512 || output.lines().count() > 8 {
                ui.push_id(index, |ui| {
                    ui.collapsing("Check output", |ui| ui.monospace(output));
                });
            } else if !output.is_empty() {
                ui.monospace(output);
            }
            continue;
        }
        ui.colored_label(color, format!("{label} · {}", s(r, "command")));
        ui.monospace(format!(
            "Expected · {}  Actual · {}",
            r["expected"], r["actual"]
        ));
    }
}

fn diff_view(ui: &mut Ui, diff: &str) {
    let colors = palette(ui.ctx());
    let mut patch = egui::text::LayoutJob::default();
    for line in diff.split_inclusive('\n') {
        let color = match line.as_bytes().first() {
            Some(b'+') => colors.accent,
            Some(b'-') => colors.danger,
            Some(b'@') => colors.muted,
            _ => colors.ink,
        };
        patch.append(
            line,
            0.,
            egui::TextFormat::simple(egui::FontId::monospace(14.), color),
        );
    }
    egui::ScrollArea::horizontal()
        .id_salt("proposal-diff")
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(patch)
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .selectable(true),
            );
        });
}

pub(super) fn evidence(ui: &mut Ui, run: &Value) {
    let c = &run["coding"];
    if !c.is_object() {
        return;
    }
    if !s(c, "message").is_empty() {
        ui.strong(s(c, "message"));
    }
    let results = rows(c, "results");
    if !results.is_empty() {
        let passed = results.iter().filter(|r| r["passed"] == true).count();
        title(
            ui,
            &format!(
                "Local checks · {passed}/{} passed · integrated",
                results.len()
            ),
        );
        check_results(ui, results);
    } else {
        small(
            ui,
            "No integrated check results yet. Candidate checks apply to individual proposals.",
        );
    }
    if !s(c, "diff").is_empty() {
        if let Some(warning) = repository::review_warning(run) {
            ui.label(
                RichText::new(warning)
                    .strong()
                    .color(palette(ui.ctx()).danger),
            );
        }
        ui.collapsing("Review diff", |ui| {
            diff_view(ui, s(c, "diff"));
        });
    }
    for task in rows(&run["pod"], "tasks") {
        let candidate = rows(task, "results");
        if !candidate.is_empty() {
            let owner = super::collaboration::who(run, s(task, "agent"));
            ui.push_id(s(task, "agent"), |ui| {
                ui.collapsing(format!("Candidate checks · {owner}"), |ui| {
                    check_results(ui, candidate)
                });
            });
        }
    }
    if !s(c, "branch").is_empty() {
        ui.strong("Local branch created");
        ui.monospace(s(c, "branch"));
        small(
            ui,
            "Your checkout is unchanged. Nothing was pushed or merged.",
        );
    } else if c["discarded"] == true {
        ui.strong("Proposal discarded");
    }
}

pub(super) fn action(run: &Value, kind: &str) -> Option<Value> {
    let c = &run["coding"];
    let allowed = match kind {
        "applyCoding" => {
            (SUPPORTED || repository(&run["brief"]))
                && c["canApply"] == true
                && !s(c, "diff").is_empty()
        }
        "discardCoding" => c["canDiscard"] == true,
        _ => false,
    };
    (allowed
        && run["status"] != "running"
        && c["discarded"] != true
        && s(c, "branch").is_empty()
        && !s(run, "id").is_empty()
        && !s(c, "token").is_empty())
    .then(|| json!({"type":kind, "id":run["id"], "token":c["token"]}))
}

impl App {
    pub(super) fn coding_actions(&mut self, ui: &mut Ui, run: &Value) {
        if !run["coding"].is_object() {
            return;
        }
        let c = &run["coding"];
        if !SUPPORTED && !repository(&run["brief"]) && c["canApply"] == true {
            ui.colored_label(palette(ui.ctx()).danger, LINUX_ONLY);
        }
        if let Some(command) = action(run, "applyCoding")
            && primary(ui, "Apply to new branch")
        {
            let spec = &run["brief"]["coding"];
            let target = if repository(&run["brief"]) {
                format!("{}\nBase · {}", s(spec, "root"), s(spec, "base"))
            } else {
                scope(spec)
            };
            let warning = repository::review_warning(run)
                .map(|message| format!("{message}\n\n"))
                .unwrap_or_default();
            self.confirm(command, "", "Create local branch", format!(
                "Create a local branch with this diff? Your checkout stays unchanged. Nothing will be pushed or merged.\n\n{target}\n\n{warning}{}",
                s(c,"diff")));
        }
        if let Some(command) = action(run, "discardCoding")
            && danger(ui, "Discard proposal")
        {
            self.confirm(command, "", "Confirm discard", format!(
                "Discard this proposal? You will no longer be able to apply it. Your checkout stays unchanged.\n\n{}",
                scope(&run["brief"]["coding"])));
        }
    }
}
