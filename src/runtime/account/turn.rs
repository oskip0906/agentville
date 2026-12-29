//! Enforce the same pinned raw-event and final-message checks as signed_in,
//! returning the single text reply directly to the provider caller.
use super::protocol::{identifier as id, same_path};
use super::*;

fn settings(v: &Value, cwd: &Path, model: &str, sandbox: &str) -> Result<()> {
    ensure!(
        v["model"] == model
            && v["modelProvider"] == "agentville"
            && same_path(&v["cwd"], cwd)
            && v["approvalPolicy"] == "never"
            && v[sandbox] == json!({"type":"readOnly","networkAccess":false}),
        INVALID
    );
    Ok(())
}

fn start_id(turn: &Value) -> Result<&str> {
    let turn_id = id(&turn["id"])?;
    ensure!(
        turn["status"] == "inProgress"
            && turn["error"].is_null()
            && turn["rootTurnId"] == turn_id
            && turn["items"] == json!([]),
        INVALID
    );
    Ok(turn_id)
}

fn raw_answer_text(raw: &Value) -> Result<&str> {
    let Some([part]) = raw["content"].as_array().map(Vec::as_slice) else {
        bail!(INVALID);
    };
    ensure!(
        raw.get("status").is_none_or(|v| v == "completed")
            && (raw["encrypted_content"].is_null() || raw["encrypted_content"].is_string())
            && only_fields(part, &["type", "text", "annotations", "logprobs"])
            && part["type"] == "output_text"
            && ["annotations", "logprobs"].iter().all(|key| {
                part.get(key)
                    .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
            }),
        INVALID
    );
    part["text"]
        .as_str()
        .filter(|s| s.len() <= TEXT_LIMIT)
        .context(INVALID)
}

fn restricted(decision: &Value) -> bool {
    decision["moderated"] == true
        || matches!(decision["display"]["mode"].as_str(), Some("hide" | "block"))
}

fn unmoderated(decision: &Value) -> bool {
    decision.is_null()
        || (only_fields(
            decision,
            &["moderated", "display", "promptWellbeingResults"],
        ) && decision["moderated"] == false
            && (decision["display"].is_null() || decision["display"]["mode"] == "show"))
}

impl Rpc<'_> {
    pub fn complete(
        &mut self,
        cwd: &Path,
        model: &str,
        instructions: &str,
        input: &str,
    ) -> Result<String> {
        self.account(true)?;
        self.preflight()?;
        let cwd_text = cwd.to_str().context(INVALID)?;
        let started = self.call("thread/start",json!({
            "model":model,"modelProvider":"agentville","allowProviderModelFallback":false,
            "cwd":cwd_text,"approvalPolicy":"never","sandbox":"read-only",
            "isolatedDynamicTools":true,"ephemeral":true,"dynamicTools":[],"environments":[],
            "experimentalRawEvents":true,
            "baseInstructions":"You are a text-only AgentVille assistant. Never use tools, access files, request permissions or delegate.",
            "developerInstructions":instructions
        }))?;
        settings(&started, cwd, model, "sandbox")?;
        let thread = &started["thread"];
        let session = id(&thread["id"])?;
        ensure!(
            started["isolatedDynamicTools"] == true
                && !self.wire.retired.iter().any(|id| id == session)
                && started["instructionSources"] == json!([])
                && started["runtimeWorkspaceRoots"] == json!([])
                && thread["sessionId"] == session
                && thread["ephemeral"] == true
                && thread["model"] == model
                && thread["modelProvider"] == "agentville"
                && thread["cliVersion"] == "0.180.0"
                && same_path(&thread["cwd"], cwd)
                && thread["environments"] == json!([])
                && thread["turns"] == json!([])
                && thread["path"].is_null()
                && thread["status"]["type"] == "idle",
            INVALID
        );
        let notice = self.next()?;
        ensure!(
            notice["method"] == "thread/started" && notice["params"]["thread"] == *thread,
            INVALID
        );
        let request = self.start(
            "turn/start",
            json!({
                "threadId":session,"model":model,"environments":[],
                "input":[{"type":"text","text":input}]
            }),
        )?;
        let text = self.finish(request, session, cwd, model)?;
        if self.wire.retired.len() == 32 {
            self.wire.retired.pop_front();
        }
        self.wire.retired.push_back(session.to_owned());
        let reply = self.call("thread/unsubscribe", json!({"threadId":session}))?;
        ensure!(reply["status"] == "unsubscribed", INVALID);
        Ok(text)
    }

    fn finish(&mut self, request: u64, session: &str, cwd: &Path, model: &str) -> Result<String> {
        // stdio notifications may race the turn/start response. Require both
        // IDs to agree even if the start event arrives first.
        let mut ack = None;
        let mut started = None;
        let mut message = None;
        let mut answer = None;
        let mut raw = None;
        let mut usage = None;
        let mut verified = false;
        loop {
            let msg = self.next()?;
            if msg["id"] == request && ack.is_none() {
                let turn = &msg["result"]["turn"];
                ack = Some(start_id(turn)?.to_owned());
                ensure!(started.is_none() || started == ack, INVALID);
                continue;
            }
            let p = &msg["params"];
            ensure!(p["threadId"] == session, INVALID);
            let method = msg["method"].as_str().context(INVALID)?;
            if method == "thread/settings/updated" {
                ensure!(p["threadSettings"]["environments"] == json!([]), INVALID);
                settings(&p["threadSettings"], cwd, model, "sandboxPolicy")?;
                continue;
            }
            if method == "thread/status/changed" {
                let status = &p["status"];
                ensure!(
                    status["type"] == "idle"
                        || (status["type"] == "active" && status["activeFlags"] == json!([])),
                    INVALID
                );
                continue;
            }
            let turn = &p["turn"];
            if method == "turn/started" && started.is_none() {
                started = Some(start_id(turn)?.to_owned());
                ensure!(ack.is_none() || started == ack, INVALID);
                continue;
            }
            let turn_id = started.as_deref().context(INVALID)?;
            if method == "turn/completed" {
                ensure!(
                    ack == started
                        && turn["id"] == turn_id
                        && turn["rootTurnId"] == turn_id
                        && turn["error"].is_null(),
                    INVALID
                );
            } else {
                ensure!(p["turnId"] == turn_id, INVALID);
            }
            let item = &p["item"];
            match method {
                "turn/moderationMetadata" => {
                    // v2 metadata is arbitrary JSON. A known restriction can
                    // veto the turn, but nothing here can authorize an answer.
                    ensure!(
                        only_fields(p, &["threadId", "turnId", "metadata"])
                            && p.get("metadata").is_some()
                            && !restricted(&p["metadata"]["final_answer_moderation"]),
                        INVALID
                    );
                }
                "item/started" | "item/completed" => match item["type"].as_str() {
                    Some("userMessage" | "reasoning") => (),
                    Some("agentMessage") if answer.is_none() => {
                        ensure!(
                            only_fields(
                                item,
                                &[
                                    "type",
                                    "id",
                                    "text",
                                    "phase",
                                    "questions",
                                    "memoryCitation",
                                    "delivery",
                                    "moderation",
                                    "fileEnvironment",
                                    "startedAtMs",
                                    "completedAtMs"
                                ]
                            ) && item["questions"].is_null()
                                && item["memoryCitation"].is_null()
                                && item["delivery"].is_null()
                                && item["fileEnvironment"].is_null()
                                && unmoderated(&item["moderation"])
                                && (item["phase"].is_null() || item["phase"] == "final_answer"),
                            INVALID
                        );
                        let key = id(&item["id"])?;
                        if method == "item/started" {
                            ensure!(message.is_none(), INVALID);
                            message = Some(key.to_owned());
                        } else {
                            ensure!(message.as_deref() == Some(key), INVALID);
                            answer = Some(item.clone());
                        }
                    }
                    _ => bail!(INVALID),
                },
                "item/agentMessage/delta" => {
                    ensure!(
                        p["delta"].is_string()
                            && message.as_deref() == Some(id(&p["itemId"])?)
                            && answer.is_none(),
                        INVALID
                    );
                }
                "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                    ensure!(p["delta"].is_string(), INVALID);
                }
                "item/reasoning/summaryPartAdded" => (),
                "rawResponseItem/completed" => match item["type"].as_str() {
                    Some("reasoning") => (),
                    Some("message")
                        if matches!(item["role"].as_str(), Some("developer" | "user")) =>
                    {
                        ensure!(
                            item["content"].as_array().is_some_and(|parts| parts
                                .iter()
                                .all(|v| v["type"] == "input_text")),
                            INVALID
                        );
                    }
                    Some("message") if item["role"] == "assistant" && raw.is_none() => {
                        ensure!(
                            only_fields(
                                item,
                                &[
                                    "type",
                                    "id",
                                    "role",
                                    "status",
                                    "phase",
                                    "content",
                                    "encrypted_content",
                                    "internal_chat_message_metadata_passthrough"
                                ]
                            ),
                            INVALID
                        );
                        raw = Some((
                            id(&item["id"])?.to_owned(),
                            item["phase"].clone(),
                            raw_answer_text(item)?.to_owned(),
                        ));
                    }
                    _ => bail!(INVALID),
                },
                "rawResponse/completed" if usage.is_none() => {
                    usage = Some(usage_counts(&p["usage"])?);
                }
                "thread/tokenUsage/updated" if !verified => {
                    let counts = usage_counts(&p["tokenUsage"]["total"])?;
                    ensure!(
                        usage.as_ref() == Some(&counts)
                            && counts == usage_counts(&p["tokenUsage"]["last"])?,
                        INVALID
                    );
                    verified = true;
                }
                "turn/completed" if verified && turn["status"] == "completed" => {
                    let item = answer.context(INVALID)?;
                    ensure!(turn["items"] == json!([item]), INVALID);
                    let (raw_id, phase, raw_text) = raw.context(INVALID)?;
                    let text = item["text"].as_str().context(INVALID)?;
                    ensure!(
                        item["id"] == raw_id && item["phase"] == phase && raw_text == text,
                        INVALID
                    );
                    ensure!(!text.trim().is_empty(), INVALID);
                    return Ok(raw_text);
                }
                _ => bail!(INVALID),
            }
        }
    }
}

fn usage_counts(v: &Value) -> Result<Value> {
    let input = v["inputTokens"].as_u64().context(INVALID)?;
    let cached = v["cachedInputTokens"].as_u64().context(INVALID)?;
    let output = v["outputTokens"].as_u64().context(INVALID)?;
    ensure!(
        cached <= input
            && input > 0
            && output > 0
            && input.checked_add(output).context(INVALID)? == v["totalTokens"],
        INVALID
    );
    Ok(json!({"inputTokens":input,"cachedInputTokens":cached,"outputTokens":output}))
}
