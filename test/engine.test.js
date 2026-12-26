import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { setImmediate } from 'node:timers/promises';
import { Store } from '../src/store.js';
import { Engine } from '../src/engine.js';
import { Companion } from '../src/companion.js';

function fixture(
  t,
  execute = () => {
    throw Error('Unexpected live request');
  },
) {
  const dir = mkdtempSync(join(tmpdir(), 'av-test-'));
  let now = 1000;
  const restart = () => {
    f.engine?.store.close();
    f.engine = new Engine(new Store(dir), new Companion(['.'], execute), () => now);
  };
  const f = {
    dir,
    restart,
    state: () => f.engine.state(f.id).project,
    advance: () => {
      now += 8001;
      return f.engine.tick();
    },
    act: (type, payload = {}) =>
      f.engine.action({ type, commandId: randomUUID(), project: f.id, ...payload }),
  };
  restart();
  f.id = f.state().id;
  t.after(() => {
    f.engine.store.close();
    rmSync(dir, { recursive: true, force: true });
  });
  return f;
}

const edit = (a, changes = {}) => ({
  agent: a.id,
  name: a.name,
  role: a.role,
  provider: a.provider,
  model: a.model,
  instructions: a.instructions,
  memory: a.memory,
  chief: a.chief,
  ...changes,
});

test('projects isolate roster, memory, Markdown, queues, mail and meetings through restart', async (t) => {
  const f = fixture(t);
  const [a, b] = f.state().agents;
  await f.act('saveMemory', { memory: 'Garden canary' });
  await f.act('saveAgent', edit(a, { memory: 'Private canary', instructions: 'Review canary' }));
  await f.act('mail', { from: a.id, to: b.id, text: 'Mail canary' });
  await f.act('meeting', { agenda: 'Agenda canary', members: [a.id, b.id] });
  await f.act('queue', { agent: b.id, text: 'Queue canary' });
  const other = (await f.act('createProject', { name: 'Station' })).project;
  assert.doesNotMatch(JSON.stringify(other), /canary/i);
  await assert.rejects(f.act('mail', { to: other.agents[0].id, from: 'human', text: 'test' }));
  await assert.rejects(f.act('meeting', { members: [other.agents[0].id], agenda: 'test' }));
  f.restart();
  assert.equal(f.state().agents[0].instructions, 'Review canary');
  assert.equal(f.state().agents[1].queue[0], 'Queue canary');
  assert.doesNotMatch(JSON.stringify(f.engine.state(other.id).project), /canary/i);
  await f.act('saveMemory', { memory: '' });
  assert.equal(f.state().memory, '');
});

test('exactly one Chief, safe edits, external Markdown and symlink rejection', async (t) => {
  const f = fixture(t);
  const [a, b] = f.state().agents;
  await assert.rejects(f.act('removeAgent', { agent: a.id }), /Chief/);
  await assert.rejects(f.act('saveAgent', edit(a, { chief: false })), /Chief/);
  await f.act('saveAgent', edit(b, { chief: true }));
  assert.deepEqual(
    f
      .state()
      .agents.filter((a) => a.chief)
      .map((a) => a.id),
    [b.id],
  );
  await f.act('removeAgent', { agent: a.id });
  await assert.rejects(
    f.act('saveAgent', edit(b, { chief: true, instructions: 'password=example' })),
    /secret/,
  );
  const path = join(f.dir, 'roles', b.roleFile);
  writeFileSync(path, 'Require keyboard checks');
  assert.equal(f.state().agents[0].instructions, 'Require keyboard checks');
  unlinkSync(path);
  symlinkSync('/etc/hostname', path);
  assert.ok(f.state().agents[0].roleError);
  await assert.rejects(f.act('run', { agent: b.id, text: 'Read role' }));
  assert.throws(() => new Store(f.dir), /locked/);
});

test('mail receipts deduplicate, decisions are final, two boards advance FIFO', async (t) => {
  const f = fixture(t);
  const members = f
    .state()
    .agents.slice(0, 2)
    .map((a) => a.id);
  const mail = { commandId: randomUUID(), from: 'human', to: members[1], text: 'Look here' };
  await f.act('mail', mail);
  await f.act('mail', mail);
  await assert.rejects(f.act('mail', { ...mail, text: 'Different' }), /already used/);
  assert.equal(f.state().mail.length, 1);
  await f.act('read', { id: f.state().mail[0].id });
  assert.equal(f.state().mail[0].read, true);
  await f.act('meeting', { agenda: 'Label?', members });
  const id = f.state().meetings[0].id;
  await f.act('decide', { id, decision: 'Empty' });
  await assert.rejects(f.act('decide', { id, decision: 'None' }));
  for (const name of ['A', 'B', 'C']) await f.act('pod', { name, members, objective: 'Build' });
  await f.act('release', { id: f.state().pods[0].id });
  assert.deepEqual(
    f.state().pods.map((b) => b.name),
    ['B', 'C'],
  );
});

test('simulation respects capacity, priority, stop, manual starts and restart', async (t) => {
  const f = fixture(t);
  const [a, b, c] = f.state().agents;
  for (const agent of [a.id, b.id]) await f.act('run', { agent, text: 'Example' });
  await assert.rejects(f.act('run', { agent: c.id, text: 'Third' }), /reserved/);
  await f.act('steer', { agent: a.id, text: 'Copy only' });
  await f.act('queue', { agent: a.id, text: 'Second' });
  await f.act('stop', { agent: b.id });
  await f.advance();
  assert.match(f.state().agents[0].output, /Copy only/);
  assert.equal(f.state().agents[1].status, 'stopped');
  await f.act('steer', { agent: a.id, text: 'First' });
  assert.deepEqual(f.state().agents[0].queue, ['First', 'Second']);
  await f.act('run', { agent: a.id, text: 'First' });
  f.restart();
  assert.equal(f.state().agents[0].status, 'stopped');
  await f.act('stopAll');
  assert.deepEqual(f.state().agents[0].queue, []);
});

const thread = {
  threadId: 'mcp:example',
  projectId: 'native',
  providerInstanceId: 'custom',
  model: 'specific',
  title: 'AgentVille Ada',
  runtimeMode: 'approval-required',
  status: 'idle',
  pendingRequestCount: 0,
  activeRunId: null,
};

test('native discovery accepts arbitrary supervised instances across all eleven routes only', async () => {
  const drivers = [
    'codex',
    'claudeAgent',
    'cursor',
    'fx',
    'opencode',
    'copilot',
    'antigravity',
    'kiro',
    'pi',
    'muse',
    'acp-registry',
  ];
  const companion = new Companion(['.'], () => [
    ...drivers.map((providerInstanceId) => ({
      ...thread,
      providerInstanceId: providerInstanceId + ':custom',
    })),
    { ...thread, runtimeMode: 'full-access' },
    { ...thread, runtimeMode: 'auto' },
    { ...thread, title: 'Unrelated' },
    { ...thread, archived: true },
    { ...thread, parentThreadId: 'other' },
  ]);
  await companion.discover();
  assert.deepEqual(
    companion.connection('native').providers.map((p) => p.id),
    drivers.map((d) => d + ':custom'),
  );
  assert.deepEqual(companion.connection('elsewhere').providers, []);
});

async function live(t) {
  const native = { ...thread };
  const sends = [];
  const f = fixture(t, async (args, input) => {
    switch (args[1]) {
      case 'list':
        return [native];
      case 'show':
        return { thread: await (f.inspect?.() ?? native) };
      case 'send':
        sends.push({ args, input });
        if (f.send) return f.send();
        Object.assign(native, { latestRunId: 'run', activeRunId: 'run', status: 'running' });
        return { threadId: native.threadId, runId: 'run', delivery: 'started' };
      default:
        throw Error('Unsupported operation');
    }
  });
  await f.act('connect');
  await f.act('bind', { t3Project: 'native' });
  const [a, b] = f.state().agents;
  await f.act('saveAgent', edit(b, { memory: 'Other private memory' }));
  await f.act('saveAgent', edit(a, { provider: 'custom', model: 'specific', memory: 'Personal note' }));
  const request = {
    agent: a.id,
    text: 'Review safely',
    confirmed: true,
    contextId: f.state().agents[0].contextId,
  };
  return Object.assign(f, { native, sends, request, agent: a.id });
}

test('live requires specific consent and sends only one targeted prompt via stdin', async (t) => {
  const f = await live(t);
  await assert.rejects(f.act('run', { ...f.request, confirmed: false }));
  await assert.rejects(f.act('run', { ...f.request, contextId: 'stale' }));
  const c = { ...f.request, commandId: randomUUID() };
  await f.act('run', c);
  await f.act('run', c);
  await setImmediate();
  assert.equal(f.sends.length, 1);
  assert.deepEqual(f.sends[0].args, ['thread', 'send', 'mcp:example', '-', '--json']);
  assert.match(f.sends[0].input, /Personal note/);
  assert.doesNotMatch(f.sends[0].input, /Other private memory/);
  await f.act('steer', { agent: f.agent, text: 'Next' });
  f.native.pendingRequestCount = 1;
  await f.advance();
  assert.equal(f.state().agents[0].status, 'waiting');
  Object.assign(f.native, { status: 'completed', pendingRequestCount: 0, activeRunId: null });
  await f.advance();
  assert.equal(f.state().agents[0].status, 'queued');
  assert.equal(f.sends.length, 1);
});

for (const change of [
  { runtimeMode: 'full-access' },
  { projectId: 'wrong' },
  { model: 'other' },
  { pendingRequestCount: 1 },
  { activeRunId: 'new' },
  { providerInstanceId: 'other' },
]) {
  test('preflight denies drift in ' + Object.keys(change)[0], async (t) => {
    const f = await live(t);
    Object.assign(f.native, change);
    await f.act('run', f.request);
    await setImmediate();
    assert.equal(f.sends.length, 0);
    assert.equal(f.state().agents[0].status, 'blocked');
  });
}

test('stop before admission prevents a late preflight from sending', async (t) => {
  const f = await live(t);
  const gate = Promise.withResolvers();
  f.inspect = () => gate.promise;
  await f.act('run', f.request);
  await f.act('stop', { agent: f.agent });
  gate.resolve(thread);
  await setImmediate();
  assert.equal(f.sends.length, 0);
  assert.equal(f.state().agents[0].status, 'stopped');
});

test('lost delivery and late receipt never claim cancellation or repeat the effect', async (t) => {
  const f = await live(t);
  const gate = Promise.withResolvers();
  f.send = () => gate.promise;
  await f.act('run', f.request);
  await setImmediate();
  await f.act('stopAll');
  gate.resolve({ threadId: thread.threadId, delivery: 'started', runId: 'late' });
  await setImmediate();
  assert.equal(f.state().agents[0].status, 'unknown');
  f.restart();
  await assert.rejects(f.act('run', f.request));
  await assert.rejects(f.act('reconcile', { agent: f.agent }));
  await f.act('reconcile', { agent: f.agent, confirmed: true });
  assert.equal(f.sends.length, 1);
});

test('crash after native dispatch is quarantined even after restart', async (t) => {
  const f = await live(t);
  await f.act('run', f.request);
  await setImmediate();
  f.restart();
  await f.advance();
  assert.equal(f.state().agents[0].status, 'unknown');
  await assert.rejects(f.act('reconcile', { agent: f.agent, confirmed: true }));
  assert.equal(f.sends.length, 1);
});

test('a native thread stays owned after release, even across projects', async (t) => {
  const f = await live(t);
  const first = f.state().agents[0];
  await f.act('saveAgent', edit(first, { provider: 'sim' }));
  await f.act('bind', { t3Project: '' });
  const second = (await f.act('createProject', { name: 'Station' })).project;
  await f.act('bind', { project: second.id, t3Project: 'native' });
  await assert.rejects(
    f.act('saveAgent', {
      project: second.id,
      ...edit(second.agents[0], {
        provider: 'custom',
        model: 'specific',
      }),
    }),
    /already belongs/,
  );
  assert.equal(f.sends.length, 0);
});

test('a native queued or unanswered delivery cannot be retried as a clean failure', async (t) => {
  const f = await live(t);
  f.send = () => ({ threadId: thread.threadId, delivery: 'queued', runId: 'ambiguous' });
  await f.act('run', f.request);
  await setImmediate();
  assert.equal(f.state().agents[0].status, 'unknown');
  await assert.rejects(f.act('run', f.request));
  assert.equal(f.sends.length, 1);
});

test('an unrelated later native run is never credited to the original task', async (t) => {
  const f = await live(t);
  await f.act('run', f.request);
  await setImmediate();
  Object.assign(f.native, { latestRunId: 'different', activeRunId: null, status: 'completed' });
  await f.advance();
  assert.equal(f.state().agents[0].status, 'unknown');
});

test('a changed role invalidates a pending dispatch confirmation', async (t) => {
  const f = await live(t);
  writeFileSync(join(f.dir, 'roles', f.state().agents[0].roleFile), 'New instructions');
  await assert.rejects(f.act('run', f.request), /context/);
  assert.equal(f.sends.length, 0);
});
