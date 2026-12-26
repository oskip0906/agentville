import test from 'node:test';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { request } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { Engine } from '../src/engine.js';
import { Companion } from '../src/companion.js';
import { Store } from '../src/store.js';
import { serverFor } from '../src/server.js';

async function start(t) {
  const dir = mkdtempSync(join(tmpdir(), 'av-http-'));
  const store = new Store(dir);
  const server = serverFor(new Engine(store, new Companion([])));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    server.close();
    store.close();
    rmSync(dir, { recursive: true, force: true });
  });
  return 'http://127.0.0.1:' + server.address().port;
}

test('only same-origin JSON POST is accepted and only app assets are served', async (t) => {
  const root = await start(t);
  const response = await fetch(root);
  assert.match(response.headers.get('content-security-policy'), /frame-ancestors 'none'/);
  assert.equal(response.headers.get('cache-control'), 'no-store');
  const html = await response.text();
  for (const [, path] of html.matchAll(/(?:href|src)="\.([^"]+)"/g))
    assert.equal((await fetch(root + path)).status, 200);
  for (const path of ['/town.js', '/app.js', '/drafts.js'])
    assert.equal((await fetch(root + path)).status, 200);
  for (const path of ['/.env', '/src/server.js', '/town.sqlite', '/AGENTS.md', '/api/action'])
    assert.equal((await fetch(root + path)).status, 404);
  const api = root + '/api/action';
  const post = (body, headers) => fetch(api, { method: 'POST', headers, body });
  const valid = { origin: root, 'content-type': 'application/json' };
  for (const headers of [{}, { origin: root }, { ...valid, origin: 'https://example.com' }])
    assert.equal((await post('{}', headers)).status, 403);
  const spoof = request(root + '/api/state', { headers: { host: 'localhost:4242' } });
  spoof.end();
  const [denied] = await once(spoof, 'response');
  assert.equal(denied.statusCode, 403);
  denied.resume();
  assert.equal((await post('{', valid)).status, 400);
  assert.equal((await post('x'.repeat(66000), valid)).status, 400);
  const { project } = await (await fetch(root + '/api/state')).json();
  const action = (type) =>
    post(
      JSON.stringify({
        type,
        commandId: randomUUID(),
        project: project.id,
        agent: project.agents[0].id,
        text: 'Try this',
      }),
      valid,
    );
  assert.equal((await action('shell')).status, 400);
  assert.equal((await (await action('run')).json()).project.agents[0].status, 'running');
  assert.equal((await (await action('stop')).json()).project.agents[0].status, 'stopped');
});
