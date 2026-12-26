use super::*;
use std::io::Cursor;

fn request() -> Value {
    json!({"mode":"chatgpt","model":MODEL,"instructions":"Provide a contribution.",
        "input":{"action":"contribute","objective":"private synthetic brief"}})
}

fn fixture(home: &Path) -> Vec<Value> {
    let mut features = json!({});
    for feature in DISABLED {
        features[feature] = json!(false);
    }
    let config = json!({
        "model_provider":PROVIDER, "model":MODEL, "features":features, "mcp_servers":{},
        "approval_policy":"never","sandbox_mode":"read-only","web_search":"disabled",
        "chatgpt_base_url":"https://chatgpt.com/backend-api/",
        "model_providers":{PROVIDER:{
            "name":"OpenAI","requires_openai_auth":true,"wire_api":"responses","base_url":null,
            "supports_websockets":false,"request_max_retries":0,"stream_max_retries":0,
            "supports_standalone_web_search":false
        }}
    });
    let thread = json!({"id":"session","sessionId":"session","ephemeral":true,"model":MODEL,
        "modelProvider":PROVIDER,"cwd":"work","cliVersion":VERSION,
        "turns":[],"environments":[],"path":null,"status":{"type":"idle"}});
    let turn =
        json!({"id":"turn","rootTurnId":"turn","status":"inProgress","items":[],"error":null});
    let text = r#"{"record":{"action":"contribute","text":"A pear tree."}}"#;
    let item =
        json!({"id":"a","type":"agentMessage","text":text,"phase":"final_answer","questions":null});
    let usage =
        json!({"inputTokens":2048,"cachedInputTokens":1024,"outputTokens":45,"totalTokens":2093});
    vec![
        json!({"id":1,"result":{"userAgent":"agentville/0.180.0 (test)","codexHome":home}}),
        json!({"id":2,"result":{"requirements":null}}),
        json!({"id":3,"result":{"config":config}}),
        json!({"id":4,"result":{"authMethod":"chatgpt","authToken":null,"requiresOpenaiAuth":true}}),
        json!({"id":5,"result":{"account":{"type":"chatgpt"},"requiresOpenaiAuth":true,
            "workspaceRouting":{"backendOrigin":"https://chatgpt.com"}}}),
        json!({"id":6,"result":{"thread":thread,"isolatedDynamicTools":true,"instructionSources":[],
            "model":MODEL,"modelProvider":PROVIDER,"approvalPolicy":"never","cwd":"work",
            "sandbox":{"type":"readOnly","networkAccess":false}}}),
        json!({"method":"thread/started","params":{"thread":thread}}),
        json!({"id":7,"result":{"turn":turn}}),
        json!({"method":"turn/started","params":{"threadId":"session","turn":turn}}),
        json!({"method":"item/started","params":{"threadId":"session","turnId":"turn","item":item}}),
        json!({"method":"item/completed","params":{"threadId":"session","turnId":"turn","item":item}}),
        json!({"method":"rawResponseItem/completed","params":{"threadId":"session","turnId":"turn",
            "item":{"type":"message","id":"a","role":"assistant","phase":"final_answer",
                "content":[{"type":"output_text","text":text}]}}}),
        json!({"method":"rawResponse/completed","params":{"threadId":"session","turnId":"turn","usage":usage}}),
        json!({"method":"thread/tokenUsage/updated","params":{"threadId":"session","turnId":"turn",
            "tokenUsage":{"total":usage,"last":usage}}}),
        json!({"method":"turn/completed","params":{"threadId":"session",
            "turn":{"id":"turn","rootTurnId":"turn","status":"completed","error":null,"items":[item]}}}),
    ]
}

fn exchange(change: impl FnOnce(&mut Vec<Value>)) -> (Result<Value>, Vec<Value>) {
    exchange_for(&request(), change)
}

fn exchange_for(req: &Value, change: impl FnOnce(&mut Vec<Value>)) -> (Result<Value>, Vec<Value>) {
    let home = tempfile::tempdir().unwrap();
    let mut messages = fixture(home.path());
    change(&mut messages);
    let mut sent = Vec::new();
    let mut stream = Cursor::new(
        messages
            .into_iter()
            .map(|m| format!("{m}\n"))
            .collect::<String>(),
    );
    let mut rpc = Rpc {
        routing_ready: false,
        stdin: &mut sent,
        reader: &mut stream,
        authorize: &|| Ok(()),
    };
    let result = rpc.exchange(home.path(), Path::new("work"), req);
    let requests = std::str::from_utf8(&sent)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (result, requests)
}

pub(crate) fn fixture_record(request: &Value, record: &Value) -> Result<Value> {
    exchange_for(request, |messages| {
        set_answer(messages, &json!({"record":record}).to_string());
    })
    .0
}

fn set_answer(messages: &mut [Value], text: &str) {
    messages[9]["params"]["item"]["text"] = json!(text);
    messages[10]["params"]["item"]["text"] = json!(text);
    messages[11]["params"]["item"]["content"][0]["text"] = json!(text);
    messages[14]["params"]["turn"]["items"][0]["text"] = json!(text);
}

#[test]
fn sends_one_turn_after_preflight_and_reconciles_counts() {
    let (result, sent) = exchange(|_| {});
    assert_eq!(
        result.unwrap(),
        json!({"answer":{"action":"contribute","text":"A pear tree."},
        "usage":{"inputTokens":2048,"cachedInputTokens":1024,"outputTokens":45}})
    );
    assert_eq!(
        sent.iter()
            .map(|v| v["method"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "initialize",
            "initialized",
            "configRequirements/read",
            "config/read",
            "getAuthStatus",
            "account/read",
            "thread/start",
            "turn/start"
        ]
    );
    assert_eq!(
        sent[4]["params"],
        json!({"includeToken":false,"refreshToken":false})
    );
    assert_eq!(sent[5]["params"], json!({"refreshToken":false}));
    let start = &sent[6]["params"];
    for option in ["isolatedDynamicTools", "experimentalRawEvents", "ephemeral"] {
        assert_eq!(start[option], true);
    }
    assert_eq!(start["dynamicTools"], json!([]));
    assert_eq!(start["environments"], json!([]));
    assert_eq!(start["allowProviderModelFallback"], false);
    assert!(
        !json!(&sent[..7])
            .to_string()
            .contains("private synthetic brief")
    );
    let turn = &sent[7]["params"];
    assert!(
        turn["input"]
            .to_string()
            .contains("private synthetic brief")
    );
    let choices = &turn["outputSchema"]["properties"]["record"]["anyOf"];
    assert_eq!(choices[0]["required"], json!(["action", "text"]));
    assert_eq!(
        choices[1]["properties"]["action"]["enum"],
        json!(["blocked"])
    );
    assert_eq!(choices[0]["additionalProperties"], false);
}

#[test]
fn missing_isolation_or_unsafe_startup_never_sends_the_brief() {
    for (path, bad) in [
        ("/0/result/userAgent", json!("agentville/0.181.0 (test)")),
        ("/1/result/requirements", json!({"hooks":{}})),
        (
            "/2/result/config/model_providers/agentville/base_url",
            json!("https://example.invalid"),
        ),
        (
            "/2/result/config/model_providers/agentville/request_max_retries",
            json!(2),
        ),
        ("/2/result/config/features/hooks", json!(true)),
        ("/2/result/config/mcp_servers", json!({"custom":{}})),
        ("/3/result/authMethod", json!("personalAccessToken")),
        ("/4/result/account/type", json!("apiKey")),
        (
            "/4/result/workspaceRouting/backendOrigin",
            json!("https://example.invalid"),
        ),
        ("/5/result/isolatedDynamicTools", json!(false)),
        ("/5/result/thread/ephemeral", json!(false)),
        ("/5/result/thread/environments", json!([{}])),
        ("/5/result/model", json!("other")),
        ("/5/result/modelProvider", json!("other")),
        ("/5/result/approvalPolicy", json!("on-request")),
        ("/5/result/sandbox/networkAccess", json!(true)),
        ("/6/params/thread/id", json!("wrong")),
    ] {
        let (result, sent) = exchange(|msgs| {
            let mut values = Value::Array(std::mem::take(msgs));
            *values.pointer_mut(path).unwrap() = bad;
            *msgs = values.as_array_mut().unwrap().split_off(0);
        });
        assert!(result.is_err(), "{path}");
        assert!(
            !json!(sent).to_string().contains("private synthetic brief"),
            "{path}"
        );
    }
    let (result, sent) = exchange(|msgs| {
        msgs[5]["result"]
            .as_object_mut()
            .unwrap()
            .remove("isolatedDynamicTools");
    });
    assert!(result.is_err());
    assert_eq!(sent.last().unwrap()["method"], "thread/start");
}

#[test]
fn rejects_tool_attempts_questions_and_malformed_or_uncorrelated_turns() {
    for method in [
        "item/tool/requestUserInput",
        "item/commandExecution/requestApproval",
        "hook/started",
        "model/rerouted",
        "error",
        "rawResponseItem/completed",
        "item/completed",
    ] {
        let (result, sent) = exchange(|msgs| {
            msgs.insert(
                9,
                json!({"method":method,"params":{"threadId":"session","turnId":"turn",
            "item":{"type":"function_call","name":"request_user_input"}}}),
            )
        });
        assert!(result.is_err(), "{method}");
        assert_eq!(sent.len(), 8);
    }
    for path in [
        "/7/id",
        "/8/params/threadId",
        "/10/params/turnId",
        "/10/params/item/questions",
        "/11/params/item/content/0/text",
        "/12/params/usage/inputTokens",
        "/13/params/tokenUsage/last/cachedInputTokens",
        "/14/params/turn/id",
        "/14/params/turn/status",
        "/14/params/turn/items",
    ] {
        let (result, _) = exchange(|msgs| {
            let mut values = Value::Array(std::mem::take(msgs));
            *values.pointer_mut(path).unwrap() = json!("unexpected");
            *msgs = values.as_array_mut().unwrap().split_off(0);
        });
        assert!(result.is_err(), "{path}");
    }
    let (result, sent) = exchange(|msgs| {
        msgs.insert(
            4,
            json!({"id":6,"method":"account/chatgptAuthTokens/refresh","params":{}}),
        )
    });
    assert!(result.is_err());
    assert_eq!(sent.last().unwrap()["method"], "account/read");
}

#[test]
fn non_null_agent_questions_reject_otherwise_valid_text() {
    for questions in [json!([]), json!([{"question":"Who owns the orchard?"}])] {
        for indices in [&[9, 10][..], &[9], &[10]] {
            let (result, sent) = exchange(|messages| {
                for &index in indices {
                    messages[index]["params"]["item"]["questions"] = questions.clone();
                }
                // Keep the final item identical so a mismatch cannot cause rejection.
                messages[14]["params"]["turn"]["items"][0] = messages[10]["params"]["item"].clone();
            });
            assert_eq!(result.unwrap_err().to_string(), INVALID);
            assert_eq!(sent.len(), 8);
        }
    }
}

#[test]
fn rejects_unsafe_config_without_editing_it() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("config.toml");
    fs::write(
        &file,
        "model = 'default'\n[projects.sample]\ntrust_level = 'trusted'",
    )
    .unwrap();
    check_home(home.path()).unwrap();
    for text in [
        "[hooks]",
        "[mcp_servers.example]",
        "[model_providers.agentville]",
        "forced_login_method='api'",
        "chatgpt_base_url='https://example.invalid'",
        "invalid configuration",
    ] {
        fs::write(&file, text).unwrap();
        assert_eq!(check_home(home.path()).unwrap_err().to_string(), CONFIG);
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    fs::remove_file(file).unwrap();
    fs::write(home.path().join(".env"), "").unwrap();
    assert!(check_home(home.path()).is_err());
}

#[cfg(unix)]
#[test]
fn timeout_and_cancellation_reap_hung_child() {
    use std::os::unix::process::CommandExt;
    for stop in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut cmd = Command::new("/bin/sh");
        cmd.env_clear()
            .process_group(0)
            .current_dir(dir.path())
            .args(["-c", "echo $$ > child; exec /bin/sleep 20"]);
        if stop {
            let flag = cancel.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(150));
                flag.store(true, std::sync::atomic::Ordering::Release);
            });
        }
        let limit = Duration::from_millis(if stop { 5000 } else { 150 });
        let result = run(
            cmd,
            dir.path().into(),
            dir.path().into(),
            &request(),
            &cancel,
            limit,
        );
        assert_eq!(
            result.unwrap_err().to_string(),
            if stop {
                "Turn cancelled."
            } else {
                "Codex turn timed out."
            }
        );
        let pid = fs::read_to_string(dir.path().join("child"))
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap();
        // SAFETY: signal zero checks existence without sending a signal.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    }
}

#[test]
fn notifications_can_race_turn_ack_but_cannot_change_its_id() {
    for wrong in [false, true] {
        let (result, _) = exchange(|msgs| {
            let mut ack = msgs.remove(7);
            if wrong {
                ack["result"]["turn"]["id"] = json!("another");
                ack["result"]["turn"]["rootTurnId"] = json!("another");
            }
            msgs.insert(11, ack);
        });
        assert_eq!(result.is_err(), wrong);
    }
}

fn assert_variant(choice: &Value, action: &str, fields: &[&str]) {
    let properties = &choice["properties"];
    assert_eq!(properties["action"]["enum"], json!([action]));
    assert_eq!(properties.as_object().unwrap().len(), fields.len());
    assert!(fields.iter().all(|key| properties.get(key).is_some()));
    assert_eq!(choice["required"], json!(fields), "{action}");
    assert_eq!(choice["additionalProperties"], false);
}

#[test]
fn each_turn_schema_only_offers_its_action_and_an_explicit_block() -> Result<()> {
    let board = &["action", "decision", "goal", "integrator", "tasks"][..];
    for (action, fields) in [
        ("plan", &["action", "agenda", "reviewer", "text", "to"][..]),
        ("contribute", &["action", "text"]),
        ("reply", &["action", "replyTo", "text"]),
        ("receive", &["action", "message"]),
        ("decide", board),
        ("replan", board),
        ("work", &["action", "artifact"]),
        ("integrate", &["action", "result"]),
        ("check", &["action", "pass", "revision", "text"]),
        ("verdict", &["action", "complete", "revision", "text"]),
    ] {
        let mut req = request();
        req["input"]["action"] = json!(action);
        let (result, sent) = exchange_for(&req, |messages| {
            set_answer(
                messages,
                r#"{"record":{"action":"blocked","reason":"Missing evidence"}}"#,
            );
        });
        assert_eq!(
            result?["answer"],
            json!({"action":"blocked","reason":"Missing evidence"}),
            "{action}"
        );
        assert_eq!(sent.len(), 8);
        let schema = &sent[7]["params"]["outputSchema"];
        let choices = schema["properties"]["record"]["anyOf"].as_array().unwrap();
        assert_eq!(choices.len(), 2, "{action}");
        assert_variant(&choices[0], action, fields);
        assert_variant(&choices[1], "blocked", &["action", "reason"]);
    }
    Ok(())
}

#[test]
fn rejects_contribution_without_text_even_when_peer_mail_is_allowed() {
    let mut req = request();
    req["input"]["canSend"] = json!(true);
    let record = crate::tests::orchard_contribution_without_text();
    let (result, sent) = exchange_for(&req, |messages| {
        set_answer(messages, &json!({"record":record}).to_string());
    });
    assert_eq!(
        result.unwrap(),
        json!({"rejected":"fields",
        "usage":{"inputTokens":2048,"cachedInputTokens":1024,"outputTokens":45}})
    );
    assert_eq!(sent.len(), 8);
    let choices = &sent[7]["params"]["outputSchema"]["properties"]["record"]["anyOf"];
    assert_eq!(choices.as_array().unwrap().len(), 3);
    assert_variant(&choices[0], "contribute", &["action", "text"]);
    assert_variant(&choices[1], "blocked", &["action", "reason"]);
    assert_variant(&choices[2], "contribute", &["action", "mail", "text"]);
}

#[test]
fn only_isolated_team_records_are_eligible_for_correction() {
    for (text, issue) in [
        (r#"{"record":{"action":"blocked"}}"#, "reason"),
        (
            r#"{"record":{"action":"contribute","text":"OK","artifact":"extra"}}"#,
            "fields",
        ),
        (r#"{"record":{"action":"contribute"}}"#, "fields"),
        (
            r#"{"record":{"action":"work","artifact":"wrong action"}}"#,
            "fields",
        ),
    ] {
        let (result, sent) = exchange(|msgs| set_answer(msgs, text));
        let envelope = result.unwrap();
        assert_eq!(envelope["rejected"], issue);
        assert!(envelope.get("answer").is_none());
        assert_eq!(sent.len(), 8);
    }
    for text in [
        r#"{"record":{"action":"blocked","tool":"shell"}}"#,
        r#"{"record":{"action":"blocked"}} trailing text"#,
        r#"{"record":{"action":"blocked"},"request_user_input":{}}"#,
        r#"{"record":{"action":"contribute","mail":{"questions":[]}}}"#,
        r#"{"record":{"action":"ask_user"}}"#,
    ] {
        assert!(exchange(|msgs| set_answer(msgs, text)).0.is_err());
    }
}

#[test]
fn rejects_truncated_or_oversized_input_and_checks_cancellation_before_write() {
    for invalid in [
        b"{}".to_vec(),
        vec![b' '; 512 * 1024 + 1],
        b"bad json\n".to_vec(),
    ] {
        let mut sent = Vec::new();
        let mut reader = Cursor::new(invalid);
        let mut rpc = Rpc {
            routing_ready: false,
            stdin: &mut sent,
            reader: &mut reader,
            authorize: &|| bail!("Cancelled"),
        };
        assert!(rpc.read().is_err());
        assert!(rpc.send(json!({"method":"turn/start"})).is_err());
        assert!(sent.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn private_workspace_is_removed_on_drop() {
    use std::os::unix::fs::PermissionsExt;
    let dir = workspace().unwrap();
    let path = dir.path().to_owned();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    drop(dir);
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn launcher_passes_only_isolated_settings_and_no_credentials() -> Result<()> {
    let home = workspace()?;
    let dir = workspace()?;
    let host = Host {
        executable: PathBuf::from("/bin/sh"),
        home: home.path().to_owned(),
    };
    let cmd = host.isolated_command(dir.path())?;
    assert_eq!(cmd.get_current_dir(), Some(dir.path()));
    let args = cmd
        .get_args()
        .map(|a| a.to_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(&args[..3], &["app-server", "--stdio", "--strict-config"]);
    for flag in [
        "model_providers.agentville.requires_openai_auth=true",
        "model_providers.agentville.request_max_retries=0",
        "model_providers.agentville.stream_max_retries=0",
        "model_providers.agentville.supports_websockets=false",
        "features.hooks=false",
        "features.auth_elicitation=false",
    ] {
        assert!(args.contains(&flag), "{flag}");
    }
    assert!(
        !args
            .iter()
            .any(|a| a.contains("base_url") || a.contains("forced_login") || a.contains("token"))
    );
    assert!(cmd.get_envs().all(|(key, _)| matches!(
        key.to_str(),
        Some(
            "HOME"
                | "CODEX_HOME"
                | "CODEX_SQLITE_HOME"
                | "CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED"
                | "PATH"
                | "RUST_LOG"
        )
    )));
    assert_eq!(failure(&anyhow::anyhow!(ACCOUNT)), ACCOUNT);
    assert!(!failure(&anyhow::anyhow!("private test details")).contains("private test details"));
    Ok(())
}

fn routing_ready() -> Value {
    json!({"method":"account/updated","emittedAtMs":1,"params":{
        "authMode":"chatgpt","planType":"plus","reason":"workspaceRoutingReady"
    }})
}

#[test]
fn routing_discovery_can_finish_on_either_side_of_account_read() {
    for index in [1, 4, 5, 6, 9] {
        let (result, sent) = exchange(|messages| messages.insert(index, routing_ready()));
        assert_eq!(result.unwrap()["answer"]["action"], "contribute");
        assert_eq!(
            sent.iter()
                .filter(|r| r["method"] == "account/read")
                .count(),
            1
        );
        assert_eq!(
            sent.iter().filter(|r| r["method"] == "turn/start").count(),
            1
        );
    }
}

#[test]
fn readiness_cannot_replace_account_checks_or_mask_account_changes() {
    for key in ["authMethod", "type", "backendOrigin"] {
        let (result, sent) = exchange(|messages| {
            let field = match key {
                "authMethod" => &mut messages[3]["result"]["authMethod"],
                "type" => &mut messages[4]["result"]["account"]["type"],
                _ => &mut messages[4]["result"]["workspaceRouting"]["backendOrigin"],
            };
            *field = json!("wrong");
            messages.insert(3, routing_ready());
        });
        assert!(result.is_err());
        assert!(!json!(sent).to_string().contains("private synthetic brief"));
    }
    for (key, value) in [
        ("authMode", json!("apikey")),
        ("authMode", json!("chatgptAuthTokens")),
        ("authMode", Value::Null),
        ("reason", Value::Null),
        ("reason", json!("unknown")),
        ("planType", json!({"request":"change"})),
        ("planType", json!("custom")),
        ("accountId", json!("other")),
        ("backendOrigin", json!("https://example.invalid")),
    ] {
        let mut notice = routing_ready();
        notice["params"][key] = value;
        for index in [4, 5, 9] {
            let (result, sent) = exchange(|messages| messages.insert(index, notice.clone()));
            assert!(result.is_err(), "{key}");
            if index < 9 {
                assert!(!json!(sent).to_string().contains("private synthetic brief"));
            }
        }
    }
    let (result, sent) = exchange(|messages| {
        messages.insert(4, routing_ready());
        messages.insert(6, routing_ready());
    });
    assert!(result.is_err());
    assert!(!json!(sent).to_string().contains("private synthetic brief"));
    let (result, sent) = exchange(|messages| {
        let mut request = routing_ready();
        request["id"] = json!(5);
        messages.insert(4, request);
    });
    assert!(result.is_err());
    assert_eq!(sent.last().unwrap()["method"], "account/read");
}

#[test]
fn streamed_reasoning_and_completed_text_preserve_only_the_answer_and_usage() {
    let (result, _) = exchange(|messages| {
        let raw = &mut messages[11]["params"]["item"];
        raw["status"] = json!("completed");
        raw["content"][0]["annotations"] = json!([]);
        raw["content"][0]["logprobs"] = json!([]);
        let text = messages[10]["params"]["item"]["text"].clone();
        messages[9]["params"]["item"]["text"] = json!("");
        messages.insert(
            10,
            json!({"method":"item/agentMessage/delta",
            "params":{"threadId":"session","turnId":"turn","itemId":"a","delta":text}}),
        );
        let event = |method: &str, mut params: Value| {
            params["threadId"] = json!("session");
            params["turnId"] = json!("turn");
            json!({"method":method,"params":params})
        };
        messages.splice(9..9, [
            event("turn/moderationMetadata", json!({"metadata":{"presentation":"inline"}})),
            event("item/started", json!({"item":{"type":"reasoning","id":"rs","summary":[],"content":[]}})),
            event("item/reasoning/summaryPartAdded",json!({"itemId":"rs","summaryIndex":0})),
            event("item/reasoning/summaryTextDelta",json!({"itemId":"rs","summaryIndex":0,"delta":"synthetic"})),
            event("item/completed",json!({"item":{"type":"reasoning","id":"rs","summary":["synthetic"],"content":[]}})),
            event("rawResponseItem/completed",json!({"item":{"type":"reasoning","id":"rs",
                "summary":[{"type":"summary_text","text":"synthetic"}],"content":null,"encrypted_content":"opaque"}})),
        ]);
    });
    assert_eq!(
        result.unwrap(),
        json!({"answer":{"action":"contribute","text":"A pear tree."},
        "usage":{"inputTokens":2048,"cachedInputTokens":1024,"outputTokens":45}})
    );
}

#[test]
fn provider_metadata_cannot_hide_an_incomplete_or_mixed_response() {
    for (field, value) in [
        ("status", json!("in_progress")),
        ("annotations", json!([{"type":"url_citation"}])),
        ("logprobs", json!({})),
        ("tool_call", json!({})),
    ] {
        let (result, _) = exchange(|messages| {
            let raw = &mut messages[11]["params"]["item"];
            if field == "status" {
                raw[field] = value;
            } else {
                raw["content"][0][field] = value;
            }
        });
        assert!(result.is_err(), "{field}");
    }
    let (result, _) = exchange(|messages| {
        messages[10]["params"]["item"]["moderation"] = json!({"moderated":true});
        messages[14]["params"]["turn"]["items"][0] = messages[10]["params"]["item"].clone();
    });
    assert!(result.is_err());
    let (result, _) = exchange(|messages| {
        messages.insert(9,json!({"method":"turn/moderationMetadata","params":{"threadId":"session","turnId":"turn",
            "metadata":{"presentation":"inline","final_answer_moderation":{"moderated":true}}}}));
    });
    assert!(result.is_err());
}

fn moderation_notice(metadata: Value) -> Value {
    json!({"method":"turn/moderationMetadata","params":{
        "threadId":"session","turnId":"turn","metadata":metadata
    }})
}

#[test]
fn opaque_moderation_metadata_and_encrypted_fields_never_become_output_or_requests() {
    let (answer, requests) = exchange(|_| {});
    for metadata in [
        Value::Null,
        json!("opaque"),
        json!([{"method":"item/tool/requestUserInput","id":42}]),
        json!({"generation":{"private":"synthetic details"},
               "final_answer_moderation":{"item_id":"a","moderated":false,"display":null},
               "record":{"action":"blocked"}}),
    ] {
        let (result, sent) = exchange(|messages| {
            messages[10]["params"]["item"]["moderation"] = json!({
                "moderated":false,"display":null,"promptWellbeingResults":[
                    {"inputItemId":"input","labels":[],"scores":{"synthetic":0.1}}
                ]
            });
            messages[14]["params"]["turn"]["items"][0] = messages[10]["params"]["item"].clone();
            messages[11]["params"]["item"]["encrypted_content"] = json!("synthetic opaque bytes");
            messages.insert(10, moderation_notice(metadata));
        });
        assert_eq!(&result.unwrap(), answer.as_ref().unwrap());
        assert_eq!(sent, requests);
    }
}

#[test]
fn moderation_notifications_require_correlated_envelopes_and_cannot_override_restrictions() {
    let notice = moderation_notice(json!({"generation":{}}));
    let mut missing = notice.clone();
    missing["params"]
        .as_object_mut()
        .unwrap()
        .remove("metadata");
    let mut invalid = vec![missing];
    for (field, value) in [
        ("threadId", json!("other")),
        ("turnId", json!("other")),
        ("item", json!({"type":"function_call"})),
    ] {
        let mut changed = notice.clone();
        changed["params"][field] = value;
        invalid.push(changed);
    }
    for (field, value) in [("id", json!(123)), ("method", json!("turn/otherMetadata"))] {
        let mut changed = notice.clone();
        changed[field] = value;
        invalid.push(changed);
    }
    for event in invalid {
        let (result, _) = exchange(|messages| messages.insert(10, event));
        assert!(result.is_err());
    }
    for decision in [
        json!({"moderated":true,"display":null}),
        json!({"moderated":false,"display":{"version":1,"mode":"hide"}}),
        json!({"moderated":false,"display":{"version":1,"mode":"block"}}),
    ] {
        let (result, _) = exchange(|messages| {
            messages[10]["params"]["item"]["moderation"] = decision.clone();
            messages[14]["params"]["turn"]["items"][0] = messages[10]["params"]["item"].clone();
            messages.insert(10, notice.clone());
        });
        assert!(result.is_err());
        let (result, _) = exchange(|messages| {
            let mut marker = decision;
            marker["item_id"] = json!("a");
            messages.insert(
                10,
                moderation_notice(json!({"final_answer_moderation":marker})),
            );
        });
        assert!(result.is_err());
    }
}

#[test]
fn config_warning_stops_preflight_or_turn_without_exposing_diagnostics() {
    for index in [1, 10] {
        let (result, sent) = exchange(|messages| {
            messages.insert(
                index,
                json!({"method":"configWarning","params":{"summary":"private diagnostic"}}),
            );
        });
        let error = result.unwrap_err();
        assert_eq!(error.to_string(), CONFIG);
        assert_eq!(failure(&error), CONFIG);
        if index == 1 {
            assert!(!json!(sent).to_string().contains("private synthetic brief"));
        }
    }
}

#[test]
fn invalid_delivery_or_moderation_stops_the_turn() {
    for (field, value) in [
        ("delivery", json!("async")),
        ("moderation", json!({"moderated":"false"})),
        (
            "moderation",
            json!({"moderated":false,"display":{"mode":"unknown"}}),
        ),
    ] {
        let (result, _) = exchange(|messages| {
            messages[10]["params"]["item"][field] = value;
            messages[14]["params"]["turn"]["items"][0] = messages[10]["params"]["item"].clone();
        });
        assert!(result.is_err(), "{field}");
    }
}

#[test]
fn encrypted_metadata_cannot_replace_plaintext_or_introduce_an_action() {
    for field in [
        "encrypted_content",
        "content",
        "tool_calls",
        "recipient",
        "channel",
    ] {
        let (result, _) = exchange(|messages| {
            let raw = &mut messages[11]["params"]["item"];
            raw["encrypted_content"] = json!("opaque");
            raw[field] = match field {
                "encrypted_content" => json!({"call":"synthetic"}),
                "content" => json!([{"type":"encrypted_content","encrypted_content":"opaque"}]),
                _ => json!("unexpected"),
            };
        });
        assert!(result.is_err(), "{field}");
    }
    let (result, _) = exchange(|messages| {
        let raw = &mut messages[11]["params"]["item"];
        raw["encrypted_content"] = json!("opaque");
        raw["content"][0]["text"] = json!("different");
    });
    assert!(result.is_err());
}

#[test]
fn repository_queries_and_edits_are_closed_records_only() {
    for (action, answer, valid) in [
        (
            "plan",
            json!({"action":"inspect","queries":[{"kind":"list","query":"","start":1}]}),
            true,
        ),
        (
            "work",
            json!({"action":"work","finish":true,"artifact":"Fixed.","edits":[{"op":"edit","path":"src/lib.rs","before":"1","after":"2"}]}),
            true,
        ),
        (
            "work",
            json!({"action":"work","finish":true,"artifact":"Fixed.","edits":[],"mail":{"to":"peer","text":"Check usage."}}),
            true,
        ),
        (
            "work",
            json!({"action":"inspect","queries":[{"kind":"shell","query":"run","start":1}]}),
            false,
        ),
        (
            "work",
            json!({"action":"work","finish":true,"artifact":"Fixed.","edits":[],"tool":"run"}),
            false,
        ),
        (
            "plan",
            json!({"action":"inspect","queries":[],"request_user_input":true}),
            false,
        ),
        ("check", json!({"action":"more","text":"Sound."}), true),
        ("verdict", json!({"action":"more","text":"Sound."}), false),
    ] {
        let mut req = request();
        req["input"] = json!({"action":action,"repository":true,"canSend":true,"moreDiff":true});
        let (result, _) = exchange_for(&req, |msgs| {
            set_answer(msgs, &json!({"record":answer}).to_string())
        });
        if action == "verdict" {
            assert_eq!(result.unwrap()["rejected"], "fields");
        } else {
            assert_eq!(result.is_ok(), valid, "{answer}");
        }
    }
}

#[test]
fn repository_decisions_bind_each_active_owner_exactly_once() -> Result<()> {
    let uuid = || json!(uuid::Uuid::new_v4().to_string());
    for (action, n) in [("decide", 2), ("replan", 3)] {
        let mut req = request();
        let mut owners = json!({});
        let mut tasks = json!({});
        let mut expected = vec![];
        for i in 1..=n {
            let slot = format!("owner{i}");
            owners[&slot] = uuid();
            tasks[&slot] = json!(format!("Fix src/file{i}"));
            expected.push(json!({"agent":owners[&slot],"task":tasks[&slot]}));
        }
        req["input"] = json!({"repository":true,"action":action,"chief":uuid(),"reviewer":uuid(),"owners":owners});
        let record = json!({"action":action,"decision":"Split","goal":"Repair","integrator":owners["owner2"],"tasks":tasks});
        let exchange = |record: &Value| {
            exchange_for(&req, |msgs| {
                set_answer(msgs, &json!({"record":record}).to_string())
            })
        };
        let (result, sent) = exchange(&record);
        let fields =
            &sent[7]["params"]["outputSchema"]["properties"]["record"]["anyOf"][0]["properties"];
        assert_eq!(
            fields["tasks"]["required"],
            json!(owners.as_object().unwrap().keys().collect::<Vec<_>>())
        );
        assert_eq!(fields["tasks"]["additionalProperties"], false);
        assert_eq!(
            fields["integrator"]["enum"],
            json!(owners.as_object().unwrap().values().collect::<Vec<_>>())
        );
        let answer = &result?["answer"];
        assert_eq!(answer["tasks"], json!(expected));
        assert_eq!(answer["integrator"], owners["owner2"]);
        for bad in [
            uuid(),
            req["input"]["chief"].clone(),
            req["input"]["reviewer"].clone(),
            json!("owner2"),
        ] {
            let mut invalid = record.clone();
            invalid["integrator"] = bad;
            assert_eq!(exchange(&invalid).0?["rejected"], "assignment");
        }
        let mut invalid = record.clone();
        invalid["tasks"].as_object_mut().unwrap().remove("owner1");
        assert_eq!(exchange(&invalid).0?["rejected"], "assignment");
        invalid["tasks"]["owner4"] = json!("Unassigned");
        assert_eq!(exchange(&invalid).0?["rejected"], "assignment");
        for alternate in [
            json!({"action":"inspect","queries":[{"kind":"list","query":"","start":1}]}),
            json!({"action":"blocked","reason":"Need more context."}),
        ] {
            assert_eq!(exchange(&alternate).0?["answer"], alternate);
        }
    }
    Ok(())
}
