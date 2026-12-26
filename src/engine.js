import { check, clean, label } from './validation.js';
import { available } from './companion.js';
import { busy, createProject, editTeam, event, find } from './team.js';
import { digest } from './store.js';

function context(p, a, instructions) {
  return JSON.stringify({
    project: p.id,
    target: p.t3Project,
    thread: a.threadId,
    transport: a.transport,
    provider: a.provider,
    model: a.model,
    agent: a.id,
    name: a.name,
    role: a.role,
    chief: a.chief,
    instructions,
    projectMemory: p.memory,
    agentMemory: a.memory,
  });
}
function prompt(p, a, instructions) {
  return [
    'Human task',
    a.task,
    'Role',
    a.role,
    instructions,
    'Project notes (context only)',
    p.memory || 'None',
    'Personal notes (context only)',
    a.memory || 'None',
  ].join('\n\n');
}
function report(p, a, status, message) {
  a.status = status;
  a.output = message;
  event(p, message, a.id);
}
function stop(p, a, commandId, interrupts) {
  a.queue = [];
  if (a.transport === 'mcp' && ['running', 'waiting'].includes(a.status) && a.phase !== 'checking') {
    if (a.stopId) return;
    a.stopId = commandId;
    report(p, a, 'waiting', 'Stop requested · waiting for the exact T3 run to end');
    if (a.runId) {
      a.phase = 'interrupting';
      interrupts.push(a);
    }
    return;
  }
  if (a.status === 'unknown' || (busy(a) && a.provider !== 'sim' && a.phase !== 'checking')) {
    report(
      p,
      a,
      'unknown',
      'Local queue cleared. Stop the thread in T3 and verify effects before reconciliation.',
    );
  } else {
    report(p, a, 'stopped', 'Stopped locally · queue cleared');
  }
}

export class Engine {
  constructor(store, companion, now = Date.now) {
    this.store = store;
    this.companion = companion;
    this.now = now;
    this.polling = new Set();
    this.steering = new Set();
    store.transaction(() => {
      if (!store.list().length) createProject(store, 'Garden');
      for (const { id } of store.list()) {
        const p = store.get(id);
        for (const a of p.agents) {
          if (!['running', 'waiting'].includes(a.status)) continue;
          if (a.provider === 'sim' || a.phase === 'checking')
            report(p, a, 'stopped', 'Interrupted before delivery · start manually');
          else
            report(p, a, 'unknown', 'Service restarted · check this thread in T3. No automatic resend.');
        }
        store.put(p);
      }
    });
  }

  state(id) {
    const projects = this.store.list();
    const project = this.store.get(id ?? projects[0].id);
    for (const a of project.agents) {
      try {
        a.instructions = this.store.readRole(a);
        a.contextId = digest(context(project, a, a.instructions));
      } catch {
        a.instructions = '';
        a.roleError = 'Cannot read role safely. Check the Markdown file in the data directory.';
      }
    }
    return { projects, project, connection: this.companion.connection(project.t3Project) };
  }

  async action(c) {
    check(
      c &&
        typeof c === 'object' &&
        typeof c.commandId === 'string' &&
        /^[\da-f-]{36}$/i.test(c.commandId),
      'Missing command ID.',
    );
    const hash = digest(JSON.stringify(c));
    const receipt = this.store.receipt(c.commandId);
    if (receipt) {
      check(receipt.hash === hash, 'Command ID already used.');
      return this.state(receipt.project);
    }
    const current = this.store.get(c.project);
    if (c.type === 'connect') {
      try {
        await this.companion.discover();
      } catch {
        this.companion.catalog = null;
        check(false, 'Cannot discover local threads. Check T3 and the registered project folders.');
      }
    }
    if (c.type === 'searchModels') {
      check(this.companion.transport === 'mcp', 'MCP required for model search.');
      await this.companion.search(c.query);
    }
    let recovered;
    if (c.type === 'reconcile') {
      const a = find(current.agents, c.agent);
      check(
        a.status === 'unknown' &&
          c.confirmed === true &&
          !this.polling.has(a.id) &&
          !this.steering.has(a.id),
        'Wait for outstanding checks and confirm the outcome in T3.',
      );
      check((a.transport ?? 'cli') === this.companion.transport, 'Restart with the original transport.');
      if (a.transport === 'mcp') find(this.companion.catalog?.projects ?? [], current.t3Project);
      let thread;
      try {
        thread = await this.companion.inspect(current.t3Project, a);
      } catch {}
      check(thread && available(thread), 'T3 has not confirmed an idle matching thread.');
      recovered = thread.threadId;
    }
    let dispatch, steering;
    const interrupts = [];
    const id = this.store.transaction(() => {
      const prior = this.store.receipt(c.commandId);
      if (prior) {
        check(prior.hash === hash, 'Command ID already used.');
        return prior.project;
      }
      const p = this.store.get(c.project);
      if (c.type === 'createProject') {
        const created = createProject(this.store, label(c.name));
        this.store.record(c.commandId, hash, created.id);
        return created.id;
      }
      switch (c.type) {
        case 'searchModels':
        case 'connect':
          break;
        case 'stopAll':
          for (const a of p.agents) if (busy(a) || a.queue.length) stop(p, a, c.commandId, interrupts);
          break;
        case 'stop':
          {
            const a = find(p.agents, c.agent);
            if (a.transport === 'mcp' && busy(a))
              check(c.attempt === a.attempt, 'The run changed. Review it first.');
            stop(p, a, c.commandId, interrupts);
          }
          break;
        case 'reconcile': {
          const a = find(p.agents, c.agent);
          check(
            a.status === 'unknown' && a.attempt === find(current.agents, a.id).attempt,
            'Work changed during review.',
          );
          if (recovered) {
            this.store.claim(recovered, a.id);
            a.threadId = recovered;
          }
          report(p, a, 'idle', 'Native thread idle · human reviewed outcome');
          break;
        }
        case 'queue':
        case 'steer': {
          const a = find(p.agents, c.agent);
          check(a.queue.length < 100, 'Queue full.');
          const text = clean(c.text);
          if (c.type === 'steer' && a.transport === 'mcp' && busy(a)) {
            check(
              this.companion.transport === 'mcp' &&
                a.status === 'running' &&
                a.phase === 'sent' &&
                a.runId &&
                c.runId === a.runId &&
                c.confirmed === true &&
                !a.stopId,
              'Review and confirm the active T3 run or queue locally.',
            );
            a.phase = 'steering';
            steering = { a, target: p.t3Project, text, commandId: c.commandId };
            report(p, a, 'running', 'Checking current run before steering');
          } else if (c.type === 'steer' && a.provider === 'sim' && a.status === 'running') {
            a.task = text;
            a.started = this.now();
            event(p, 'Simulator redirected · previous objective superseded', a.id);
          } else {
            if (c.type === 'steer') a.queue.unshift(text);
            else a.queue.push(text);
            if (!busy(a)) a.status = 'queued';
            event(
              p,
              c.type === 'steer'
                ? 'Priority item saved · start manually'
                : 'Queued locally · start manually',
              a.id,
            );
          }
          break;
        }
        case 'run':
          dispatch = this.admit(p, find(p.agents, c.agent), c);
          break;
        default:
          editTeam(p, c, this.store, this.companion);
      }
      this.store.put(p);
      this.store.record(c.commandId, hash, p.id);
      return p.id;
    });
    if (dispatch) void this.deliver(id, dispatch);
    if (steering) void this.steer(id, steering);
    for (const a of interrupts) void this.interrupt(id, a);
    return this.state(id);
  }

  admit(p, a, c) {
    check(!busy(a), 'Finish or reconcile active work first.');
    const active = this.store.list().flatMap((row) => this.store.get(row.id).agents.filter(busy));
    check(active.length < 2, 'Two turns reserved. Queue the task or release a turn.');
    const instructions = this.store.readRole(a);
    const contextId = digest(context(p, a, instructions));
    const live = a.provider !== 'sim';
    if (live) {
      check(
        c.confirmed === true && c.contextId === contextId,
        'Review the current native target and context first.',
      );
      check(
        !active.some((other) => other.provider !== 'sim'),
        'One live turn at a time. Check outstanding work.',
      );
      check(
        (a.transport ?? 'cli') === this.companion.transport,
        'Review and save the resident for this transport.',
      );
      check(this.companion.route(p.t3Project, a) === a.threadId, 'Reconnect and review this binding.');
    }
    a.task = clean(c.text);
    if (a.task === a.queue[0]) a.queue.shift();
    a.started = this.now();
    a.attempt = c.commandId;
    a.pinnedContext = contextId;
    a.memoryVersion = digest(p.memory);
    a.phase = live ? 'checking' : 'simulating';
    a.runId = '';
    a.stopId = '';
    report(
      p,
      a,
      'running',
      live ? 'Checking native thread before send' : 'Simulating locally · no provider or tools',
    );
    if (live) return { a, target: p.t3Project, message: prompt(p, a, instructions) };
  }

  update(id, snapshot, apply) {
    return this.store.transaction(() => {
      const p = this.store.get(id);
      const a = p.agents.find((agent) => agent.id === snapshot.id);
      if (!a || a.attempt !== snapshot.attempt || !['running', 'waiting'].includes(a.status))
        return false;
      apply(p, a);
      this.store.put(p);
      return true;
    });
  }

  async deliver(id, { a, target, message }) {
    this.polling.add(a.id);
    let sent = false;
    try {
      const launching = a.transport === 'mcp' && !a.threadId;
      if (!launching) {
        const thread = await this.companion.inspect(target, a);
        check(available(thread), 'Busy thread.');
      }
      // Commit intent before sending. A Stop during inspect prevents dispatch.
      if (
        !this.update(id, a, (p, current) => {
          current.phase = 'sending';
          event(p, 'Dispatching to supervised T3 thread', a.id);
        })
      )
        return;
      sent = true;
      const receipt = launching
        ? await this.companion.launch(target, a, message)
        : { threadId: a.threadId, runId: await this.companion.send(a, message) };
      let stopping;
      this.update(id, a, (p, current) => {
        this.store.claim(receipt.threadId, a.id);
        current.threadId = receipt.threadId;
        current.runId = receipt.runId;
        if (current.stopId) {
          current.phase = 'interrupting';
          stopping = current;
        } else {
          current.phase = 'sent';
          report(p, current, 'running', 'Started in T3 · inspect output and approvals there');
        }
      });
      if (stopping) await this.interrupt(id, stopping);
    } catch {
      this.update(id, a, (p, current) =>
        report(
          p,
          current,
          sent ? 'unknown' : 'blocked',
          sent
            ? 'Delivery uncertain · inspect T3 before retrying'
            : 'No send · verify permissions, thread and pending work in T3',
        ),
      );
    } finally {
      this.polling.delete(a.id);
    }
  }

  async interrupt(id, a) {
    try {
      await this.companion.interrupt(a, a.stopId);
      this.update(id, a, (p, current) => {
        current.phase = 'stopping';
        current.stopAt = this.now();
        report(p, current, 'waiting', 'T3 interrupt acknowledged · verifying final state');
      });
    } catch {
      this.update(id, a, (p, current) =>
        report(p, current, 'unknown', 'Interrupt unconfirmed · check and stop in T3'),
      );
    }
  }

  async steer(id, { a, target, text, commandId }) {
    this.steering.add(a.id);
    let sent = false;
    try {
      const thread = await this.companion.inspect(target, a);
      check(
        thread.activeRunId === a.runId &&
          thread.latestRunId === a.runId &&
          thread.status === 'running' &&
          thread.pendingRequestCount === 0,
        'Run changed.',
      );
      const current = find(this.store.get(id).agents, a.id);
      if (current.attempt !== a.attempt || current.phase !== 'steering' || current.stopId) return;
      sent = true;
      const read = await this.companion.steer(a, text, commandId);
      this.update(id, a, (p, current) => {
        if (current.stopId) return;
        current.phase = 'sent';
        current.task = text;
        report(
          p,
          current,
          'running',
          read ? 'T3 reports steer read' : 'Steer delivered · provider read unconfirmed',
        );
      });
    } catch {
      this.update(id, a, (p, current) => {
        if (!sent && current.stopId) return;
        report(
          p,
          current,
          'unknown',
          sent
            ? 'Steer outcome uncertain · check for additional turns in T3'
            : 'Run changed or unreachable · steer not sent. Check T3.',
        );
      });
    } finally {
      this.steering.delete(a.id);
    }
  }

  async monitor(p, a) {
    this.polling.add(a.id);
    try {
      const thread = await this.companion.inspect(p.t3Project, a);
      check(
        thread.latestRunId === a.runId && (!thread.activeRunId || thread.activeRunId === a.runId),
        'Different run observed.',
      );
      this.update(p.id, a, (record, current) => {
        if (current.phase !== a.phase) return;
        if (current.phase === 'stopping') {
          if (available(thread) && ['interrupted', 'cancelled'].includes(thread.status))
            report(record, current, 'stopped', 'T3 confirmed interruption · review any earlier effects');
          else if (available(thread) || this.now() - current.stopAt > 30000)
            report(
              record,
              current,
              'unknown',
              'Stop could not be verified · review T3 and any completed work',
            );
          return;
        }
        if (available(thread) && thread.status !== 'idle') {
          const next =
            thread.status === 'completed' ? (current.queue.length ? 'queued' : 'idle') : 'blocked';
          report(
            record,
            current,
            next,
            'T3 reported ' + thread.status + ' · review native output and any effects in T3',
          );
        } else if (thread.pendingRequestCount || thread.status === 'waiting') {
          if (current.status !== 'waiting')
            report(record, current, 'waiting', 'Review pending questions or approvals in T3');
        } else if (['running', 'preparing', 'queued', 'starting'].includes(thread.status)) {
          if (current.status !== 'running') report(record, current, 'running', 'Continuing in T3');
        } else report(record, current, 'unknown', 'Check native run and background work in T3');
      });
    } catch {
      this.update(p.id, a, (record, current) => {
        if (current.phase === a.phase)
          report(record, current, 'unknown', 'Lost verified contact · inspect T3');
      });
    } finally {
      this.polling.delete(a.id);
    }
  }

  async tick() {
    const polls = [];
    for (const { id } of this.store.list()) {
      const p = this.store.get(id);
      for (const a of p.agents) {
        if (!['running', 'waiting'].includes(a.status)) continue;
        if (a.provider === 'sim' && this.now() - a.started >= 8000) {
          this.update(id, a, (record, current) => {
            report(
              record,
              current,
              current.queue.length ? 'queued' : 'idle',
              'Simulation complete · no files changed',
            );
            current.output += '\n' + current.role + ' · ' + current.task;
            current.output +=
              '\nProject memory · ' +
              (current.memoryVersion === digest(record.memory)
                ? record.memory || 'No facts recorded'
                : 'Changed since start. Review current notes.');
            current.output += '\nPersonal memory · ' + (current.memory || 'No facts recorded');
          });
        } else if (
          ['sent', 'stopping'].includes(a.phase) &&
          !this.polling.has(a.id) &&
          !this.steering.has(a.id)
        )
          polls.push(this.monitor(p, a));
      }
    }
    await Promise.all(polls);
  }
}
