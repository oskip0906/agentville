//! Fixed probes only. Do not run a package manager or resolve project links.
use super::*;
use dependencies::{REGISTRY, pin};
use std::path::PathBuf;

pub(super) fn stable(home: &Path) -> PathBuf {
    home.join(format!(
        ".rustup/toolchains/stable-{}-unknown-linux-gnu",
        std::env::consts::ARCH
    ))
}

fn directory(path: &Path) -> bool {
    pin(path).is_ok_and(|f| f.metadata().is_ok_and(|m| m.is_dir()))
}

pub(super) fn packages() -> Option<PathBuf> {
    let python = fs::canonicalize("/usr/bin/python3").ok()?;
    Some(
        Path::new("lib")
            .join(python.file_name()?)
            .join("site-packages"),
    )
}

pub(crate) fn suggestions(
    root: &Path,
    home: Option<&Path>,
    files: &Map,
    checks: &str,
    custom: &str,
    excluded: &[String],
) -> Vec<String> {
    let mut found = Vec::new();
    let commands = parse(checks).unwrap_or_default();
    let uses = |names: &[&str]| {
        commands.iter().any(|args| {
            let command = args[0].rsplit('/').next().unwrap_or_default();
            names.contains(&command)
        })
    };
    let wants = |kind: &str| {
        !excluded.iter().any(|s| s == kind)
            && !custom
                .lines()
                .filter_map(|s| s.split_once("=>"))
                .any(|(_, d)| match kind {
                    "@rustup" => d.trim() == "@tools",
                    "venv" => matches!(d.trim(), "venv" | ".venv"),
                    _ => d.trim() == kind,
                })
    };
    let mut suggest = |source: &Path, dest: &str| {
        if let Some(src) = source.to_str()
            && dependencies::valid_source(src, dest)
            && !src.contains("=>")
            && !crate::coding_repo::project::secret(src)
            && crate::memory::check_credentials(src).is_ok()
        {
            found.push(format!("{src} => {dest}"));
        }
    };
    if let Some(home) = home
        && (files.contains_key("Cargo.toml") || uses(&["cargo", "rustc", "rustfmt", "rustdoc"]))
    {
        let rust = stable(home);
        if wants("@rustup")
            && ["bin/cargo", "bin/rustc"]
                .iter()
                .all(|p| pin(&rust.join(p)).is_ok_and(|f| f.metadata().is_ok_and(|m| m.is_file())))
            && directory(&rust.join(format!(
                "lib/rustlib/{}-unknown-linux-gnu/lib",
                std::env::consts::ARCH
            )))
        {
            suggest(&rust, "@rustup");
        }
        let registry = home.join(".cargo/registry");
        if wants("@cargo")
            && (files.contains_key("Cargo.toml") || uses(&["cargo"]))
            && ["index", "cache"]
                .iter()
                .all(|p| directory(&registry.join(p).join(REGISTRY)))
        {
            suggest(&registry, "@cargo");
        }
    }
    let free = |name: &str| !files.keys().any(|p| Path::new(p).starts_with(name));
    if wants("node_modules")
        && (files.contains_key("package.json") || uses(&["npm", "node", "npx"]))
        && free("node_modules")
        && directory(&root.join("node_modules"))
    {
        suggest(&root.join("node_modules"), "node_modules");
    }
    if wants("venv")
        && (uses(&["python", "python3", "pytest"])
            || files.keys().any(|p| {
                p.ends_with(".py") || matches!(p.as_str(), "pyproject.toml" | "requirements.txt")
            }))
        && let Some(packages) = packages()
    {
        for name in [".venv", "venv"] {
            let path = root.join(name);
            if free(name) && directory(&path.join(&packages)) {
                suggest(&path, name);
                break;
            }
        }
    }
    found
}

pub(crate) fn check_folders(mappings: &str) -> Result<()> {
    for mapping in mappings.lines() {
        let (source, dest) = mapping
            .split_once("=>")
            .context("Invalid dependency mapping.")?;
        let dest = dest.trim();
        let source = source.trim().trim_end_matches('/');
        let path = Path::new(source);
        let ready = dependencies::valid_source(source, dest)
            && directory(path)
            && match dest {
                "@tools" => path.ends_with("bin") || directory(&path.join("bin")),
                "@cargo" => {
                    let registry = if path.ends_with("registry") {
                        path.to_owned()
                    } else {
                        path.join("registry")
                    };
                    ["index", "cache"]
                        .iter()
                        .all(|part| directory(&registry.join(part).join(REGISTRY)))
                }
                _ if Path::new(dest).ends_with(".venv") || Path::new(dest).ends_with("venv") => {
                    packages().is_some_and(|packages| directory(&path.join(packages)))
                }
                _ => true,
            };
        ensure!(
            ready,
            "Dependency folder for {} is missing or unsafe. Restore it or change the mapping and save again.",
            destination(dest)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn fixed_probes_respect_context_links_and_custom_mappings() -> Result<()> {
        let dir = tempfile::tempdir_in("/tmp")?;
        let home = dir.path();
        let repo = home.join("repo");
        let rust = stable(home);
        let registry = home.join(".cargo/registry");
        for path in [
            rust.join("bin"),
            rust.join(format!(
                "lib/rustlib/{}-unknown-linux-gnu/lib",
                std::env::consts::ARCH
            )),
            registry.join("index").join(REGISTRY),
            registry.join("cache").join(REGISTRY),
            repo.join("node_modules"),
            repo.join(".venv").join(packages().unwrap()),
            repo.join("venv").join(packages().unwrap()),
        ] {
            fs::create_dir_all(path)?;
        }
        for file in ["cargo", "rustc"] {
            fs::write(rust.join("bin").join(file), "fixture")?;
        }
        fs::write(home.join(".cargo/credentials.toml"), "synthetic")?;
        let probe = |cmd: &str, manual: &str| {
            suggestions(&repo, Some(home), &Map::new(), cmd, manual, &[]).join("\n")
        };
        assert!(probe("true", "").is_empty());
        assert_eq!(
            probe("cargo test", ""),
            format!(
                "{} => @rustup\n{} => @cargo",
                rust.display(),
                registry.display()
            )
        );
        assert!(probe("cargo test", "/opt/tools => @tools\n/opt/cache => @cargo").is_empty());
        assert_eq!(
            probe("pytest", ""),
            format!("{} => .venv", repo.join(".venv").display())
        );
        assert!(probe("npm test", "").ends_with(" => node_modules"));
        fs::rename(repo.join(".venv"), repo.join("other"))?;
        symlink(repo.join("other"), repo.join(".venv"))?;
        assert!(probe("python3 -V", "").ends_with(" => venv"));
        fs::remove_dir(repo.join("node_modules"))?;
        symlink(home, repo.join("node_modules"))?;
        assert!(probe("npm test", "").is_empty());
        fs::rename(home.join(".cargo"), home.join("elsewhere"))?;
        symlink(home.join("elsewhere"), home.join(".cargo"))?;
        assert!(!probe("cargo test", "").contains("@cargo"));
        Ok(())
    }

    #[test]
    fn staging_quota_errors_have_their_own_remedy() {
        for code in [libc::EDQUOT, libc::ENOSPC] {
            assert!(
                stage_error(io::Error::from_raw_os_error(code), ISOLATION)
                    .to_string()
                    .contains("Free temporary space")
            );
        }
        assert!(!storage_full(
            &io::Error::from_raw_os_error(libc::ENOENT).into()
        ));
    }
}
