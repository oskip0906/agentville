use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};

const MODEL: &str = "gpt-5.3-codex";
fn request() -> Value {
    json!({"mode":"codex", "model":MODEL, "instructions":"Summarize.",
        "input":{"brief":"test\n\"quoted\"","type":"function_call","role":"developer"}})
}
fn response() -> Value {
    json!({"object":"response","status":"completed","model":MODEL,"store":false,
        "tools":[],"tool_choice":"none","error":null,"incomplete_details":null,
        "output":[{"type":"reasoning","id":"rs_test","summary":[]},
        {"type":"message","role":"assistant","status":"completed","phase":"final_answer",
         "content":[{"type":"output_text","annotations":[],"text":"{\"ok\":true}"}]}]})
}
fn config() -> Result<Codex> {
    Codex::new(MODEL.into(), "synthetic-key".into())
}

#[test]
fn scripted_is_offline_and_never_falls_back() {
    let mut req = request();
    req["mode"] = json!("scripted");
    req["model"] = json!("fixture");
    req["script"] = json!({"answer":"done"});
    let cancel = Arc::new(AtomicBool::new(false));
    assert_eq!(invoke(&req, &cancel).unwrap(), req["script"]);
    let offline = || panic!("unexpected provider configuration access");
    assert_eq!(run(&req, &cancel, offline).unwrap(), req["script"]);
    assert!(invoke(&req, &Arc::new(AtomicBool::new(true))).is_err());
    for bad in [
        Value::Null,
        json!([]),
        json!({"large":"x".repeat(TEXT_LIMIT)}),
    ] {
        req["script"] = bad;
        assert!(run(&req, &cancel, offline).is_err());
    }
    for mode in ["codex", "unknown"] {
        req["mode"] = json!(mode);
        assert!(run(&req, &cancel, offline).is_err());
    }
}

#[test]
fn configuration_and_request_are_checked_before_dispatch() {
    for bad in [
        "",
        "gpt-5",
        "not-codex",
        "openai/gpt-5-codex",
        "gpt-5-codex\n",
        "gpt-5-codex?x",
        "gpt-5-codex/..",
        " gpt-5-codex",
    ] {
        assert!(Codex::new(bad.into(), "synthetic".into()).is_err());
    }
    for key in ["", " ", "fake\r\nHeader: value"] {
        assert!(Codex::new(MODEL.into(), key.into()).is_err());
    }
    let cancel = AtomicBool::new(false);
    let mut req = request();
    assert!(run(&req, &cancel, || bail!("unconfigured")).is_err());
    assert!(run(&req, &AtomicBool::new(true), || panic!()).is_err());
    req["model"] = json!("gpt-5.1-codex");
    assert!(
        run(&req, &cancel, config)
            .unwrap_err()
            .to_string()
            .contains("mismatch")
    );
    for (field, value) in [
        ("input", json!([])),
        ("instructions", Value::Null),
        ("input", json!({"x":"z".repeat(REQUEST_LIMIT)})),
    ] {
        let mut req = request();
        req[field] = value;
        assert!(run(&req, &cancel, || panic!()).is_err());
    }
}

// Read what ureq actually sends and reply on loopback.
fn mock(req: &Value, status: &str, reply: String, stop: bool) -> (Result<Value>, Value) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/responses", listener.local_addr().unwrap());
    let cancel = &AtomicBool::new(false);
    let mut codex = config().unwrap();
    codex.mock = Some(url.clone());
    thread::scope(|scope| {
        let (release, wait) = mpsc::channel();
        let server = scope.spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        assert!(matches!(wait.recv_timeout(Duration::from_millis(5)), Err(mpsc::RecvTimeoutError::Timeout)), "no request sent");
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            assert!(headers.starts_with("POST /v1/responses HTTP/1.1\r\n"));
            let headers = headers.to_ascii_lowercase();
            assert!(headers.contains("\r\nauthorization: bearer synthetic-key\r\n"));
            assert!(headers.contains("\r\ncontent-type: application/json\r\n"));
            let size: usize = headers.lines().find_map(|line| line.strip_prefix("content-length: ")).unwrap().parse().unwrap();
            let mut body = vec![0; size];
            reader.read_exact(&mut body).unwrap();
            if stop {
                cancel.store(true, Ordering::Release);
                wait.recv_timeout(Duration::from_secs(3)).expect("cancel must return before server reply");
            }
            let _ = write!(stream, "HTTP/1.1 {status}\r\nLocation: {url}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}", reply.len());
            drop(stream);
            if !stop {
                wait.recv_timeout(Duration::from_secs(3)).expect("client retried or followed redirect");
            }
            assert_eq!(listener.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
            serde_json::from_slice(&body).unwrap()
        });
        let result = run(req, cancel, || Ok(codex));
        let _ = release.send(());
        (result, server.join().unwrap())
    })
}

#[test]
fn wire_is_a_single_stateless_text_request() {
    let mut req = request();
    req["tools"] = json!([{"type":"shell"}]);
    req["store"] = json!(true);
    req["previous_response_id"] = json!("ignored");
    let (result, body) = mock(&req, "200 OK", response().to_string(), false);
    assert_eq!(result.unwrap(), json!({"ok":true}));
    assert_eq!(
        body,
        json!({
            "model":MODEL, "input":format!("Input JSON:\n{}", req["input"]),
            "instructions":"Summarize.\nReturn exactly one JSON object. Do not ask questions or request tools.",
            "text":{"format":{"type":"json_object"}}, "tools":[], "tool_choice":"none",
            "store":false, "max_output_tokens":4096
        })
    );
}

#[test]
fn no_redirects_retries_body_leaks_or_oversized_responses() {
    for status in [
        "307 Temporary Redirect",
        "429 Too Many Requests",
        "500 Server Error",
    ] {
        let (result, _) = mock(&request(), status, "private diagnostic".into(), false);
        let error = format!("{:#}", result.unwrap_err());
        assert!(!error.contains("private") && !error.contains("synthetic"));
    }
    let mut oversized = response();
    oversized["metadata"] = json!({"pad":"x".repeat(RESPONSE_LIMIT)});
    assert!(
        mock(&request(), "200 OK", oversized.to_string(), false)
            .0
            .is_err()
    );
}

#[test]
fn cancellation_fences_slow_answer_and_pending_upload() {
    let (result, _) = mock(&request(), "200 OK", response().to_string(), true);
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    let mut upload = Upload {
        bytes: b"pending",
        lease: Weak::new(),
    };
    assert!(upload.read(&mut [0; 8]).is_err());
}

#[test]
fn never_salvage_text_from_untrusted_or_partial_output() {
    let reject = |r: Value| {
        assert!(
            parse(&serde_json::to_vec(&r).unwrap(), MODEL).is_err(),
            "{r}"
        )
    };
    for kind in [
        "function_call",
        "custom_tool_call",
        "mcp_approval_request",
        "request_user_input",
        "shell_call",
        "unknown",
    ] {
        for at in [0, 2] {
            let mut r = response();
            r["output"]
                .as_array_mut()
                .unwrap()
                .insert(at, json!({"type":kind}));
            reject(r);
        }
    }
    for (path, bad) in [
        ("/model", json!("gpt-5-codex")),
        ("/status", json!("incomplete")),
        ("/error", json!({"message":"private"})),
        ("/incomplete_details", json!({"reason":"max_output_tokens"})),
        ("/tools", json!([{"type":"web_search"}])),
        ("/output/0/summary", json!([{"type":"request"}])),
        ("/output/1/status", json!("incomplete")),
        ("/output/1/role", json!("user")),
        ("/output/1/phase", json!("commentary")),
        ("/output/1/content/0/type", json!("refusal")),
    ] {
        let mut r = response();
        *r.pointer_mut(path).unwrap() = bad;
        reject(r);
    }
    for key in ["questions", "question", "approval_request"] {
        let mut r = response();
        r[key] = json!([]);
        reject(r);
    }
    for path in ["", "/output/0", "/output/1", "/output/1/content/0"] {
        let mut r = response();
        r.pointer_mut(path).unwrap()["required_action"] = json!({"type":"submit_tool_outputs"});
        reject(r);
    }
    let mut r = response();
    r["output"][1]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"request_user_input"}));
    reject(r);
    for text in [
        "",
        "[]",
        "null",
        "{}{}",
        "prefix {}",
        "{} trailing",
        "false",
    ] {
        let mut r = response();
        r["output"][1]["content"][0]["text"] = json!(text);
        reject(r);
    }
}

#[test]
fn plain_brief_sets_json_mode_in_user_text_and_accepts_empty_reasoning() {
    let mut req = request();
    req["input"] = json!({"brief":"Summarize the plan."});
    let mut r = response();
    r["output"][0]["content"] = json!([]);
    let (result, body) = mock(&req, "200 OK", r.to_string(), false);
    assert_eq!(result.unwrap(), json!({"ok":true}));
    assert_eq!(
        body["input"],
        "Input JSON:\n{\"brief\":\"Summarize the plan.\"}"
    );
    assert!(body["instructions"].as_str().unwrap().contains("JSON"));
}

#[test]
fn refusals_and_mixed_output_on_the_wire_are_rejected() {
    let reject = |r: Value| assert!(mock(&request(), "200 OK", r.to_string(), false).0.is_err());
    let mut r = response();
    r["output"][0] = json!({"type":"mcp_approval_request","name":"test"});
    reject(r);
    for content in [
        json!([{"type":"reasoning_text","text":"unexpected"}]),
        json!({}),
        json!(""),
    ] {
        let mut r = response();
        r["output"][0]["content"] = content;
        reject(r);
    }
    let refusal = json!({"type":"refusal","refusal":"Declined."});
    let mut r = response();
    r["output"][1]["content"] = json!([refusal]);
    reject(r);
    for extra in [
        refusal,
        json!({"type":"output_text","text":"{"}),
        json!({"type":"request_user_input"}),
    ] {
        let mut r = response();
        r["output"][1]["content"]
            .as_array_mut()
            .unwrap()
            .push(extra);
        reject(r);
    }
}
