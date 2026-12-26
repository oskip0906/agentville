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
