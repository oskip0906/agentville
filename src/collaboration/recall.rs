//! Keep demo records, capacity, duplicate checks and deletion fingerprints
//! independent of live work. Only the settings projection combines the lists.
use crate::{engine::rows, memory};
use anyhow::Result;
use serde_json::{Value, json};

fn demo_store(p: &Value) -> Value {
    json!({
        "id": p["id"],
        "agents": rows(p, "agents").iter().map(|a|json!({"id":a["id"]})).collect::<Vec<_>>(),
        "memories": rows(p, "demoMemories"),
        "forgotten": rows(p, "demoForgotten"),
    })
}

fn update_demo(p: &mut Value, update: impl FnOnce(&mut Value) -> Result<()>) -> Result<()> {
    let mut demo = demo_store(p);
    update(&mut demo)?;
    p["demoMemories"] = demo["memories"].take();
    p["demoForgotten"] = demo["forgotten"].take();
    Ok(())
}

pub fn project_settings(p: &mut Value) {
    if !rows(p, "demoMemories").is_empty() {
        let mut all = rows(p, "memories").to_vec();
        all.extend_from_slice(rows(p, "demoMemories"));
        p["memories"] = Value::Array(all);
    }
}

pub fn edit(p: &mut Value, command: &Value) -> Result<()> {
    if rows(p, "demoMemories")
        .iter()
        .any(|m| m["id"] == command["id"])
    {
        update_demo(p, |demo| memory::action(demo, command))
    } else {
        memory::action(p, command)
    }
}

pub(super) fn remember(
    p: &mut Value,
    actor: &str,
    kind: &str,
    content: &str,
    shared: bool,
) -> Result<()> {
    let w = &p["workflow"];
    let demo = w["brief"]["mode"] == "scripted";
    let prefix = if demo { "demo:" } else { "" };
    let source = format!("{prefix}{}:{}", crate::engine::s(w, "id"), w["turn"]);
    let save = |store: &mut Value| {
        memory::remember(store, actor, kind, content, &source)?;
        if shared {
            memory::remember(store, "", kind, content, &source)?;
        }
        Ok(())
    };
    if demo { update_demo(p, save) } else { save(p) }
}
