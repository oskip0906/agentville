use super::*;
use crate::{Companion, Engine, Store, portable};
use serde_json::json;
use std::{
    cell::Cell,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn project() -> Result<Value> {
    let tmp = tempfile::tempdir()?;
    let engine = Engine::open(
        Store::open(&tmp.path().join("town"))?,
        Companion::fixture("cli"),
    )?;
    Ok(engine.state("")?["project"].clone())
}

fn roster(p: &Value) -> Result<Vec<Resident>> {
    ["first", "second", "third"]
        .into_iter()
        .zip(rows(p, "agents"))
        .map(|(model, a)| {
            Resident::read(
                p,
                s(a, "id"),
                Model {
                    provider: "custom".into(),
                    model: model.into(),
                },
            )
        })
        .collect()
}

fn source() -> Result<(tempfile::TempDir, PathBuf, Workspace)> {
    let dir = tempfile::tempdir()?;
    #[cfg(unix)]
    let root = dir.path().canonicalize()?;
    #[cfg(windows)]
    let root = dir.path().to_owned();
    let path = root.join("sample.json");
    fs::write(&path, "{}")?;
    fs::write(root.join("outside.txt"), "unselected source")?;
    let files = portable::load(&[path])?;
    Ok((dir, root, files))
}

fn edit() -> String {
    json!({"files":[{"path":"sample.json","content":"{\"ok\":true}"}]}).to_string()
}

// Exercise real model discovery, authentication, dispatch, response parsing
// and disconnect through the custom provider, without an external account.
#[test]
fn loopback_resident_and_three_model_team() -> Result<()> {
    let (_dir, root, files) = source()?;
    let mut p = project()?;
    p["memory"] = json!("unshared notes");
    let agents = roster(&p)?;
    let server = TcpListener::bind("127.0.0.1:0")?;
    server.set_nonblocking(true)?;
    let url = format!("http://{}/v1", server.local_addr()?);
    let worker = thread::spawn(move || -> Result<Vec<Value>> {
        let mut requests = vec![];
        let models = json!({"data":[{"id":"first"},{"id":"second"},{"id":"third"}]});
        for answer in [
            None,
            Some("Direct reply".into()),
            Some("Set ok to true.".into()),
            Some(edit()),
            Some(r#"{"verdict":"approve","reason":"Matches the goal."}"#.into()),
            Some("Kit, write the note.".into()),
            Some("Our first draft.".into()),
            Some("Mention the deadline.".into()),
            Some("Final version.".into()),
            Some("Follow-up reply.".into()),
        ] {
            let start = Instant::now();
            let mut stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(5) =>
                    {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(e) => return Err(e.into()),
                }
            };
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(&stream);
            let mut lines = reader.by_ref().lines();
            let line = lines.next().unwrap()?;
            let mut size = 0;
            for header in lines {
                let header = header?;
                if header.is_empty() {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    size = value.trim().parse::<usize>()?;
                }
            }
            let body = if let Some(answer) = answer {
                assert!(line.starts_with("POST /v1/chat/completions "));
                let mut data = vec![0; size];
                reader.read_exact(&mut data)?;
                requests.push(serde_json::from_slice(&data)?);
                json!({"choices":[{"message":{"content":answer}}]})
            } else {
                assert!(line.starts_with("GET /v1/models "));
                models.clone()
            }
            .to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )?;
        }
        Ok(requests)
    });
    let cancel = AtomicBool::new(false);
    let models = providers::connect("custom", &url, "", &cancel)?;
    assert!(agents.iter().all(|a| models.contains(&a.model.model)));
    let direct = Request::new(&p, vec![agents[0].clone()], "Draft an outline.", None)?;
    let out = direct.execute(&cancel, |_| {}, Model::complete)?;
    assert!(matches!(out,Output::Text(t) if t=="Direct reply"));
    let team = Request::new(&p, agents.clone(), "Add ok.", Some(files))?;
    let Output::Approved(proposal) = team.execute(&cancel, |_| {}, Model::complete)? else {
        panic!("expected proposal")
    };
    let written = Request::new(&p, agents.clone(), "Write a note.", None)?
        .sharing("Prior direct reply.".into())?;
    let visible = written.input();
    let out = written.execute(&cancel, |_| {}, Model::complete)?;
    assert!(matches!(out,Output::Text(t) if t=="Final version."));
    let follow = Request::new(&p, vec![agents[2].clone()], "Shorten it.", None)?
        .sharing("Prior direct reply.\nFinal version.".into())?;
    let approved = follow.input();
    follow.execute(&cancel, |_| {}, Model::complete)?;
    providers::disconnect("custom");
    assert!(agents[0].model.complete("role", "task", &cancel).is_err());
    let requests = worker.join().unwrap()?;
    assert_eq!(requests.len(), 9);
    for (request, index) in requests[4..8].iter().zip([0, 1, 2, 0]) {
        assert_eq!(request["model"], agents[index].model.model);
        let input = request["messages"][1]["content"].as_str().unwrap();
        assert!(input.starts_with(&visible) && input.contains("Writer: Kit"));
        assert!(!input.contains("sample.json"));
    }
    assert!(requests[5].to_string().contains("Kit, write the note."));
    assert!(requests[6].to_string().contains("Our first draft."));
    assert!(requests[7].to_string().contains("Mention the deadline."));
    assert_eq!(requests[8]["messages"][1]["content"], approved);
    let text = json!(requests).to_string();
    for private in [
        "unshared notes",
        "unselected source",
        root.to_str().unwrap(),
    ] {
        assert!(!text.contains(private));
    }
    assert_eq!(requests[0]["messages"][1]["content"], "Draft an outline.");
    assert!(!requests[0].to_string().contains("sample.json"));
    for (request, agent) in requests[1..].iter().zip(&agents) {
        assert_eq!(request["model"], agent.model.model);
        assert!(
            request["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains(&agent.instructions)
        );
        assert!(
            request["messages"][1]["content"]
                .as_str()
                .unwrap()
                .contains("sample.json")
        );
    }
    assert!(requests[2].to_string().contains("Set ok to true."));
    let review = requests[3]["messages"][1]["content"].as_str().unwrap();
    assert!(review.contains(&proposal.diff()) && review.contains(&proposal.check()?));
    assert!(!review.contains("Set ok to true."));
    let export = proposal.export(&root)?;
    assert_eq!(
        fs::read_to_string(export.join("sample.json"))?,
        "{\"ok\":true}"
    );
    assert_eq!(fs::read_to_string(root.join("sample.json"))?, "{}");
    Ok(())
}

#[test]
fn cancellation_invalid_edits_and_rejection_cannot_export() -> Result<()> {
    let (_dir, _root, files) = source()?;
    let p = project()?;
    let residents = roster(&p)?;
    let mut duplicate = residents.clone();
    duplicate[2] = duplicate[1].clone();
    assert!(Request::new(&p, duplicate, "change", Some(files.clone())).is_err());
    for (builder, reviewer, stop, expected) in [
        (edit(), "", true, 1),
        ("{}".into(), "", false, 2),
        (
            r#"{"files":[{"path":"sample.json","content":"{"}]}"#.into(),
            "",
            false,
            2,
        ),
        (
            edit(),
            r#"{"verdict":"reject","reason":"Unsafe."}"#,
            false,
            3,
        ),
        (edit(), "approved", false, 3),
    ] {
        let request = Request::new(&p, residents.clone(), "change", Some(files.clone()))?;
        let count = Cell::new(0);
        let result = request.execute(
            &AtomicBool::new(false),
            |_| {},
            |_, _, _, cancel| {
                count.set(count.get() + 1);
                cancel.store(stop, Ordering::Release);
                Ok(match count.get() {
                    1 => "plan".into(),
                    2 => builder.clone(),
                    _ => reviewer.into(),
                })
            },
        );
        assert!(result.is_err());
        assert_eq!(count.get(), expected);
    }
    Ok(())
}

#[test]
fn only_a_single_unambiguous_review_can_approve() {
    assert!(
        verdict(r#"{"reason":"Checked: \"ok\"","verdict":"approve"}"#)
            .unwrap()
            .0
    );
    assert!(
        !verdict(r#"{"verdict":"reject","reason":"missing test"}"#)
            .unwrap()
            .0
    );
    for invalid in [
        r#"{"verdict":"reject","verdict":"approve","reason":"looks good"}"#,
        r#"{"verdict":"reject","\u0076erdict":"approve","reason":"looks good"}"#,
        r#"{"verdict":"approve","reason":"ok","r\u0065ason":"ok"}"#,
        r#"{"verdict":"approve","reason":"ok","override":true}"#,
        r#"{"verdict":"approve","reason":false}"#,
        r#"{"verdict":"approve","reason":" "}"#,
        r#"{"verdict":"approved","reason":"ok"}"#,
        r#"{"verdict":"approve","reason":"ok"}{}"#,
        r#"["approve","ok"]"#,
    ] {
        assert!(verdict(invalid).is_err());
    }
}

#[test]
fn written_cancellation_and_limits_stop_before_another_handoff() -> Result<()> {
    let p = project()?;
    for stop_at in 1..=4 {
        let task = Request::new(&p, roster(&p)?, "Write.", None)?;
        let count = Cell::new(0);
        let result = task.execute(
            &AtomicBool::new(false),
            |_| {},
            |_, _, _, cancel| {
                count.set(count.get() + 1);
                if count.get() == stop_at {
                    cancel.store(true, Ordering::Release);
                }
                Ok("reply".into())
            },
        );
        assert!(result.is_err());
        assert_eq!(count.get(), stop_at);
    }
    let task = Request::new(&p, roster(&p)?, "Write.", None)?;
    assert!(task.sharing("x".repeat(32769)).is_err());
    let task = Request::new(&p, roster(&p)?, "Write.", None)?;
    let count = Cell::new(0);
    assert!(
        task.execute(
            &AtomicBool::new(false),
            |_| {},
            |_, _, _, _| {
                count.set(count.get() + 1);
                Ok("x".repeat(6145))
            }
        )
        .is_err()
    );
    assert_eq!(count.get(), 1);
    Ok(())
}
