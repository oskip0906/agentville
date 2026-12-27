use super::*;

fn example() -> Value {
    let mut p = project("chatgpt");
    let mut reviewer = p["agents"][1].clone();
    reviewer["id"] = json!("Dee");
    reviewer["name"] = json!("Dee");
    p["agents"].as_array_mut().unwrap().push(reviewer);
    p["brief"]["team"] = p["agents"].clone();
    p["brief"]["members"] = json!(["Ari", "Bee", "Cal", "Dee"]);
    p["brief"]["coding"] = json!({
        "root":"/tmp/fixture","base":"a".repeat(40),"files":["double.py","triple.py"],
        "checks":"python3 double.py 5 => 10\npython3 triple.py -4 => -12"
    });
    p
}

#[test]
fn coding_only_allows_the_signed_in_route_with_two_files_and_four_residents() {
    let p = example();
    let b = &p["brief"];
    let mut request = b.clone();
    request["coding"] = crate::ui::coding::request(&b["coding"]);
    assert!(request["coding"].get("base").is_none());
    if !crate::ui::coding::SUPPORTED {
        assert!(validate(&p, &request).unwrap_err().contains("Linux"));
        assert!(start_command(&p, false, "30").is_err());
        return;
    }
    validate(&p, &request).unwrap();
    for (path, invalid) in [
        ("/mode", json!("codex")),
        ("/members", json!(["Ari", "Bee", "Cal"])),
        ("/coding/root", json!("relative")),
        ("/coding/files/1", json!("double.py")),
        ("/coding/files/1", json!("src/other.py")),
        ("/coding/checks", json!("python3 double.py 1 => 2")),
        (
            "/coding/checks",
            json!("python3 double.py 5=>10\npython3 triple.py -4 => -12"),
        ),
        (
            "/coding/checks",
            json!(format!("{}\n", s(&request["coding"], "checks")).repeat(5)),
        ),
    ] {
        let mut changed = request.clone();
        *changed.pointer_mut(path).unwrap() = invalid;
        assert!(validate(&p, &changed).is_err(), "{path}");
    }
}

#[test]
fn consent_covers_the_saved_source_scope_and_invalidates_on_base_change() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = example();
    let (mut app, commands) = app_for_render(&p);
    app.selected = "workflow".into();
    assert_eq!(app.limit_form(&p)["turnLimit"], "30");
    assert!(limit_warning(&p["brief"], 20).contains("replan"));
    let command = start_command(&p, false, "30").unwrap();
    assert_eq!(command["confirmProvider"], "chatgpt");
    app.start_saved(&p, command.clone());
    let dialog = app.confirmation.as_ref().unwrap();
    for phrase in [
        "Turn limit · 30",
        "source files",
        "outputs",
        "locally",
        "secrets",
        "bubblewrap",
        "/tmp/fixture",
        "python3 triple.py -4 => -12",
        "double.py",
        s(&p["brief"]["coding"], "base"),
    ] {
        assert!(dialog.body.contains(phrase), "{phrase}");
    }
    assert!(app.review_current(&command));
    p["brief"]["coding"]["base"] = json!("b".repeat(40));
    app.state = Arc::new(json!({"project":p}));
    assert!(!app.review_current(&command));
    assert!(commands.try_recv().is_err());
}

fn proposal() -> Value {
    let mut p = example();
    p["workflow"] = json!({
        "id":"fixture-run", "brief":p["brief"],"status":"succeeded", "dispatched":14,"turnLimit":30,
        "coding":{"token":"revision-token","canApply":true,"canDiscard":true,"diff":"-print(0)\n+print(2*x)",
            "results":[{"command":"python3 double.py 5","expected":"10","actual":"10","passed":true},
                       {"command":"python3 triple.py -4","expected":"-12","actual":"-12","passed":true}]}
    });
    p
}

#[test]
fn evidence_and_stop_are_available_in_both_views_and_stale_proposals_cannot_dispatch() {
    let mut p = proposal();
    for operations in [true, false] {
        let (mut app, commands) = app_for_render(&p);
        let text = render(&mut app, "workflow", operations);
        for label in [
            "Local checks · 2/2 passed",
            "Pass · python3 double.py 5",
            "Expected · \"10\"",
            "Actual · \"-12\"",
            "Review diff",
            "Discard proposal",
        ] {
            assert!(text.contains(label), "{label} in {text}");
        }
        let discard = json!({"type":"discardCoding","id":"fixture-run","token":"revision-token"});
        assert!(app.review_current(&discard));
        let mut replaced = p.clone();
        replaced["workflow"]["coding"]["token"] = json!("new");
        app.state = Arc::new(json!({"project":replaced}));
        assert!(!app.review_current(&discard));
        assert!(commands.try_recv().is_err());
    }
    p["workflow"]["status"] = json!("running");
    for operations in [true, false] {
        let (mut app, commands) = app_for_render(&p);
        app.operations = operations;
        app.selected = "workflow".into();
        controls(&mut app, egui::vec2(900., 590.))("Stop workflow", None);
        let Message::Command(cmd) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(cmd["type"], "stopWorkflow");
        assert_eq!(cmd["run"], "fixture-run");
    }
}

#[test]
fn applying_and_discarding_require_confirmation_bound_to_the_proposal() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    for (operations, size) in [
        (true, egui::vec2(900., 590.)),
        (false, egui::vec2(1500., 1100.)),
    ] {
        for (button, confirmation, kind) in [
            ("Apply to new branch", "Create local branch", "applyCoding"),
            ("Discard proposal", "Confirm discard", "discardCoding"),
        ] {
            let (mut app, commands) = app_for_render(&proposal());
            app.operations = operations;
            app.selected = "workflow".into();
            let mut click = controls(&mut app, size);
            click(button, None);
            click("Cancel", None);
            click(button, None);
            assert!(commands.try_recv().is_err());
            click(confirmation, None);
            let Message::Command(cmd) = commands.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(cmd["type"], kind);
            assert_eq!(cmd["id"], "fixture-run");
            assert_eq!(cmd["token"], "revision-token");
            assert!(commands.try_recv().is_err());
        }
    }
}

#[test]
fn selecting_coding_saves_a_signed_in_request_and_switching_away_clears_files() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = example();
    let spec = crate::ui::coding::request(&p["brief"]["coding"]);
    p["brief"] = Value::Null;
    p["workflow"] = Value::Null;
    for regular in [false, true] {
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        let key = app.key("brief");
        let size = egui::vec2(1440., 1800.);
        {
            let mut click = controls(&mut app, size);
            click("Supervised work", None);
            click("Coding team · Python (Linux)", None);
        }
        let draft = app.drafts.edits.get_mut(&key).unwrap();
        assert_eq!(draft["mode"], "chatgpt");
        assert_eq!(draft["coding"]["files"], json!(["", ""]));
        draft["objective"] = json!("Fix both programs");
        draft["context"] = json!("Signed integers");
        draft["criteria"] = json!("Exact results");
        draft["coding"] = spec.clone();
        let mut click = controls(&mut app, size);
        if regular {
            click("Coding team · Python (Linux)", None);
            click("Codex · ChatGPT sign-in", None);
        } else {
            click("/tmp/fixture", Some("/tmp/example"));
        }
        click("Save brief and team", None);
        let Message::Command(cmd) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(cmd["type"], "saveBrief");
        assert_eq!(cmd["mode"], "chatgpt");
        if regular {
            assert!(cmd["coding"].is_null());
        } else {
            assert_eq!(cmd["coding"]["root"], "/tmp/example");
            assert_eq!(cmd["coding"]["files"], spec["files"]);
            assert_eq!(cmd["coding"]["checks"], spec["checks"]);
            assert!(cmd["coding"].get("base").is_none());
        }
        assert!(commands.try_recv().is_err());
    }
}

fn repository() -> Value {
    let mut p = example();
    p["brief"]["coding"] = json!({
        "kind":"repository", "root":"/tmp/fixture", "base":"a".repeat(40), "fileCount":12, "opaqueCount":3,
        "checks":"cargo test --locked --offline\npython3 tests/check.py",
        "locks":"docs/\n!tests/math.rs", "locked":["docs/readme.md","Cargo.toml"],
        "deps":"/opt/sdk => @tools\n/home/me/.cargo => @cargo\n/opt/env => .venv"
    });
    p
}

#[test]
fn repository_brief_validates_the_team_and_multiline_fields() {
    let mut p = repository();
    let b = &p["brief"];
    let spec = crate::ui::coding::request(&b["coding"]);
    assert_eq!(
        spec,
        json!({
            "kind":"repository", "root":"/tmp/fixture", "checks":b["coding"]["checks"],
            "locks":b["coding"]["locks"], "deps":b["coding"]["deps"]
        })
    );
    if !crate::ui::coding::SUPPORTED {
        assert!(validate(&p, b).is_err());
        return;
    }
    validate(&p, b).unwrap();
    for (path, invalid) in [
        ("/mode", json!("codex")),
        ("/members", json!(["Ari", "Bee", "Cal"])),
        ("/coding/root", json!("relative")),
        ("/coding/checks", json!(" ")),
        ("/coding/checks", json!("cargo test | less")),
        ("/coding/checks", json!("cargo test\n".repeat(9))),
        ("/coding/locks", json!("!tests/")),
        ("/coding/locks", json!("../parent")),
        ("/coding/locks", json!(".git/config")),
        ("/coding/deps", json!("node_modules => node_modules")),
        ("/coding/deps", json!("/opt/env => /tmp/env")),
        ("/coding/deps", json!("/opt/env => ../env")),
    ] {
        let mut changed = b.clone();
        *changed.pointer_mut(path).unwrap() = invalid;
        assert!(validate(&p, &changed).is_err(), "{path}");
    }
    for key in ["base", "fileCount", "locked"] {
        let mut incomplete = p.clone();
        incomplete["brief"]["coding"][key] = Value::Null;
        assert!(
            start_command(&incomplete, false, "30")
                .unwrap_err()
                .contains("scope")
        );
    }
    p["brief"]["coding"]["deps"] = json!("");
    p["brief"]["coding"]["locks"] = json!("");
    for id in ["Eli", "Fay"] {
        let mut agent = p["agents"][1].clone();
        agent["name"] = json!(id);
        agent["id"] = json!(id);
        p["agents"].as_array_mut().unwrap().push(agent);
        p["brief"]["members"]
            .as_array_mut()
            .unwrap()
            .push(json!(id));
        p["brief"]["team"] = p["agents"].clone();
        assert_eq!(start_command(&p, false, "30").is_ok(), id == "Eli");
    }
}

#[test]
fn repository_picker_round_trips_only_editable_fields_and_resets_python() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = repository();
    let spec = crate::ui::coding::request(&p["brief"]["coding"]);
    p["brief"] = Value::Null;
    p["workflow"] = Value::Null;
    for operations in [true, false] {
        let (mut app, commands) = app_for_render(&p);
        app.operations = operations;
        app.selected = "workflow".into();
        let key = app.key("brief");
        {
            let mut click = controls(&mut app, egui::vec2(900., 590.));
            click("Supervised work", None);
            click("Coding team · Python (Linux)", None);
            click("Coding team · Python (Linux)", None);
            click("Repository team", None);
        }
        let draft = app.drafts.edits.get_mut(&key).unwrap();
        assert_eq!(draft["mode"], "chatgpt");
        assert_eq!(
            draft["coding"],
            json!({"kind":"repository","root":"","checks":"","locks":"","deps":""})
        );
        draft["objective"] = json!("Fix math");
        draft["context"] = json!("Nested project");
        draft["criteria"] = json!("Tests pass");
        draft["coding"] = spec.clone();
        let mut click = controls(&mut app, egui::vec2(1440., 2100.));
        click("Save brief and team", None);
        let Message::Command(cmd) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(cmd["type"], "saveBrief");
        assert_eq!(cmd["mode"], "chatgpt");
        assert_eq!(cmd["coding"], spec);
        click("Repository team", None);
        click("Coding team · Python (Linux)", None);
        drop(click);
        assert_eq!(
            app.drafts.edits[&key]["coding"],
            json!({"root":"","files":["",""],"checks":""})
        );
    }
}

#[test]
fn repository_consent_binds_scope_and_requires_fresh_dependency_trust_in_both_views() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let p = repository();
    for operations in [true, false] {
        let (mut app, commands) = app_for_render(&p);
        app.operations = operations;
        app.selected = "workflow".into();
        let cmd = start_command(&p, false, "30").unwrap();
        assert_eq!(app.limit_form(&p)["turnLimit"], "30");
        app.start_saved(&p, cmd.clone());
        let dialog = app.confirmation.as_ref().unwrap();
        for phrase in [
            "Repository team",
            "Turn limit · 30",
            "All 12 tracked files",
            "Text · 9    Opaque · 3",
            "check output is withheld",
            "Locked files · 2",
            "docs/readme.md",
            "Cargo.toml",
            "!tests/math.rs",
            "cargo test --locked --offline",
            "python3 tests/check.py",
            "/opt/sdk => @tools",
            "offline",
            "secrets",
            s(&p["brief"]["coding"], "base"),
        ] {
            assert!(dialog.body.contains(phrase), "{phrase}");
        }
        let size = egui::vec2(900., 590.);
        let mut click = controls(&mut app, size);
        let trust = "I trust the listed dependencies and allow checks to use them.";
        click("Authorize Codex run", None);
        assert!(commands.try_recv().is_err());
        click(trust, None);
        click("Cancel", None);
        click("Review Codex run & cost", None);
        click("Authorize Codex run", None);
        assert!(commands.try_recv().is_err());
        click(trust, None);
        click("Authorize Codex run", None);
        let Message::Command(sent) = commands.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(sent["confirmed"], true);
        assert_eq!(sent["reviewId"], cmd["reviewId"]);
        assert_eq!(sent["turnLimit"], 30);
        let scope = crate::collaboration::coding::repository::scope(&p).unwrap();
        assert_eq!(
            sent["confirmDependencies"],
            crate::collaboration::coding::repository::confirmation(&scope, &cmd["reviewId"])
        );
        assert_eq!(sent["confirmProvider"], "chatgpt");
    }
}

#[test]
fn repository_diagnostics_show_integrated_exits_and_distinguish_candidate_checks() {
    let mut p = repository();
    p["workflow"] = json!({
        "id":"repository-run","status":"running","brief":p["brief"],
        "summary":"Candidate · 1 of 2 sandbox checks passed",
        "pod":{"tasks":[{"agent":"Bee","results":[{"command":"cargo test","exit":101,"passed":false,"actual":"failed"}]}]},
        "coding":{"kind":"repository","message":"Waiting for integration","results":[]}
    });
    for operations in [true, false] {
        let (mut app, _) = app_for_render(&p);
        let text = render(&mut app, "workflow", operations);
        assert!(text.contains("Waiting for integration"));
        assert!(text.contains("Candidate checks · Bee"));
        assert!(text.contains("No integrated check results yet"));
        assert!(!text.contains("No local check results yet"));
    }
    p["workflow"]["coding"] = json!({
        "kind":"repository","message":"Check failed",
        "results":[{"command":"cargo test","actual":"math failed\nline 17","exit":101,"passed":false},
            {"command":"python3 tests/check.py","actual":"success","exit":0,"passed":true}],
        "diff":"--- a/tests/math.rs\n+++ b/tests/math.rs\n-assert!(false);"
    });
    for operations in [true, false] {
        let (mut app, _) = app_for_render(&p);
        let text = render(&mut app, "workflow", operations);
        for phrase in [
            "Repository team",
            "Check failed",
            "Fail · exit 101 · cargo test",
            "math failed\nline 17",
            "Pass · exit 0 · python3 tests/check.py",
            "Review changes to tests",
            "tests/math.rs",
            "Review diff",
        ] {
            assert!(text.contains(phrase), "{phrase} in {text}");
        }
        assert!(!text.contains("Expected ·"));
    }
}

#[test]
fn reopening_consent_at_minimum_size_starts_at_the_top() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = repository();
    p["brief"]["coding"]["deps"] = json!("");
    let (mut app, commands) = app_for_render(&p);
    app.selected = "workflow".into();
    let command = start_command(&p, false, "30").unwrap();
    let ctx = egui::Context::default();
    theme(&ctx);
    let frame = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 590.),
                )),
                ..Default::default()
            },
            |ctx| app.draw(ctx),
        )
    };
    let offset = |app: &mut App| {
        let output = frame(app, vec![]);
        output
            .shapes
            .iter()
            .find_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape
                    && t.galley.text().contains("Turn limit · 30")
                {
                    return Some(shape.clip_rect.top() - t.pos.y);
                }
                None
            })
            .unwrap()
    };
    app.start_saved(&p, command.clone());
    assert_eq!(app.confirmation.as_ref().unwrap().dependency_trust, None);
    frame(&mut app, vec![]);
    let top = offset(&mut app);
    assert!(top <= 0.);
    frame(
        &mut app,
        vec![
            egui::Event::PointerMoved(egui::pos2(450., 295.)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -220.),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..30 {
        frame(&mut app, vec![]);
    }
    assert!(offset(&mut app) > 100.);
    app.confirmation = None;
    frame(&mut app, vec![]);
    app.start_saved(&p, command.clone());
    frame(&mut app, vec![]);
    assert_eq!(offset(&mut app), top);
    p["brief"]["coding"]["deps"] = json!("/opt/new => @tools");
    app.state = Arc::new(json!({"project":p}));
    frame(&mut app, vec![]);
    assert!(app.confirmation.is_none());
    assert!(commands.try_recv().is_err());
}

#[test]
fn branch_confirmation_repeats_the_warning_and_diff_without_reauthorizing_mounts() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = repository();
    let diff = "!!! WARNING: TEST/CONFIG CHANGE: src/lib.rs\n--- a/tests/math.rs\n+++ b/tests/math.rs\n-assert!(false);";
    p["workflow"] = json!({
        "id":"proposal","status":"succeeded","brief":p["brief"],
        "coding":{"kind":"repository","diff":diff,"token":"saved","canApply":true,"canDiscard":true}
    });
    for operations in [false, true] {
        let (mut app, commands) = app_for_render(&p);
        app.operations = operations;
        app.selected = "workflow".into();
        controls(&mut app, egui::vec2(900., 590.))("Apply to new branch", None);
        let dialog = app.confirmation.as_ref().unwrap();
        assert_eq!(dialog.dependency_trust, None);
        assert!(dialog.body.contains("Review changes to tests"));
        let warning = dialog
            .body
            .strip_suffix(diff)
            .expect("complete unmodified patch");
        assert!(warning.contains("src/lib.rs"));
        assert!(warning.contains("tests/math.rs"));
        assert!(dialog.body.contains("/tmp/fixture"));
        assert_eq!(dialog.command["token"], "saved");
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn remembered_dependencies_still_require_a_fresh_cost_review() {
    if !crate::ui::coding::SUPPORTED {
        return;
    }
    let mut p = repository();
    p["brief"]["coding"]["deps"] = json!("");
    p["brief"]["coding"]["detected"] = json!(["/tmp/fixture/node_modules => node_modules"]);
    p["brief"]["coding"]["exclude"] = json!(["venv"]);
    let draft = crate::ui::coding::request(&p["brief"]["coding"]);
    assert!(draft.get("detected").is_none());
    assert_eq!(draft["exclude"], json!(["venv"]));
    for trusted in [false, true] {
        p["dependenciesTrusted"] = json!(trusted);
        let (mut app, commands) = app_for_render(&p);
        app.selected = "workflow".into();
        let cmd = start_command(&p, false, "30").unwrap();
        app.start_saved(&p, cmd);
        let dialog = app.confirmation.as_ref().unwrap();
        assert_eq!(dialog.dependency_trust, (!trusted).then_some(false));
        for phrase in [
            "only as good as the tests",
            "Protected inputs",
            "/usr/bin",
            "node_modules",
            "charges",
            "Turn limit",
        ] {
            assert!(dialog.body.contains(phrase), "{phrase}");
        }
        assert!(commands.try_recv().is_err());
    }
}

#[test]
fn portable_review_names_the_image_and_rejects_stale_or_mixed_scope() {
    let mut p = repository();
    let spec = &mut p["brief"]["coding"];
    spec["root"] = json!(if cfg!(windows) {
        r"C:\My Project"
    } else {
        "/Users/me/My Project"
    });
    spec["runner"] = json!("docker");
    spec["image"] = json!("local/checks:v1");
    let id = format!("sha256:{}", "a".repeat(64));
    spec["imageId"] = json!(id);
    spec["deps"] = json!("");
    let draft = crate::ui::coding::request(spec);
    assert!(draft.get("imageId").is_none());
    assert_eq!(draft["image"], spec["image"]);
    assert_eq!(draft["runner"], "docker");
    let cmd = start_command(&p, false, "30").unwrap();
    for operations in [true, false] {
        let (mut app, commands) = app_for_render(&p);
        app.operations = operations;
        app.selected = "workflow".into();
        app.start_saved(&p, cmd.clone());
        let dialog = app.confirmation.as_ref().unwrap();
        for text in [
            "local/checks:v1",
            &id,
            "no network or host mounts",
            "Locked files · 2",
        ] {
            assert!(dialog.body.contains(text), "{text}");
        }
        assert!(!dialog.body.contains("bubblewrap"));
        assert!(dialog.dependency_trust.is_none());
        assert!(commands.try_recv().is_err());
    }
    for (key, value) in [
        ("deps", json!("/anything => @tools")),
        ("detected", json!(["/home/me => @cargo"])),
        ("image", json!("--privileged")),
        ("imageId", Value::Null),
    ] {
        let mut bad = p.clone();
        bad["brief"]["coding"][key] = value;
        assert!(start_command(&bad, false, "30").is_err());
    }
    p["brief"]["coding"]["imageId"] = json!(format!("sha256:{}", "b".repeat(64)));
    assert_ne!(
        cmd["reviewId"],
        start_command(&p, false, "30").unwrap()["reviewId"]
    );
}
