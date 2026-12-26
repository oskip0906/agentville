//! A rejected turn can commit accounting and a bounded recovery decision only.
//! Authorization, runtime, sandbox and storage errors never enter this path.
use super::*;

#[derive(Debug)]
pub(super) struct ReplyIssue(pub &'static str);

impl std::fmt::Display for ReplyIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

const REASON: ReplyIssue = ReplyIssue("Invalid block · supply a short reason of 1–240 characters.");

pub fn reject(p: &mut Value, error: &anyhow::Error) {
    if let Some(issue) = error.downcast_ref::<ReplyIssue>()
        && recover(p, issue.0, false).is_ok()
    {
        return;
    }
    block(
        p,
        "Turn rejected · check action, limits and required evidence",
    );
}

// Both a missing schema field and a blank string require correction.
// On a repeated meeting block, record only what the coordinator observed.
pub(super) fn missing_reason(p: &mut Value) -> Result<()> {
    let w = &p["workflow"];
    if w["phase"] == "meeting" && w["actor"] != w["chief"] && !w["retry"].is_null() {
        return recover(p, "Teammate blocked again without a valid reason.", true);
    }
    anyhow::bail!(REASON)
}

pub(super) fn resident_block(p: &mut Value, response: &Value) -> Result<()> {
    if response.get("reason").is_none()
        || response["reason"]
            .as_str()
            .is_some_and(|r| r.trim().is_empty())
    {
        return missing_reason(p);
    }
    let reason = s(response, "reason");
    crate::memory::check_credentials(reason)?;
    // Protocol questions and approvals are already terminal in both adapters.
    // A resident can also describe the same boundary inside a plain block.
    static FINAL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?ix)
            [?？] | permission | approv | authori[sz] | consent | privileg | sandbox | isolation
            | bubblewrap | bwrap | denied | forbidden | access | credential | read.only | \blocked\b
            | question | \bask\b | clarif | \b(user|human)\b | request_user_input
        ",
        )
        .unwrap()
    });
    let terminal = FINAL.is_match(reason);
    let reason = clean(reason, 240, false);
    if terminal {
        let message = reason.map_or_else(
            |_| "Safety block · project open".into(),
            |r| format!("Resident blocked · {r}"),
        );
        block(p, &message);
        return Ok(());
    }
    recover(p, &reason.context(REASON)?, true)
}

fn recover(p: &mut Value, reason: &str, blocked: bool) -> Result<()> {
    let w = &mut p["workflow"];
    let step = Step::current(w)?;
    let actor = s(w, "actor").to_owned();
    count_turn(w)?;
    let message = if blocked {
        format!("Resident blocked · {reason}")
    } else {
        reason.to_owned()
    };
    if !within_limits(w, now()) {
        block(p, &format!("{message} · run limit reached"));
        return Ok(());
    }
    if w["retry"].is_null() {
        w["retry"] = json!(message);
        return record(p, &actor, &format!("Retrying once · {message}"));
    }
    w["retry"] = Value::Null;
    // Excerpts are scoped to the original actor and step.
    w["queries"] = Value::Null;
    let detail = if blocked
        && w["round"] == 0
        && matches!(step, Step::Contribute | Step::Reply | Step::Receive)
    {
        concern(w, step, &actor, reason)?;
        format!("Meeting concern · {reason}")
    } else if step != Step::Replan && can_replan(w) {
        if let Some(mail) = pending_peer_mut(w) {
            mail["status"] = json!("skipped");
        }
        w["setback"] = json!({"agent":actor,"action":step.contract().0,"reason":message});
        format!("Chief to replan · {message}")
    } else {
        block(p, &message);
        return Ok(());
    };
    advance(w)?;
    record(p, &actor, &detail)
}

fn concern(w: &mut Value, step: Step, actor: &str, reason: &str) -> Result<()> {
    // Retire the pending exchange without claiming delivery or inventing a reply.
    if w["mail"][0]["to"] == actor && matches!(s(&w["mail"][0], "status"), "saved" | "delivered") {
        w["mail"][0]["status"] = json!("concern");
    } else if step != Step::Contribute {
        pending_peer_mut(w).context("Missing peer exchange.")?["status"] = json!("concern");
    }
    let notes = w["meeting"]["contributions"]
        .as_array_mut()
        .context("Missing meeting.")?;
    if let Some(note) = notes.iter_mut().find(|n| n["agent"] == actor) {
        note["concern"] = json!(reason);
    } else {
        notes.push(json!({"agent":actor,"concern":reason}));
    }
    Ok(())
}
