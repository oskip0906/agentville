//! Provider catalog normalization and ordering. Adapted from T3 Code's
//! applyCatalogDefault and sortModelsForProviderInstance. See THIRD_PARTY_T3.md.
use super::{Provider, Session};
use anyhow::{Result, anyhow, bail, ensure};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use ureq::Agent;

pub(super) fn valid_model(provider: Provider, id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 512
        && id.bytes().all(|b| b.is_ascii_graphic())
        && (provider.id != "gemini"
            || (id.as_bytes()[0].is_ascii_alphanumeric()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))))
}

impl Session {
    pub(super) fn discover(&self, agent: &Agent) -> Result<Vec<String>> {
        let provider = self.provider;
        let mut models = Vec::new();
        // Use authenticated catalogs, including on services with a separate
        // public (anonymous) list. Ignore upstream-supplied URLs throughout.
        let (path, field) = match provider.id {
            "gemini" => ("models?pageSize=1000", "models"),
            "anthropic" => ("models?limit=1000", "data"),
            "xai" => ("language-models", "models"),
            "openrouter" => ("models/user", "data"),
            "opencode" => ("console/api/v1/models", "opencode"),
            _ => ("models", "data"),
        };
        let mut cursors = HashSet::new();
        let mut page: Option<(&str, String)> = None;
        for _ in 0..16 {
            let reply = self.get(agent, path, page.as_ref().map(|(k, v)| (*k, v.as_str())))?;
            let invalid = || anyhow!("Invalid provider model catalog.");
            if provider.id == "opencode" {
                let entries = reply[field]["models"].as_object().ok_or_else(invalid)?;
                for (id, entry) in entries {
                    if entry["type"] == "chat" && !id.ends_with("-free") {
                        models.push(id.clone());
                    }
                }
            } else {
                for entry in reply[field].as_array().ok_or_else(invalid)? {
                    if let Some(id) = model_id(provider, entry) {
                        models.push(id.to_owned());
                    }
                }
            }

            let (param, token) = match provider.id {
                "gemini" if !reply["nextPageToken"].is_null() && reply["nextPageToken"] != "" => {
                    ("pageToken", &reply["nextPageToken"])
                }
                "anthropic" if reply["has_more"] == true => ("after_id", &reply["last_id"]),
                _ => {
                    for id in &models {
                        self.check_echo(id)?;
                    }
                    order(provider, &mut models);
                    ensure!(
                        !models.is_empty(),
                        "No usable text models returned by provider."
                    );
                    return Ok(models);
                }
            };
            let token = token
                .as_str()
                .filter(|t| !t.is_empty() && t.len() <= 2048)
                .ok_or_else(invalid)?;
            self.check_echo(token)?;
            ensure!(
                cursors.insert(token.to_owned()),
                "Repeated model catalog page."
            );
            page = Some((param, token.to_owned()));
        }
        bail!("Too many model catalog pages.")
    }
}

fn model_id(provider: Provider, entry: &Value) -> Option<&str> {
    if provider.id == "gemini" {
        let methods = entry["supportedGenerationMethods"].as_array()?;
        if !methods.iter().any(|m| m == "generateContent") {
            return None;
        }
        return entry["name"].as_str()?.strip_prefix("models/");
    }
    let id = entry["id"].as_str()?;
    if entry["active"] == false
        || entry["capabilities"]["completion_chat"] == false
        || entry["architecture"]["output_modalities"]
            .as_array()
            .is_some_and(|a| !a.iter().any(|m| m == "text"))
    {
        return None;
    }
    if matches!(provider.id, "openai" | "groq")
        && [
            "embedding",
            "whisper",
            "transcribe",
            "tts-",
            "dall-e",
            "gpt-image",
            "moderation",
            "realtime",
            "audio",
            "sora-",
            "prompt-guard",
            "safeguard",
        ]
        .iter()
        .any(|s| id.contains(s))
    {
        return None;
    }
    Some(id)
}

// Prefer an exact default, then the first provider-reported member of that
// family. Date suffixes are recognized only for providers using snapshot IDs.
fn family(provider: Provider, id: &str) -> &str {
    let pattern = match provider.id {
        "anthropic" => "-00000000",
        "openai" | "openrouter" | "opencode" => "-0000-00-00",
        _ => return id,
    };
    if id.len() > pattern.len() && id.is_ascii() {
        let (base, suffix) = id.split_at(id.len() - pattern.len());
        if suffix.bytes().zip(pattern.bytes()).all(|(c, p)| {
            if p == b'-' {
                c == p
            } else {
                c.is_ascii_digit()
            }
        }) {
            return base;
        }
    }
    id
}

fn order(provider: Provider, models: &mut Vec<String>) {
    let mut seen = HashSet::new();
    models.retain(|id| valid_model(provider, id) && seen.insert(id.clone()));

    let ranks: HashMap<_, _> = provider
        .preferred
        .iter()
        .copied()
        .enumerate()
        .map(|(rank, id)| (id, rank))
        .collect();
    let default = provider
        .preferred
        .first()
        .and_then(|&wanted| {
            models.iter().find(|id| *id == wanted).or_else(|| {
                models
                    .iter()
                    .find(|id| family(provider, id) == family(provider, wanted))
            })
        })
        .cloned();
    // T3's grouped favorites become the selected default, followed by explicit
    // preference ranks. A stable sort retains discovery order for unranked IDs.
    models.sort_by_key(|id| {
        (
            Some(id) != default.as_ref(),
            ranks.get(id.as_str()).copied().unwrap_or(usize::MAX),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::lookup;
    use serde_json::json;
    #[test]
    fn model_preferences_use_exact_then_family_then_stable_discovery_order() {
        let p = lookup("openai").unwrap();
        let mut models = [
            "last",
            "gpt-4.1-mini",
            "gpt-5-mini-2025-08-07",
            "first",
            "last",
            "bad\nid",
        ]
        .map(str::to_owned)
        .to_vec();
        order(p, &mut models);
        assert_eq!(
            models,
            ["gpt-5-mini-2025-08-07", "gpt-4.1-mini", "last", "first"]
        );
        models.push("gpt-5-mini".into());
        order(p, &mut models);
        assert_eq!(
            models,
            [
                "gpt-5-mini",
                "gpt-4.1-mini",
                "gpt-5-mini-2025-08-07",
                "last",
                "first"
            ]
        );
        assert_eq!(model_id(p, &json!({"id":"text-embedding-3-small"})), None);
    }
}
