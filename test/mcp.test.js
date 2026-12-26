import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { Readable } from 'node:stream';
import { randomUUID } from 'node:crypto';
import { setImmediate } from 'node:timers/promises';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { Engine } from '../src/engine.js';
import { Store } from '../src/store.js';
import { McpCompanion } from '../src/mcp.js';
import { endpoint, mcpClient, readGrant } from '../src/mcp-http.js';

test('MCP only permits canonical loopback /mcp endpoints and single-line grants', async () => {
  for (const url of [
    'http://127.1:9000/mcp',
    'http://127.0.0.1:0/mcp',
    'http://localhost:99999/mcp',
    'https://example.org/mcp',
    'http://user@localhost:9000/mcp',
    'http://localhost.example.org:9000/mcp',
    'http://localhost:9000/mcp?x',
    'http://localhost:9000/mcp#abc',
    'http://localhost:9000/other',
    'http://[::ffff:127.0.0.1]:9000/mcp',
  ])
    assert.throws(() => endpoint(url));
  assert.equal(endpoint('http://localhost:8000/mcp').hostname, '127.0.0.1');
  assert.equal(endpoint('http://[::1]:8080/mcp').hostname, '::1');
  const grant = randomUUID();
  assert.equal(await readGrant(Readable.from([grant, '\n'])), grant);
  assert.throws(() => mcpClient('http://localhost:8000/mcp', grant + '\nexample'));
  await assert.rejects(readGrant({ isTTY: true }));
});

async function httpFixture(t, run) {
  const server = createServer(run);
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  return 'http://127.0.0.1:' + server.address().port + '/mcp';
}

test('MCP streamable HTTP handshake, mode ceiling, SSE, session cleanup and secret isolation', async (t) => {
  const grant = randomUUID();
  const methods = [];
  const url = await httpFixture(t, async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    assert.equal(req.url, '/mcp');
    assert.equal(req.headers.authorization, 'Bearer ' + grant);
    assert.equal(req.headers['t3-mode-limit'], 'approval-required/default');
    assert.ok(!body.includes(grant));
    const packet = body ? JSON.parse(body) : { method: req.method };
    methods.push(packet.method);
    if (packet.method === 'initialize') {
      assert.equal(req.headers['mcp-session-id'], undefined);
      assert.equal(packet.params.protocolVersion, '2025-06-18');
      res.writeHead(200, { 'content-type': 'application/json', 'mcp-session-id': 'unique-session' });
      return res.end(
        JSON.stringify({ jsonrpc: '2.0', id: packet.id, result: { protocolVersion: '2025-06-18' } }),
      );
    }
    assert.equal(req.headers['mcp-session-id'], 'unique-session');
    assert.equal(req.headers['mcp-protocol-version'], '2025-06-18');
    if (packet.method === 'tools/call') {
      assert.deepEqual(packet.params, { name: 'orchestrator_capabilities', arguments: {} });
      res.writeHead(200, { 'content-type': 'text/event-stream; charset=utf-8' });
      res.write(': ping\n\ndata: {"jsonrpc":"2.0","method":"notifications/progress"}\n\n');
      return res.end(
        'data: ' +
          JSON.stringify({
            id: packet.id,
            jsonrpc: '2.0',
            result: {
              structuredContent: { providers: [] },
              content: [{ text: grant }],
            },
          }) +
          '\r\n\r\n',
      );
    }
    res.writeHead(202);
    res.end();
  });
  const call = mcpClient(url, grant);
  assert.deepEqual(await call('orchestrator_capabilities', {}), { providers: [] });
  assert.deepEqual(methods, ['initialize', 'notifications/initialized', 'tools/call', 'DELETE']);
  await assert.rejects(call('t3_project_delete', {}));
  assert.equal(methods.length, 4);
});

test('MCP refuses redirects and never returns upstream error text or echoed credentials', async (t) => {
  const grant = randomUUID();
  let count = 0;
  const url = await httpFixture(t, async (req, res) => {
    count++;
    let body = '';
    for await (const chunk of req) body += chunk;
    const packet = JSON.parse(body);
    if (count === 1) {
      res.writeHead(307, { location: url + '/other' });
      return res.end(grant);
    }
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(
      JSON.stringify({
        id: packet.id,
        jsonrpc: '2.0',
        result: {
          protocolVersion: '2025-06-18',
          structuredContent: { information: grant },
        },
      }),
    );
  });
  const call = mcpClient(url, grant);
  await assert.rejects(call('t3_project_list', {}), { message: 'Local T3 MCP request failed.' });
  assert.equal(count, 1);
  await assert.rejects(call('t3_project_list', {}), { message: 'Local T3 MCP request failed.' });
});

async function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'av-mcp-'));
  const store = new Store(dir);
  const calls = [];
  const grant = randomUUID();
  const thread = {
    threadId: 'native-1',
    projectId: 'p',
    providerInstanceId: 'custom-1',
    model: 'extra',
    runtimeMode: 'approval-required',
    status: 'running',
    latestRunId: 'r1',
    activeRunId: 'r1',
    pendingRequestCount: 0,
  };
  const overrides = {};
  const companion = new McpCompanion(['/allowed'], async (name, args) => {
    calls.push({ name, args });
    if (overrides[name]) return overrides[name](args);
    switch (name) {
      case 'orchestrator_capabilities':
        return {
          parentThreadId: null,
          runtimeMode: 'approval-required',
          providers: [
            {
              providerInstanceId: 'custom-1',
              displayName: 'Work',
              models: [{ id: args.search ? 'extra' : 'standard' }],
              omittedModels: 1,
            },
            { providerInstanceId: 'custom-2', runtimeModes: ['auto'], models: [{ id: 'another' }] },
          ],
        };
      case 't3_project_list':
        return args.cursor === 0
          ? {
              projects: [{ id: 'private', workspaceRoot: '/elsewhere', title: 'secret-name' }],
              nextCursor: 1,
            }
          : {
              projects: [{ id: 'p', workspaceRoot: '/allowed', title: 'Work', scripts: [grant] }],
              nextCursor: null,
            };
      case 't3_thread_launch':
        return {
          threadId: thread.threadId,
          projectId: 'p',
          modelSelection: args.modelSelection,
          runId: 'r1',
          status: 'running',
        };
      case 't3_thread_read':
        return { thread: { ...thread }, items: [{ text: grant }] };
      case 't3_thread_send':
        return {
          threadId: thread.threadId,
          runId: thread.activeRunId,
          delivery: args.mode === 'steer' ? 'steered' : 'started',
          read: true,
        };
      case 't3_thread_interrupt':
        return { threadId: args.threadId, runId: args.runId, status: 'interrupt_requested' };
      case 't3_thread_list':
        return { threads: [{ threadId: thread.threadId }], nextCursor: null };
      default:
        throw Error('Unexpected tool');
    }
  });
  const e = new Engine(store, companion);
  t.after(() => {
    store.close();
    assert.ok(!readFileSync(join(dir, 'town.sqlite')).includes(grant));
    rmSync(dir, { recursive: true, force: true });
  });
  const project = e.state().project.id;
  const agent = e.state().project.agents[0].id;
  const act = (type, fields = {}) =>
    e.action({ project, type, commandId: randomUUID(), agent, ...fields });
  const resident = () => e.state().project.agents[0];
  await act('connect');
  assert.deepEqual(e.state().connection.projects, [{ id: 'p', name: 'Work' }]);
  assert.equal(e.state().connection.providers.length, 2);
  await act('bind', { t3Project: 'p' });
  const fields = {
    name: 'Ada',
    role: 'Chief',
    chief: true,
    provider: 'custom-1',
    model: 'extra',
    instructions: 'Review',
    memory: '',
  };
  await assert.rejects(act('saveAgent', fields));
  await assert.rejects(act('saveAgent', { ...fields, provider: 'custom-2', model: 'another' }));
  await act('searchModels', { query: 'extra' });
  await act('saveAgent', fields);
  const run = async () => {
    await act('run', { text: 'Check', confirmed: true, contextId: resident().contextId });
    await setImmediate();
  };
  return { e, act, agent, thread, calls, overrides, resident, run, grant };
}

test('MCP catalogs, launches explicitly supervised, steers and verifies an exact interrupt', async (t) => {
  const f = await fixture(t);
  assert.equal(f.resident().threadId, '');
  await f.run();
  const a = f.resident();
  const launch = f.calls.find((c) => c.name === 't3_thread_launch').args;
  assert.equal(launch.runtimeMode, 'approval-required');
  assert.equal(launch.projectId, 'p');
  assert.deepEqual(launch.modelSelection, { instanceId: 'custom-1', model: 'extra' });
  assert.equal(launch.clientRequestId, 'agentville:' + a.attempt);
  assert.equal(a.threadId, 'native-1');
  assert.equal(a.runId, 'r1');
  await assert.rejects(f.act('steer', { runId: 'stale', text: 'test', confirmed: true }));
  await assert.rejects(f.act('steer', { runId: 'r1', text: 'test' }));
  await f.act('steer', { runId: 'r1', text: 'Only copy', confirmed: true });
  await setImmediate();
  assert.equal(f.resident().task, 'Only copy');
  assert.equal(f.calls.at(-1).args.mode, 'steer');
  await assert.rejects(f.act('stop', { attempt: 'stale' }));
  await f.act('stop', { attempt: a.attempt });
  await setImmediate();
  const interrupt = f.calls.at(-1);
  assert.equal(interrupt.name, 't3_thread_interrupt');
  assert.deepEqual(interrupt.args, {
    threadId: 'native-1',
    runId: 'r1',
    clientRequestId: 'agentville:' + f.resident().stopId,
  });
  assert.equal(f.resident().status, 'waiting');
  await f.e.tick();
  assert.equal(f.resident().status, 'waiting');
  Object.assign(f.thread, { status: 'interrupted', activeRunId: null });
  await f.e.tick();
  assert.equal(f.resident().status, 'stopped');
  assert.ok(!JSON.stringify(f.e.state()).includes(f.grant));
});

test('MCP Stop during launch waits for the matching receipt and interrupts once', async (t) => {
  const f = await fixture(t);
  const gate = Promise.withResolvers();
  f.overrides.t3_thread_launch = () => gate.promise;
  await f.run();
  await f.act('stopAll');
  assert.equal(f.resident().status, 'waiting');
  gate.resolve({
    threadId: 'native-1',
    projectId: 'p',
    runId: 'r1',
    modelSelection: { instanceId: 'custom-1', model: 'extra' },
  });
  await setImmediate();
  await f.act('stopAll');
  assert.equal(f.calls.filter((c) => c.name === 't3_thread_interrupt').length, 1);
  Object.assign(f.thread, { status: 'completed', activeRunId: null });
  await f.e.tick();
  assert.equal(f.resident().status, 'unknown');
});

test('lost launch is resolved by the original request ID with no replay', async (t) => {
  const f = await fixture(t);
  f.overrides.t3_thread_launch = () => {
    throw Error('Lost receipt');
  };
  await f.run();
  assert.equal(f.resident().status, 'unknown');
  Object.assign(f.thread, { status: 'completed', activeRunId: null });
  await f.act('reconcile', { confirmed: true });
  assert.equal(
    f.calls.find((c) => c.name === 't3_thread_list').args.clientRequestId,
    'agentville:' + f.resident().attempt,
  );
  assert.equal(f.resident().threadId, 'native-1');
  f.overrides.t3_thread_send = () => ({ threadId: 'native-1', runId: 'r2', delivery: 'started' });
  await f.run();
  assert.equal(f.calls.filter((c) => c.name === 't3_thread_launch').length, 1);
  assert.equal(f.resident().runId, 'r2');
});

test('MCP steer falling back to another turn is quarantined', async (t) => {
  const f = await fixture(t);
  await f.run();
  f.overrides.t3_thread_send = () => ({ threadId: 'native-1', runId: 'r2', delivery: 'started' });
  await f.act('steer', { runId: 'r1', text: 'Only copy', confirmed: true });
  await setImmediate();
  assert.equal(f.resident().status, 'unknown');
  assert.equal(f.resident().runId, 'r1');
});

test('MCP steer refuses run drift, interrupt refuses mismatched receipt', async (t) => {
  const f = await fixture(t);
  await f.run();
  f.thread.activeRunId = 'different';
  await f.act('steer', { runId: 'r1', text: 'Only copy', confirmed: true });
  await setImmediate();
  assert.equal(f.resident().status, 'unknown');
  assert.equal(
    f.calls.some((c) => c.name === 't3_thread_send'),
    false,
  );
  Object.assign(f.thread, { status: 'completed', activeRunId: null });
  await f.act('reconcile', { confirmed: true });
  f.overrides.t3_thread_send = () => ({ threadId: 'native-1', runId: 'r2', delivery: 'started' });
  await f.run();
  f.overrides.t3_thread_interrupt = () => ({
    threadId: 'native-1',
    runId: 'wrong',
    status: 'interrupt_requested',
  });
  await f.act('stopAll');
  await setImmediate();
  assert.equal(f.resident().status, 'unknown');
});

test('a late steer cannot complete after Stop with a false acknowledgement', async (t) => {
  const f = await fixture(t);
  await f.run();
  const gate = Promise.withResolvers();
  f.overrides.t3_thread_send = () => gate.promise;
  await f.act('steer', { runId: 'r1', text: 'Only copy', confirmed: true });
  await setImmediate();
  await f.act('stopAll');
  await setImmediate();
  Object.assign(f.thread, { status: 'interrupted', activeRunId: null });
  await f.e.tick();
  assert.equal(f.resident().status, 'waiting');
  gate.resolve({ threadId: 'native-1', runId: 'r2', delivery: 'queued' });
  await setImmediate();
  assert.equal(f.resident().status, 'unknown');
});

test('catalog refuses agent-scoped or insufficiently narrowed sessions', async () => {
  for (const limits of [
    { parentThreadId: 'parent', runtimeMode: 'approval-required' },
    { parentThreadId: null, runtimeMode: 'full-access' },
  ]) {
    const companion = new McpCompanion(['/allowed'], async () => ({ ...limits, providers: [] }));
    await assert.rejects(companion.discover(), /supervised MCP grant/);
    assert.equal(companion.catalog, null);
  }
});
