use crate::{companion::Companion, store::Store};
use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use serde_json::{Value, json};
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
fn required(v: &Value, key: &str, max: usize, optional: bool) -> Result<String> {
    clean(
        v.get(key)
            .and_then(Value::as_str)
            .context(format!("Expected text up to {max} characters."))?,
        max,
        optional,
    )
}
pub fn clean(value: &str, max: usize, optional: bool) -> Result<String> {
    ensure!(
        value.encode_utf16().count() <= max
            && !value
                .chars()
                .any(|c| matches!(c, '\0'..='\x08' | '\x0b' | '\x0c' | '\x0e'..='\x1f')),
        "Expected text up to {max} characters."
    );
    let text = value.trim();
    ensure!(optional || !text.is_empty(), "Enter a value.");
    static SECRET: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)(-----BEGIN [^\n]*PRIVATE KEY|\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-)[\w-]{12,}|\bBearer\s+[\w.-]{8,}|\b(?:password|api[_-]?key|access[_-]?token|secret)\s*[:=]\s*\S+)").unwrap()
    });
    ensure!(
        !SECRET.is_match(text),
        "This looks like a secret. Remove it and use the native provider settings."
    );
    Ok(text.to_owned())
}
pub fn label(value: &str, max: usize) -> Result<String> {
    let text = clean(value, max, false)?;
    ensure!(!text.contains(['\r', '\n', '\t']), "Use a single line.");
    Ok(text)
}
fn lbl(v: &Value, key: &str, max: usize) -> Result<String> {
    label(
        v.get(key)
            .and_then(Value::as_str)
            .context(format!("Expected text up to {max} characters."))?,
        max,
    )
}
pub fn busy(a: &Value) -> bool {
    matches!(s(a, "status"), "running" | "waiting" | "unknown")
}
pub fn event(p: &mut Value, text: &str, agent: &str) {
    if let Some(events) = p.get_mut("events").and_then(Value::as_array_mut) {
        events.insert(0, json!({"id":id(),"at":now(),"agent":agent,"text":text}));
        events.truncate(200);
    }
}
fn resident() -> Value {
    json!({"id":id(),"provider":"sim","model":"local","status":"idle","task":"","memory":"","queue":[],"threadId":"","output":""})
}
fn array<'a>(p: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    p.get(key)
        .and_then(Value::as_array)
        .context(format!("Invalid project {key}."))
}
fn index(p: &Value, key: &str, id: &str) -> Result<usize> {
    array(p, key)?
        .iter()
        .position(|a| s(a, "id") == id)
        .context("Item not found in this project.")
}
pub(crate) fn members(p: &Value, c: &Value, max: usize) -> Result<Vec<String>> {
    let list = c
        .get("members")
        .and_then(Value::as_array)
        .context(format!("Select 1–{max} distinct residents."))?;
    let mut result = Vec::new();
    ensure!(
        !list.is_empty() && list.len() <= max,
        "Select 1–{max} distinct residents."
    );
    for v in list {
        let member = v.as_str().context("Item not found in this project.")?;
        ensure!(
            !result.iter().any(|x| x == member),
            "Select 1–{max} distinct residents."
        );
        index(p, "agents", member)?;
        result.push(member.to_owned());
    }
    Ok(result)
}
pub fn create_project(store: &Store, name: &str) -> Result<Value> {
    let projects = store.list()?;
    ensure!(
        projects.len() < 50
            && !projects
                .iter()
                .any(|p| s(p, "name").to_lowercase() == name.to_lowercase()),
        "Use a unique project name. Maximum 50 projects."
    );
    let mut p = json!({"id":id(),"name":name,"memory":"","t3Project":"","mail":[],"events":[],"meetings":[],"pods":[],"agents":[]});
    for (i, (name, role, instructions)) in [
        (
            "Ada",
            "Chief of Staff",
            "Clarify the goal, coordinate the team and record decisions.",
        ),
        (
            "Kit",
            "Builder",
            "Implement focused changes and explain how to verify them.",
        ),
        (
            "Rue",
            "Reviewer",
            "Review changes for regressions and missing tests.",
        ),
        (
            "Sol",
            "Researcher",
            "Investigate open questions and cite supporting evidence.",
        ),
    ]
    .iter()
    .enumerate()
    {
        let mut a = resident();
        a["name"] = json!(name);
        a["role"] = json!(role);
        a["chief"] = json!(i == 0);
        store.write_role(&mut a, instructions)?;
        p["agents"].as_array_mut().unwrap().push(a);
    }
    event(&mut p, "Town ready · offline simulator", "");
    store.put(&p)?;
    Ok(p)
}
pub fn edit_team(p: &mut Value, c: &Value, store: &Store, companion: &Companion) -> Result<()> {
    let mut next = p.clone();
    edit_inner(&mut next, c, store, companion)?;
    *p = next;
    Ok(())
}
fn edit_inner(p: &mut Value, c: &Value, store: &Store, companion: &Companion) -> Result<()> {
    match s(c, "type") {
        "bind" => {
            ensure!(
                !array(p, "agents")?.iter().any(busy),
                "Resolve active work before changing a binding."
            );
            let target = s(c, "t3Project");
            if !target.is_empty() {
                let connection = companion.connection(target);
                index(&connection, "projects", target)?;
                for other in store.list()? {
                    if s(&other, "id") != s(p, "id")
                        && s(&store.get(s(&other, "id"))?, "t3Project") == target
                    {
                        bail!("This T3 project is already bound to another town.");
                    }
                }
            }
            ensure!(
                !array(p, "agents")?
                    .iter()
                    .any(|a| s(a, "provider") != "sim")
                    || s(p, "t3Project") == target,
                "Return residents to the simulator before changing projects."
            );
            p["t3Project"] = json!(if target.is_empty() {
                String::new()
            } else {
                label(target, 256)?
            });
            event(
                p,
                if target.is_empty() {
                    "Disconnected local T3 project"
                } else {
                    "Bound local T3 project"
                },
                "",
            );
        }
        "saveAgent" => {
            let existing = !s(c, "agent").is_empty();
            let pos = if existing {
                Some(index(p, "agents", s(c, "agent"))?)
            } else {
                None
            };
            let mut a = pos.map(|i| p["agents"][i].clone()).unwrap_or_else(resident);
            ensure!(
                !busy(&a),
                "Wait for a checkpoint before editing this resident."
            );
            ensure!(
                existing || array(p, "agents")?.len() < 32,
                "Maximum 32 residents."
            );
            let name = lbl(c, "name", 64)?;
            ensure!(
                !array(p, "agents")?
                    .iter()
                    .any(|other| s(other, "id") != s(&a, "id")
                        && s(other, "name").to_lowercase() == name.to_lowercase()),
                "Choose a unique resident name."
            );
            let chief = c
                .get("chief")
                .and_then(Value::as_bool)
                .context("Select another Chief first.")?;
            let was_chief = a["chief"].as_bool().unwrap_or(false);
            ensure!(!was_chief || chief, "Select another Chief first.");
            if chief && !was_chief {
                let prior = array(p, "agents")?
                    .iter()
                    .position(|x| x["chief"].as_bool() == Some(true))
                    .context("Select another Chief first.")?;
                ensure!(
                    !busy(&p["agents"][prior]),
                    "Wait for the Chief to finish first."
                );
                p["agents"][prior]["chief"] = json!(false);
            }
            let provider = lbl(c, "provider", 256)?;
            let model = if provider == "sim" {
                "local".to_owned()
            } else {
                lbl(c, "model", 256)?
            };
            let transport = if provider == "sim" {
                "sim"
            } else {
                companion.transport
            };
            if s(&a, "provider") != provider
                || s(&a, "model") != model
                || s(&a, "name") != name
                || a.get("transport").and_then(Value::as_str).unwrap_or("cli") != transport
            {
                ensure!(
                    a["queue"].as_array().is_none_or(|q| q.is_empty()),
                    "Clear queued work before changing the destination."
                );
                a["threadId"] = json!("");
            }
            a["name"] = json!(name);
            a["role"] = json!(lbl(c, "role", 96)?);
            a["memory"] = json!(required(c, "memory", 4000, true)?);
            a["provider"] = json!(provider);
            a["transport"] = json!(transport);
            a["model"] = json!(model);
            a["chief"] = json!(chief);
            if provider != "sim" {
                let thread = companion.route(s(p, "t3Project"), &a)?;
                if !thread.is_empty() {
                    store.claim(&thread, s(&a, "id"))?;
                }
                a["threadId"] = json!(thread);
            }
            let instructions = required(c, "instructions", 8000, false)?;
            if s(&a, "roleFile").is_empty() || store.read_role(&a)? != instructions {
                store.write_role(&mut a, &instructions)?;
            }
            if s(&a, "phase") == "simulating" {
                a["output"] = json!("");
            }
            let agent = s(&a, "id").to_owned();
            if let Some(i) = pos {
                p["agents"][i] = a;
            } else {
                p["agents"].as_array_mut().unwrap().push(a);
            }
            event(
                p,
                if existing {
                    "Resident settings saved"
                } else {
                    "Resident joined"
                },
                &agent,
            );
        }
        "removeAgent" => {
            let i = index(p, "agents", s(c, "agent"))?;
            let a = &p["agents"][i];
            let aid = s(a, "id");
            ensure!(
                a["chief"].as_bool() != Some(true),
                "Select another Chief first."
            );
            let included = |v: &Value| {
                v["members"]
                    .as_array()
                    .is_some_and(|m| m.iter().any(|x| x.as_str() == Some(aid)))
            };
            ensure!(
                !busy(a)
                    && a["queue"].as_array().is_none_or(|q| q.is_empty())
                    && !array(p, "pods")?.iter().any(included)
                    && !array(p, "meetings")?
                        .iter()
                        .any(|m| s(m, "decision").is_empty() && included(m)),
                "Resolve work, invitations and boards first."
            );
            let name = s(a, "name").to_owned();
            p["agents"].as_array_mut().unwrap().remove(i);
            event(p, &format!("{name} left the team"), "");
        }
        "saveMemory" => {
            p["memory"] = json!(required(c, "memory", 6000, true)?);
            for a in p["agents"]
                .as_array_mut()
                .context("Invalid project agents.")?
            {
                if s(a, "phase") == "simulating" && !busy(a) {
                    a["output"] = json!("");
                }
            }
            event(p, "Project memory updated", "");
        }
        "mail" => {
            ensure!(array(p, "mail")?.len() < 1000, "Local mailbox full.");
            let to = s(c, "to");
            index(p, "agents", to)?;
            let from = s(c, "from");
            if from != "human" {
                index(p, "agents", from)?;
            }
            let text = required(c, "text", 4000, false)?;
            p["mail"].as_array_mut().unwrap().insert(
                0,
                json!({"id":id(),"at":now(),"from":from,"to":to,"text":text,"read":false}),
            );
            event(p, "Mail delivered locally · no turn started", to);
        }
        "read" => {
            let i = index(p, "mail", s(c, "id"))?;
            p["mail"][i]["read"] = json!(true);
        }
        "meeting" => {
            ensure!(array(p, "meetings")?.len() < 200, "Meeting archive full.");
            let agenda = required(c, "agenda", 1000, false)?;
            let m = members(p, c, 32)?;
            let chief = array(p, "agents")?
                .iter()
                .find(|a| a["chief"].as_bool() == Some(true))
                .context("Select another Chief first.")?["id"]
                .as_str()
                .unwrap_or("")
                .to_owned();
            p["meetings"].as_array_mut().unwrap().insert(
                0,
                json!({"id":id(),"agenda":agenda,"members":m,"decision":""}),
            );
            event(p, "Meeting called · no turns started", &chief);
        }
        "decide" => {
            let i = index(p, "meetings", s(c, "id"))?;
            ensure!(
                s(&p["meetings"][i], "decision").is_empty(),
                "Decision already recorded."
            );
            p["meetings"][i]["decision"] = json!(required(c, "decision", 2000, false)?);
            event(p, "Human decision recorded", "");
        }
        "pod" => {
            ensure!(array(p, "pods")?.len() < 32, "Pod queue full.");
            let name = lbl(c, "name", 64)?;
            let objective = required(c, "objective", 1000, false)?;
            let m = members(p, c, 3)?;
            p["pods"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":id(),"name":name,"objective":objective,"members":m}));
            event(
                p,
                if array(p, "pods")?.len() > 2 {
                    "Pod queued"
                } else {
                    "Pod opened"
                },
                "",
            );
        }
        "release" => {
            let i = index(p, "pods", s(c, "id"))?;
            p["pods"].as_array_mut().unwrap().remove(i);
            event(p, "Pod released", "");
        }
        _ => bail!("Unknown command."),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_and_team_invariants() -> Result<()> {
        assert!(clean("password=example", 4000, false).is_err());
        assert!(label("two\nlines", 64).is_err());
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("data"))?;
        let mut p = create_project(&store, "Town")?;
        let companion = Companion::new(vec![])?;
        assert!(create_project(&store, "town").is_err());
        let chief = p["agents"][0]["id"].as_str().unwrap().to_owned();
        assert!(
            edit_team(
                &mut p,
                &json!({"type":"removeAgent","agent":chief}),
                &store,
                &companion
            )
            .is_err()
        );
        let member = p["agents"][1]["id"].as_str().unwrap().to_owned();
        edit_team(
            &mut p,
            &json!({"type":"pod","name":"Work","objective":"Build","members":[member]}),
            &store,
            &companion,
        )?;
        assert!(
            edit_team(
                &mut p,
                &json!({"type":"removeAgent","agent":member}),
                &store,
                &companion
            )
            .is_err()
        );
        edit_team(
            &mut p,
            &json!({"type":"mail","from":"human","to":member,"text":"Hello"}),
            &store,
            &companion,
        )?;
        assert_eq!(p["mail"][0]["text"], "Hello");
        Ok(())
    }
}
