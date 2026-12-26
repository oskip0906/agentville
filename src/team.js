import { randomUUID } from 'node:crypto';
import { check, clean, label } from './validation.js';

export const busy = (a) => ['running', 'waiting', 'unknown'].includes(a.status);
export const find = (list, id) => {
  const item = list.find((i) => i.id === id);
  check(item, 'Item not found in this project.');
  return item;
};
export function event(p, text, agent = '') {
  p.events.unshift({ id: randomUUID(), at: new Date().toISOString(), agent, text });
  p.events.length = Math.min(p.events.length, 200);
}

function resident() {
  return {
    id: randomUUID(),
    provider: 'sim',
    model: 'local',
    status: 'idle',
    task: '',
    memory: '',
    queue: [],
    threadId: '',
    output: '',
  };
}

const roster = [
  ['Ada', 'Chief of Staff', 'Clarify the goal, coordinate the team and record decisions.'],
  ['Kit', 'Builder', 'Implement focused changes and explain how to verify them.'],
  ['Rue', 'Reviewer', 'Review changes for regressions and missing tests.'],
  ['Sol', 'Researcher', 'Investigate open questions and cite supporting evidence.'],
];

export function createProject(store, name) {
  const projects = store.list();
  check(
    projects.length < 50 && !projects.some((p) => p.name.toLowerCase() === name.toLowerCase()),
    'Use a unique project name. Maximum 50 projects.',
  );
  const p = {
    id: randomUUID(),
    name,
    memory: '',
    t3Project: '',
    mail: [],
    events: [],
    meetings: [],
    pods: [],
  };
  p.agents = roster.map(([name, role, instructions], i) => {
    const a = { ...resident(), name, role, chief: i === 0 };
    store.writeRole(a, instructions);
    return a;
  });
  event(p, 'Town ready · offline simulator');
  store.put(p);
  return p;
}

function members(p, c, max) {
  check(
    Array.isArray(c.members) &&
      c.members.length &&
      c.members.length <= max &&
      new Set(c.members).size === c.members.length,
    `Select 1–${max} distinct residents.`,
  );
  return c.members.map((id) => find(p.agents, id).id);
}

export function editTeam(p, c, store, companion) {
  switch (c.type) {
    case 'bind': {
      check(!p.agents.some(busy), 'Resolve active work before changing a binding.');
      if (c.t3Project) {
        find(companion.catalog?.projects ?? [], c.t3Project);
        check(
          !store
            .list()
            .some((other) => other.id !== p.id && store.get(other.id).t3Project === c.t3Project),
          'This T3 project is already bound to another town.',
        );
      }
      check(
        !p.agents.some((a) => a.provider !== 'sim') || p.t3Project === c.t3Project,
        'Return residents to the simulator before changing projects.',
      );
      p.t3Project = c.t3Project ? label(c.t3Project, 256) : '';
      event(p, p.t3Project ? 'Bound local T3 project' : 'Disconnected local T3 project');
      break;
    }
    case 'saveAgent': {
      const a = c.agent ? find(p.agents, c.agent) : resident();
      check(!busy(a), 'Wait for a checkpoint before editing this resident.');
      check(c.agent || p.agents.length < 32, 'Maximum 32 residents.');
      const name = label(c.name);
      check(
        !p.agents.some((other) => other.id !== a.id && other.name.toLowerCase() === name.toLowerCase()),
        'Choose a unique resident name.',
      );
      check(typeof c.chief === 'boolean' && (!a.chief || c.chief), 'Select another Chief first.');
      if (c.chief && !a.chief) {
        const prior = p.agents.find((other) => other.chief);
        check(!busy(prior), 'Wait for the Chief to finish first.');
        prior.chief = false;
      }
      const provider = label(c.provider, 256);
      const model = provider === 'sim' ? 'local' : label(c.model, 256);
      const transport = provider === 'sim' ? 'sim' : companion.transport;
      if (
        a.provider !== provider ||
        a.model !== model ||
        a.name !== name ||
        (a.transport ?? 'cli') !== transport
      ) {
        check(!a.queue.length, 'Clear queued work before changing the destination.');
        a.threadId = '';
      }
      Object.assign(a, {
        name,
        role: label(c.role, 96),
        memory: clean(c.memory, 4000, true),
        provider,
        transport,
        model,
        chief: c.chief,
      });
      if (provider !== 'sim') {
        a.threadId = companion.route(p.t3Project, a);
        if (a.threadId) store.claim(a.threadId, a.id);
      }
      const instructions = clean(c.instructions, 8000);
      if (!a.roleFile || store.readRole(a) !== instructions) store.writeRole(a, instructions);
      if (a.phase === 'simulating') a.output = '';
      if (!c.agent) p.agents.push(a);
      event(p, c.agent ? 'Resident settings saved' : 'Resident joined', a.id);
      break;
    }
    case 'removeAgent': {
      const a = find(p.agents, c.agent);
      check(!a.chief, 'Select another Chief first.');
      check(
        !busy(a) &&
          !a.queue.length &&
          !p.pods.some((b) => b.members.includes(a.id)) &&
          !p.meetings.some((m) => !m.decision && m.members.includes(a.id)),
        'Resolve work, invitations and boards first.',
      );
      p.agents.splice(p.agents.indexOf(a), 1);
      event(p, a.name + ' left the team');
      break;
    }
    case 'saveMemory':
      p.memory = clean(c.memory, 6000, true);
      for (const a of p.agents) if (a.phase === 'simulating' && !busy(a)) a.output = '';
      event(p, 'Project memory updated');
      break;
    case 'mail': {
      check(p.mail.length < 1000, 'Local mailbox full.');
      const to = find(p.agents, c.to);
      const from = c.from === 'human' ? 'human' : find(p.agents, c.from).id;
      p.mail.unshift({
        id: randomUUID(),
        at: new Date().toISOString(),
        from,
        to: to.id,
        text: clean(c.text),
        read: false,
      });
      event(p, 'Mail delivered locally · no turn started', to.id);
      break;
    }
    case 'read':
      find(p.mail, c.id).read = true;
      break;
    case 'meeting':
      check(p.meetings.length < 200, 'Meeting archive full.');
      p.meetings.unshift({
        id: randomUUID(),
        agenda: clean(c.agenda, 1000),
        members: members(p, c, 32),
        decision: '',
      });
      event(p, 'Meeting called · no turns started', p.agents.find((a) => a.chief).id);
      break;
    case 'decide': {
      const meeting = find(p.meetings, c.id);
      check(!meeting.decision, 'Decision already recorded.');
      meeting.decision = clean(c.decision, 2000);
      event(p, 'Human decision recorded');
      break;
    }
    case 'pod':
      check(p.pods.length < 32, 'Pod queue full.');
      p.pods.push({
        id: randomUUID(),
        name: label(c.name),
        objective: clean(c.objective, 1000),
        members: members(p, c, 3),
      });
      event(p, p.pods.length > 2 ? 'Pod queued' : 'Pod opened');
      break;
    case 'release':
      p.pods.splice(p.pods.indexOf(find(p.pods, c.id)), 1);
      event(p, 'Pod released');
      break;
    default:
      check(false, 'Unknown command.');
  }
}
