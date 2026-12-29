use super::{Provider, Session};
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::Value;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use ureq::http::{HeaderValue, Uri};
use ureq::{Agent, RequestBuilder};

pub(super) fn endpoint(provider: Provider, url: &str) -> Result<(String, bool)> {
    let base = url.trim_end_matches('/');
    if provider.id != "custom" {
        ensure!(
            url.is_empty() || base == provider.base,
            "This provider has a fixed API address."
        );
        return Ok((provider.base.into(), false));
    }

    let invalid = || anyhow!("Enter an HTTPS API base URL or a loopback HTTP address.");
    ensure!(
        base.len() <= 2048 && !url.contains(['?', '#', '@', '\\', '%']),
        "Invalid API base URL."
    );
    let uri = base.parse::<Uri>().map_err(|_| invalid())?;
    let authority = uri.authority().ok_or_else(invalid)?;
    let host = authority.host();
    let port = authority.port_u16();
    // Reject ambiguous ports and userinfo before adding credentials.
    let suffix = &authority.as_str()[host.len()..];
    if !suffix.is_empty() && (port.is_none() || port == Some(0)) {
        return Err(invalid());
    }
    if host.is_empty() || uri.path().split('/').any(|part| matches!(part, "." | "..")) {
        return Err(invalid());
    }
    let local = host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    match uri.scheme_str() {
        Some("https") => {}
        Some("http") if local => {
            // Never resolve a plaintext localhost through a configured DNS server.
            if host.eq_ignore_ascii_case("localhost") {
                return Ok((
                    format!(
                        "http://127.0.0.1{suffix}{}",
                        uri.path().trim_end_matches('/')
                    ),
                    true,
                ));
            }
        }
        _ => return Err(invalid()),
    }
    Ok((base.to_owned(), local))
}

fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .build()
        .into()
}

impl Session {
    pub(super) fn check(&self, cancel: &AtomicBool) -> Result<()> {
        ensure!(
            !cancel.load(Ordering::Acquire) && !self.revoked.load(Ordering::Acquire),
            "Provider request cancelled."
        );
        Ok(())
    }

    // Each operation owns its connection pool. Shutting it down interrupts both
    // requests and body reads without aborting other callers on the same key.
    pub(super) fn run<T: Send + 'static>(
        self: &Arc<Self>,
        cancel: &AtomicBool,
        timeout: Duration,
        work: impl FnOnce(&Session, &Agent) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.check(cancel)?;
        let deadline = Instant::now() + timeout;
        let client = agent(timeout);
        let worker = Arc::new(client.clone());
        {
            let mut requests = self.requests.lock().unwrap_or_else(|e| e.into_inner());
            self.check(cancel)?;
            requests.retain(|r| r.strong_count() > 0);
            requests.push(Arc::downgrade(&worker));
        }
        let session = self.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = tx.send(work(&session, &worker));
            })
            .map_err(|_| anyhow!("Could not start provider request."))?;
        let result = loop {
            if let Err(e) = self.check(cancel) {
                break Err(e);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break Err(anyhow!("Provider request timed out."));
            }
            match rx.recv_timeout(left.min(Duration::from_millis(20))) {
                Ok(result) => break result,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break Err(anyhow!("Provider request interrupted.")),
            }
        };
        client.shutdown();
        self.check(cancel)?;
        result
    }

    fn auth<B>(&self, mut req: RequestBuilder<B>) -> Result<RequestBuilder<B>> {
        ensure!(
            !self.revoked.load(Ordering::Acquire),
            "Provider request cancelled."
        );
        if !self.key.is_empty() {
            let (name, value) = match self.provider.id {
                "anthropic" => {
                    req = req.header("anthropic-version", "2023-06-01");
                    ("x-api-key", self.key.clone())
                }
                "gemini" => ("x-goog-api-key", self.key.clone()),
                _ => ("authorization", format!("Bearer {}", self.key)),
            };
            let mut header =
                HeaderValue::from_str(&value).map_err(|_| anyhow!("Invalid API key format."))?;
            header.set_sensitive(true);
            req = req.header(name, header);
        }
        Ok(req.header("accept", "application/json"))
    }

    pub(super) fn get(
        &self,
        agent: &Agent,
        path: &str,
        page: Option<(&str, &str)>,
    ) -> Result<Value> {
        let mut req = agent.get(format!("{}/{path}", self.base));
        if let Some((name, cursor)) = page {
            req = req.query(name, cursor);
        }
        decode(self.auth(req)?.call())
    }

    pub(super) fn post(&self, agent: &Agent, path: &str, body: Value) -> Result<Value> {
        let req = agent.post(format!("{}/{path}", self.base));
        decode(self.auth(req)?.send_json(body))
    }

    pub(super) fn check_echo(&self, text: &str) -> Result<()> {
        ensure!(
            self.key.is_empty() || !text.contains(&self.key),
            "Provider returned credential data."
        );
        Ok(())
    }
}

// Never propagate transport diagnostics, response bodies or parser errors.
// Even a malformed response or redirect may contain a reflected credential.
fn decode(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value> {
    let mut response = response.map_err(|err| match err {
        ureq::Error::Timeout(_) => anyhow!("Provider request timed out."),
        _ => anyhow!("Could not reach provider. Check the address and network."),
    })?;
    match response.status().as_u16() {
        200..=299 => {}
        300..=399 => bail!("Provider redirect refused. Check the API base URL."),
        401 | 403 => bail!("Provider refused access. Check the API key and permissions."),
        429 => bail!("Provider rate limit or quota reached."),
        status => bail!("Provider returned HTTP {status}."),
    }
    let json: Value = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_json()
        .map_err(|_| anyhow!("Invalid or oversized provider response."))?;
    ensure!(json["error"].is_null(), "Provider reported an error.");
    Ok(json)
}
