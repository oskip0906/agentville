use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub struct Store {
    db: Connection,
    roles: PathBuf,
}

pub(crate) fn private_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700).create(path)?;
        let m = fs::symlink_metadata(path)?;
        ensure!(
            m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0,
            "Use an owner-only AgentVille directory (0700)."
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        fs::create_dir_all(path)?;
        let m = fs::symlink_metadata(path)?;
        ensure!(
            m.is_dir() && m.file_attributes() & 0x400 == 0,
            "Use a private AgentVille directory."
        );
    }
    Ok(())
}
pub(crate) fn safe_open(path: &Path, write: bool, create_new: bool) -> Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.read(!write).write(write);
    if write {
        if create_new {
            opts.create_new(true);
        } else {
            opts.create(true);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = opts.open(path)?;
    let m = file.metadata()?;
    ensure!(m.is_file(), "Unsafe file type.");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(m.file_attributes() & 0x400 == 0, "Unsafe file link.");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() },
            "Check file ownership and links."
        );
        if write && !create_new {
            ensure!(m.mode() & 0o077 == 0, "Unsafe database permissions.");
        }
    }
    Ok(file)
}
impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        private_dir(dir)?;
        let roles = dir.join("roles");
        private_dir(&roles)?;
        let file = dir.join("town.sqlite");
        drop(safe_open(&file, true, false).context("Unsafe database permissions.")?);
        let db = Connection::open(file)?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch(
            "PRAGMA locking_mode = EXCLUSIVE;
            BEGIN EXCLUSIVE;
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, data TEXT
            );
            CREATE TABLE IF NOT EXISTS receipts (id TEXT PRIMARY KEY, hash TEXT, project TEXT);
            CREATE TABLE IF NOT EXISTS dependency_trust (project TEXT PRIMARY KEY, scope TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS owners (thread TEXT PRIMARY KEY, agent TEXT);
            COMMIT;",
        )?;
        Ok(Self { db, roles })
    }
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        match f() {
            Ok(v) => {
                if let Err(e) = self.db.execute_batch("COMMIT") {
                    let _ = self.db.execute_batch("ROLLBACK");
                    return Err(e.into());
                }
                Ok(v)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }
    pub fn list(&self) -> Result<Vec<Value>> {
        let db = &self.db;
        let mut q = db.prepare("SELECT id,name FROM projects ORDER BY rowid")?;
        let rows = q
            .query_map([], |r| {
                Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
    pub fn get(&self, id: &str) -> Result<Value> {
        let s: Option<String> = self
            .db
            .query_row("SELECT data FROM projects WHERE id=?", [id], |r| r.get(0))
            .optional()?;
        Ok(serde_json::from_str(&s.context("Project not found.")?)?)
    }
    pub fn put(&self, p: &Value) -> Result<()> {
        let id = p["id"].as_str().context("Missing project id.")?;
        let name = p["name"].as_str().context("Missing project name.")?;
        self.db.execute(
            "INSERT INTO projects VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            params![id, name, serde_json::to_string(p)?],
        )?;
        Ok(())
    }
    pub(crate) fn write_role(&self, agent: &mut Value, instructions: &str) -> Result<()> {
        private_dir(&self.roles)?;
        let id = agent["id"].as_str().context("Missing resident id.")?;
        ensure!(
            id.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase() || b == b'-'),
            "Invalid resident id."
        );
        let name = format!("{}-{}.md", id, Uuid::new_v4());
        let mut f = safe_open(&self.roles.join(&name), true, true)?;
        writeln!(f, "{instructions}")?;
        f.sync_all()?;
        agent["roleFile"] = json!(name);
        Ok(())
    }
    pub fn read_role(&self, agent: &Value) -> Result<String> {
        private_dir(&self.roles)?;
        let name = agent["roleFile"].as_str().context("Invalid role file.")?;
        let stem = name.strip_suffix(".md").context("Invalid role file.")?;
        ensure!(
            !stem.is_empty()
                && stem
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-'),
            "Invalid role file."
        );
        let f = safe_open(&self.roles.join(name), false, false)?;
        ensure!(
            f.metadata()?.len() <= 32768,
            "Check role file ownership, size and links."
        );
        let mut s = String::new();
        f.take(32769).read_to_string(&mut s)?;
        ensure!(s.len() <= 32768, "Role file too large.");
        crate::team::clean(s.trim(), 8000, false)
    }
    pub fn claim(&self, thread: &str, agent: &str) -> Result<()> {
        let db = &self.db;
        let owner: Option<String> = db
            .query_row("SELECT agent FROM owners WHERE thread=?", [thread], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(owner) = owner {
            if owner != agent {
                bail!("Thread already belongs to another resident. Create a fresh thread.");
            }
        } else {
            db.execute("INSERT INTO owners VALUES(?,?)", params![thread, agent])?;
        }
        Ok(())
    }
    pub fn dependency_trust(&self, project: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT scope FROM dependency_trust WHERE project=?",
                [project],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn clear_dependency_trust(&self, project: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM dependency_trust WHERE project=?", [project])?;
        Ok(())
    }

    pub fn trust_dependencies(&self, project: &str, scope: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO dependency_trust VALUES(?,?)",
            params![project, scope],
        )?;
        Ok(())
    }

    pub fn receipt(&self, id: &str) -> Result<Option<Value>> {
        Ok(self
            .db
            .query_row("SELECT hash,project FROM receipts WHERE id=?", [id], |r| {
                Ok(json!({"hash":r.get::<_,String>(0)?,"project":r.get::<_,String>(1)?}))
            })
            .optional()?)
    }
    pub fn record(&self, id: &str, hash: &str, project: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO receipts VALUES(?,?,?)",
            params![id, hash, project],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn persistence_transactions_and_ownership() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("data"))?;
        let p = json!({"id":"one","name":"Town"});
        store.put(&p)?;
        assert_eq!(store.get("one")?, p);
        assert_eq!(store.list()?.len(), 1);
        assert!(Store::open(&dir.path().join("data")).is_err());
        assert!(
            store
                .transaction::<()>(|| {
                    store.put(&json!({"id":"two","name":"Other"}))?;
                    bail!("rollback")
                })
                .is_err()
        );
        assert!(store.get("two").is_err());
        store.claim("thread", "one")?;
        store.claim("thread", "one")?;
        assert!(store.claim("thread", "two").is_err());
        store.record("request", "hash", "one")?;
        assert_eq!(
            store.receipt("request")?,
            Some(json!({"hash":"hash","project":"one"}))
        );
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn rejects_unsafe_links_and_permissions() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir()?;
        let store = Store::open(&dir.path().join("data"))?;
        let outside = dir.path().join("outside");
        fs::write(&outside, "hello")?;
        symlink(&outside, dir.path().join("data/roles/abc.md"))?;
        assert!(store.read_role(&json!({"roleFile":"abc.md"})).is_err());
        drop(store);
        fs::set_permissions(
            dir.path().join("data/town.sqlite"),
            fs::Permissions::from_mode(0o644),
        )?;
        assert!(Store::open(&dir.path().join("data")).is_err());
        Ok(())
    }
}
