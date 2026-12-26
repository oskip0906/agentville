mod http;
use anyhow::{Result, ensure};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    io::{IsTerminal, Read, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use crate::team::label;
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().unwrap_or(0.) != 0.,
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
fn absolute(p: &Path) -> Result<PathBuf> {
    let p = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()?.join(p)
    };
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => (),
            _ => out.push(c.as_os_str()),
        }
    }
    Ok(out)
}
pub fn available(t: &Value) -> bool {
    [
        "idle",
        "completed",
        "cancelled",
        "failed",
        "interrupted",
        "rolled_back",
    ]
    .contains(&string(t, "status"))
        && !truth(&t["activeRunId"])
        && t["pendingRequestCount"] == 0
        && !truth(&t["waitingForInput"])
        && t["pendingBackgroundTasks"]
            .as_array()
            .is_none_or(|a| a.is_empty())
        && !truth(&t["blockedOnThreadWait"])
}
fn supervised(t: &Value) -> bool {
    let id = string(t, "threadId");
    t["runtimeMode"] == "approval-required"
        && !truth(&t["archived"])
        && !truth(&t["parentThreadId"])
        && !truth(&t["relationshipToParent"])
        && !truth(&t["settled"])
        && string(t, "title")
            .strip_prefix("AgentVille ")
            .is_some_and(|s| !s.is_empty() && !s.contains('\n'))
        && !id.starts_with('-')
        && !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_:.-".contains(&c))
        && truth(&t["providerInstanceId"])
        && t["providerInstanceId"] != "sim"
        && truth(&t["model"])
}
fn cli(args: &[&str], input: Option<&str>) -> Result<Value> {
    let mut cmd = Command::new("t3");
    cmd.args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for k in [
        "PATH",
        "HOME",
        "T3CODE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "LANG",
    ] {
        if let Some(v) = std::env::var_os(k)
            && !v.is_empty()
        {
            cmd.env(k, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        for name in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "SystemRoot"] {
            if let Some(v) = std::env::var_os(name) {
                cmd.env(name, v);
            }
        }
    }
    let mut child = cmd
        .spawn()
        .map_err(|_| anyhow::anyhow!("Native T3 command failed."))?;
    let mut stdin = child.stdin.take().unwrap();
    let data = input.unwrap_or("").as_bytes().to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&data));
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        (&mut stdout)
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut v)
            .map(|_| v)
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() < Duration::from_secs(15) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    // A descendant can keep an inherited pipe open after the CLI exits.
    while !(writer.is_finished() && reader.is_finished())
        && start.elapsed() < Duration::from_secs(15)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    ensure!(
        writer.is_finished() && reader.is_finished() && matches!(writer.join(), Ok(Ok(()))),
        "Native T3 command failed."
    );
    let data = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| anyhow::anyhow!("Native T3 command failed."))?;
    ensure!(
        status.is_some_and(|s| s.success()) && data.len() <= 4 * 1024 * 1024,
        "Native T3 command failed."
    );
    serde_json::from_slice(&data).map_err(|_| anyhow::anyhow!("Unexpected T3 response."))
}
#[derive(Clone)]
pub struct Companion {
    pub transport: &'static str,
    roots: Vec<PathBuf>,
    url: Option<String>,
    client: Arc<Mutex<Option<Arc<http::Client>>>>,
    catalog: Arc<RwLock<Option<Value>>>,
}
impl Companion {
    pub fn new(roots: Vec<PathBuf>) -> Result<Self> {
        let url = std::env::var("AGENTVILLE_MCP_URL").ok();
        if let Some(u) = &url {
            // Validate endpoint without reading stdin.
            let re =
                Regex::new(r"^http://(127\.0\.0\.1|localhost|\[::1\]):([1-9][0-9]{0,4})/mcp$")?;
            let captures = re.captures(u).ok_or_else(|| {
                anyhow::anyhow!("Expected a loopback HTTP MCP endpoint with explicit port.")
            })?;
            ensure!(
                captures[2].parse::<u32>()? <= 65535,
                "Expected a loopback HTTP MCP endpoint with explicit port."
            );
        }
        Ok(Self {
            transport: if url.is_some() { "mcp" } else { "cli" },
            roots: roots.iter().map(|p| absolute(p)).collect::<Result<_>>()?,
            url,
            client: Arc::new(Mutex::new(None)),
            catalog: Arc::new(RwLock::new(None)),
        })
    }
    fn call(&self, name: &str, args: Value) -> Result<Value> {
        let client = self
            .client
            .lock()
            .map_err(|_| anyhow::anyhow!("Local T3 MCP request failed."))?
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Discover T3 first."))?;
        client.call(name, args)
    }
    fn capabilities(&self, search: Option<&str>) -> Result<Vec<Value>> {
        let data = self.call(
            "orchestrator_capabilities",
            search.map_or(json!({}), |s| json!({"search":s})),
        )?;
        ensure!(
            data.get("parentThreadId") == Some(&Value::Null)
                && data["runtimeMode"] == "approval-required",
            "Use an external supervised MCP grant."
        );
        let providers = data["providers"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Unexpected T3 response."))?;
        providers.iter().filter(|p| p["providerInstanceId"] != "sim").map(|p| {
            let id = label(string(p,"providerInstanceId"),256)?;
            let name = label(if truth(&p["displayName"]) { string(p,"displayName") } else { &id },256)?;
            let models = p["models"].as_array().ok_or_else(|| anyhow::anyhow!("Unexpected T3 response."))?.iter().map(|m| label(string(m,"id"),256)).collect::<Result<Vec<_>>>()?;
            Ok(json!({"id":id,"name":name,"models":models,"omitted":p.get("omittedModels").filter(|v| !v.is_null()).cloned().unwrap_or(json!(0)),"supervised":p.get("runtimeModes").is_none_or(|v| v.is_null() || v.as_array().is_some_and(|a| a.contains(&json!("approval-required"))))}))
        }).collect()
    }
    pub fn discover(&mut self) -> Result<()> {
        *self.catalog.write().unwrap() = None;
        if self.transport == "mcp" {
            {
                let mut client = self
                    .client
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Local T3 MCP request failed."))?;
                if client.is_none() {
                    ensure!(
                        !std::io::stdin().is_terminal(),
                        "Supply an existing supervised MCP grant through a private pipe."
                    );
                    let mut grant = String::new();
                    std::io::stdin().take(16386).read_to_string(&mut grant)?;
                    ensure!(grant.len() <= 16384, "Invalid MCP grant.");
                    if grant.ends_with('\n') {
                        grant.pop();
                        if grant.ends_with('\r') {
                            grant.pop();
                        }
                    }
                    *client = Some(Arc::new(http::Client::new(
                        self.url.as_deref().unwrap(),
                        grant,
                    )?));
                }
            }
            let providers = self.capabilities(None)?;
            let mut projects = Vec::new();
            let mut cursor = 0u64;
            loop {
                let page = self.call("t3_project_list", json!({"cursor":cursor,"limit":100}))?;
                for p in page["projects"]
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Unexpected T3 response."))?
                {
                    if !string(p, "workspaceRoot").is_empty()
                        && !truth(&p["deletedAt"])
                        && self
                            .roots
                            .contains(&absolute(Path::new(string(p, "workspaceRoot")))?)
                    {
                        projects.push(json!({"id":label(string(p,"id"),256)?,"name":label(string(p,"title"),256)?}));
                    }
                }
                if page["nextCursor"].is_null() {
                    break;
                }
                let next = page["nextCursor"]
                    .as_u64()
                    .ok_or_else(|| anyhow::anyhow!("Invalid T3 project page."))?;
                ensure!(next > cursor && next <= 10000, "Invalid T3 project page.");
                cursor = next;
            }
            *self.catalog.write().unwrap() =
                Some(json!({"projects":projects,"providers":providers}));
        } else {
            let mut projects: Vec<Value> = vec![];
            let mut routes = vec![];
            for root in &self.roots {
                let rootstr = root.to_string_lossy();
                let rows = cli(&["thread", "list", "--project", &rootstr, "--json"], None)?;
                let rows = rows
                    .as_array()
                    .ok_or_else(|| anyhow::anyhow!("Unexpected native thread list."))?;
                if rows.is_empty() {
                    continue;
                }
                let id = label(string(&rows[0], "projectId"), 256)?;
                ensure!(
                    rows.iter().all(|r| r["projectId"] == id),
                    "Inconsistent T3 project."
                );
                if projects.iter().any(|p| p["id"] == id) {
                    continue;
                }
                projects.push(json!({"id":id,"name":label(&root.file_name().unwrap_or_default().to_string_lossy(),64)?}));
                for row in rows.iter().filter(|r| supervised(r)) {
                    routes.push(json!({"project":id,"provider":label(string(row,"providerInstanceId"),256)?,"model":label(string(row,"model"),256)?,"title":label(string(row,"title"),256)?,"threadId":row["threadId"]}));
                }
            }
            *self.catalog.write().unwrap() = Some(json!({"projects":projects,"routes":routes}));
        }
        Ok(())
    }
    pub fn search(&mut self, query: &str) -> Result<()> {
        ensure!(self.transport == "mcp", "MCP required for model search.");
        let before = self
            .catalog
            .read()
            .unwrap()
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Discover T3 first."))?;
        let matches = self.capabilities(Some(&label(query, 200)?))?;
        let mut guard = self.catalog.write().unwrap();
        let catalog = guard
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Catalog changed. Search again."))?;
        ensure!(*catalog == before, "Catalog changed. Search again.");
        for p in catalog["providers"].as_array_mut().unwrap() {
            if let Some(result) = matches
                .iter()
                .find(|r| r["id"] == p["id"] && r["supervised"] == true)
            {
                let models = p["models"].as_array_mut().unwrap();
                for m in result["models"].as_array().unwrap() {
                    if models.len() >= 1000 {
                        break;
                    }
                    if !models.contains(m) {
                        models.push(m.clone());
                    }
                }
            }
        }
        Ok(())
    }
    pub fn connection(&self, project: &str) -> Value {
        let guard = self.catalog.read().unwrap();
        let cat = guard.as_ref();
        if self.transport == "mcp" {
            let projects = cat.map(|c| c["projects"].clone()).unwrap_or(json!([]));
            return json!({"transport":"mcp","online":cat.is_some(),"projects":projects,"providers":cat.map(|c| c["providers"].clone()).unwrap_or(json!([])),"detail":if cat.is_none() {"MCP configured · discover local T3 to begin."} else if projects.as_array().is_some_and(|p| !p.is_empty()) {"MCP · select a registered project and a supervised model."} else {"No matching T3 project. Start AgentVille with the exact registered workspace folder."}});
        }
        let Some(cat) = cat else {
            return json!({"transport":"cli","online":false,"detail":"Offline simulator · connect to inspect local T3","projects":[],"providers":[]});
        };
        let selected: Vec<_> = cat["routes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["project"] == project)
            .collect();
        let mut providers: Vec<Value> = vec![];
        for r in &selected {
            let id = &r["provider"];
            if !providers.iter().any(|p| &p["id"] == id) {
                let mut models = vec![];
                for row in &selected {
                    if &row["provider"] == id && !models.contains(&row["model"]) {
                        models.push(row["model"].clone());
                    }
                }
                providers.push(json!({"id":id,"name":id,"models":models}));
            }
        }
        json!({"transport":"cli","online":true,"projects":cat["projects"],"providers":providers,"detail":if project.is_empty() {"Bind a native project with a saved thread. Manage accounts, models and approvals in T3.".to_owned()} else {format!("{} supervised threads · name each “AgentVille <resident name>” in T3. Reconnect to refresh.",selected.len())}})
    }
    pub fn route(&self, project: &str, a: &Value) -> Result<String> {
        let guard = self.catalog.read().unwrap();
        if self.transport == "mcp" {
            let cat = guard
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Discover and bind a T3 project first."))?;
            ensure!(
                cat["projects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["id"] == project),
                "Discover and bind a T3 project first."
            );
            ensure!(
                cat["providers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["id"] == a["provider"]
                        && p["supervised"] == true
                        && p["models"]
                            .as_array()
                            .is_some_and(|m| m.contains(&a["model"]))),
                "Choose an advertised model supporting supervised work. Search for additional models in settings."
            );
            Ok(string(a, "threadId").to_owned())
        } else {
            let rows: Vec<_> = guard
                .as_ref()
                .and_then(|c| c["routes"].as_array())
                .into_iter()
                .flatten()
                .filter(|r| {
                    r["project"] == project
                        && r["title"] == format!("AgentVille {}", string(a, "name"))
                        && r["provider"] == a["provider"]
                        && r["model"] == a["model"]
                })
                .collect();
            ensure!(
                rows.len() == 1,
                "Connect and bind exactly one top-level approval-required T3 thread named “AgentVille {}” with the selected instance and model.",
                string(a, "name")
            );
            Ok(string(rows[0], "threadId").to_owned())
        }
    }
    pub fn inspect(&self, project: &str, a: &Value) -> Result<Value> {
        if self.transport == "cli" {
            let id = string(a, "threadId");
            ensure!(!id.is_empty() && !id.starts_with('-'), "Invalid thread ID.");
            let r = cli(&["thread", "show", id, "--messages", "0", "--json"], None)?;
            let t = &r["thread"];
            ensure!(
                supervised(t)
                    && t["threadId"] == id
                    && t["projectId"] == project
                    && t["providerInstanceId"] == a["provider"]
                    && t["model"] == a["model"]
                    && t["title"] == format!("AgentVille {}", string(a, "name")),
                "Native thread settings changed."
            );
            return Ok(t.clone());
        }
        let id = if truth(&a["threadId"]) {
            string(a, "threadId").to_owned()
        } else {
            let r = self.call("t3_thread_list",json!({"projectId":project,"clientRequestId":format!("agentville:{}",string(a,"attempt")),"limit":2}))?;
            let rows = r["threads"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("No unique launch record."))?;
            ensure!(
                rows.len() == 1 && r["nextCursor"].is_null(),
                "No unique launch record."
            );
            label(string(&rows[0], "threadId"), 512)?
        };
        let r = self.call(
            "t3_thread_read",
            json!({"threadId":id,"limit":1,"runLimit":1,"maxCharsPerItem":1}),
        )?;
        let t = &r["thread"];
        ensure!(
            t["threadId"] == id
                && t["projectId"] == project
                && t["providerInstanceId"] == a["provider"]
                && t["model"] == a["model"]
                && t["runtimeMode"] == "approval-required"
                && !truth(&t["archived"])
                && !truth(&t["readOnly"])
                && !truth(&t["parentThreadId"])
                && !truth(&t["movedTo"])
                && !truth(&t["relationshipToParent"]),
            "MCP thread identity or permissions changed."
        );
        Ok(t.clone())
    }
    pub fn launch(&self, project: &str, a: &Value, message: &str) -> Result<Value> {
        ensure!(self.transport == "mcp", "MCP required to launch a thread.");
        let r = self.call("t3_thread_launch",json!({"projectId":project,"title":format!("AgentVille {}",string(a,"name")),"generateTitle":false,"runtimeMode":"approval-required","interactionMode":"default","modelSelection":{"instanceId":a["provider"],"model":a["model"]},"message":message,"clientRequestId":format!("agentville:{}",string(a,"attempt"))}))?;
        ensure!(
            r["projectId"] == project
                && r["modelSelection"]["instanceId"] == a["provider"]
                && r["modelSelection"]["model"] == a["model"],
            "Unexpected launch target."
        );
        Ok(
            json!({"threadId":label(string(&r,"threadId"),512)?,"runId":label(string(&r,"runId"),512)?}),
        )
    }
    pub fn send(&self, a: &Value, message: &str) -> Result<String> {
        let id = string(a, "threadId");
        if self.transport == "cli" {
            let r = cli(&["thread", "send", id, "-", "--json"], Some(message))?;
            ensure!(
                r["threadId"] == id
                    && !string(&r, "runId").is_empty()
                    && r["delivery"] == "started",
                "Unconfirmed T3 delivery."
            );
            return Ok(string(&r, "runId").to_owned());
        }
        let r = self.call("t3_thread_send",json!({"threadId":id,"message":message,"mode":"queue","clientRequestId":format!("agentville:{}",string(a,"attempt"))}))?;
        ensure!(
            r["threadId"] == id && r["delivery"] == "started",
            "Unexpected send receipt."
        );
        label(string(&r, "runId"), 512)
    }
    pub fn steer(&self, a: &Value, message: &str, id: &str) -> Result<bool> {
        ensure!(self.transport == "mcp", "MCP required to steer a thread.");
        let r = self.call("t3_thread_send",json!({"threadId":a["threadId"],"message":message,"mode":"steer","clientRequestId":format!("agentville:{id}")}))?;
        ensure!(
            r["threadId"] == a["threadId"]
                && r["runId"] == a["runId"]
                && r["delivery"] == "steered",
            "Unexpected steer receipt."
        );
        Ok(r["read"] == true)
    }
    pub fn interrupt(&self, a: &Value, id: &str) -> Result<()> {
        ensure!(
            self.transport == "mcp",
            "MCP required to interrupt a thread."
        );
        ensure!(
            truth(&a["threadId"]) && truth(&a["runId"]),
            "Missing exact run."
        );
        let r = self.call("t3_thread_interrupt",json!({"threadId":a["threadId"],"runId":a["runId"],"clientRequestId":format!("agentville:{id}")}))?;
        ensure!(
            r["threadId"] == a["threadId"]
                && r["runId"] == a["runId"]
                && [
                    "interrupt_requested",
                    "completed",
                    "failed",
                    "cancelled",
                    "interrupted",
                    "rolled_back"
                ]
                .contains(&string(&r, "status")),
            "Unexpected interrupt receipt."
        );
        Ok(())
    }
}
#[cfg(test)]
impl Companion {
    pub(crate) fn fixture(transport: &'static str) -> Self {
        Self {
            transport,
            roots: vec![],
            url: None,
            client: Arc::new(Mutex::new(None)),
            catalog: Arc::new(RwLock::new(Some(json!({
                "projects":[{"id":"native","name":"Native"}],
                "providers":[{"id":"custom","supervised":true,"models":["model"]}],
                "routes":[{"project":"native","provider":"custom","model":"model","title":"AgentVille Ada","threadId":"thread"}]
            })))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn availability_requires_no_pending_work() {
        let mut t = json!({"status":"idle","pendingRequestCount":0});
        assert!(available(&t));
        t["pendingBackgroundTasks"] = json!([{}]);
        assert!(!available(&t));
        t["pendingBackgroundTasks"] = json!([]);
        t["activeRunId"] = json!("run");
        assert!(!available(&t));
    }
    #[test]
    fn only_supervised_top_level_threads_are_accepted() {
        let mut t = json!({"runtimeMode":"approval-required","title":"AgentVille Ada","threadId":"thread:1","providerInstanceId":"local","model":"m"});
        assert!(supervised(&t));
        t["parentThreadId"] = json!("parent");
        assert!(!supervised(&t));
        t["parentThreadId"] = Value::Null;
        t["threadId"] = json!("-bad");
        assert!(!supervised(&t));
    }
}
