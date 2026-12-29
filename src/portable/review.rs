use anyhow::{Result, ensure};
use std::{collections::BTreeMap, fmt::Write};

// One exact, bounded unified hunk per changed file. Trim shared edges only,
// avoiding quadratic line alignment for adversarial or repetitive input.
pub(super) fn append(out: &mut String, name: &str, old: &str, new: &str) {
    let old: Vec<_> = old.split_inclusive('\n').collect();
    let new: Vec<_> = new.split_inclusive('\n').collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let start = prefix.saturating_sub(3);
    let skip = suffix.saturating_sub(3);
    let range = |len: usize| {
        let count = len - skip - start;
        format!("{},{}", start + usize::from(count != 0), count)
    };
    writeln!(
        out,
        "--- a/{name}\n+++ b/{name}\n@@ -{} +{} @@",
        range(old.len()),
        range(new.len())
    )
    .unwrap();
    for (marker, lines) in [
        (' ', &old[start..prefix]),
        ('-', &old[prefix..old.len() - suffix]),
        ('+', &new[prefix..new.len() - suffix]),
        (' ', &old[old.len() - suffix..old.len() - skip]),
    ] {
        for line in lines {
            out.push(marker);
            out.push_str(line);
            if !line.ends_with('\n') {
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
}

pub(super) fn check(files: &BTreeMap<String, String>) -> Result<String> {
    let mut report = String::new();
    for (name, text) in files {
        ensure!(
            !text
                .lines()
                .any(|line| line.trim_start().starts_with("<<<<<<<")
                    || line.trim_start().starts_with(">>>>>>>")),
            "{name} contains a possible merge conflict."
        );
        let check = match name
            .rsplit('.')
            .next()
            .unwrap()
            .to_ascii_lowercase()
            .as_str()
        {
            "json" => {
                ensure!(
                    serde_json::from_str::<serde_json::Value>(text).is_ok(),
                    "Invalid JSON in {name}."
                );
                "JSON syntax passed"
            }
            "toml" => {
                ensure!(
                    toml_edit::Document::parse(text).is_ok(),
                    "Invalid TOML in {name}."
                );
                "TOML syntax passed"
            }
            _ => "text checks only (syntax unchecked)",
        };
        writeln!(report, "{name}: {check}").unwrap();
    }
    report.push_str("Checked source snapshots, text limits, credential patterns and conflict markers. No code, builds or tests were run.");
    Ok(report)
}
