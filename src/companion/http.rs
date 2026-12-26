use anyhow::{Result, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::time::Duration;
use uuid::Uuid;

pub struct Client {
    url: String,
    grant: String,
    agent: ureq::Agent,
    cleanup: ureq::Agent,
}
impl Client {
    pub fn new(url: &str, grant: String) -> Result<Self> {
        let re = Regex::new(r"^http://(127\.0\.0\.1|localhost|\[::1\]):([1-9][0-9]{0,4})/mcp$")?;
        let c = re.captures(url).ok_or_else(|| {
            anyhow::anyhow!("Expected a loopback HTTP MCP endpoint with explicit port.")
        })?;
        let port: u32 = c[2].parse()?;
        ensure!(
            port <= 65535,
            "Expected a loopback HTTP MCP endpoint with explicit port."
        );
        ensure!(
            Regex::new(r"^[A-Za-z0-9._~+/\-]{8,16384}=*$")?.is_match(&grant),
            "Invalid MCP grant."
        );
        let host = if &c[1] == "[::1]" {
            "[::1]"
        } else {
            "127.0.0.1"
        };
        let agent = |seconds| {
            ureq::Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_millis(seconds)))
                .build()
                .into()
        };
        Ok(Self {
            url: format!("http://{host}:{port}/mcp"),
            grant,
            agent: agent(15000),
            cleanup: agent(1500),
        })
    }
    pub fn call(&self, name: &str, args: Value) -> Result<Value> {
        ensure!(
            [
                "t3_project_list",
                "orchestrator_capabilities",
                "t3_thread_launch",
                "t3_thread_read",
                "t3_thread_send",
                "t3_thread_interrupt",
                "t3_thread_list"
            ]
            .contains(&name),
            "Unsupported MCP operation."
        );
        let mut session = None;
        let mut version = None;
        let result = (|| -> Result<Value> {
            let hello = self.rpc("initialize", Some(json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"agentville","version":env!("CARGO_PKG_VERSION")}})), false, &mut session, &version)?;
            let v = hello["protocolVersion"].as_str().unwrap_or("");
            ensure!(["2025-03-26", "2025-06-18", "2025-11-25"].contains(&v));
            version = Some(v.to_owned());
            self.rpc(
                "notifications/initialized",
                None,
                true,
                &mut session,
                &version,
            )?;
            let r = self.rpc(
                "tools/call",
                Some(json!({"name":name,"arguments":args})),
                false,
                &mut session,
                &version,
            )?;
            ensure!(
                r["isError"] != true && r.get("structuredContent").is_some_and(|x| !x.is_null())
            );
            let content = r["structuredContent"].clone();
            ensure!(!serde_json::to_string(&content)?.contains(&self.grant));
            Ok(content)
        })();
        if let Some(s) = session {
            let mut req = self
                .cleanup
                .delete(&self.url)
                .header("authorization", format!("Bearer {}", self.grant))
                .header("accept", "application/json, text/event-stream")
                .header("content-type", "application/json")
                .header("t3-mode-limit", "approval-required/default")
                .header("mcp-session-id", &s);
            if let Some(v) = version {
                req = req.header("mcp-protocol-version", v);
            }
            let _ = req.call();
        }
        result.map_err(|_| anyhow::anyhow!("Local T3 MCP request failed."))
    }
    fn rpc(
        &self,
        method: &str,
        params: Option<Value>,
        notification: bool,
        session: &mut Option<String>,
        version: &Option<String>,
    ) -> Result<Value> {
        let id = Uuid::new_v4().to_string();
        let mut payload = json!({"jsonrpc":"2.0", "method":method});
        if !notification {
            payload["id"] = json!(id);
        }
        if let Some(p) = params {
            payload["params"] = p;
        }
        let mut req = self
            .agent
            .post(&self.url)
            .header("authorization", format!("Bearer {}", self.grant))
            .header("accept", "application/json, text/event-stream")
            .header("content-type", "application/json")
            .header("t3-mode-limit", "approval-required/default");
        if let Some(s) = session.as_ref() {
            req = req.header("mcp-session-id", s);
        }
        if let Some(v) = version {
            req = req.header("mcp-protocol-version", v);
        }
        let mut response = req.send_json(payload)?;
        ensure!(response.status().is_success());
        if let Some(s) = response.headers().get("mcp-session-id") {
            let s = s.to_str()?.to_owned();
            ensure!(session.as_ref().is_none_or(|existing| *existing == s));
            *session = Some(s);
        }
        if notification {
            return Ok(Value::Null);
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        let text = response
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .read_to_string()?;
        let mut rows = Vec::new();
        let mut add = |text: &str| -> Result<()> {
            let v: Value = serde_json::from_str(text)?;
            if let Value::Array(a) = v {
                rows.extend(a);
            } else {
                rows.push(v);
            }
            Ok(())
        };
        if content_type == "application/json" {
            add(&text)?;
        } else if content_type == "text/event-stream" {
            let normalized = text.replace("\r\n", "\n");
            for block in normalized.split("\n\n") {
                let data = block
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(str::trim_start)
                    .collect::<Vec<_>>()
                    .join("\n");
                if !data.is_empty() {
                    add(&data)?;
                }
            }
        } else {
            bail!("Unexpected MCP response type.");
        }
        let matches: Vec<_> = rows
            .iter()
            .filter(|r| r["jsonrpc"] == "2.0" && r["id"] == id)
            .collect();
        ensure!(
            matches.len() == 1
                && matches[0].get("error").is_none()
                && matches[0].get("result").is_some_and(|v| !v.is_null())
        );
        Ok(matches[0]["result"].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    #[test]
    fn rejects_nonlocal_urls_and_multiline_grants() {
        for url in [
            "https://127.0.0.1:80/mcp",
            "http://user@localhost:80/mcp",
            "http://127.0.0.1:65536/mcp",
            "http://localhost:80/mcp?token=x",
            "http://example.com:80/mcp",
        ] {
            assert!(Client::new(url, "abcdefgh".into()).is_err());
        }
        assert!(Client::new("http://127.0.0.1:80/mcp", "abcdefgh\nsecond".into()).is_err());
    }
    #[test]
    fn loopback_handshake_and_redaction() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            for index in 0..8 {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0; 4096];
                let (headers, body) = loop {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(pos) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..pos]).to_string();
                        let len = headers
                            .lines()
                            .find_map(|s| {
                                s.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if bytes.len() >= pos + 4 + len {
                            break (headers, bytes[pos + 4..pos + 4 + len].to_vec());
                        }
                    }
                };
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("t3-mode-limit: approval-required/default")
                );
                let response = if index % 4 == 3 {
                    assert!(headers.starts_with("DELETE "));
                    String::new()
                } else {
                    let request: Value = serde_json::from_slice(&body).unwrap();
                    if index % 4 == 1 {
                        assert_eq!(request["method"], "notifications/initialized");
                        String::new()
                    } else {
                        let result = if index % 4 == 0 {
                            json!({"protocolVersion":"2025-06-18"})
                        } else if index < 4 {
                            json!({"structuredContent":{"ok":true}})
                        } else {
                            json!({"structuredContent":{"secret":"abcdefgh"}})
                        };
                        json!({"jsonrpc":"2.0","id":request["id"],"result":result}).to_string()
                    }
                };
                let (content_type, response) = if index == 2 {
                    (
                        "text/event-stream",
                        format!("event: message\r\ndata: {response}\r\n\r\n"),
                    )
                } else {
                    ("application/json", response)
                };
                let message = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nMcp-Session-Id: session1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response.len(),
                    response
                );
                stream.write_all(message.as_bytes()).unwrap();
            }
        });
        let client = Client::new(&url, "abcdefgh".into()).unwrap();
        assert_eq!(
            client.call("t3_project_list", json!({})).unwrap(),
            json!({"ok":true})
        );
        assert_eq!(
            client
                .call("t3_project_list", json!({}))
                .unwrap_err()
                .to_string(),
            "Local T3 MCP request failed."
        );
        server.join().unwrap();
        assert!(Client::new("http://example.com:80/mcp", "abcdefgh".into()).is_err());
    }
}
