use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Instant;

const KEY: &str = "synthetic-secret-74";
const TIMEOUT: Duration = Duration::from_secs(4);
static LIVE: AtomicBool = AtomicBool::new(false);
// Serialize only tests using the process-wide custom slot.
static CUSTOM: Mutex<()> = Mutex::new(());

struct Request {
    line: String,
    headers: HashMap<String, String>,
    body: Value,
}

fn listen() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    (
        format!("http://{}/v1", listener.local_addr().unwrap()),
        listener,
    )
}

fn receive(listener: &TcpListener) -> (TcpStream, Request) {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < TIMEOUT => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(e) => panic!("test server failed to accept: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut reader = BufReader::new(&stream);
    let mut lines = reader.by_ref().lines().map(Result::unwrap);
    let line = lines.next().unwrap();
    let headers: HashMap<_, _> = lines
        .take_while(|l| !l.is_empty())
        .map(|l| {
            let (name, value) = l.split_once(':').unwrap();
            (name.to_ascii_lowercase(), value.trim().to_owned())
        })
        .collect();
    let body = if let Some(size) = headers.get("content-length") {
        let mut bytes = vec![0; size.parse().unwrap()];
        reader.read_exact(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    } else {
        Value::Null
    };
    (
        stream,
        Request {
            line,
            headers,
            body,
        },
    )
}

fn response(status: u16, body: impl ToString) -> String {
    let body = body.to_string();
    format!(
        "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn serve(replies: Vec<String>) -> (String, thread::JoinHandle<Vec<Request>>) {
    let (base, listener) = listen();
    let handle = thread::spawn(move || {
        replies
            .into_iter()
            .map(|reply| {
                let (mut stream, request) = receive(&listener);
                stream.write_all(reply.as_bytes()).unwrap();
                request
            })
            .collect()
    });
    (base, handle)
}

fn session(id: &str, base: String) -> Arc<Session> {
    Arc::new(Session {
        provider: lookup(id).unwrap(),
        base,
        key: KEY.into(),
        revoked: AtomicBool::new(false),
        requests: Mutex::default(),
    })
}

#[test]
fn every_protocol_discovers_and_completes_on_loopback() {
    for provider in PROVIDERS {
        let id = provider.id;
        let (list, catalog) = match id {
            "anthropic" => ("models?limit=1000", json!({"data":[{"id":"one"}]})),
            "gemini" => (
                "models?pageSize=1000",
                json!({"models":[
                {"name":"models/embed","supportedGenerationMethods":["embedContent"]},
                {"name":"models/one","supportedGenerationMethods":["generateContent"]}]}),
            ),
            "openrouter" => (
                "models/user",
                json!({"data":[{"id":"one"},{"id":"image","architecture":{"output_modalities":["image"]}}]}),
            ),
            "xai" => ("language-models", json!({"models":[{"id":"one"}]})),
            "opencode" => (
                "console/api/v1/models",
                json!({
                "opencode":{"models":{"one":{"type":"chat"},"two":{"type":"image"},"three-free":{"type":"chat"}}},
                "console-private":{"models":{"other":{"type":"chat"}}}}),
            ),
            _ => (
                "models",
                json!({"data":[{"id":"one"},{"id":"one"},{"id":"old","active":false},
                {"id":"vec","capabilities":{"completion_chat":false}}]}),
            ),
        };
        let (post, payload, answer) = match id {
            "openai" | "xai" => (
                "responses",
                json!({"model":"other","instructions":"rule","input":"question","store":false}),
                json!({"status":"completed","output":[{"type":"reasoning","text":"hidden"},
                    {"type":"message","content":[{"type":"output_text","text":"a"},{"type":"output_text","text":"b"}]}]}),
            ),
            "anthropic" => (
                "messages",
                json!({"model":"other","system":"rule","max_tokens":8192,"messages":[{"role":"user","content":"question"}]}),
                json!({"stop_reason":"end_turn","content":[{"type":"thinking","text":"hidden"},{"type":"text","text":"ab"}]}),
            ),
            "gemini" => (
                "models/other:generateContent",
                json!({"systemInstruction":{"parts":[{"text":"rule"}]},
                "contents":[{"role":"user","parts":[{"text":"question"}]}]}),
                json!({"candidates":[{"finishReason":"STOP","content":{"parts":[{"thought":true,"text":"hidden"},{"text":"a"},{"text":"b"}]}}]}),
            ),
            _ => (
                if id == "opencode" {
                    "inference/openai/v1/chat/completions"
                } else {
                    "chat/completions"
                },
                json!({"model":"other","messages":[{"role":"system","content":"rule"},{"role":"user","content":"question"}]}),
                json!({"choices":[{"finish_reason":"stop","message":{"content":"ab"}},{"message":{"content":"ignore"}}]}),
            ),
        };
        let (base, server) = serve(vec![response(200, catalog), response(200, answer)]);
        let client = session(id, base);
        assert_eq!(
            client.run(&LIVE, TIMEOUT, Session::discover).unwrap(),
            ["one"],
            "{id}"
        );
        let (path, body) = client.request("other", "rule", "question").unwrap();
        let output = client
            .run(&LIVE, TIMEOUT, move |s, a| s.text(&s.post(a, &path, body)?))
            .unwrap();
        assert_eq!(output, "ab");
        let requests = server.join().unwrap();
        assert_eq!(requests[0].line, format!("GET /v1/{list} HTTP/1.1"));
        assert_eq!(requests[1].line, format!("POST /v1/{post} HTTP/1.1"));
        assert_eq!(requests[1].body, payload);
        for req in requests {
            assert!(!req.line.contains(KEY) && !req.body.to_string().contains(KEY));
            let h = req.headers;
            assert_eq!(h.values().filter(|v| v.contains(KEY)).count(), 1);
            match id {
                "gemini" => assert_eq!(h["x-goog-api-key"], KEY),
                "anthropic" => {
                    assert_eq!(h["x-api-key"], KEY);
                    assert_eq!(h["anthropic-version"], "2023-06-01");
                }
                _ => assert_eq!(h["authorization"], format!("Bearer {KEY}")),
            }
        }
    }
}

#[test]
fn pagination_escapes_cursors_and_stops_cycles() {
    let first = json!({"models":[{"name":"models/x","supportedGenerationMethods":["generateContent"]}],"nextPageToken":"abc&key=trap"});
    let (base, server) = serve(vec![response(200, &first), response(200, &first)]);
    let err = session("gemini", base)
        .run(&LIVE, TIMEOUT, Session::discover)
        .unwrap_err();
    assert!(err.to_string().contains("Repeated"));
    let requests = server.join().unwrap();
    assert!(
        requests[1]
            .line
            .contains("pageSize=1000&pageToken=abc%26key%3Dtrap")
    );
    let (base, server) = serve(vec![
        response(
            200,
            json!({"has_more":true,"last_id":"m1","data":[{"id":"m1"}]}),
        ),
        response(200, json!({"has_more":false,"data":[{"id":"m2"}]})),
    ]);
    assert_eq!(
        session("anthropic", base)
            .run(&LIVE, TIMEOUT, Session::discover)
            .unwrap(),
        ["m1", "m2"]
    );
    assert!(
        server.join().unwrap()[1]
            .line
            .contains("limit=1000&after_id=m1")
    );
}

fn catalog_response() -> String {
    response(200, json!({"data":[{"id":"listed"}]}))
}

#[test]
fn catalog_and_endpoints_are_bound_to_the_selected_provider() {
    let list = catalog();
    assert_eq!(list.as_array().unwrap().len(), PROVIDERS.len());
    for item in list.as_array().unwrap() {
        let p = lookup(item["id"].as_str().unwrap()).unwrap();
        assert_eq!(item["name"], p.name);
        assert_eq!(item["baseUrl"], p.base);
        if item["custom"] == true {
            assert_eq!(p.id, "custom");
        } else {
            assert!(p.base.starts_with("https://"));
            assert_eq!(item["defaultModel"], p.preferred[0]);
            assert!(transport::endpoint(p, "https://other.invalid").is_err());
            assert!(connect(p.id, "", "", &LIVE).is_err());
            assert!(connect(p.id, "", "test\r\nmalformed", &LIVE).is_err());
        }
    }
    for id in ["github", "github-models", "unknown"] {
        assert!(connect(id, "", KEY, &LIVE).is_err());
        assert!(!connected(id));
    }
    let p = lookup("custom").unwrap();
    for bad in [
        "",
        "http://127.0.0.1.invalid",
        "http://[::2]:8800",
        "http://localhost.example",
        "http://localhost@other.invalid",
        "http://127.1",
        "http://0.0.0.0",
        "http://10.0.0.1",
        "https://user:secret@host",
        "https://example.invalid/?k=secret",
        "https://host#secret",
        "https://host/../path",
        "https://host/path%0a",
        "https://host:99999",
        "https://host:bad",
        "https://host:0",
        "ftp://example.invalid",
        "file:///secret",
        "https://host\\x",
    ] {
        assert!(transport::endpoint(p, bad).is_err(), "{bad}");
    }
    for good in [
        "http://127.0.0.1:8080/v1",
        "http://[::1]:1234",
        "https://example.invalid/api/v1",
    ] {
        assert_eq!(transport::endpoint(p, good).unwrap().0, good);
    }
    assert_eq!(
        transport::endpoint(p, "http://localhost:11434/v1/")
            .unwrap()
            .0,
        "http://127.0.0.1:11434/v1"
    );
    assert!(connect("custom", "https://example.invalid", "", &LIVE).is_err());
    let gemini = session("gemini", String::new());
    for bad in [
        "",
        ".",
        "../x",
        "x:op",
        "x?key=bad",
        "/host",
        "x#h",
        "x%2fy",
        "x\r\nfoo",
    ] {
        assert!(gemini.request(bad, "", "input").is_err());
    }
}

#[test]
fn successful_connection_allows_manual_ids_and_failed_reconnect_preserves_session() {
    let _guard = CUSTOM.lock().unwrap();
    let (base, server) = serve(vec![
        catalog_response(),
        response(
            200,
            json!({"choices":[{"message":{"content":[{"type":"text","text":"ok"}]}}]}),
        ),
    ]);
    assert_eq!(connect("custom", &base, KEY, &LIVE).unwrap(), ["listed"]);
    assert!(connected("custom"));
    assert!(!connected("gemini"));
    let (other, reject) = serve(vec![response(401, KEY)]);
    assert!(connect("custom", &other, "different", &LIVE).is_err());
    reject.join().unwrap();
    disconnect("unknown");
    assert_eq!(
        complete(
            "custom",
            "private/extension:latest",
            "rule",
            "question",
            &LIVE
        )
        .unwrap(),
        "ok"
    );
    let reqs = server.join().unwrap();
    assert_eq!(reqs[1].body["model"], "private/extension:latest");
    assert_eq!(reqs[1].headers["authorization"], format!("Bearer {KEY}"));
    disconnect("custom");
    assert!(!connected("custom"));
    assert!(complete("custom", "listed", "", "prompt", &LIVE).is_err());
}

#[test]
fn local_keyless_connection_does_not_inherit_credentials_or_proxy() {
    let _guard = CUSTOM.lock().unwrap();
    let (base, server) = serve(vec![catalog_response()]);
    connect("custom", &base, "", &LIVE).unwrap();
    disconnect("custom");
    let reqs = server.join().unwrap();
    for header in [
        "authorization",
        "proxy-authorization",
        "x-api-key",
        "x-goog-api-key",
        "cookie",
    ] {
        assert!(!reqs[0].headers.contains_key(header));
    }
    session("custom", base)
        .run(&LIVE, TIMEOUT, |_, agent| {
            assert!(agent.config().proxy().is_none());
            assert_eq!(agent.config().max_redirects(), 0);
            Ok(())
        })
        .unwrap();
}

#[test]
fn refused_redirects_errors_and_malformed_or_echoed_payloads_never_establish_a_session() {
    let _guard = CUSTOM.lock().unwrap();
    let (trap, listener) = listen();
    for response in [
        format!("HTTP/1.1 307 Redirect\r\nLocation: {trap}/{KEY}\r\nContent-Length: 0\r\n\r\n"),
        response(401, KEY),
        response(403, KEY),
        response(429, KEY),
        response(503, KEY),
        response(200, KEY),
        response(200, json!({"error":{"message":KEY},"data":[{"id":"one"}]})),
        response(200, json!({"data":[]})),
        response(200, json!({"data":[{"id":KEY}]})),
        "HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\n\r\n".to_owned(),
    ] {
        let (base, server) = serve(vec![response]);
        let error = connect("custom", &base, KEY, &LIVE).unwrap_err();
        assert!(!format!("{error:?}").contains(KEY));
        assert!(!connected("custom"));
        server.join().unwrap();
    }
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn incomplete_empty_and_reflected_completions_fail_closed() {
    for (id, reply) in [
        (
            "openai",
            json!({"status":"incomplete","output":[{"type":"message","content":[{"type":"output_text","text":"partial"}]}]}),
        ),
        (
            "anthropic",
            json!({"stop_reason":"max_tokens","content":[{"type":"text","text":"partial"}]}),
        ),
        (
            "gemini",
            json!({"candidates":[{"finishReason":"SAFETY","content":{"parts":[{"text":"partial"}]}}]}),
        ),
        (
            "groq",
            json!({"choices":[{"finish_reason":"length","message":{"content":"partial"}}]}),
        ),
        ("custom", json!({"choices":[{"message":{"content":KEY}}]})),
        ("custom", json!({"choices":[{"message":{"content":" "}}]})),
        ("mistral", json!({"choices":[]})),
    ] {
        let err = session(id, String::new()).text(&reply).unwrap_err();
        assert!(!format!("{err:?}").contains(KEY));
    }
}

fn assert_closed(mut stream: TcpStream) {
    let mut byte = [0];
    match stream.read(&mut byte) {
        Ok(0) => (),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
            ) => {}
        other => panic!("expected interrupted socket, saw {other:?}"),
    }
}

#[test]
fn cancel_interrupts_a_stalled_body_and_timeout_closes_the_socket() {
    for timed in [false, true] {
        let (base, listener) = listen();
        let client = session("custom", base);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let timeout = if timed {
            Duration::from_millis(500)
        } else {
            TIMEOUT
        };
        let worker = thread::spawn(move || client.run(&flag, timeout, Session::discover));
        let (mut stream, _) = receive(&listener);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 200\r\n\r\n{")
            .unwrap();
        let start = Instant::now();
        if !timed {
            cancel.store(true, Ordering::Release);
        }
        let error = worker.join().unwrap().unwrap_err().to_string();
        if !timed {
            assert!(error.contains("cancelled"));
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_closed(stream);
    }
}

#[test]
fn signout_cancels_both_pending_discovery_and_active_completion() {
    let _guard = CUSTOM.lock().unwrap();
    let (base, listener) = listen();
    let connect_worker = thread::spawn(move || connect("custom", &base, KEY, &LIVE));
    let (mut stream, _) = receive(&listener);
    stream.write_all(catalog_response().as_bytes()).unwrap();
    connect_worker.join().unwrap().unwrap();
    let completion = thread::spawn(|| complete("custom", "listed", "", "question", &LIVE));
    let (active, _) = receive(&listener);
    let (base, pending_listener) = listen();
    let discovery = thread::spawn(move || connect("custom", &base, "new-key", &LIVE));
    let (pending, _) = receive(&pending_listener);
    disconnect("custom");
    assert!(completion.join().unwrap().is_err());
    assert!(discovery.join().unwrap().is_err());
    assert_closed(active);
    assert_closed(pending);
    assert!(!connected("custom"));
}

#[test]
fn cancelled_attempt_never_sends_and_older_attempt_cannot_replace_new_connection() {
    let _guard = CUSTOM.lock().unwrap();
    let (base, listener) = listen();
    assert!(connect("custom", &base, KEY, &AtomicBool::new(true)).is_err());
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let old = thread::spawn(move || connect("custom", &base, KEY, &LIVE));
    let (pending, _) = receive(&listener);
    let (new, server) = serve(vec![catalog_response()]);
    connect("custom", &new, "new-key", &LIVE).unwrap();
    server.join().unwrap();
    assert!(old.join().unwrap().is_err());
    assert_closed(pending);
    assert!(connected("custom"));
    disconnect("custom");
}
