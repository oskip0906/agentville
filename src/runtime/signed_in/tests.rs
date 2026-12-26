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
        stdin: &mut sent,
        reader: &mut stream,
        authorize: &|| Ok(()),
    };
    let result = rpc.exchange(home.path(), Path::new("work"), &request());
    let requests = std::str::from_utf8(&sent)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (result, requests)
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

#[test]
fn accepts_only_the_requested_action_or_blocked_without_repairs() {
    for text in [
        r#"{"record":{"action":"blocked"}}"#,
        r#"{"record":{"action":"contribute","text":"OK","artifact":"extra"}}"#,
        r#"{"record":{"action":"contribute"}}"#,
        r#"{"record":{"action":"work","artifact":"wrong action"}}"#,
        r#"{"record":{"action":"blocked","tool":"shell"}}"#,
        r#"{"record":{"action":"blocked"}} trailing text"#,
        r#"{"record":{"action":"blocked"},"request_user_input":{}}"#,
    ] {
        let (result, sent) = exchange(|msgs| {
            msgs[10]["params"]["item"]["text"] = json!(text);
            msgs[11]["params"]["item"]["content"][0]["text"] = json!(text);
            msgs[14]["params"]["turn"]["items"][0]["text"] = json!(text);
        });
        assert_eq!(result.is_ok(), text == r#"{"record":{"action":"blocked"}}"#);
        assert_eq!(sent.len(), 8);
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
