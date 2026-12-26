import { DatabaseSync } from 'node:sqlite';
import { randomUUID, createHash } from 'node:crypto';
import {
  closeSync,
  constants,
  fstatSync,
  lstatSync,
  mkdirSync,
  openSync,
  readFileSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { check, clean } from './validation.js';

export const digest = (value) => createHash('sha256').update(value).digest('hex');

function privateDirectory(path) {
  mkdirSync(path, { recursive: true, mode: 0o700 });
  const info = lstatSync(path);
  if (!info.isDirectory() || info.uid !== process.getuid() || info.mode & 0o077)
    throw new Error('Use an owner-only AgentVille directory (0700).');
}

export class Store {
  constructor(dir) {
    privateDirectory(dir);
    this.roles = join(dir, 'roles');
    privateDirectory(this.roles);
    const file = join(dir, 'town.sqlite');
    const fd = openSync(file, constants.O_RDWR | constants.O_CREAT | constants.O_NOFOLLOW, 0o600);
    const info = fstatSync(fd);
    closeSync(fd);
    check(
      info.isFile() && info.nlink === 1 && info.uid === process.getuid() && !(info.mode & 0o077),
      'Unsafe database permissions.',
    );
    this.db = new DatabaseSync(file);
    try {
      this.db.exec(`
        PRAGMA locking_mode = EXCLUSIVE;
        BEGIN EXCLUSIVE;
        CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, name TEXT UNIQUE COLLATE NOCASE, data TEXT);
        CREATE TABLE IF NOT EXISTS receipts (id TEXT PRIMARY KEY, hash TEXT, project TEXT);
        CREATE TABLE IF NOT EXISTS owners (thread TEXT PRIMARY KEY, agent TEXT);
        COMMIT;
      `);
    } catch (error) {
      this.db.close();
      throw error;
    }
  }

  transaction(fn) {
    this.db.exec('BEGIN IMMEDIATE');
    try {
      const result = fn();
      this.db.exec('COMMIT');
      return result;
    } catch (error) {
      this.db.exec('ROLLBACK');
      throw error;
    }
  }

  list() {
    return this.db.prepare('SELECT id, name FROM projects ORDER BY rowid').all();
  }

  get(id) {
    check(typeof id === 'string', 'Select a project.');
    const row = this.db.prepare('SELECT data FROM projects WHERE id=?').get(id);
    check(row, 'Project not found.');
    return JSON.parse(row.data);
  }

  put(p) {
    this.db
      .prepare('INSERT INTO projects VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data')
      .run(p.id, p.name, JSON.stringify(p));
  }

  // New files are durable before the DB points at them. Never follow a link or
  // overwrite an older version when a save is interrupted.
  writeRole(agent, instructions) {
    privateDirectory(this.roles);
    agent.roleFile = agent.id + '-' + randomUUID() + '.md';
    writeFileSync(join(this.roles, agent.roleFile), instructions + '\n', {
      flag: 'wx',
      mode: 0o600,
      flush: true,
    });
  }

  readRole(agent) {
    privateDirectory(this.roles);
    check(/^[a-f0-9-]+\.md$/.test(agent.roleFile), 'Invalid role file.');
    const fd = openSync(
      join(this.roles, agent.roleFile),
      constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
    );
    try {
      const info = fstatSync(fd);
      check(
        info.isFile() && info.nlink === 1 && info.size <= 32768 && info.uid === process.getuid(),
        'Check role file ownership, size and links.',
      );
      return clean(readFileSync(fd, 'utf8').trim(), 8000);
    } finally {
      closeSync(fd);
    }
  }

  claim(thread, agent) {
    const owner = this.db.prepare('SELECT agent FROM owners WHERE thread=?').get(thread);
    check(
      !owner || owner.agent === agent,
      'Thread already belongs to another resident. Create a fresh thread.',
    );
    if (!owner) this.db.prepare('INSERT INTO owners VALUES(?,?)').run(thread, agent);
  }

  receipt(id) {
    return this.db.prepare('SELECT * FROM receipts WHERE id=?').get(id);
  }
  record(id, hash, project) {
    this.db.prepare('INSERT INTO receipts VALUES(?,?,?)').run(id, hash, project);
  }
  close() {
    this.db.close();
  }
}
