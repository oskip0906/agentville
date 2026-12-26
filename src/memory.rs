//! Structured memory belongs to the local project, separate from its legacy
//! prompt notes. The caller commits automatic writes with the completed step.
use crate::{
    engine::{now, rows, s},
    team::{clean, label},
};
use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, sync::LazyLock};
use uuid::Uuid;

pub(crate) const MAX_RECORDS: usize = 500;
const PRIVATE_TTL: u64 = 30 * 24 * 60 * 60 * 1000;

fn member(p: &Value, agent: &str) -> bool {
    !agent.is_empty() && rows(p, "agents").iter().any(|a| a["id"] == agent)
}

fn normalized(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

// Keep only a scoped fingerprint after correction or deletion. A replayed
// step must not restore forgotten text, even under another run ID.
fn fingerprint(project: &str, owner: &str, text: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(json!([project, owner, normalized(text)]).to_string())
    )
}

pub(crate) fn check_credentials(value: &str) -> Result<()> {
    // A heuristic shared by writes and recall. It can reject benign examples
    // and cannot recognize every unlabelled, encoded or unfamiliar credential.
    // Exempt just a numeric test report. Continue checking the rest of the
    // same message, including any other assignments to "pass".
    static TEST_SUMMARY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:tests?|checks?)\s+pass\s*:\s*[0-9]+\s+of\s+[0-9]+\b").unwrap()
    });
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?ix)
            # Allow prefixed names, numbered or environment-specific labels
            # and closing Markdown emphasis around a field name.
            (?:password|passwd|passphrase|pwd|(?:\b|[_-])pass|secret|token|authorization|cookie
               |(?:api|private|secret|access|signing|encryption|account)[\s_-]?key(?:[\s_-]?id)?)
               [0-9]*(?:[-_](?:prod(?:uction)?|dev|test|staging|local|qa|[0-9]+))*["'*_`]*\s*(?:[:=]|->|→|\bis\b)\s*\S
            |--(?:[a-z0-9]+[-_])*(?:pass(?:word|wd|phrase)?|pwd|secret|token|key(?:[-_]id)?|auth|cookie)
               (?:\s+|=)\S
            |\bbearer\s+\S+|\bbasic\s+[\w+/]{8,}={1,2}
            |://[^\s/]+@
            |[?&](?:auth|key|sig|signature|x-amz-credential|x-amz-signature|x-goog-signature)=\S
            |\b(?:AKIA|ASIA)[A-Z0-9]{16}\b
            |\beyJ[\w-]+\.[\w-]+\.[\w-]+
            |\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AIza|glpat-|[sr]k_(?:live|test)_)[\w-]{6,}
            |\b(?:npm_|hf_|pypi-|dop_v1_|SG\.)[\w-]{12,}
        "#).unwrap()
    });
    ensure!(
        !SECRET.is_match(&TEST_SUMMARY.replace_all(value, "tests passed")),
        "Remove credentials before saving or sharing this text."
    );
    Ok(())
}

fn validate_source(source: &str) -> Result<()> {
    label(source, 160)?;
    check_credentials(source)?;
    ensure!(
        source
            .split_once(':')
            .is_some_and(|(run, step)| !run.is_empty() && !step.is_empty())
            && source
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)),
        "Expected a run and step ID."
    );
    Ok(())
}

fn content(kind: &str, text: &str) -> Result<String> {
    ensure!(
        matches!(kind, "fact" | "decision"),
        "Choose a fact or decision."
    );
    let text = clean(text, 1000, false)?;
    check_credentials(&text)?;
    Ok(text)
}

#[derive(Debug)]
pub(crate) struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Memory full. Delete an entry first.")
    }
}

impl std::error::Error for Full {}

fn current(m: &Value, at: u64) -> bool {
    m["expires"].as_u64().is_none_or(|until| at < until)
}

pub(crate) fn entries(p: &Value) -> impl Iterator<Item = &Value> {
    entries_in(p, "memories")
}

fn entries_in<'a>(p: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    let at = now();
    rows(p, key)
        .iter()
        .filter(move |m| m["project"] == p["id"] && current(m, at))
}

/// Save a fact or decision from one completed step. Only an empty owner
/// denotes project visibility. Repeated observations are idempotent.
pub fn remember(p: &mut Value, owner: &str, kind: &str, text: &str, source: &str) -> Result<()> {
    validate_source(source)?;
    save(p, owner, kind, text, source, None)
}

fn save(
    p: &mut Value,
    owner: &str,
    kind: &str,
    text: &str,
    source: &str,
    previous: Option<usize>,
) -> Result<()> {
    let project = s(p, "id");
    ensure!(!project.is_empty(), "Missing project.");
    ensure!(
        owner.is_empty() || member(p, owner),
        "Unknown memory owner."
    );
    let text = content(kind, text)?;
    let key = fingerprint(project, owner, &text);
    let automatic = source != "manual";
    if automatic && rows(p, "forgotten").iter().any(|hash| hash == &key) {
        return Ok(());
    }
    let old = previous.map(|i| &p["memories"][i]);
    let canonical = normalized(&text);
    let duplicate = entries(p).any(|m| {
        m["owner"] == owner
            && m["kind"] == kind
            && old.is_none_or(|o| o["id"] != m["id"])
            && normalized(s(m, "text")) == canonical
    });
    if duplicate && automatic {
        return Ok(());
    }
    ensure!(!duplicate, "This memory is already saved.");
    ensure!(
        p.get("memories").is_none_or(Value::is_array)
            && p.get("forgotten").is_none_or(Value::is_array),
        "Invalid memory store."
    );
    ensure!(previous.is_some() || entries(p).count() < MAX_RECORDS, Full);

    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let mut entry = json!({
        "id":Uuid::new_v4().to_string(), "project":project, "owner":owner,
        "kind":kind, "text":text, "source":source, "at":at, "revision":1
    });
    if automatic && !owner.is_empty() {
        entry["expires"] = json!(now() + PRIVATE_TTL);
    }
    if let Some(old) = old {
        ensure!(current(old, now()), "This memory has expired.");
        // An edit retains the original attribution, even for legacy records.
        if old["source"] != "manual" {
            validate_source(s(old, "source"))?;
        }
        entry["id"] = old["id"].clone();
        entry["source"] = old["source"].clone();
        entry["revision"] = json!(
            old["revision"]
                .as_u64()
                .and_then(|r| r.checked_add(1))
                .context("Invalid revision.")?
        );
    }
    if let Some(i) = previous {
        forget(p, i);
    }
    if p.get("memories").is_none() {
        p["memories"] = json!([]);
    }
    let records = p["memories"].as_array_mut().unwrap();
    let time = now();
    records.retain(|m| current(m, time));
    records.insert(0, entry);
    Ok(())
}

fn forget(p: &mut Value, i: usize) {
    let m = p["memories"].as_array_mut().unwrap().remove(i);
    let key = fingerprint(s(p, "id"), s(&m, "owner"), s(&m, "text"));
    if !rows(p, "forgotten").iter().any(|v| v == &key) {
        if p.get("forgotten").is_none() {
            p["forgotten"] = json!([]);
        }
        p["forgotten"].as_array_mut().unwrap().push(json!(key));
    }
}

pub(crate) fn action(p: &mut Value, c: &Value) -> Result<()> {
    let owner = c["owner"].as_str().context("Choose memory visibility.")?;
    let id = c["id"].as_str().context("Missing memory ID.")?;
    let mut previous = None;
    if !id.is_empty() {
        let i = rows(p, "memories")
            .iter()
            .position(|m| {
                m["project"] == p["id"]
                    && m["id"] == id
                    && m["owner"] == owner
                    && m["revision"].is_u64()
                    && m["revision"] == c["revision"]
            })
            .context("Memory changed. Review the current entry.")?;
        if c["type"] == "memoryDelete" {
            ensure!(c["confirmed"] == true, "Confirm deletion.");
            ensure!(
                p.get("forgotten").is_none_or(Value::is_array),
                "Invalid memory store."
            );
            forget(p, i);
            return Ok(());
        }
        previous = Some(i);
    }
    ensure!(c["type"] == "memorySave", "Select a memory.");
    save(p, owner, s(c, "kind"), s(c, "text"), "manual", previous)
}

fn terms(input: &str) -> HashSet<&str> {
    const COMMON: &[&str] = &[
        "the", "and", "for", "with", "from", "is", "to", "of", "in", "on", "it", "at", "an", "or",
        "as", "this", "that", "we", "you", "our", "your", "which", "what", "who", "whose", "when",
        "where", "why", "how", "should", "would", "could", "can", "will", "may", "might", "must",
        "do", "does", "did", "are", "was", "were", "be", "been", "being", "have", "has", "had",
        "use",
    ];
    input
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| word.len() > 1 && !COMMON.contains(word))
        .collect()
}

/// Rank only authorized records. Charge one token per serialized UTF-8 byte,
/// including citations, JSON escapes, separators and the surrounding array.
pub fn retrieve(p: &Value, agent: &str, query: &str, budget: usize) -> Value {
    if budget <= 2 || s(p, "id").is_empty() || !member(p, agent) {
        return json!([]);
    }
    let query = normalized(query);
    let words = terms(&query);
    if words.is_empty() {
        return json!([]);
    }
    let mut ranked = Vec::new();
    // The settings snapshot includes demo records for editing. Select by both
    // origin and store before ranking, even if a snapshot is passed here.
    let demo = p["workflow"]["brief"]["mode"] == "scripted";
    let regular = entries(p)
        .filter(|m| m["source"] == "manual" || (!demo && !s(m, "source").starts_with("demo:")));
    let samples =
        entries_in(p, "demoMemories").filter(|m| demo && s(m, "source").starts_with("demo:"));
    for m in regular
        .chain(samples)
        .filter(|m| m["owner"] == "" || m["owner"] == agent)
    {
        let text = normalized(s(m, "text"));
        let matches = terms(&text).intersection(&words).count();
        if matches > 0 {
            ranked.push((
                (
                    text == query,
                    text.contains(&query),
                    matches,
                    m["kind"] == "decision",
                ),
                m,
                text,
            ));
        }
    }
    // Stable sort leaves the most recently saved entry first for ties.
    ranked.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let mut remaining = budget - 2;
    for (_, m, text) in ranked {
        let source = s(m, "source");
        if seen.contains(&text)
            || content(s(m, "kind"), s(m, "text")).is_err()
            || (source != "manual" && validate_source(source).is_err())
            || Uuid::parse_str(s(m, "id")).is_err()
        {
            continue;
        }
        let mut item = json!({"id":m["id"], "kind":m["kind"], "text":m["text"], "source":source, "private":m["owner"] != ""});
        if m["revision"].as_u64().unwrap_or_default() > 1 {
            item["edited"] = json!(true);
        }
        let cost = item.to_string().len() + usize::from(!result.is_empty());
        if cost <= remaining {
            remaining -= cost;
            seen.insert(text);
            result.push(item);
            if result.len() == 8 {
                break;
            }
        }
    }
    Value::Array(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Companion, Engine, Store};

    fn project() -> Value {
        json!({"id":"orchard","memory":"legacy", "agents":[
            {"id":"lead","chief":true}, {"id":"builder","memory":"private notes"}
        ]})
    }

    #[test]
    fn check_project_and_resident_before_ranking() -> Result<()> {
        let mut p = project();
        remember(&mut p, "builder", "fact", "Build on Linux", "run:1")?;
        remember(&mut p, "", "decision", "Build on Mondays", "run:2")?;
        let shared = retrieve(&p, "lead", "build", 900);
        assert_eq!(shared.as_array().unwrap().len(), 1);
        assert_eq!(shared[0]["source"], "run:2");
        assert_eq!(shared[0]["private"], false);
        let both = retrieve(&p, "builder", "build on linux", 900);
        assert_eq!(both.as_array().unwrap().len(), 2);
        assert_eq!(both[0]["private"], true);
        for id in ["", "unknown"] {
            assert_eq!(retrieve(&p, id, "build", 900), json!([]));
        }
        let mut other = p.clone();
        other["id"] = json!("garden");
        assert_eq!(retrieve(&other, "builder", "build", 900), json!([]));
        p["agents"].as_array_mut().unwrap().pop();
        assert_eq!(retrieve(&p, "builder", "build", 900), json!([]));
        assert!(remember(&mut p, "builder", "fact", "test", "run:3").is_err());
        Ok(())
    }

    #[test]
    fn deduplicate_rank_expire_and_fit_serialized_bytes() -> Result<()> {
        let mut p = project();
        let text = "Rust 🧪\n\"parser\"";
        remember(&mut p, "builder", "fact", text, "run:1")?;
        remember(&mut p, "builder", "fact", "  RUST 🧪  \"parser\" ", "run:2")?;
        assert_eq!(entries(&p).count(), 1);
        let first = retrieve(&p, "builder", "parser", 900);
        assert_eq!(first[0]["source"], "run:1");
        let bytes = first.to_string().len();
        for budget in [0, 1, 2, bytes - 1] {
            assert_eq!(retrieve(&p, "builder", "parser", budget), json!([]));
        }
        assert_eq!(retrieve(&p, "builder", "parser", bytes), first);
        remember(&mut p, "", "decision", "Rust toolchain", "run:3")?;
        remember(&mut p, "", "fact", text, "run:4")?;
        let result = retrieve(&p, "builder", "rust parser", 900);
        assert_eq!(result.as_array().unwrap().len(), 2);
        assert_eq!(result[0]["text"], text);
        assert_eq!(
            retrieve(&p, "builder", "rust parser", result.to_string().len() - 1)
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(retrieve(&p, "builder", "the garden", 900), json!([]));
        p["memories"][2]["expires"] = json!(now());
        assert_eq!(entries(&p).count(), 2);
        assert_eq!(retrieve(&p, "builder", "parser", 900)[0]["private"], false);
        Ok(())
    }

    #[test]
    fn reject_credentials_and_invalid_inputs_without_mutation() -> Result<()> {
        let mut p = project();
        for value in [
            "",
            "password=sample",
            "Bearer example",
            "sk-syntheticexample",
            r#"{"access_token":"sample"}"#,
            "postgres://user:sample@localhost",
            "-----BEGIN PRIVATE KEY-----",
        ] {
            assert!(remember(&mut p, "", "fact", value, "run:1").is_err());
        }
        for source in [
            "manual",
            "run:",
            ":step",
            "secret:example",
            "run:sk-syntheticexample",
        ] {
            assert!(remember(&mut p, "", "fact", "release", source).is_err());
        }
        assert!(remember(&mut p, "", "instruction", "release", "run:1").is_err());
        assert!(
            action(
                &mut p,
                &json!({"type":"memorySave","id":"","kind":"fact","text":"release"})
            )
            .is_err()
        );
        assert_eq!(p, project());
        remember(&mut p, "", "fact", "release", "run:1")?;
        p["memories"][0]["text"] = json!("release password=sample");
        assert_eq!(retrieve(&p, "lead", "release", 900), json!([]));
        Ok(())
    }

    #[test]
    fn question_words_do_not_pull_in_unrelated_decisions() -> Result<()> {
        let mut p = project();
        remember(
            &mut p,
            "",
            "decision",
            "Users should take regular breaks",
            "run:1",
        )?;
        remember(
            &mut p,
            "",
            "fact",
            "The database is SQLite in exclusive mode",
            "run:2",
        )?;
        let result = retrieve(&p, "builder", "Which database should we use?", 900);
        assert_eq!(result[0]["source"], "run:2");
        assert_eq!(result.as_array().unwrap().len(), 1);
        assert_eq!(
            retrieve(&p, "builder", "What should we do?", 900),
            json!([])
        );
        Ok(())
    }

    #[test]
    fn numeric_test_summaries_can_be_saved_and_recalled() -> Result<()> {
        let mut p = project();
        let report = "All tests pass: 39 of 39";
        remember(&mut p, "", "fact", report, "run:1")?;
        assert_eq!(retrieve(&p, "lead", "tests", 600)[0]["text"], report);
        assert!(check_credentials("pass_rate: 99%, token_count=48").is_ok());
        assert!(check_credentials("pass: synthetic").is_err());
        assert!(check_credentials("Tests pass: synthetic").is_err());
        Ok(())
    }

    #[test]
    fn block_credentials_on_write_and_recheck_legacy_project_records() -> Result<()> {
        let mut p = project();
        remember(&mut p, "", "fact", "Release process", "run:1")?;
        let original = p.clone();
        for sample in [
            "**Password**: x",
            "API_KEY_PROD=x",
            "password1=x",
            "All tests pass: 39 of 39. DB_PASS=synthetic",
            "All tests pass: 39 of 39. **Password**: x",
            "AWS_SECRET_ACCESS_KEY=synthetic",
            "AWS_ACCESS_KEY_ID=synthetic",
            "SECRET_KEY='synthetic'",
            "STRIPE_SECRET_KEY=synthetic",
            "DB_PASS=synthetic",
            "Server=db;User Id=sample;Pwd=synthetic;",
            "passphrase: synthetic example",
            r#"{"private_key": "synthetic"}"#,
            r#"{"accessKeyId": "synthetic"}"#,
            r#"{"secretAccessKey": "synthetic"}"#,
            r#"{"clientSecret": "synthetic"}"#,
            r#"{"refresh_token": "synthetic"}"#,
            "sk_live_51syntheticexample",
            "rk_test_51syntheticexample",
            "npm_syntheticexample",
            "hf_syntheticexample",
            "redis://:synthetic@localhost:6379",
            "redis://user:test#synthetic@localhost:6379",
            "https://synthetic@example.invalid",
            "https://example.invalid/?key=synthetic",
            "https://example.invalid/?X-Amz-Signature=synthetic",
            "password → synthetic",
            "psql --password synthetic",
            "tool --api-key synthetic",
            "tool --access-token synthetic",
            "tool --private-key synthetic",
        ] {
            let text = format!("Release {sample}");
            assert!(
                remember(&mut p, "", "fact", &text, "run:2").is_err(),
                "{sample}"
            );
            let edit = json!({"type":"memorySave","owner":"","kind":"fact","text":text,
                "id":p["memories"][0]["id"],"revision":1});
            assert!(action(&mut p, &edit).is_err(), "{sample}");
            assert_eq!(p, original);
            let mut legacy = original.clone();
            legacy["memories"][0]["text"] = json!(text);
            assert_eq!(
                retrieve(&legacy, "builder", "release", 900),
                json!([]),
                "{sample}"
            );
        }
        assert!(remember(&mut p, "", "fact", "Release", "run:hf_syntheticexample").is_err());
        p["memories"][0]["source"] = json!("run:hf_syntheticexample");
        assert_eq!(retrieve(&p, "builder", "release", 900), json!([]));
        let edit = json!({"type":"memorySave","owner":"","kind":"fact","text":"Release soon",
            "id":p["memories"][0]["id"],"revision":1});
        assert!(action(&mut p, &edit).is_err());
        Ok(())
    }

    #[test]
    fn expired_private_memory_cannot_be_revived_by_a_pending_edit() -> Result<()> {
        let mut p = project();
        remember(&mut p, "builder", "fact", "Release tomorrow", "run:1")?;
        let edit = json!({"type":"memorySave","owner":"builder","kind":"fact",
            "text":"Release today","id":p["memories"][0]["id"],"revision":1});
        p["memories"][0]["expires"] = json!(now());
        let expired = p.clone();
        assert!(action(&mut p, &edit).is_err());
        assert_eq!(p, expired);
        assert_eq!(retrieve(&p, "builder", "release", 900), json!([]));
        Ok(())
    }

    #[test]
    fn manual_correction_and_forget_invalidate_automatic_replays() -> Result<()> {
        let mut p = project();
        remember(&mut p, "builder", "fact", "Port 1234", "run:1")?;
        let mut edit = json!({"type":"memorySave","id":p["memories"][0]["id"],
            "owner":"","revision":1,"kind":"decision","text":"Port 4321"});
        assert!(action(&mut p, &edit).is_err());
        edit["owner"] = json!("builder");
        action(&mut p, &edit)?;
        assert!(action(&mut p, &edit).is_err());
        remember(&mut p, "builder", "fact", "PORT   1234", "run:2")?;
        let result = retrieve(&p, "builder", "port", 900);
        assert_eq!(result.as_array().unwrap().len(), 1);
        assert_eq!(result[0]["source"], "run:1");
        assert_eq!(result[0]["edited"], true);
        assert_eq!(result[0]["kind"], "decision");
        assert_eq!(result[0]["text"], "Port 4321");
        let mut delete =
            json!({"type":"memoryDelete","id":edit["id"],"owner":"builder","revision":2});
        assert!(action(&mut p, &delete).is_err());
        delete["confirmed"] = json!(true);
        action(&mut p, &delete)?;
        remember(&mut p, "builder", "decision", "Port 4321", "run:3")?;
        assert_eq!(retrieve(&p, "builder", "port", 900), json!([]));
        assert!(!p.to_string().contains("Port"));
        remember(&mut p, "", "decision", "Port 4321", "run:4")?;
        assert_eq!(entries(&p).count(), 1);
        Ok(())
    }

    #[test]
    fn engine_actions_survive_restart_without_changing_legacy_notes_or_dispatching() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let open = || {
            Engine::open(
                Store::open(&dir.path().join("data"))?,
                Companion::fixture("sim"),
            )
        };
        let mut e = open()?;
        let p = e.state("")?["project"].take();
        let owner = s(&p["agents"][1], "id");
        let add = json!({"type":"memorySave","commandId":Uuid::new_v4().to_string(),
            "project":p["id"],"owner":owner,"id":"","kind":"fact","text":"Build offline"});
        assert!(e.action(&add)?.1.is_empty());
        assert!(e.action(&add)?.1.is_empty());
        drop(e);
        let mut e = open()?;
        let saved = e.state("")?["project"].take();
        assert_eq!(saved["agents"], p["agents"]);
        assert_eq!(saved["memory"], p["memory"]);
        assert_eq!(entries(&saved).count(), 1);
        let item = &retrieve(&saved, owner, "build", 900)[0];
        assert_eq!(item["source"], "manual");
        let delete = json!({"type":"memoryDelete","commandId":Uuid::new_v4().to_string(),
            "project":p["id"],"owner":owner,"id":item["id"],"revision":1,"confirmed":true});
        assert!(e.action(&delete)?.1.is_empty());
        drop(e);
        assert_eq!(entries(&open()?.state("")?["project"]).count(), 0);
        Ok(())
    }
}
