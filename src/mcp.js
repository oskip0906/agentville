import { resolve } from 'node:path';
import { check, label } from './validation.js';

const supervised = 'approval-required';
const requestId = (id) => 'agentville:' + id;

export class McpCompanion {
  transport = 'mcp';
  catalog = null;
  #call;
  constructor(roots, call) {
    this.roots = roots.map((root) => resolve(root));
    this.#call = call;
  }

  async capabilities(search) {
    const data = await this.#call('orchestrator_capabilities', search ? { search } : {});
    check(
      data.parentThreadId === null && data.runtimeMode === supervised,
      'Use an external supervised MCP grant.',
    );
    return data.providers
      .filter((p) => p.providerInstanceId !== 'sim')
      .map((p) => ({
        id: label(p.providerInstanceId, 256),
        name: label(p.displayName || p.providerInstanceId, 256),
        models: p.models.map((model) => label(model.id, 256)),
        omitted: p.omittedModels ?? 0,
        supervised: !p.runtimeModes || p.runtimeModes.includes(supervised),
      }));
  }

  async discover() {
    const providers = await this.capabilities();
    const projects = [];
    let cursor = 0;
    do {
      const page = await this.#call('t3_project_list', { cursor, limit: 100 });
      for (const project of page.projects) {
        if (!project.deletedAt && this.roots.includes(resolve(project.workspaceRoot)))
          projects.push({ id: label(project.id, 256), name: label(project.title, 256) });
      }
      check(
        page.nextCursor === null ||
          (Number.isSafeInteger(page.nextCursor) &&
            page.nextCursor > cursor &&
            page.nextCursor <= 10000),
        'Invalid T3 project page.',
      );
      cursor = page.nextCursor;
    } while (cursor !== null);
    this.catalog = { projects, providers };
  }

  async search(query) {
    const catalog = this.catalog;
    check(catalog, 'Discover T3 first.');
    const matches = await this.capabilities(label(query, 200));
    check(this.catalog === catalog, 'Catalog changed. Search again.');
    for (const p of catalog.providers) {
      const result = matches.find((item) => item.id === p.id);
      if (result?.supervised) p.models = [...new Set([...p.models, ...result.models])].slice(0, 1000);
    }
  }

  connection() {
    return {
      transport: this.transport,
      online: Boolean(this.catalog),
      projects: this.catalog?.projects ?? [],
      providers: this.catalog?.providers ?? [],
      detail: !this.catalog
        ? 'MCP configured · discover local T3 to begin.'
        : this.catalog.projects.length
          ? 'MCP · select a registered project and a supervised model.'
          : 'No matching T3 project. Start AgentVille with the exact registered workspace folder.',
    };
  }

  route(project, a) {
    check(
      this.catalog?.projects.some((p) => p.id === project),
      'Discover and bind a T3 project first.',
    );
    const provider = this.catalog.providers.find((p) => p.id === a.provider);
    check(
      provider?.supervised && provider.models.includes(a.model),
      'Choose an advertised model supporting supervised work. Search for additional models in settings.',
    );
    return a.threadId;
  }

  async launch(projectId, a, message) {
    const r = await this.#call('t3_thread_launch', {
      projectId,
      title: 'AgentVille ' + a.name,
      generateTitle: false,
      runtimeMode: supervised,
      interactionMode: 'default',
      modelSelection: { instanceId: a.provider, model: a.model },
      message,
      clientRequestId: requestId(a.attempt),
    });
    check(
      r.projectId === projectId &&
        r.modelSelection?.instanceId === a.provider &&
        r.modelSelection.model === a.model,
      'Unexpected launch target.',
    );
    return { threadId: label(r.threadId, 512), runId: label(r.runId, 512) };
  }

  async inspect(projectId, a) {
    let threadId = a.threadId;
    if (!threadId) {
      // Recover a lost launch receipt by lookup only. Never replay a prompt.
      const result = await this.#call('t3_thread_list', {
        projectId,
        clientRequestId: requestId(a.attempt),
        limit: 2,
      });
      check(result.threads.length === 1 && result.nextCursor === null, 'No unique launch record.');
      threadId = label(result.threads[0].threadId, 512);
    }
    const { thread } = await this.#call('t3_thread_read', {
      threadId,
      limit: 1,
      runLimit: 1,
      maxCharsPerItem: 1,
    });
    check(
      thread.threadId === threadId &&
        thread.projectId === projectId &&
        thread.providerInstanceId === a.provider &&
        thread.model === a.model &&
        thread.runtimeMode === supervised &&
        !thread.archived &&
        !thread.readOnly &&
        !thread.parentThreadId &&
        !thread.movedTo &&
        !thread.relationshipToParent,
      'MCP thread identity or permissions changed.',
    );
    return thread;
  }

  async send(a, message) {
    const r = await this.#call('t3_thread_send', {
      threadId: a.threadId,
      message,
      mode: 'queue',
      clientRequestId: requestId(a.attempt),
    });
    check(r.threadId === a.threadId && r.delivery === 'started', 'Unexpected send receipt.');
    return label(r.runId, 512);
  }

  async steer(a, message, id) {
    const r = await this.#call('t3_thread_send', {
      threadId: a.threadId,
      message,
      mode: 'steer',
      clientRequestId: requestId(id),
    });
    check(
      r.threadId === a.threadId && r.runId === a.runId && r.delivery === 'steered',
      'Unexpected steer receipt.',
    );
    return r.read === true;
  }

  async interrupt(a, id) {
    check(a.threadId && a.runId, 'Missing exact run.');
    const r = await this.#call('t3_thread_interrupt', {
      threadId: a.threadId,
      runId: a.runId,
      clientRequestId: requestId(id),
    });
    check(
      r.threadId === a.threadId &&
        r.runId === a.runId &&
        [
          'interrupt_requested',
          'completed',
          'failed',
          'cancelled',
          'interrupted',
          'rolled_back',
        ].includes(r.status),
      'Unexpected interrupt receipt.',
    );
  }
}
