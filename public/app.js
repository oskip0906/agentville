import { Drafts } from './drafts.js';
import { renderTown } from './town.js';

const $ = (selector, root = document) => root.querySelector(selector);
const esc = (value) =>
  String(value ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
const initials = (name) =>
  String(name || '?')
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0])
    .join('')
    .toUpperCase();
const time = (value) => {
  const d = new Date(value);
  return Number.isNaN(d.valueOf())
    ? ''
    : d.toLocaleString([], { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
};
const drafts = new Drafts();

function showDraftStatus() {
  const project = state.project?.id;
  const agentDraft = drafts.has(project, state.selected, 'saveAgent');
  const memoryDraft = drafts.has(project, 'settings', 'saveMemory');
  const warning = $('#dispatch-warning');
  if (warning) warning.hidden = !(agentDraft || memoryDraft);
  for (const form of document.querySelectorAll('#inspector form[data-form]')) {
    const changed = drafts.has(project, state.selected, form.dataset.form, form.dataset.id);
    const marker = $('.draft-marker', form);
    if (marker) marker.hidden = !changed;
  }
}
const state = {
  projects: [],
  project: null,
  connection: { online: false, detail: 'Connecting', providers: [] },
  selected: null,
  view: 'town',
  filter: 'all',
  search: '',
  loading: false,
  error: '',
};
const statusLabel = (status) =>
  ({
    idle: 'Resting',
    running: 'Working',
    queued: 'Queued',
    blocked: 'Blocked',
    unknown: 'Needs review',
    stopped: 'Stopped',
    waiting: 'Waiting',
  })[status] || 'Unknown';
const status = (value) =>
  `<span class="status status-${esc(value)}"><span aria-hidden="true">●</span> ${esc(statusLabel(value))}</span>`;
const selectedAgent = () => state.project?.agents?.find((a) => a.id === state.selected);
const online = () => Boolean(state.project && !state.error);
const disabled = () => (!online() ? 'disabled title="Reconnect to send actions"' : '');
const agentOptions = (selected, includeHuman = false) =>
  `${includeHuman ? `<option value="human" ${selected === 'human' ? 'selected' : ''}>You</option>` : ''}${(state.project?.agents || []).map((a) => `<option value="${esc(a.id)}" ${a.id === selected ? 'selected' : ''}>${esc(a.name)}</option>`).join('')}`;
const memberInputs = (members) =>
  (state.project?.agents || [])
    .map(
      (a) =>
        `<label class="check"><input type="checkbox" name="members" value="${esc(a.id)}" ${members?.includes(a.id) ? 'checked' : ''}> ${esc(a.name)}</label>`,
    )
    .join('') || '<p class="muted">Add an agent first.</p>';
const panelHeader = (kicker, title, description = '') =>
  `<div class="panel-header"><div><p class="eyebrow">${esc(kicker)}</p><h2>${esc(title)}</h2>${description ? `<p>${esc(description)}</p>` : ''}</div><button class="close-panel" type="button" data-select="" aria-label="Close details">×</button></div>`;
const field = (name, label, value = '', options = {}) =>
  `<label class="field"><span>${esc(label)}</span>${options.area ? `<textarea name="${name}" rows="${options.rows || 3}" ${options.required ? 'required' : ''}>${esc(value)}</textarea>` : `<input name="${name}" value="${esc(value)}" ${options.required ? 'required' : ''}>`}</label>`;
const submit = (label, cls = 'primary') =>
  `<button class="button ${cls}" type="submit" ${disabled()}>${esc(label)}</button>`;
const form = (type, inner, label) =>
  `<form data-form="${type}">${inner}<div class="form-actions"><small hidden class="draft-marker">Unsaved draft</small>${submit(label)}</div></form>`;

let generation = 0;
async function refresh() {
  const revision = generation;
  if (state.loading) return;
  state.loading = true;
  try {
    const query = state.project?.id ? `?project=${encodeURIComponent(state.project.id)}` : '';
    const response = await fetch(`/api/state${query}`, { cache: 'no-store' });
    const data = await response.json();
    if (!response.ok || data.error) throw new Error(data.error || 'Could not load project');
    if (
      generation === revision &&
      (state.error ||
        JSON.stringify(data.project) !== JSON.stringify(state.project) ||
        JSON.stringify(data.connection) !== JSON.stringify(state.connection) ||
        JSON.stringify(state.projects) !== JSON.stringify(data.projects))
    )
      apply(data);
  } catch (error) {
    if (revision !== generation) return;
    state.connection = { ...state.connection, online: false, detail: error.message };
    state.error = error.message;
    render();
  } finally {
    state.loading = false;
  }
}
function apply(data) {
  state.projects = data.projects || [];
  state.project = data.project || null;
  state.connection = data.connection || { online: false, detail: 'Disconnected', providers: [] };
  state.error = '';
  render();
}
async function action(type, payload = {}, submittedForm) {
  const complete = submittedForm && drafts.submission(submittedForm);
  const projectId = state.project?.id;
  const panel = state.selected;
  if (!online() && type !== 'connect') {
    announce('Disconnected. Your draft has been kept.');
    return false;
  }
  try {
    const response = await fetch('/api/action', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        type,
        project: state.project?.id,
        commandId: crypto.randomUUID(),
        ...payload,
      }),
    });
    const data = await response.json();
    if (!response.ok || data.error) throw new Error(data.error || 'Action failed');
    complete?.();
    if (state.project?.id !== projectId) return false;
    generation++;
    if (state.selected !== panel) {
      if (data.project.id === projectId) apply(data);
      return false;
    }
    if (type === 'connect') state.selected = 'settings';
    if (type === 'createProject') {
      state.search = '';
      $('#search').value = '';
      state.filter = 'all';
      $('#filter').value = 'all';
    }
    apply(data);
    renderInspector();
    const notices = {
      connect: 'Native discovery complete.',
      run: 'Run requested with saved settings.',
      queue: 'Queued locally for manual start.',
      mail: 'Message delivered locally.',
      bind: 'Project binding saved.',
      saveMemory: 'Project memory saved.',
      saveAgent: 'Resident settings saved.',
    };
    announce(notices[type] || 'Saved locally.');
    return true;
  } catch (error) {
    announce(error.message);
    return false;
  }
}
let noticeTimer;
function announce(message) {
  $('#notice').textContent = message;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => {
    $('#notice').textContent = '';
  }, 5000);
}
function select(id) {
  state.selected = id || null;
  render();
  renderInspector();
  $('#inspector').scrollTop = 0;
  if (window.innerWidth < 960) {
    const target = id ? $('#inspector') : $('#main');
    target.scrollIntoView({ behavior: 'instant' });
    target.focus({ preventScroll: true });
  }
}
function matches(a) {
  const query = state.search.toLowerCase();
  const text = `${a.name} ${a.role} ${a.task} ${a.status}`.toLowerCase();
  return (
    (!query || text.includes(query)) &&
    (state.filter === 'all' ||
      (state.filter === 'active' && ['running', 'queued', 'waiting'].includes(a.status)) ||
      (state.filter === 'resting' && ['idle', 'stopped'].includes(a.status)) ||
      (state.filter === 'attention' && ['blocked', 'unknown', 'waiting'].includes(a.status)))
  );
}
function render() {
  const p = state.project;
  const agents = p?.agents || [];
  const visible = agents.map((a, color) => ({ ...a, color })).filter(matches);
  const focusKey = document.activeElement?.closest('[data-row]')?.dataset.row;
  const townFocus = [...document.querySelectorAll('#town button')].indexOf(document.activeElement);
  $('#project-select').innerHTML =
    state.projects
      .map(
        (project) =>
          `<option value="${esc(project.id)}" ${project.id === p?.id ? 'selected' : ''}>${esc(project.name)}</option>`,
      )
      .join('') || '<option>No project</option>';
  $('#connection').innerHTML =
    `<span class="connection-dot ${online() ? 'online' : ''}"></span>${online() ? (state.connection.online ? (agents.some((a) => a.provider !== 'sim') ? 'T3 configured' : 'Offline simulator') : agents.some((a) => a.provider !== 'sim') ? 'Reconnect T3' : 'Offline simulator') : 'Disconnected'}`;
  $('#page-title').textContent = state.view === 'town' ? 'Postmark Square' : 'Operations';
  $('#page-subtitle').textContent =
    state.view === 'town'
      ? 'Visit a house to assign work or check a resident’s progress.'
      : 'Select a row to inspect, steer or stop work.';
  $('#town-view').hidden = state.view !== 'town';
  $('#operations-view').hidden = state.view !== 'operations';
  document
    .querySelectorAll('[data-view]')
    .forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.view === state.view)));
  $('#roster-count').textContent = `${visible.length} OF ${agents.length} AGENTS`;
  if (p) {
    try {
      renderTown($('#town'), { ...p, agents: visible }, state.selected, select);
    } catch (e) {
      console.error('Town rendering failed', e);
    }
  }
  $('#mail-count').textContent = `${(p?.mail || []).filter((m) => !m.read).length} unread`;
  $('#meeting-count').textContent = `${(p?.meetings || []).length} meetings`;
  $('#pod-count').textContent =
    `${Math.min((p?.pods || []).length, 2)} active · ${Math.max((p?.pods || []).length - 2, 0)} queued`;
  $('#operations-rows').innerHTML =
    visible
      .map((a) => {
        const last = (p.events || []).find((e) => e.agent === a.id);
        const board = p.pods.slice(0, 2).find((pod) => pod.members.includes(a.id));
        const location = ['running', 'waiting'].includes(a.status)
          ? 'Office'
          : a.status === 'unknown'
            ? 'Check T3'
            : 'Home';
        return `<tr tabindex="0" data-row="${esc(a.id)}" aria-label="Open ${esc(a.name)}"><td><div class="row-agent"><span class="avatar small">${esc(initials(a.name))}</span><span><strong>${esc(a.name)}</strong><small>${esc(a.role)}</small></span></div></td><td>${esc(a.task || '—')}<small>${esc(board?.name || location)}</small></td><td>${esc(a.provider || '—')}<small>${esc(a.model || '')}</small></td><td>${status(a.status)}</td><td>${(a.queue || []).length}</td><td>${esc(last?.text || '—')}<small>${esc(time(last?.at))}</small></td></tr>`;
      })
      .join('') || '<tr><td colspan="6" class="empty">No agents match this view.</td></tr>';
  if (focusKey)
    document.querySelector(`[data-row="${CSS.escape(focusKey)}"]`)?.focus({ preventScroll: true });
  if (townFocus >= 0)
    document.querySelectorAll('#town button')[townFocus]?.focus({ preventScroll: true });
  $('#events').innerHTML =
    (p?.events || [])
      .slice(0, 5)
      .map(
        (e) =>
          `<div class="event"><span class="event-dot">✳</span><span>${e.agent ? esc(nameFor(e.agent)) + ' · ' : ''}${esc(e.text)}</span><time>${esc(time(e.at))}</time></div>`,
      )
      .join('') || '<p class="empty">Nothing to report yet. Good things start here.</p>';
  const needs = agents.filter((a) => ['blocked', 'unknown', 'waiting'].includes(a.status));
  $('#attention-text').textContent = needs.length
    ? `${needs.length} agent${needs.length === 1 ? '' : 's'} need attention`
    : 'All quiet for now';
  const inspector = $('#inspector');
  $('#roster-count').textContent +=
    ' · ' + agents.filter((a) => ['running', 'waiting'].includes(a.status)).length + ' ACTIVE';
  if (state.error) $('#connection').title = state.error;
  else $('#connection').title = state.connection.detail;
  if (
    state.selected &&
    !selectedAgent() &&
    !['mail', 'meeting', 'pods', 'settings', 'new-agent'].includes(state.selected)
  ) {
    state.selected = null;
    renderInspector();
  }
  if (!inspector.contains(document.activeElement) && !inspector.querySelector('details[open]'))
    renderInspector();
  const live = $('#resident-state'),
    resident = selectedAgent();
  if (live && resident) {
    live.innerHTML = residentState(resident);
    const reconcile = $('[data-action="reconcile"]');
    if (reconcile) reconcile.hidden = resident.status !== 'unknown';
  }
  const result = $('#resident-output');
  if (result && resident) result.textContent = resident.output || 'No output yet.';
  if (state.error) $('#attention-text').textContent = 'Connection lost · showing last confirmed state';
  document.querySelectorAll('[data-action="stopAll"]').forEach((b) => (b.disabled = !online()));
}
function residentState(a) {
  return `${status(a.status)}<p>${esc(a.task || 'No current task')}</p><p>${esc(a.roleError || a.output?.split('\n')[0] || '')}</p>`;
}
function t3Picker(p) {
  const projects = state.connection.projects ?? [];
  return `<label class="field"><span>Native project</span><select name="t3Project">
    <option value="">Unbound</option>
    ${p.t3Project && !projects.some((item) => item.id === p.t3Project) ? `<option selected value="${esc(p.t3Project)}">Reconnect to verify binding</option>` : ''}
    ${projects.map((item) => `<option value="${esc(item.id)}" ${item.id === p.t3Project ? 'selected' : ''}>${esc(item.name)} · ${esc(item.id.slice(-8))}</option>`).join('')}
  </select></label>`;
}
function confirmDispatch(a, text) {
  if (a.provider === 'sim') return true;
  const target = a.threadId || 'New approval-required thread';
  const controls =
    a.transport === 'mcp'
      ? 'Stop will request interruption of this run. Review effects in T3.'
      : 'Use only a dedicated approval-required thread. Stop live work in T3.';
  return confirm(
    `Send to ${a.name} in ${state.project.name}?\n${a.provider} / ${a.model} · ${target}\nThis turn may cost money. Verify the project, account, history and tools in T3. Leave settings unchanged during dispatch. ${controls}\n\nTask\n${text}\n\nRole · ${a.role}\n${a.instructions}\n\nProject notes\n${state.project.memory || 'None'}\n\nAgent notes\n${a.memory || 'None'}`,
  );
}
function modelCatalog() {
  if (!state.connection.online) return '';
  return (
    form(
      'searchModels',
      field('query', 'Find more models across instances', '', { required: true }),
      'Search catalog',
    ) +
    '<details class="native-help"><summary>Discovered instances and models</summary>' +
    state.connection.providers
      .map(
        (p) => `<p><strong>${esc(p.name)}</strong> · ${esc(p.id)}
      ${p.supervised ? '' : ' · supervised mode unavailable'}<br>${esc(p.models.join(', ') || 'No models listed')}
      ${p.omitted ? ' · Search for additional models' : ''}</p>`,
      )
      .join('') +
    '</details>'
  );
}
function renderInspector() {
  const p = state.project,
    a = selectedAgent();
  let html = '';
  if (!p)
    html =
      panelHeader('WELCOME', 'Make yourself at home', 'Create a project to get started.') +
      form('createProject', field('name', 'Project name', '', { required: true }), 'Create project') +
      `<button class="button quiet" data-action="connect">Connect to T3</button>`;
  else if (a) {
    const unread = (p.mail || []).filter((m) => m.to === a.id && !m.read).length;
    html = /* HTML */ `${panelHeader('RESIDENT / DETAILS', a.name, a.role || 'Agent')}
      <div class="agent-overview">
        <span class="avatar large">${esc(initials(a.name))}</span>
        <div id="resident-state">${residentState(a)}</div>
      </div>
      <div class="meta-grid">
        <div><small>PROVIDER</small><strong>${esc(a.provider || '—')}</strong></div>
        <div><small>MODEL</small><strong>${esc(a.model || '—')}</strong></div>
        <div><small>MAIL</small><strong>${unread} unread</strong></div>
        <div><small>THREAD</small><strong>${esc(a.threadId || 'Not started')}</strong></div>
      </div>
      <div class="panel-section">
        <div class="section-title">
          <h3>Dispatch work</h3>
          <span>TO ${esc(a.name)}</span>
        </div>
        <p class="hint">
          ${a.provider === 'sim'
            ? 'Offline simulator · 8 seconds, no provider or tools. Steer redirects an active simulation.'
            : a.transport === 'mcp'
              ? 'MCP · Steer targets an active turn with confirmation. Stop requests interruption and checks the result. Review approvals and effects in T3.'
              : 'Live · Steer saves a priority item for manual start. Stop clears the local queue. Interrupt live work and review approvals in T3.'}
        </p>
        <p id="dispatch-warning" class="draft-warning" role="status" hidden>
          Unsaved changes stay in this tab. Runs use the saved role, model and notes.
        </p>
        ${form(
          'dispatch',
          `<label class="field"><span>Action</span><select name="kind"><option value="run">Run now</option><option value="queue">Add to queue</option><option value="steer">Steer${a.transport === 'mcp' || a.provider === 'sim' ? '' : ' next'}</option></select></label>${field('text', 'Task or instruction', '', { area: true, required: true })}`,
          'Continue',
        )}
      </div>
      <div class="button-row">
        <button class="button quiet" data-action="stop" data-id="${esc(a.id)}" ${disabled()}>
          ${a.provider === 'sim' ? 'Stop' : a.transport === 'mcp' ? 'Stop run' : 'Stop locally'}</button
        ><button
          ${a.status === 'unknown' ? '' : 'hidden'}
          class="button quiet"
          data-action="reconcile"
          data-id="${esc(a.id)}"
          ${disabled()}
        >
          Reconcile after checking T3
        </button>
      </div>
      <div class="panel-section">
        <div class="section-title">
          <h3>Queue</h3>
          <span>${(a.queue || []).length} WAITING</span>
        </div>
        ${(a.queue || [])
          .map(
            (q, i) =>
              `<div class="queue-item"><span>${esc(q)}</span>${i === 0 ? `<button class="text-button" data-start-queue="${esc(a.id)}" ${disabled()}>Start</button>` : ''}</div>`,
          )
          .join('') || '<p class="muted">Nothing queued.</p>'}
      </div>
      <div class="panel-section">
        <h3>Message ${esc(a.name)}</h3>
        ${form(
          'agentMail',
          field('text', 'Message', '', { area: true, required: true }),
          'Send message',
        )}
      </div>
      <details class="panel-section">
        <summary>Edit agent</summary>
        ${agentForm(a)}<button
          class="text-button destructive"
          data-action="removeAgent"
          data-id="${esc(a.id)}"
          ${disabled()}
        >
          Remove agent
        </button>
      </details>
      <details class="panel-section">
        <summary>Latest output</summary>
        <pre id="resident-output">${esc(a.output || 'No output yet.')}</pre>
      </details>`;
  } else if (state.selected === 'new-agent')
    html =
      panelHeader(
        'TEAM / NEW RESIDENT',
        'Add an agent',
        'Start in the offline simulator, or bind dedicated T3 threads in Project settings.',
      ) + agentForm();
  else if (state.selected === 'settings')
    html =
      panelHeader('PROJECT / SETTINGS', p.name, 'Connections and shared context.') +
      /* HTML */ `<div class="panel-section">
          <h3>T3 connection</h3>
          <p class="hint">${esc(state.connection.detail)}</p>
          <p class="hint">
            ${state.connection.transport === 'mcp'
              ? 'MCP · Bind a project, then choose the provider instance and model on each resident. The first confirmed run opens a new approval-required thread. Use T3 for sign-in, settings and approvals.'
              : 'CLI · In T3, dedicate an approval-required thread named AgentVille Ada (replace Ada with the resident’s name). Discover, bind the project, then edit the resident. Use T3 for login, settings, approvals and Stop.'}
          </p>
          <details class="native-help">
            <summary>Supported native routes</summary>
            <p>
              Choose the vendor and sign in through T3 or its provider. Codex, Claude Code, ACP registry,
              OpenCode, GitHub Copilot, Grok Build (Cursor), Antigravity, Kiro, Pi, Muse Code and fx all
              use their native settings.
            </p>
            <p>
              Availability depends on the installed runtime, permissions and account. AgentVille cannot
              verify entitlement or billing.
            </p>
          </details>
          <button class="button quiet" data-action="connect">Connect / discover</button>${form(
            'bind',
            t3Picker(p),
            'Bind project',
          )}
          ${state.connection.transport === 'mcp' ? modelCatalog() : ''}
        </div>
        <div class="panel-section">
          <h3>Project memory</h3>
          ${form(
            'saveMemory',
            field('memory', 'Shared context', p.memory, { area: true, rows: 5 }),
            'Save memory',
          )}
        </div>
        <div class="panel-section">
          <h3>New project</h3>
          ${form(
            'createProject',
            field('name', 'Project name', '', { required: true }),
            'Create project',
          )}
        </div>`;
  else if (state.selected === 'mail')
    html =
      panelHeader(
        'TOWN / MAILROOM',
        'The mailroom',
        'Local notes only. No provider receives a prompt. You choose the sender label.',
      ) +
      form(
        'mail',
        `<label class="field"><span>From</span><select name="from">${agentOptions('human', true)}</select></label><label class="field"><span>To</span><select name="to" required>${agentOptions()}</select></label>${field('text', 'Message', '', { area: true, required: true })}`,
        'Send mail',
      ) +
      /* HTML */ `<div class="panel-section">
        <h3>Postmarked</h3>
        ${(p.mail || [])
          .map(
            (m) =>
              `<article class="list-item"><div class="list-meta"><strong>${esc(nameFor(m.from))} → ${esc(nameFor(m.to))}</strong><time>${esc(time(m.at))}</time></div><p>${esc(m.text)}</p>${!m.read ? `<button class="text-button" data-action="read" data-id="${esc(m.id)}" ${disabled()}>Mark read</button>` : '<small>READ</small>'}</article>`,
          )
          .join('') || '<p class="muted">The mailroom is quiet.</p>'}
      </div>`;
  else if (state.selected === 'meeting')
    html =
      panelHeader(
        'TOWN / TOWN CENTER',
        'Town center',
        'Local meeting record. Busy residents stay at work. No provider turns are started.',
      ) +
      form(
        'meeting',
        `${field('agenda', 'Agenda', '', { area: true, required: true })}<fieldset><legend>Attendees</legend>${memberInputs()}</fieldset>`,
        'Convene meeting',
      ) +
      /* HTML */ `<div class="panel-section">
        <h3>Meetings</h3>
        ${(p.meetings || [])
          .map(
            (m) =>
              `<article class="list-item"><strong>${esc(m.agenda)}</strong><p class="muted">${esc((m.members || []).map((id) => nameFor(id) + (m.decision ? '' : ['running', 'waiting', 'unknown'].includes(p.agents.find((a) => a.id === id)?.status) ? ' (busy)' : ' (invited)')).join(', '))}</p>${m.decision ? `<p><b>Decision:</b> ${esc(m.decision)}</p>` : `<form data-form="decide" data-id="${esc(m.id)}">${field('decision', 'Decision', '', { area: true, required: true })}${submit('Record decision')}</form>`}</article>`,
          )
          .join('') || '<p class="muted">No meetings yet.</p>'}
      </div>`;
  else if (state.selected === 'pods')
    html =
      panelHeader(
        'OFFICE / PODS',
        'Office pods',
        'Two active boards, up to three members each. Additional boards wait in order.',
      ) +
      form(
        'pod',
        `${field('name', 'Pod name', '', { required: true })}${field('objective', 'Objective', '', { area: true, required: true })}<fieldset><legend>Members</legend>${memberInputs()}</fieldset>`,
        'Create pod',
      ) +
      /* HTML */ `<div class="panel-section">
        <h3>Work boards</h3>
        ${(p.pods || [])
          .map(
            (pod, i) =>
              `<article class="list-item"><div class="list-meta"><strong>${esc(pod.name)}</strong><span class="tag">${i < 2 ? 'ACTIVE' : 'QUEUED'}</span></div><p>${esc(pod.objective)}</p><p class="muted">${esc((pod.members || []).map(nameFor).join(', ') || 'No members')}</p><button class="text-button" data-action="release" data-id="${esc(pod.id)}" ${disabled()}>Release pod</button></article>`,
          )
          .join('') || '<p class="muted">No pods yet.</p>'}
      </div>`;
  else
    html = /* HTML */ `${panelHeader(
        'THE INSPECTOR',
        'Pull up a chair',
        'Select an agent or a place to see the details.',
      )}
      <div class="welcome-art" aria-hidden="true">
        <span>✳</span><span>AV<br />POST</span>
      </div>
      <p class="welcome-copy">
        Select a house to run an offline simulation. Connect a supervised thread in Project settings when
        you’re ready for live work.
      </p>
      <div class="quick-links">
        <button data-select="mail">✉ <span>Open the mailroom</span> →</button
        ><button data-select="meeting">◉ <span>Gather at town center</span> →</button
        ><button data-select="pods">▦ <span>See the office pods</span> →</button>
      </div>
      <button class="button quiet" data-action="connect">Connect to T3</button>`;
  $('#inspector-content').innerHTML = html;
  for (const form of document.querySelectorAll('#inspector form[data-form]')) {
    drafts.mount(form, p?.id, state.selected);
    if (form.dataset.form === 'saveAgent') {
      syncModels(form, false);
      const details = form.closest('details');
      if (details && drafts.has(p.id, state.selected, 'saveAgent')) details.open = true;
    }
  }
  showDraftStatus();
}
function nameFor(id) {
  return id === 'human'
    ? 'You'
    : state.project?.agents?.find((a) => a.id === id)?.name || 'Former resident';
}
function agentForm(a = {}) {
  const providers = state.connection.providers || [];
  const currentProvider = a.provider || 'sim';
  const providerNames = [{ id: 'sim', name: 'Simulation' }, ...providers.filter((p) => p.id !== 'sim')];
  if (!providerNames.some((item) => item.id === currentProvider))
    providerNames.push({ id: currentProvider, name: currentProvider + ' (reconnect)' });
  return form(
    'saveAgent',
    /* HTML */ `${field('name', 'Name', a.name, { required: true })}${field('role', 'Role', a.role, {
        required: true,
      })}<label class="field"
        ><span>Provider</span
        ><select name="provider">
          ${providerNames
            .map(
              (p) =>
                `<option value="${esc(p.id)}" ${p.supervised === false ? 'disabled' : ''} ${p.id === currentProvider ? 'selected' : ''}>${esc(p.name)}${p.id === 'sim' || p.name === p.id ? '' : ' · ' + esc(p.id)}</option>`,
            )
            .join('')}
        </select></label
      ><label class="field"
        ><span>Model</span
        ><input
          name="model"
          list="models"
          value="${esc(a.model || 'local')}"
          ${currentProvider === 'sim' ? 'readonly' : ''} /><datalist id="models"></datalist></label
      >${field('instructions', 'Role instructions · Markdown', a.instructions, {
        area: true,
        required: true,
      })}${a.roleFile ? `<small>roles/${esc(a.roleFile)}</small>` : ''}${field(
        'memory',
        'Agent memory',
        a.memory,
        { area: true },
      )}<label class="check"
        ><input type="checkbox" name="chief" ${a.chief ? 'checked' : ''} /> Chief</label
      >`,
    a.id ? 'Save changes' : 'Add agent',
  );
}

document.addEventListener('click', async (event) => {
  const view = event.target.closest('[data-view]');
  if (view) {
    state.view = view.dataset.view;
    render();
    return;
  }
  const selection = event.target.closest('[data-select]');
  if (selection) {
    select(selection.dataset.select);
    return;
  }
  const row = event.target.closest('[data-row]');
  if (row) {
    select(row.dataset.row);
    return;
  }
  const start = event.target.closest('[data-start-queue]');
  if (start) {
    const a = state.project.agents.find((x) => x.id === start.dataset.startQueue);
    if (a?.queue?.length && confirmDispatch(a, a.queue[0]))
      await action('run', { agent: a.id, text: a.queue[0], confirmed: true, contextId: a.contextId });
    return;
  }
  const button = event.target.closest('[data-action]');
  if (!button) return;
  const type = button.dataset.action,
    id = button.dataset.id;
  if (
    type === 'stopAll' &&
    !confirm(
      state.connection.transport === 'mcp'
        ? 'Clear local queues, stop simulations and request interruption of active MCP runs in this project? Check results and prior effects in T3.'
        : 'Clear all local queues and stop simulations in this project? Live threads must be interrupted in T3.',
    )
  )
    return;
  if (type === 'removeAgent' && !confirm('Remove this agent?')) return;
  if (type === 'reconcile' && !confirm('Have you verified this agent’s state in T3?')) return;
  const payload = ['stop', 'removeAgent', 'reconcile'].includes(type)
    ? { agent: id }
    : ['read', 'release'].includes(type)
      ? { id }
      : {};
  if (type === 'stop') payload.attempt = selectedAgent()?.attempt;
  if (type === 'reconcile') payload.confirmed = true;
  if ((await action(type, payload)) && type === 'removeAgent') select(null);
});
document.addEventListener('submit', async (event) => {
  const f = event.target.closest('form[data-form]');
  if (!f) return;
  event.preventDefault();
  const data = new FormData(f),
    type = f.dataset.form;
  let payload = Object.fromEntries(data);
  let actionType = type;
  if (type === 'dispatch') {
    const a = selectedAgent();
    actionType = payload.kind;
    delete payload.kind;
    payload.agent = a.id;
    if (actionType === 'run' && a.provider !== 'sim') {
      if (!confirmDispatch(a, payload.text)) return;
      payload.confirmed = true;
      payload.contextId = a.contextId;
    } else if (
      actionType === 'steer' &&
      a.transport === 'mcp' &&
      ['running', 'waiting', 'unknown'].includes(a.status)
    ) {
      if (a.phase !== 'sent' || a.status !== 'running') {
        announce('Wait for an active run, or choose Add to queue.');
        return;
      }
      if (
        !confirm(
          `Steer ${a.name} in ${state.project.name}?\n${a.provider} / ${a.model} · run ${a.runId}\nIf this turn finishes during delivery, T3 may queue or start another billable turn. Review unexpected receipts in T3.\n\n${payload.text}`,
        )
      )
        return;
      payload.confirmed = true;
      payload.runId = a.runId;
    } else payload.confirmed = false;
  }
  if (type === 'agentMail') {
    actionType = 'mail';
    payload = { from: 'human', to: state.selected, text: payload.text };
  }
  if (type === 'saveAgent') {
    payload.chief = data.has('chief');
    if (selectedAgent()) payload.agent = state.selected;
  }
  if (type === 'meeting' || type === 'pod') payload.members = data.getAll('members');
  if (type === 'decide') payload.id = f.dataset.id;
  if (await action(actionType, payload, f)) {
    if (
      type === 'saveAgent' &&
      state.selected === 'new-agent' &&
      !drafts.has(state.project.id, state.selected, 'saveAgent')
    )
      select(null);
  }
});
function syncModels(form, reset) {
  const provider = form.elements.provider.value;
  const models =
    provider === 'sim'
      ? ['local']
      : state.connection.providers.find((item) => item.id === provider)?.models || [];
  $('#models', form).innerHTML = models.map((m) => `<option value="${esc(m)}">`).join('');
  form.elements.model.readOnly = provider === 'sim';
  if (reset) form.elements.model.value = models[0] || '';
}

function recordEdit(event) {
  const form = event.target.closest('#inspector form[data-form]');
  if (!form) return;
  if (event.target.name === 'provider' && event.type === 'change') syncModels(form, true);
  drafts.edit(form);
  showDraftStatus();
}
document.addEventListener('input', recordEdit);
document.addEventListener('change', recordEdit);
$('#search').addEventListener('input', (event) => {
  state.search = event.target.value;
  render();
});
$('#filter').addEventListener('change', (event) => {
  state.filter = event.target.value;
  render();
});
$('#project-select').addEventListener('change', async (event) => {
  generation++;
  state.loading = false;
  state.project = { id: event.target.value };
  state.selected = null;
  state.error = 'Switching project';
  state.search = '';
  $('#search').value = '';
  state.filter = 'all';
  $('#filter').value = 'all';
  $('#inspector-content').replaceChildren();
  render();
  await refresh();
});
$('#motion').addEventListener('click', (event) => {
  const off = document.body.classList.toggle('motion-off');
  localStorage.setItem('agentville-motion-off', String(off));
  event.currentTarget.setAttribute('aria-pressed', String(off));
  event.currentTarget.textContent = off ? 'Resume motion' : 'Pause motion';
});
$('#attention').addEventListener('click', () => {
  state.search = '';
  $('#search').value = '';
  state.filter = 'attention';
  $('#filter').value = 'attention';
  state.view = 'operations';
  render();
  $('#operations-rows tr')?.focus();
});
document.addEventListener('keydown', (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    $('#search').focus();
  } else if (
    event.key === 'Escape' &&
    state.selected &&
    !event.target.closest('input, textarea, select')
  )
    select(null);
  else if (event.target.matches('tr[data-row]')) {
    if (event.key === 'Enter') select(event.target.dataset.row);
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      (event.key === 'ArrowDown'
        ? event.target.nextElementSibling
        : event.target.previousElementSibling
      )?.focus();
    }
  }
});
if (localStorage.getItem('agentville-motion-off') === 'true') {
  document.body.classList.add('motion-off');
  $('#motion').setAttribute('aria-pressed', 'true');
  $('#motion').textContent = 'Resume motion';
}
refresh();
setInterval(refresh, 2000);
