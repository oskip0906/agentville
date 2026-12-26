import { execFile } from 'node:child_process';
import { basename, resolve } from 'node:path';
import { check, label } from './validation.js';

const terminal = ['idle', 'completed', 'cancelled', 'failed', 'interrupted', 'rolled_back'];
export const available = (thread) =>
  terminal.includes(thread.status) &&
  !thread.activeRunId &&
  thread.pendingRequestCount === 0 &&
  !thread.waitingForInput &&
  !thread.pendingBackgroundTasks?.length &&
  !thread.blockedOnThreadWait;

// Fixed native CLI commands only. T3 owns the transient local MCP session.
// In particular, never forward vendor keys or the calling agent's identity.
function cli(args, input) {
  const env = Object.fromEntries(
    ['PATH', 'HOME', 'T3CODE_HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_RUNTIME_DIR', 'LANG']
      .filter((k) => process.env[k])
      .map((k) => [k, process.env[k]]),
  );
  return new Promise((accept, reject) => {
    const child = execFile(
      't3',
      args,
      { env, timeout: 15000, maxBuffer: 4 * 1024 * 1024, killSignal: 'SIGKILL', shell: false },
      (error, stdout) => {
        if (error) return reject(new Error('Native T3 command failed.'));
        try {
          accept(JSON.parse(stdout));
        } catch {
          reject(new Error('Unexpected T3 response.'));
        }
      },
    );
    child.stdin.on('error', reject);
    child.stdin.end(input);
  });
}

function supervised(t) {
  return (
    t.runtimeMode === 'approval-required' &&
    !t.archived &&
    !t.parentThreadId &&
    !t.relationshipToParent &&
    !t.settled &&
    /^AgentVille .+/.test(t.title) &&
    typeof t.threadId === 'string' &&
    /^[\w:.-]+$/.test(t.threadId) &&
    !t.threadId.startsWith('-') &&
    t.providerInstanceId &&
    t.providerInstanceId !== 'sim' &&
    t.model
  );
}

export class Companion {
  transport = 'cli';
  constructor(roots, execute = cli) {
    this.roots = roots.map((path) => resolve(path));
    this.execute = execute;
    this.catalog = null;
  }

  async discover() {
    const projects = [];
    const routes = [];
    for (const root of this.roots) {
      const rows = await this.execute(['thread', 'list', '--project', root, '--json']);
      check(Array.isArray(rows), 'Unexpected native thread list.');
      if (!rows.length) continue;
      const id = label(rows[0].projectId, 256);
      check(
        rows.every((r) => r.projectId === id),
        'Inconsistent T3 project.',
      );
      if (projects.some((p) => p.id === id)) continue;
      projects.push({ id, name: label(basename(root)) });
      for (const row of rows.filter(supervised)) {
        routes.push({
          project: id,
          provider: label(row.providerInstanceId, 256),
          model: label(row.model, 256),
          title: label(row.title, 256),
          threadId: row.threadId,
        });
      }
    }
    this.catalog = { projects, routes };
  }

  connection(project) {
    if (!this.catalog)
      return {
        online: false,
        detail: 'Offline simulator · connect to inspect local T3',
        projects: [],
        providers: [],
      };
    const { projects, routes } = this.catalog;
    const selected = routes.filter((r) => r.project === project);
    const providers = [...new Set(selected.map((r) => r.provider))].map((id) => ({
      id,
      name: id,
      models: [...new Set(selected.filter((r) => r.provider === id).map((r) => r.model))],
    }));
    return {
      online: true,
      projects,
      providers,
      detail: project
        ? `${selected.length} supervised threads · name each “AgentVille <resident name>” in T3. Reconnect to refresh.`
        : 'Bind a native project with a saved thread. Manage accounts, models and approvals in T3.',
    };
  }

  route(project, agent) {
    const matches = this.catalog?.routes.filter(
      (r) =>
        r.project === project &&
        r.title === 'AgentVille ' + agent.name &&
        r.provider === agent.provider &&
        r.model === agent.model,
    );
    check(
      matches?.length === 1,
      'Connect and bind exactly one top-level approval-required T3 thread named “AgentVille ' +
        agent.name +
        '” with the selected instance and model.',
    );
    return matches[0].threadId;
  }

  async inspect(project, agent) {
    const { thread } = await this.execute([
      'thread',
      'show',
      agent.threadId,
      '--messages',
      '0',
      '--json',
    ]);
    check(
      supervised(thread) &&
        thread.threadId === agent.threadId &&
        thread.projectId === project &&
        thread.providerInstanceId === agent.provider &&
        thread.model === agent.model &&
        thread.title === 'AgentVille ' + agent.name,
      'Native thread settings changed.',
    );
    return thread;
  }

  async send(agent, prompt) {
    const receipt = await this.execute(['thread', 'send', agent.threadId, '-', '--json'], prompt);
    check(
      receipt.threadId === agent.threadId &&
        typeof receipt.runId === 'string' &&
        receipt.runId &&
        receipt.delivery === 'started',
      'Unconfirmed T3 delivery.',
    );
    return receipt.runId;
  }
}
