//! Offline exercise of the live packet and response contract. No task-specific
//! claims about real outcomes, even when a free-text brief asks for one.
use super::*;

// Pick from the same visible roster, instructions, board and mail as the runtime.
pub(super) fn response(step: Step, input: &Value) -> Result<Value> {
    let team = rows(input, "team");
    let reviewer = &team[2]["id"];
    let first = &team[1]["id"];
    let other = &team.get(3).unwrap_or(&team[0])["id"];
    let revised = input["round"] == 2;
    let action = step.contract().0;
    let objective = s(input, "objective").chars().take(96).collect::<String>();
    let context = s(input, "context").chars().take(300).collect::<String>();
    let context = context.trim_end();
    let checklist = format!(
        "Checklist: {}",
        s(input, "criteria").chars().take(600).collect::<String>()
    );
    let checklist = checklist.trim_end();
    Ok(match step {
        Step::Plan => {
            json!({"action":action,"agenda":format!("Prepare a sample handoff for {objective}"),"reviewer":reviewer,"to":first,"text":"Report how the handoff can be verified."})
        }
        Step::Contribute => {
            let person = team
                .iter()
                .find(|a| a["id"] == input["actor"])
                .context("Missing participant.")?;
            let mut response = json!({"action":action,"text":format!("{} recommends a named owner and a criteria checklist for {objective}.",s(person,"name"))});
            if input["actor"] == *first && input["canSend"] == true {
                response["mail"] = json!({"to":reviewer,"text":"Which detail should I double-check before handoff?"});
            }
            response
        }
        Step::Reply => {
            json!({"action":action,"replyTo":input["mail"][0]["id"],"text":if input["mail"][0]["from"]==input["chief"] {"I will combine the draft and checklist, then send them for review."} else {"Verify a named owner before handing off."}})
        }
        Step::Receive => json!({"action":action,"message":input["mail"][0]["id"]}),
        Step::Decide | Step::Replan => {
            let replan = step == Step::Replan;
            json!({"action":action,"decision":if replan {"Require an explicit handoff owner after review."} else {"Combine a draft with a criteria checklist."},
                "goal":format!("Sample handoff for {objective}"),"integrator":first,
                "tasks":[{"agent":first,"task":if replan {"Name the handoff owner in the draft."} else {"Draft the handoff."}},
                    {"agent":other,"task":"List the acceptance criteria."}]})
        }
        Step::Work => {
            let artifact = if input["actor"] == *first {
                let owner = if revised {
                    s(&team[1], "name")
                } else {
                    "unassigned"
                };
                format!("Sample draft for {objective}. Owner: {owner}.\nContext: {context}")
            } else {
                checklist.to_owned()
            };
            json!({"action":action,"artifact":artifact})
        }
        Step::Integrate => {
            let tasks = rows(&input["pod"], "tasks");
            json!({"action":action,"result":format!("{}\n{}",s(&tasks[0],"artifact"),s(&tasks[1],"artifact"))})
        }
        Step::Check => {
            let result = s(&input["pod"], "result");
            let pass = revised
                && result.contains(&format!("Owner: {}.", s(&team[1], "name")))
                && result.contains(&format!("Context: {context}"))
                && result.contains(checklist);
            let text = if pass {
                "Sample includes the named owner, supplied context excerpt and checklist."
            } else if !revised {
                "The handoff is missing a named owner. Revise the draft."
            } else {
                "The revised sample is missing the owner, context excerpt or checklist."
            };
            json!({"action":action,"revision":input["round"],"pass":pass,"text":text})
        }
        Step::Verdict => {
            json!({"action":action,"revision":input["round"],"complete":input["passed"],"text":"Scripted exercise complete. Real-world criteria remain unverified."})
        }
    })
}
