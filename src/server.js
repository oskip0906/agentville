import { endpoint, mcpClient, readGrant } from './mcp-http.js';
import { McpCompanion } from './mcp.js';
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { Store } from './store.js';
import { Engine } from './engine.js';
import { Companion } from './companion.js';
import { InputError, check } from './validation.js';

const assets = new Map(
  ['index.html', 'app.js', 'drafts.js', 'app.css', 'town.js', 'town.css'].map((name) => [
    name === 'index.html' ? '/' : '/' + name,
    {
      type: { js: 'text/javascript', css: 'text/css', html: 'text/html' }[name.split('.')[1]],
      data: readFileSync(new URL('../public/' + name, import.meta.url)),
    },
  ]),
);

async function readCommand(req) {
  const buffers = [];
  let size = 0;
  for await (const block of req) {
    size += block.length;
    check(size <= 65536, 'Command too large.');
    buffers.push(block);
  }
  try {
    return JSON.parse(Buffer.concat(buffers).toString());
  } catch {
    throw new InputError('Invalid JSON.');
  }
}

export function serverFor(engine) {
  return createServer({ requestTimeout: 15000, headersTimeout: 10000 }, async (req, res) => {
    const host = '127.0.0.1:' + req.socket.localPort;
    const origin = 'http://' + host;
    const send = (code, data, type = 'application/json') => {
      res.writeHead(code, {
        'Content-Type': type + '; charset=utf-8',
        'Cache-Control': 'no-store',
        'Content-Security-Policy':
          "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        'X-Content-Type-Options': 'nosniff',
        'Cross-Origin-Resource-Policy': 'same-origin',
        'Referrer-Policy': 'no-referrer',
        'X-Frame-Options': 'DENY',
      });
      res.end(Buffer.isBuffer(data) ? data : JSON.stringify(data));
    };
    try {
      const site = req.headers['sec-fetch-site'];
      if (
        req.headers.host !== host ||
        (site && !['same-origin', 'none'].includes(site)) ||
        (req.headers.origin && req.headers.origin !== origin) ||
        !req.url.startsWith('/') ||
        req.url.startsWith('//')
      )
        return send(403, { error: 'Use the local AgentVille origin.' });
      const url = new URL(req.url, origin);
      if (url.origin !== origin) return send(403, { error: 'Local requests only.' });
      if (req.method === 'GET') {
        const asset = assets.get(url.pathname);
        if (asset) return send(200, asset.data, asset.type);
        if (url.pathname === '/api/state')
          return send(200, engine.state(url.searchParams.get('project')));
      }
      if (req.method === 'POST' && url.pathname === '/api/action') {
        if (req.headers.origin !== origin || req.headers['content-type'] !== 'application/json')
          return send(403, { error: 'Expected local JSON request.' });
        return send(200, await engine.action(await readCommand(req)));
      }
      send(404, { error: 'Not found.' });
    } catch (error) {
      if (error instanceof InputError) send(400, { error: error.message });
      else send(500, { error: 'Local operation failed. Check data permissions and disk space.' });
    }
  });
}

if (import.meta.main) {
  process.umask(0o077);
  const port = Number(process.env.AGENTVILLE_PORT ?? 4242);
  const dir =
    process.env.AGENTVILLE_HOME ||
    join(process.env.XDG_DATA_HOME || join(homedir(), '.local/share'), 'agentville');
  const roots = process.argv.slice(2);
  if (!roots.length) roots.push('.');
  let companion;
  if (process.env.AGENTVILLE_MCP_URL !== undefined) {
    const url = process.env.AGENTVILLE_MCP_URL;
    endpoint(url);
    companion = new McpCompanion(roots, mcpClient(url, await readGrant(process.stdin)));
  } else companion = new Companion(roots);
  const engine = new Engine(new Store(dir), companion);
  const server = serverFor(engine);
  server.listen(port, '127.0.0.1', () => {
    console.log('AgentVille · http://127.0.0.1:' + server.address().port);
    setInterval(() => engine.tick(), 2000).unref();
  });
}
