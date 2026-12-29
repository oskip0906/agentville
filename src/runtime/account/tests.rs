use super::*;
use std::cell::RefCell;

const URL: &str = "https://auth.openai.com/oauth/authorize?state=synthetic";

fn response(id: u64, result: Value) -> Value {
    json!({"id":id,"result":result})
}

fn notice(method: &str, params: Value) -> Value {
    json!({"method":method,"params":params})
}

fn config() -> Value {
    let mut features = json!({});
    for feature in helper::DISABLED {
        features[feature] = json!(false);
    }
    json!({"config":{
        "model_provider":"agentville","features":features,"mcp_servers":{},"plugins":{},
        "approval_policy":"never","sandbox_mode":"read-only","web_search":"disabled",
        "chatgpt_base_url":"https://chatgpt.com/backend-api/","forced_login_method":"chatgpt",
        "cli_auth_credentials_store":"ephemeral","mcp_oauth_credentials_store":"file",
        "allow_login_shell":false,"project_doc_max_bytes":0,"project_root_markers":[],
        "history":{"persistence":"none"},"analytics":{"enabled":false},"include_environment_context":false,
        "model_providers":{"agentville":{
            "name":"OpenAI","requires_openai_auth":true,"wire_api":"responses","base_url":null,
            "supports_websockets":false,"request_max_retries":0,"stream_max_retries":0,
            "supports_standalone_web_search":false
        }}
    }})
}

fn policy() -> Value {
    json!({"requirements":{"allowedLoginMethods":["chatgpt"],"allowLocal":true,"hooks":null}})
}

fn signed_in(first: u64) -> [Value; 4] {
    [
        response(
            first,
            json!({"authMethod":"chatgpt","authToken":null,"requiresOpenaiAuth":true}),
        ),
        response(
            first + 1,
            json!({"account":{"type":"chatgpt"},"requiresOpenaiAuth":true,
            "workspaceRouting":{"backendOrigin":"https://chatgpt.com"}}),
        ),
        response(first + 2, policy()),
        response(first + 3, config()),
    ]
}

fn login() -> Vec<Value> {
    let mut messages = vec![
        response(
            1,
            json!({"userAgent":"agentville/0.180.0 (test)","codexHome":"private"}),
        ),
        response(2, policy()),
        response(3, config()),
        response(
            4,
            json!({"authMethod":null,"authToken":null,"requiresOpenaiAuth":true}),
        ),
        response(5, json!({"account":null,"requiresOpenaiAuth":true})),
        response(6, json!({"type":"chatgpt","authUrl":URL,"loginId":"login"})),
        notice(
            "account/login/completed",
            json!({"loginId":"login","success":true,"error":null}),
        ),
        notice(
            "account/updated",
            json!({"authMode":"chatgpt","reason":null}),
        ),
    ];
    messages.extend(signed_in(7));
    messages.push(response(
        11,
        json!({"nextCursor":"more","data":[
            {"id":"display-id","model":"first","hidden":false,"inputModalities":["text"]},
            {"model":"secret","hidden":true,"inputModalities":["text"]},
            {"model":"picture","hidden":false,"inputModalities":["image"]}
        ]}),
    ));
    messages.push(response(
        12,
        json!({"nextCursor":null,"data":[
            {"model":"second","hidden":false,"inputModalities":["text"],"isDefault":true},
            {"model":"first","hidden":false,"inputModalities":["text"]}
        ]}),
    ));
    messages
}

fn turn() -> Vec<Value> {
    let thread = json!({"id":"session","sessionId":"session","ephemeral":true,"model":"first",
        "modelProvider":"agentville","cwd":"work","cliVersion":"0.180.0",
        "turns":[],"environments":[],"path":null,"status":{"type":"idle"}});
    let turn =
        json!({"id":"turn","rootTurnId":"turn","status":"inProgress","items":[],"error":null});
    let item = json!({"id":"a","type":"agentMessage","text":"reply","phase":"final_answer"});
    let usage = json!({"inputTokens":20,"cachedInputTokens":10,"outputTokens":5,"totalTokens":25});
    let mut messages = Vec::from(signed_in(1));
    messages.extend([
        response(5,json!({"thread":thread,"isolatedDynamicTools":true,"instructionSources":[],
            "runtimeWorkspaceRoots":[],"model":"first","modelProvider":"agentville","approvalPolicy":"never",
            "cwd":"work","sandbox":{"type":"readOnly","networkAccess":false}})),
        notice("thread/started",json!({"thread":thread})),
        notice("turn/started",json!({"threadId":"session","turn":turn})),
        response(6,json!({"turn":turn})),
        notice("item/started",json!({"threadId":"session","turnId":"turn","item":item})),
        notice("item/completed",json!({"threadId":"session","turnId":"turn","item":item})),
        notice("rawResponseItem/completed",json!({"threadId":"session","turnId":"turn","item":{
            "type":"message","id":"a","role":"assistant","phase":"final_answer",
            "content":[{"type":"output_text","text":"reply"}]}})),
        notice("rawResponse/completed",json!({"threadId":"session","turnId":"turn","usage":usage})),
        notice("thread/tokenUsage/updated",json!({"threadId":"session","turnId":"turn",
            "tokenUsage":{"total":usage,"last":usage}})),
        notice("turn/completed",json!({"threadId":"session",
            "turn":{"id":"turn","rootTurnId":"turn","status":"completed","error":null,"items":[item]}})),
        notice("thread/status/changed",json!({"threadId":"session","status":{"type":"idle"}})),
        response(7,json!({"status":"unsubscribed"})),
    ]);
    messages
}

fn mock<T>(
    messages: Vec<Value>,
    run: impl FnOnce(&mut Rpc<'_>) -> Result<T>,
) -> (Result<T>, Vec<Value>) {
    let (outbound, written) = mpsc::sync_channel(64);
    let (tx, inbound) = mpsc::sync_channel(64);
    for msg in messages {
        tx.send(serde_json::to_vec(&msg).unwrap()).unwrap();
    }
    drop(tx);
    let mut wire = Wire {
        outbound,
        inbound,
        serial: 0,
        retired: Default::default(),
    };
    let req = Request {
        cancel: &AtomicBool::new(false),
        deadline: Instant::now() + DEADLINE,
    };
    let result = run(&mut Rpc::new(&mut wire, &req));
    let sent = written
        .try_iter()
        .map(|line| serde_json::from_slice(&line).unwrap())
        .collect();
    (result, sent)
}

fn run_turn(messages: Vec<Value>) -> (Result<String>, Vec<Value>) {
    mock(messages, |rpc| {
        rpc.complete(Path::new("work"), "first", "instructions", "input")
    })
}

#[test]
fn browser_login_correlates_early_completion_and_lists_text_slugs() {
    let mut replies = login();
    replies.swap(5, 6);
    let urls = RefCell::new(Vec::new());
    let (result, sent) = mock(replies, |rpc| {
        rpc.login(Path::new("private"), |url| urls.borrow_mut().push(url))
    });
    assert_eq!(result.unwrap(), ["second", "first"]);
    assert_eq!(urls.into_inner(), [URL]);
    assert_eq!(sent[6]["method"], "account/login/start");
    assert_eq!(sent[6]["params"], json!({"type":"chatgpt"}));
    assert_eq!(sent[7]["params"]["includeToken"], false);
    assert_eq!(sent[8]["method"], "account/read");
    assert_eq!(sent[12]["method"], "model/list");
    assert_eq!(sent[12]["params"]["cursor"], "more");
    assert!(!json!(sent).to_string().contains(URL));
}

#[test]
fn rejects_unsafe_browser_links_before_notifying() {
    for url in [
        "http://auth.openai.com/oauth/authorize?x",
        "https://auth.openai.com.evil.invalid/oauth/authorize?x",
        "https://auth.openai.com@evil.invalid/oauth/authorize?x",
        "https://auth.openai.com/logout",
        "https://auth.openai.com/oauth/authorize?x\n",
        "https://auth.openai.com/oauth/authorize?x#fragment",
    ] {
        let mut messages = login();
        messages[5]["result"]["authUrl"] = json!(url);
        let (result, _) = mock(messages, |rpc| {
            rpc.login(Path::new("private"), |_| panic!())
        });
        assert!(result.is_err());
    }
}

#[test]
fn login_rejects_ambient_credentials_invalid_routing_and_bad_catalogs() {
    for (index, pointer, bad) in [
        (0, "/result/codexHome", json!("unrelated")),
        (1, "/result/requirements/hooks", json!({})),
        (
            2,
            "/result/config/cli_auth_credentials_store",
            json!("keyring"),
        ),
        (3, "/result/authMethod", json!("chatgpt")),
        (4, "/result/account", json!({"type":"chatgpt"})),
        (5, "/result/type", json!("apiKey")),
        (6, "/params/loginId", json!("unrelated")),
        (6, "/params/success", json!(false)),
        (8, "/result/authToken", json!("sensitive")),
        (
            9,
            "/result/workspaceRouting/backendOrigin",
            json!("https://invalid.example"),
        ),
        (
            11,
            "/result/config/model_providers/agentville/base_url",
            json!("https://invalid.example"),
        ),
        (12, "/result/data/0/model", json!("bad\nslug")),
        (13, "/result/nextCursor", json!("more")),
    ] {
        let mut replies = login();
        *replies[index].pointer_mut(pointer).unwrap() = bad;
        let (result, sent) = mock(replies, |rpc| rpc.login(Path::new("private"), |_| {}));
        assert!(result.is_err(), "{pointer}");
        if index < 5 {
            assert!(!sent.iter().any(|v| v["method"] == "account/login/start"));
        }
    }
}

#[test]
fn logout_requires_reply_and_signed_out_notification() {
    let logout = response(1, json!({}));
    let cleared = notice("account/updated", json!({"authMode":null}));
    for replies in [
        vec![logout.clone(), cleared.clone()],
        vec![cleared, logout.clone()],
    ] {
        let (result, sent) = mock(replies, |rpc| rpc.logout());
        result.unwrap();
        assert_eq!(
            sent,
            [json!({"id":1,"method":"account/logout","params":{}})]
        );
    }
    assert!(mock(vec![logout], |rpc| rpc.logout()).0.is_err());
}

#[test]
fn ephemeral_text_only_turn_reconciles_raw_reply_and_unsubscribes() {
    let (result, sent) = run_turn(turn());
    assert_eq!(result.unwrap(), "reply");
    let thread = &sent[4]["params"];
    assert_eq!(thread["developerInstructions"], "instructions");
    assert_eq!(thread["ephemeral"], true);
    assert_eq!(thread["sandbox"], "read-only");
    assert_eq!(thread["approvalPolicy"], "never");
    assert_eq!(thread["isolatedDynamicTools"], true);
    assert_eq!(thread["allowProviderModelFallback"], false);
    assert_eq!(thread["dynamicTools"], json!([]));
    assert_eq!(thread["environments"], json!([]));
    assert_eq!(
        sent[5]["params"]["input"],
        json!([{"type":"text","text":"input"}])
    );
    assert_eq!(sent[6]["method"], "thread/unsubscribe");
}

#[test]
fn rejects_permissions_tools_moderation_and_uncorrelated_replies() {
    for (index, pointer, bad) in [
        (3, "/result/config/features/hooks", json!(true)),
        (3, "/result/config/mcp_servers", json!({"other":{}})),
        (4, "/result/instructionSources", json!(["AGENTS.md"])),
        (4, "/result/sandbox/networkAccess", json!(true)),
        (4, "/result/isolatedDynamicTools", json!(false)),
        (4, "/result/model", json!("other")),
        (7, "/result/turn/id", json!("other")),
        (8, "/params/item/type", json!("commandExecution")),
        (9, "/params/threadId", json!("other")),
        (10, "/params/item/content/0/text", json!("mismatch")),
        (10, "/params/item/type", json!("function_call")),
        (12, "/params/tokenUsage/last/outputTokens", json!(6)),
        (13, "/params/turn/status", json!("failed")),
    ] {
        let mut replies = turn();
        *replies[index].pointer_mut(pointer).unwrap() = bad;
        let (result, sent) = run_turn(replies);
        assert!(result.is_err(), "{pointer}");
        if index < 5 {
            assert!(!sent.iter().any(|v| v["method"] == "turn/start"));
        }
    }
    let mut replies = turn();
    replies[9]["params"]["item"]["moderation"] = json!({"moderated":true});
    assert!(run_turn(replies).0.is_err());
}

#[test]
fn no_reply_to_server_requests_or_diagnostic_leaks() {
    for bad in [
        json!({"method":"item/commandExecution/requestApproval","id":6,"params":{}}),
        json!({"id":6,"error":{"message":"sensitive"}}),
        notice("configWarning", json!({"summary":"sensitive"})),
        notice(
            "account/updated",
            json!({"authMode":"chatgpt","reason":null}),
        ),
    ] {
        let mut replies = turn();
        replies.insert(7, bad);
        let (result, sent) = run_turn(replies);
        assert_eq!(format!("{:#}", result.unwrap_err()), INVALID);
        assert_eq!(sent.last().unwrap()["method"], "turn/start");
    }
}

#[test]
fn cancel_before_start_or_while_waiting_discards_exchange() {
    let cancel = AtomicBool::new(true);
    assert!(connect(|_| panic!(), &cancel).is_err());
    assert!(complete("first", "instructions", "input", &cancel).is_err());
    cancel.store(false, Ordering::Release);
    let (outbound, written) = mpsc::sync_channel(1);
    let (_tx, inbound) = mpsc::sync_channel(1);
    let mut wire = Wire {
        outbound,
        inbound,
        serial: 0,
        retired: Default::default(),
    };
    let req = Request {
        cancel: &cancel,
        deadline: Instant::now() + Duration::from_secs(2),
    };
    thread::scope(|scope| {
        let flag = &cancel;
        scope.spawn(move || {
            written.recv_timeout(Duration::from_secs(1)).unwrap();
            flag.store(true, Ordering::Release);
        });
        let err = Rpc::new(&mut wire, &req)
            .call("account/read", json!({}))
            .unwrap_err();
        assert_eq!(err.to_string(), "Turn cancelled.");
    });
}

#[test]
fn cancel_in_browser_callback_prevents_follow_up_requests() {
    let (result, sent) = mock(login(), |rpc| {
        let flag = rpc.req.cancel;
        rpc.login(Path::new("private"), |_| {
            flag.store(true, Ordering::Release)
        })
    });
    assert_eq!(result.unwrap_err().to_string(), "Turn cancelled.");
    assert_eq!(sent.last().unwrap()["method"], "account/login/start");
}

fn numbered_turn(n: u64) -> Vec<Value> {
    let mut messages: Vec<Value> = serde_json::from_str(
        &json!(turn())
            .to_string()
            .replace("\"session\"", &format!("\"session-{n}\"")),
    )
    .unwrap();
    for msg in &mut messages {
        if let Some(id) = msg["id"].as_u64() {
            msg["id"] = json!(id + n * 7);
        }
    }
    messages
}

#[test]
fn three_turns_share_a_wire_despite_delayed_unload_events() {
    let mut replies = numbered_turn(0);
    let mut second = numbered_turn(1);
    second.insert(
        0,
        notice(
            "thread/status/changed",
            json!({"threadId":"session-0","status":{"type":"notLoaded"}}),
        ),
    );
    second.insert(9, notice("thread/closed", json!({"threadId":"session-0"})));
    replies.extend(second);
    let mut third = numbered_turn(2);
    third.insert(
        5,
        notice(
            "thread/status/changed",
            json!({"threadId":"session-1","status":{"type":"notLoaded"}}),
        ),
    );
    third.insert(6, notice("thread/closed", json!({"threadId":"session-1"})));
    replies.extend(third);
    let (result, sent) = mock(replies, |rpc| {
        for _ in 0..3 {
            let mut next = Rpc::new(rpc.wire, rpc.req);
            assert_eq!(
                next.complete(Path::new("work"), "first", "instructions", "input")?,
                "reply"
            );
        }
        Ok(())
    });
    result.unwrap();
    for (n, chunk) in sent.as_chunks::<7>().0.iter().enumerate() {
        assert_eq!(chunk[6]["method"], "thread/unsubscribe");
        assert_eq!(chunk[6]["params"]["threadId"], format!("session-{n}"));
    }
    assert_eq!(sent.len(), 21);
}

#[test]
fn only_terminal_events_for_finished_threads_can_cross_turns() {
    for unexpected in [
        notice("thread/closed", json!({"threadId":"unknown"})),
        notice(
            "thread/status/changed",
            json!({"threadId":"session","status":{"type":"active"}}),
        ),
        notice(
            "item/started",
            json!({"threadId":"session","item":{"type":"commandExecution"}}),
        ),
    ] {
        let mut replies = turn();
        replies.insert(15, unexpected);
        assert!(run_turn(replies).0.is_err());
    }
}
