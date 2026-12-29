use super::*;

// The standalone Linux helper emits this exact notice with an empty PATH.
// No external sandbox program is needed for isolated, tool-free threads.
const BUNDLED: &str = "Codex could not find bubblewrap on PATH. Install bubblewrap with your OS package manager. See the sandbox prerequisites: https://developers.openai.com/codex/concepts/sandboxing#prerequisites. Codex will use the bundled bubblewrap in the meantime.";

pub(super) fn same_path(value: &Value, path: &Path) -> bool {
    fn plain(path: &str) -> &str {
        #[cfg(windows)]
        if let Some(rest) = path.strip_prefix(r"\\?\")
            && rest.as_bytes().get(1..3) == Some(b":\\")
        {
            return rest;
        }
        path
    }
    value
        .as_str()
        .zip(path.to_str())
        .is_some_and(|(a, b)| plain(a) == plain(b))
}

fn validate_config(config: &Value) -> Result<()> {
    let mut provider = config["model_providers"]["agentville"].clone();
    ensure!(provider.get("base_url") == Some(&Value::Null), INVALID);
    provider
        .as_object_mut()
        .context(INVALID)?
        .retain(|_, value| !value.is_null());
    ensure!(
        provider
            == json!({
                "name":"OpenAI","requires_openai_auth":true,"wire_api":"responses",
                "supports_websockets":false,"request_max_retries":0,"stream_max_retries":0,
                "supports_standalone_web_search":false
            })
            && config["model_provider"] == "agentville"
            && config["chatgpt_base_url"] == "https://chatgpt.com/backend-api/"
            && config["openai_base_url"].is_null()
            && config["forced_login_method"] == "chatgpt"
            && config["cli_auth_credentials_store"] == "ephemeral"
            && config["mcp_oauth_credentials_store"] == "file"
            && config["mcp_servers"] == json!({})
            && config["plugins"] == json!({})
            && config["hooks"].is_null()
            && config["notify"].is_null()
            && config["web_search"] == "disabled"
            && config["approval_policy"] == "never"
            && config["sandbox_mode"] == "read-only"
            && config["allow_login_shell"] == false
            && config["project_doc_max_bytes"] == 0
            && config["project_root_markers"] == json!([])
            && config["history"]["persistence"] == "none"
            && config["include_environment_context"] == false
            && config["analytics"]["enabled"] == false
            && helper::DISABLED
                .iter()
                .all(|key| config["features"][key] == false),
        INVALID
    );
    Ok(())
}

fn browser_url(url: &str) -> bool {
    url.len() <= 8192
        && url
            .strip_prefix("https://auth.openai.com/oauth/authorize?")
            .is_some_and(|s| !s.is_empty())
        && url
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'\\' | b'#' | b'"' | b'<' | b'>'))
}

impl<'a> Rpc<'a> {
    pub fn new(wire: &'a mut Wire, req: &'a Request<'a>) -> Self {
        Self {
            wire,
            req,
            remaining: 4 * 1024 * 1024,
            logging_in: false,
        }
    }

    fn send(&self, msg: Value) -> Result<()> {
        let mut bytes = bounded_json(&msg, 2 * REQUEST_LIMIT + 4096)?;
        bytes.push(b'\n');
        self.req.check()?;
        self.wire
            .outbound
            .try_send(bytes)
            .map_err(|_| anyhow!(INVALID))
    }

    pub(super) fn start(&mut self, method: &str, params: Value) -> Result<u64> {
        self.wire.serial += 1;
        let id = self.wire.serial;
        self.send(json!({"id":id,"method":method,"params":params}))?;
        Ok(id)
    }

    // Never forward RPC errors, stderr, account metadata or parse diagnostics.
    // Reject every server request, including approvals and credential prompts.
    pub(super) fn next(&mut self) -> Result<Value> {
        loop {
            self.req.check()?;
            let line = match self.wire.inbound.recv_timeout(POLL) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!(INVALID),
            };
            self.req.check()?;
            self.remaining = self.remaining.checked_sub(line.len()).context(INVALID)?;
            let msg: Value = serde_json::from_slice(&line).map_err(|_| anyhow!(INVALID))?;
            if msg.get("id").is_some() {
                ensure!(
                    only_fields(&msg, &["id", "result"])
                        && msg["id"] == self.wire.serial
                        && msg["result"].is_object(),
                    INVALID
                );
                return Ok(msg);
            }
            let p = &msg["params"];
            ensure!(
                only_fields(&msg, &["method", "params", "emittedAtMs"]) && p.is_object(),
                INVALID
            );
            // The pinned server can emit notLoaded and closed well after the
            // unsubscribe reply, even during a subsequent account or turn RPC.
            if self.wire.retired.iter().any(|id| p["threadId"] == *id) {
                ensure!(
                    (msg["method"] == "thread/closed" && only_fields(p, &["threadId"]))
                        || (msg["method"] == "thread/status/changed"
                            && only_fields(p, &["threadId", "status"])
                            && only_fields(&p["status"], &["type"])
                            && matches!(p["status"]["type"].as_str(), Some("idle" | "notLoaded"))),
                    INVALID
                );
                continue;
            }
            match msg["method"].as_str().context(INVALID)? {
                "configWarning"
                    if cfg!(target_os = "linux")
                        && p["summary"] == BUNDLED
                        && p["details"].is_null() => {}
                "remoteControl/status/changed" if p["status"] == "disabled" => (),
                "account/rateLimits/updated" => (),
                "account/updated"
                    if p["authMode"] == "chatgpt"
                        && ((self.logging_in && p["reason"].is_null())
                            || p["reason"] == "workspaceRoutingReady") => {}
                _ => return Ok(msg),
            }
        }
    }

    pub(super) fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.start(method, params)?;
        let mut msg = self.next()?;
        ensure!(msg["id"] == id, INVALID);
        Ok(msg["result"].take())
    }

    pub(super) fn preflight(&mut self) -> Result<()> {
        let policy = self.call("configRequirements/read", json!({}))?;
        // --forced-login-method introduces this one constraint even on a clean install.
        let mut rules = policy["requirements"].clone();
        rules
            .as_object_mut()
            .context(INVALID)?
            .retain(|_, v| !v.is_null());
        ensure!(
            rules == json!({"allowedLoginMethods":["chatgpt"],"allowLocal":true}),
            INVALID
        );
        validate_config(&self.call("config/read", json!({"includeLayers":false}))?["config"])
    }

    pub(super) fn account(&mut self, signed_in: bool) -> Result<()> {
        let auth = self.call(
            "getAuthStatus",
            json!({"includeToken":false,"refreshToken":false}),
        )?;
        let account = self.call("account/read", json!({"refreshToken":false}))?;
        ensure!(
            auth["authToken"].is_null()
                && auth["requiresOpenaiAuth"] == true
                && account["requiresOpenaiAuth"] == true,
            INVALID
        );
        if signed_in {
            ensure!(
                auth["authMethod"] == "chatgpt"
                    && account["account"]["type"] == "chatgpt"
                    && account["workspaceRouting"]["backendOrigin"] == "https://chatgpt.com",
                SIGN_IN
            );
        } else {
            ensure!(
                auth.get("authMethod") == Some(&Value::Null)
                    && account.get("account") == Some(&Value::Null),
                INVALID
            );
        }
        Ok(())
    }

    pub fn login(&mut self, home: &Path, notify: impl Fn(String)) -> Result<Vec<String>> {
        let init = self.call(
            "initialize",
            json!({
                "clientInfo":{"name":"agentville","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{"experimentalApi":true}
            }),
        )?;
        ensure!(
            init["userAgent"]
                .as_str()
                .is_some_and(|v| v.starts_with("agentville/0.180.0 "))
                && same_path(&init["codexHome"], home),
            INVALID
        );
        self.send(json!({"method":"initialized","params":{}}))?;
        self.preflight()?;
        self.account(false)?;

        // Adapted from T3 Code 30c6726ad899e56a364b8400b7b3e0aa8f7cb8da,
        // apps/server/src/provider/CodexCliAuth.ts. Capture early completion,
        // correlate loginId, then confirm via account/read without exporting tokens.
        self.logging_in = true;
        let id = self.start("account/login/start", json!({"type":"chatgpt"}))?;
        let mut login = None;
        let mut completed = None;
        while login.is_none() || completed.is_none() {
            let mut msg = self.next()?;
            if msg["id"] == id && login.is_none() {
                let reply = &mut msg["result"];
                ensure!(reply["type"] == "chatgpt", INVALID);
                login = Some(identifier(&reply["loginId"])?.to_owned());
                let Value::String(url) = reply["authUrl"].take() else {
                    bail!(INVALID)
                };
                ensure!(browser_url(&url), INVALID);
                notify(url);
            } else {
                ensure!(
                    msg["method"] == "account/login/completed" && completed.is_none(),
                    INVALID
                );
                let p = &msg["params"];
                ensure!(p["success"] == true && p["error"].is_null(), SIGN_IN);
                completed = Some(identifier(&p["loginId"])?.to_owned());
            }
        }
        ensure!(login == completed, INVALID);
        self.account(true)?;
        self.preflight()?;
        let models = self.models()?;
        self.logging_in = false;
        Ok(models)
    }

    // Adapt T3 Code 30c6726ad899e56a364b8400b7b3e0aa8f7cb8da
    // apps/server/src/provider/CodexProvider.ts (requestAllCodexModels,
    // parseCodexModelListResponse). Use the wire model slug across all pages.
    fn models(&mut self) -> Result<Vec<String>> {
        let mut models = Vec::new();
        let mut cursors = Vec::new();
        let mut params = json!({"includeHidden":false,"limit":50});
        loop {
            let page = self.call("model/list", params.clone())?;
            for item in page["data"].as_array().context(INVALID)? {
                if item["hidden"] != false
                    || !item["inputModalities"]
                        .as_array()
                        .is_some_and(|list| list.iter().any(|v| v == "text"))
                {
                    continue;
                }
                let slug = identifier(&item["model"])?;
                ensure!(
                    slug.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)),
                    INVALID
                );
                if !models.iter().any(|v| v == slug) {
                    ensure!(models.len() < 256, INVALID);
                    if item["isDefault"] == true {
                        models.insert(0, slug.to_owned());
                    } else {
                        models.push(slug.to_owned());
                    }
                }
            }
            if page["nextCursor"].is_null() {
                break;
            }
            let cursor = identifier(&page["nextCursor"])?;
            ensure!(
                cursors.len() < 16 && !cursors.iter().any(|v| v == cursor),
                INVALID
            );
            cursors.push(cursor.to_owned());
            params["cursor"] = json!(cursor);
        }
        ensure!(!models.is_empty(), "No ChatGPT text models available.");
        Ok(models)
    }

    pub fn logout(&mut self) -> Result<()> {
        let id = self.start("account/logout", json!({}))?;
        let mut ack = false;
        let mut cleared = false;
        while !ack || !cleared {
            let msg = self.next()?;
            if !ack && msg["id"] == id && msg["result"] == json!({}) {
                ack = true;
            } else {
                ensure!(
                    !cleared
                        && msg["method"] == "account/updated"
                        && msg["params"].get("authMode") == Some(&Value::Null),
                    INVALID
                );
                cleared = true;
            }
        }
        Ok(())
    }
}

pub(super) fn identifier(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .context(INVALID)
}
