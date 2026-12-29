use super::{Session, models::valid_model};
use anyhow::{Result, anyhow, ensure};
use serde_json::{Value, json};

impl Session {
    pub(super) fn request(
        &self,
        model: &str,
        instructions: &str,
        input: &str,
    ) -> Result<(String, Value)> {
        let model = if self.provider.id == "gemini" {
            model.strip_prefix("models/").unwrap_or(model)
        } else {
            model
        };
        ensure!(valid_model(self.provider, model), "Enter a valid model ID.");
        ensure!(!input.trim().is_empty(), "Enter a prompt.");
        Ok(match self.provider.id {
            "openai" | "xai" => (
                "responses".into(),
                json!({
                    "model":model, "instructions":instructions, "input":input, "store":false
                }),
            ),
            "anthropic" => (
                "messages".into(),
                json!({
                    "model":model, "system":instructions, "messages":[{"role":"user","content":input}], "max_tokens":8192
                }),
            ),
            "gemini" => (
                format!("models/{model}:generateContent"),
                json!({
                    "systemInstruction":{"parts":[{"text":instructions}]},
                    "contents":[{"role":"user", "parts":[{"text":input}]}]
                }),
            ),
            other => {
                let path = if other == "opencode" {
                    "inference/openai/v1/chat/completions"
                } else {
                    "chat/completions"
                };
                (
                    path.into(),
                    json!({
                        "model":model, "messages":[{"role":"system","content":instructions},
                        {"role":"user","content":input}]
                    }),
                )
            }
        })
    }

    pub(super) fn text(&self, reply: &Value) -> Result<String> {
        let invalid = || anyhow!("Provider returned no complete text response.");
        let mut text = String::new();
        let mut append = |v: &Value| {
            if let Some(s) = v.as_str() {
                text.push_str(s);
            }
        };
        match self.provider.id {
            "openai" | "xai" => {
                ensure!(
                    reply["status"].is_null() || reply["status"] == "completed",
                    "Incomplete provider response."
                );
                for item in reply["output"].as_array().ok_or_else(invalid)? {
                    if item["type"] == "message" {
                        for block in item["content"].as_array().ok_or_else(invalid)? {
                            if block["type"] == "output_text" {
                                append(&block["text"]);
                            }
                        }
                    }
                }
            }
            "anthropic" => {
                ensure!(
                    matches!(
                        reply["stop_reason"].as_str(),
                        None | Some("end_turn" | "stop_sequence")
                    ),
                    "Incomplete provider response."
                );
                for block in reply["content"].as_array().ok_or_else(invalid)? {
                    if block["type"] == "text" {
                        append(&block["text"]);
                    }
                }
            }
            "gemini" => {
                let first = &reply["candidates"][0];
                ensure!(
                    first["finishReason"].is_null() || first["finishReason"] == "STOP",
                    "Incomplete provider response."
                );
                for part in first["content"]["parts"].as_array().ok_or_else(invalid)? {
                    if part["thought"] != true {
                        append(&part["text"]);
                    }
                }
            }
            _ => {
                let first = &reply["choices"][0];
                ensure!(
                    first["finish_reason"].is_null() || first["finish_reason"] == "stop",
                    "Incomplete provider response."
                );
                let content = &first["message"]["content"];
                if let Some(parts) = content.as_array() {
                    for part in parts {
                        if part["type"] == "text" {
                            append(&part["text"]);
                        }
                    }
                } else {
                    append(content);
                }
            }
        }
        ensure!(!text.trim().is_empty(), "Provider returned no text.");
        self.check_echo(&text)?;
        Ok(text)
    }
}
