//! One stateless, text-only turn. The coordinator validates the returned action.
use anyhow::{Context, Result, anyhow, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Read},
    sync::{
        Arc, LazyLock, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const ENDPOINT: &str = "https://api.openai.com/v1/responses";
const REQUEST_LIMIT: usize = 64 * 1024;
const RESPONSE_LIMIT: usize = 256 * 1024;
const TEXT_LIMIT: usize = 32 * 1024;
const DEADLINE: Duration = Duration::from_secs(90);

fn valid_model(name: &str) -> bool {
    static CODEX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^gpt-[1-9][0-9]?(?:\.[0-9]{1,2})?-codex(?:-mini|-max)?(?:-[0-9]{4}-[0-9]{2}-[0-9]{2})?$").unwrap()
    });
    CODEX.is_match(name)
}

/// Empty when no safe Codex model has been explicitly selected.
pub fn model() -> String {
    env::var("AGENTVILLE_CODEX_MODEL")
        .ok()
        .filter(|s| valid_model(s))
        .unwrap_or_default()
}

struct Codex {
    model: String,
    key: String,
    #[cfg(test)]
    mock: Option<String>,
}

impl Codex {
    fn from_env() -> Result<Self> {
        let model = model();
        ensure!(
            !model.is_empty(),
            "Set AGENTVILLE_CODEX_MODEL to a Codex model."
        );
        Self::new(model, env::var("OPENAI_API_KEY").unwrap_or_default())
    }

    fn new(model: String, key: String) -> Result<Self> {
        ensure!(valid_model(&model), "Invalid Codex model.");
        ensure!(
            (1..=4096).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
            "Missing or invalid OPENAI_API_KEY."
        );
        Ok(Self {
            model,
            key,
            #[cfg(test)]
            mock: None,
        })
    }
}

/// Checks local configuration only. No network or sign-in.
pub fn configured() -> bool {
    Codex::from_env().is_ok()
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "Turn cancelled.");
    Ok(())
}

fn bounded_json(value: &Value, limit: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0; limit];
    let mut dst = buf.as_mut_slice();
    serde_json::to_writer(&mut dst, value).map_err(|_| anyhow!("Turn exceeds size limit."))?;
    let used = limit - dst.len();
    buf.truncate(used);
    Ok(buf)
}

pub fn invoke(request: &Value, cancel: &Arc<AtomicBool>) -> Result<Value> {
    if request["mode"] == "chatgpt" {
        signed_in::invoke(request, cancel)
    } else {
        run(request, cancel, Codex::from_env)
    }
}

fn run(
    request: &Value,
    cancel: &AtomicBool,
    config: impl FnOnce() -> Result<Codex>,
) -> Result<Value> {
    check_cancel(cancel)?;
    bounded_json(request, REQUEST_LIMIT)?;
    let model = request["model"].as_str().context("Missing model.")?;
    let instructions = request["instructions"]
        .as_str()
        .context("Missing instructions.")?;
    ensure!(request["input"].is_object(), "Expected object input.");
    let result = match request["mode"].as_str() {
        Some("scripted") => {
            let script = &request["script"];
            ensure!(script.is_object(), "Expected scripted object.");
            bounded_json(script, TEXT_LIMIT)?;
            script.clone()
        }
        Some("codex") => {
            ensure!(request.get("script").is_none(), "Unexpected script.");
            let codex = config()?;
            ensure!(model == codex.model, "Configured model mismatch.");
            // Keep JSON explicit in the user message even when the brief never mentions it.
            // Input stays a single string. Never forward caller-supplied API options.
            let body = bounded_json(
                &json!({
                    "model": model,
                    "instructions": format!("{instructions}\nReturn exactly one JSON object. Do not ask questions or request tools."),
                    "input": format!("Input JSON:\n{}", request["input"]),
                    "text": {"format": {"type": "json_object"}},
                    "tools": [], "tool_choice": "none", "store": false,
                    "max_output_tokens": 4096,
                }),
                REQUEST_LIMIT,
            )?;
            let response = dispatch(codex, body, cancel)?;
            parse(&response, model)?
        }
        _ => bail!("Unsupported runtime mode."),
    };
    check_cancel(cancel)?;
    Ok(result)
}

// Dropping the caller's lease prevents a delayed connection from starting or
// finishing an upload. Already transmitted bytes cannot be recalled. The
// deadline still bounds blocked I/O and no late result can reach the caller.
struct Upload<'a> {
    bytes: &'a [u8],
    lease: Weak<()>,
}

impl Read for Upload<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.lease.upgrade().is_none() {
            return Err(io::Error::other("Turn cancelled."));
        }
        self.bytes.read(buf)
    }
}

fn dispatch(codex: Codex, body: Vec<u8>, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let start = Instant::now();
    let active = Arc::new(());
    let lease = Arc::downgrade(&active);
    let (send, recv) = mpsc::channel();
    check_cancel(cancel)?;
    thread::Builder::new().spawn(move || {
        let _ = send.send(post(codex, &body, lease));
    })?;
    loop {
        check_cancel(cancel)?;
        let left = DEADLINE
            .checked_sub(start.elapsed())
            .context("Turn timed out.")?;
        match recv.recv_timeout(left.min(Duration::from_millis(50))) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Turn interrupted."),
        }
    }
}

fn post(codex: Codex, body: &[u8], lease: Weak<()>) -> Result<Vec<u8>> {
    #[cfg(not(test))]
    let endpoint = ENDPOINT;
    #[cfg(test)]
    let endpoint = codex.mock.as_deref().context("Mock endpoint required.")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(endpoint == ENDPOINT)
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(DEADLINE))
        .timeout_connect(Some(Duration::from_secs(10)))
        .build()
        .into();
    ensure!(lease.upgrade().is_some(), "Turn cancelled.");
    let mut upload = Upload { bytes: body, lease };
    let mut response = agent
        .post(endpoint)
        .header("Authorization", format!("Bearer {}", codex.key))
        .header("Content-Type", "application/json")
        .header("Content-Length", body.len().to_string())
        .send(ureq::SendBody::from_reader(&mut upload))
        .map_err(|e| match e {
            ureq::Error::StatusCode(status) => anyhow!("Codex HTTP {status}."),
            _ => anyhow!("Codex request failed."),
        })?;
    ensure!(
        response.status().as_u16() == 200,
        "Unexpected Codex HTTP status."
    );
    response
        .body_mut()
        .with_config()
        .limit(RESPONSE_LIMIT as u64)
        .read_to_vec()
        .map_err(|_| anyhow!("Invalid or oversized Codex response."))
}

fn only_fields(item: &Value, fields: &[&str]) -> bool {
    item.as_object()
        .is_some_and(|obj| obj.keys().all(|k| fields.contains(&k.as_str())))
}

// A malformed team record may be corrected. Unknown operations, question,
// permission and tool fields (including nested ones) are never retryable.
pub(crate) fn team_record(record: &Value) -> bool {
    fn data_field(key: &str, value: &Value) -> bool {
        const FIELDS: &[&str] = &[
            "agenda",
            "reviewer",
            "to",
            "text",
            "mail",
            "replyTo",
            "message",
            "decision",
            "goal",
            "integrator",
            "tasks",
            "agent",
            "task",
            "artifact",
            "edits",
            "finish",
            "path",
            "before",
            "after",
            "result",
            "revision",
            "pass",
            "complete",
            "queries",
            "query",
            "start",
        ];
        match key {
            "kind" => matches!(value.as_str(), Some("read" | "list" | "search")),
            "op" => matches!(value.as_str(), Some("edit" | "write" | "delete")),
            _ => {
                (FIELDS.contains(&key)
                    || key
                        .strip_prefix("owner")
                        .is_some_and(|n| n.parse::<u32>().is_ok()))
                    && data(value)
            }
        }
    }
    fn data(v: &Value) -> bool {
        match v {
            Value::Array(items) => items.iter().all(data),
            Value::Object(obj) => obj.iter().all(|(key, value)| data_field(key, value)),
            _ => true,
        }
    }
    if record["action"] == "blocked" {
        return only_fields(record, &["action", "reason"])
            && !record["reason"].is_object()
            && !record["reason"].is_array();
    }
    record.as_object().is_some_and(|obj| {
        obj.iter().all(|(key, value)| match key.as_str() {
            "action" => matches!(
                value.as_str(),
                Some(
                    "plan"
                        | "contribute"
                        | "reply"
                        | "receive"
                        | "decide"
                        | "work"
                        | "integrate"
                        | "check"
                        | "replan"
                        | "verdict"
                        | "inspect"
                        | "more"
                )
            ),
            _ => data_field(key, value),
        })
    })
}

fn parse(bytes: &[u8], model: &str) -> Result<Value> {
    let response: Value =
        serde_json::from_slice(bytes).map_err(|_| anyhow!("Invalid Codex response."))?;
    ensure!(
        response["object"] == "response"
            && response["status"] == "completed"
            && response["error"].is_null()
            && response["incomplete_details"].is_null()
            && response["model"] == model,
        "Unsuccessful or mismatched Codex response."
    );
    ensure!(
        response
            .get("tools")
            .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty))
            && response.get("tool_choice").is_none_or(|v| v == "none")
            && response.get("store").is_none_or(|v| v == false)
            && [
                "required_action",
                "tool_call",
                "tool_calls",
                "function_call",
                "request",
                "requests",
                "request_user_input",
                "question",
                "questions",
                "approval_request",
                "mcp_approval_request",
                "refusal",
                "output_text"
            ]
            .iter()
            .all(|k| response[*k].is_null()),
        "Unexpected Codex response fields."
    );
    let output = response["output"]
        .as_array()
        .context("Missing Codex output.")?;
    let (message, reasoning) = output.split_last().context("Empty Codex output.")?;
    // A reasoning item may precede the answer. Never extract text from it.
    for item in reasoning {
        ensure!(
            item["type"] == "reasoning"
                && only_fields(
                    item,
                    &[
                        "type",
                        "id",
                        "status",
                        "summary",
                        "encrypted_content",
                        "content"
                    ]
                )
                && item.get("status").is_none_or(|s| s == "completed")
                && item["summary"].as_array().is_some_and(Vec::is_empty)
                && (item["content"].is_null()
                    || item["content"].as_array().is_some_and(Vec::is_empty)),
            "Unexpected Codex output item."
        );
    }
    ensure!(
        message["type"] == "message"
            && message["role"] == "assistant"
            && message["status"] == "completed"
            && only_fields(
                message,
                &["type", "id", "status", "role", "phase", "content"]
            )
            && message
                .get("phase")
                .is_none_or(|v| v.is_null() || v == "final_answer"),
        "Expected completed Codex answer."
    );
    let [part] = message["content"]
        .as_array()
        .context("Missing Codex content.")?
        .as_slice()
    else {
        bail!("Expected one Codex content item.");
    };
    ensure!(
        part["type"] == "output_text"
            && only_fields(part, &["type", "text", "annotations", "logprobs"])
            && part
                .get("annotations")
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)),
        "Expected Codex text."
    );
    let text = part["text"].as_str().context("Missing Codex text.")?;
    ensure!(text.len() <= TEXT_LIMIT, "Codex text too large.");
    let answer: Value = serde_json::from_str(text).map_err(|_| anyhow!("Invalid Codex JSON."))?;
    ensure!(answer.is_object(), "Expected one Codex object.");
    Ok(answer)
}

pub mod account;
pub mod signed_in;
#[cfg(test)]
mod tests;
