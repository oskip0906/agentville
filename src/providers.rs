//! Direct provider sessions. The caller supplies every credential explicitly.
//! Connecting reads the provider's catalog only. Only `complete` sends a prompt.

mod models;
mod protocol;
#[cfg(test)]
mod tests;
mod transport;

use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::Duration;

#[derive(Clone, Copy)]
struct Provider {
    id: &'static str,
    name: &'static str,
    base: &'static str,
    preferred: &'static [&'static str],
}

const PROVIDERS: &[Provider] = &[
    Provider {
        id: "openai",
        name: "OpenAI",
        base: "https://api.openai.com/v1",
        preferred: &["gpt-5-mini", "gpt-5.4-mini", "gpt-4.1-mini"],
    },
    Provider {
        id: "anthropic",
        name: "Anthropic",
        base: "https://api.anthropic.com/v1",
        preferred: &["claude-sonnet-4-6", "claude-haiku-4-5"],
    },
    Provider {
        id: "gemini",
        name: "Google Gemini",
        base: "https://generativelanguage.googleapis.com/v1beta",
        preferred: &["gemini-3.5-flash", "gemini-2.5-flash"],
    },
    Provider {
        id: "xai",
        name: "xAI",
        base: "https://api.grok.com/v1",
        preferred: &["grok-4.7", "grok-4.3"],
    },
    Provider {
        id: "openrouter",
        name: "OpenRouter",
        base: "https://openrouter.ai/api/v1",
        preferred: &["openai/gpt-5-mini", "openai/gpt-4.1-mini"],
    },
    Provider {
        id: "opencode",
        name: "OpenCode Zen (Console)",
        base: "https://opencode.ai",
        preferred: &["gpt-5.4-mini", "claude-sonnet-4-6"],
    },
    Provider {
        id: "mistral",
        name: "Mistral",
        base: "https://api.mistral.ai/v1",
        preferred: &["mistral-small-latest", "mistral-large-latest"],
    },
    Provider {
        id: "groq",
        name: "Groq",
        base: "https://api.groq.com/openai/v1",
        preferred: &["openai/gpt-oss-20b", "openai/gpt-oss-120b"],
    },
    Provider {
        id: "custom",
        name: "OpenAI-compatible",
        base: "",
        preferred: &[],
    },
];

fn lookup(id: &str) -> Result<Provider> {
    if matches!(id, "github" | "github-models") {
        bail!("GitHub Models retired on July 30, 2026. Choose another provider.");
    }
    PROVIDERS
        .iter()
        .copied()
        .find(|p| p.id == id)
        .ok_or_else(|| anyhow::anyhow!("Unknown model provider."))
}

/// Available direct APIs. Only the custom entry accepts a caller-defined URL.
pub fn catalog() -> Value {
    Value::Array(
        PROVIDERS
            .iter()
            .map(|p| {
                json!({
                    "id": p.id, "name": p.name, "baseUrl": p.base,
                    "defaultModel": p.preferred.first().copied().unwrap_or(""),
                    "custom": p.id == "custom"
                })
            })
            .collect(),
    )
}

// Deliberately neither Debug nor serializable. Revocation covers all outstanding
// requests sharing the session, including a discovery racing with sign-out.
struct Session {
    provider: Provider,
    base: String,
    key: String,
    revoked: AtomicBool,
    requests: Mutex<Vec<Weak<ureq::Agent>>>,
}

// Adapted from T3 Code providerAuthFlow.ts. Only the current attempt can
// publish a result, and logout stops every request owned by the session.
#[derive(Default)]
struct Slot {
    active: Option<Arc<Session>>,
    pending: Option<Arc<Session>>,
}

fn sessions() -> MutexGuard<'static, HashMap<&'static str, Slot>> {
    static SESSIONS: LazyLock<Mutex<HashMap<&'static str, Slot>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

fn revoke(session: Option<Arc<Session>>) {
    if let Some(session) = session {
        session.revoked.store(true, Ordering::Release);
        let mut requests = session.requests.lock().unwrap_or_else(|e| e.into_inner());
        for client in requests.drain(..).filter_map(|r| r.upgrade()) {
            client.as_ref().clone().shutdown();
        }
    }
}

/// Validate by authenticated model discovery. A failed reconnect leaves the
/// previous session intact. A key is optional only for a custom loopback server.
pub fn connect(
    provider: &str,
    base_url: &str,
    key: &str,
    cancel: &AtomicBool,
) -> Result<Vec<String>> {
    let provider = lookup(provider)?;
    let (base, local) = transport::endpoint(provider, base_url)?;
    ensure!(local || !key.is_empty(), "Enter an API key.");
    ensure!(
        key.len() <= 8192 && key.bytes().all(|b| b.is_ascii_graphic()),
        "Invalid API key format."
    );
    let session = Arc::new(Session {
        provider,
        base,
        key: key.to_owned(),
        revoked: AtomicBool::new(false),
        requests: Mutex::default(),
    });
    {
        let mut slots = sessions();
        session.check(cancel)?;
        revoke(
            slots
                .entry(provider.id)
                .or_default()
                .pending
                .replace(session.clone()),
        );
    }
    let result = session.run(cancel, Duration::from_secs(30), Session::discover);
    let mut slots = sessions();
    // Only the newest attempt can install credentials, even if replies arrive
    // in reverse order. Never hold the registry lock during I/O.
    let slot = slots
        .get_mut(provider.id)
        .filter(|slot| {
            slot.pending
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &session))
        })
        .ok_or_else(|| anyhow::anyhow!("Connection cancelled."))?;
    slot.pending = None;
    session.check(cancel)?;
    let models = result?;
    revoke(slot.active.replace(session));
    Ok(models)
}

/// Forget local credentials and cancel pending work. This does not delete the
/// key from the provider's account.
pub fn disconnect(provider: &str) {
    if let Some(slot) = sessions().remove(provider) {
        revoke(slot.pending);
        revoke(slot.active);
    }
}

pub fn connected(provider: &str) -> bool {
    sessions()
        .get(provider)
        .is_some_and(|slot| slot.active.is_some())
}

/// Send one non-streaming request. Explicit model IDs need not be listed in
/// discovery (for example, private deployments and newly released aliases).
pub fn complete(
    provider: &str,
    model: &str,
    instructions: &str,
    input: &str,
    cancel: &AtomicBool,
) -> Result<String> {
    let session = sessions()
        .get(provider)
        .and_then(|slot| slot.active.clone())
        .ok_or_else(|| anyhow::anyhow!("Connect the provider first."))?;
    session.check(cancel)?;
    let (path, body) = session.request(model, instructions, input)?;
    session.run(cancel, Duration::from_secs(180), move |session, agent| {
        let reply = session.post(agent, &path, body)?;
        session.text(&reply)
    })
}
