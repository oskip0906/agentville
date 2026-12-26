import { request } from 'node:http';
import { randomUUID } from 'node:crypto';
import { check } from './validation.js';

const version = '2025-06-18';
const methods = new Set([
  't3_project_list',
  'orchestrator_capabilities',
  't3_thread_launch',
  't3_thread_read',
  't3_thread_send',
  't3_thread_interrupt',
  't3_thread_list',
]);

// Use a literal loopback address. Never resolve a user-supplied host, use a
// proxy, accept a redirect, or put the grant in a URL or process argument.
export function endpoint(value) {
  const match = /^http:\/\/(127\.0\.0\.1|localhost|\[::1\]):([1-9]\d{0,4})\/mcp$/.exec(value);
  check(match && Number(match[2]) <= 65535, 'Expected a loopback HTTP MCP endpoint with explicit port.');
  return { hostname: match[1] === '[::1]' ? '::1' : '127.0.0.1', port: Number(match[2]), path: '/mcp' };
}

export async function readGrant(input) {
  check(!input.isTTY, 'Supply an existing supervised MCP grant through a private pipe.');
  let grant = '';
  for await (const chunk of input) {
    grant += chunk;
    check(grant.length <= 16384, 'Invalid MCP grant.');
  }
  return grant.replace(/\r?\n$/, '');
}

function exchange(address, headers, body) {
  return new Promise((resolve, reject) => {
    const req = request(
      {
        ...address,
        agent: false,
        method: body ? 'POST' : 'DELETE',
        headers,
        signal: AbortSignal.timeout(body ? 15000 : 1500),
      },
      (response) => {
        const parts = [];
        let size = 0;
        response.on('error', reject);
        response.on('data', (part) => {
          size += part.length;
          if (size > 4 * 1024 * 1024) response.destroy(new Error('MCP response too large.'));
          else parts.push(part);
        });
        response.on('end', () =>
          resolve({
            status: response.statusCode,
            headers: response.headers,
            text: Buffer.concat(parts).toString('utf8'),
          }),
        );
      },
    );
    req.on('error', reject);
    req.end(body);
  });
}

function envelopes(response) {
  const type = response.headers['content-type']?.split(';')[0].trim();
  if (type === 'application/json') return [JSON.parse(response.text)].flat();
  check(type === 'text/event-stream', 'Unexpected MCP response type.');
  return response.text.split(/\r?\n\r?\n/).flatMap((block) => {
    const data = block
      .split(/\r?\n/)
      .filter((line) => line.startsWith('data:'))
      .map((line) => line.slice(5).trimStart())
      .join('\n');
    return data ? [JSON.parse(data)].flat() : [];
  });
}

// One short-lived Streamable HTTP session per operation. A slow read must
// never hold a transport lock needed by Stop. No retry of any tool call.
export function mcpClient(url, grant) {
  const address = endpoint(url);
  check(
    typeof grant === 'string' && /^[A-Za-z0-9._~+\/-]{8,16384}=*$/.test(grant),
    'Invalid MCP grant.',
  );
  return async (name, args) => {
    check(methods.has(name), 'Unsupported MCP operation.');
    const headers = {
      authorization: 'Bearer ' + grant,
      accept: 'application/json, text/event-stream',
      'content-type': 'application/json',
      't3-mode-limit': 'approval-required/default',
    };
    async function rpc(method, params, notification = false) {
      const id = notification ? undefined : randomUUID();
      const response = await exchange(
        address,
        headers,
        JSON.stringify({ jsonrpc: '2.0', id, method, params }),
      );
      if (response.status < 200 || response.status >= 300) throw Error();
      const session = response.headers['mcp-session-id'];
      if (session) {
        if (headers['mcp-session-id'] && headers['mcp-session-id'] !== session) throw Error();
        headers['mcp-session-id'] = session;
      }
      if (notification) return;
      const matches = envelopes(response).filter((row) => row?.jsonrpc === '2.0' && row.id === id);
      if (matches.length !== 1 || matches[0].error || !matches[0].result) throw Error();
      return matches[0].result;
    }
    try {
      const hello = await rpc('initialize', {
        protocolVersion: version,
        capabilities: {},
        clientInfo: { name: 'agentville', version: '0.1.0' },
      });
      if (!['2025-03-26', version, '2025-11-25'].includes(hello.protocolVersion)) throw Error();
      headers['mcp-protocol-version'] = hello.protocolVersion;
      await rpc('notifications/initialized', undefined, true);
      const result = await rpc('tools/call', { name, arguments: args });
      if (
        result.isError ||
        !result.structuredContent ||
        JSON.stringify(result.structuredContent).includes(grant)
      )
        throw Error();
      return result.structuredContent;
    } catch {
      // Never surface native messages, request headers or exception details.
      throw new Error('Local T3 MCP request failed.');
    } finally {
      if (headers['mcp-session-id']) await exchange(address, headers).catch(() => {});
    }
  };
}
