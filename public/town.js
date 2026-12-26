// Postmark Square: all labels are inserted as text, never interpreted as markup.
const SVG = 'http://www.w3.org/2000/svg';
const statuses = new Set(['idle', 'running', 'queued', 'blocked', 'unknown', 'stopped', 'waiting']);

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text != null) node.textContent = text;
  return node;
}
function shape(tag, attrs = {}, text) {
  const node = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, String(value));
  if (text != null) node.textContent = text;
  return node;
}
function illustration(className, viewBox) {
  const svg = shape('svg', { viewBox, 'aria-hidden': 'true', focusable: 'false', class: className });
  return svg;
}
function add(parent, ...children) {
  parent.append(...children);
  return parent;
}
function initial(name) {
  return Array.from(String(name || '?').trim())[0]?.toLocaleUpperCase() || '?';
}
function countLabel(n, singular, plural = `${singular}s`) {
  return `${n} ${n === 1 ? singular : plural}`;
}
function makeButton(className, label, selected, callback) {
  const button = el('button', className);
  button.type = 'button';
  button.setAttribute('aria-label', label);
  if (selected) button.setAttribute('aria-current', 'true');
  button.addEventListener('click', callback);
  return button;
}
function residentArt(index, x, y) {
  const character = shape('g', {
    transform: `translate(${x} ${y})`,
    class: `town-pattern-${index % 4}`,
  });
  return add(
    character,
    shape('ellipse', { cx: 0, cy: 14, rx: 12, ry: 3, class: 'town-shadow' }),
    shape('path', { d: 'M-8 12 Q-8 -3 0 -2 Q8 -3 8 12 Z', class: 'town-roof' }),
    shape('circle', { cx: 0, cy: -6, r: 8, class: 'town-paper' }),
    shape('path', { d: 'M-10 -7 Q-9 -16 0 -16 Q8 -16 9 -8 L12 -7 Z', class: 'town-roof' }),
    shape('path', { d: 'M-3 -5 v1 M3 -5 v1 M-4 13 v2 M4 13 v2', class: 'town-ink-line' }),
  );
}
function houseArt(agent, index, unread) {
  const svg = illustration('town-house-art', '0 0 180 132');
  const group = shape('g', { class: `town-pattern-${index % 4}` });
  add(
    group,
    shape('ellipse', { cx: 90, cy: 119, rx: 70, ry: 9, class: 'town-shadow' }),
    shape('path', { d: 'M30 68 L90 23 L150 68 L150 112 Q90 119 30 112 Z', class: 'town-house-wall' }),
    shape('path', {
      d: 'M20 68 L87 17 Q90 15 94 18 L160 68 L150 75 L90 31 L30 75 Z',
      class: 'town-roof',
    }),
    shape('path', {
      d: 'M43 58 L53 50 M62 44 L72 36 M108 37 L118 45 M127 51 L137 59',
      class: 'town-roof-marks',
    }),
    shape('path', { d: 'M116 39 L116 20 L129 20 L129 49', class: 'town-chimney' }),
    shape('rect', { x: 47, y: 75, width: 24, height: 23, rx: 3, class: 'town-window' }),
    shape('path', { d: 'M59 75 V98 M47 86 H71', class: 'town-ink-line' }),
    shape('rect', { x: 109, y: 75, width: 24, height: 23, rx: 3, class: 'town-window' }),
    shape('path', { d: 'M121 75 V98 M109 86 H133', class: 'town-ink-line' }),
    shape('path', { d: 'M79 111 V87 Q90 77 101 87 V111', class: 'town-door' }),
    shape('circle', { cx: 96, cy: 99, r: 1.7, class: 'town-ink-fill' }),
    shape('path', { d: 'M28 112 Q90 120 152 112 M22 117 Q90 126 158 117', class: 'town-porch' }),
    shape('circle', { cx: 90, cy: 59, r: 13, class: 'town-stamp' }),
    shape(
      'text',
      { x: 90, y: 64, 'text-anchor': 'middle', class: 'town-art-initial' },
      initial(agent.name),
    ),
  );
  for (const x of [22, 153]) {
    add(
      group,
      shape('path', { d: `M${x} 115 v-24`, class: 'town-ink-line' }),
      shape('ellipse', { cx: x, cy: 88, rx: 11, ry: 18, class: 'town-tree' }),
      shape('path', { d: `M${x} 104 v-16 l-5 -6`, class: 'town-fine-line' }),
    );
  }
  if (!['running', 'waiting', 'unknown'].includes(agent.status))
    group.append(residentArt(index, 112, 107));
  if (unread)
    add(
      group,
      shape('rect', { x: 24, y: 94, width: 27, height: 18, rx: 3, class: 'town-envelope' }),
      shape('path', { d: 'M24 95 L37 105 L51 95', class: 'town-ink-line' }),
      shape('circle', { cx: 51, cy: 94, r: 6, class: 'town-seal' }),
    );
  svg.append(group);
  return svg;
}
function meetingArt() {
  const svg = illustration('town-place-art', '0 0 240 150');
  add(
    svg,
    shape('circle', { cx: 119, cy: 76, r: 62, class: 'town-postmark' }),
    shape('circle', { cx: 119, cy: 76, r: 55, class: 'town-postmark-inner' }),
    shape('path', {
      d: 'M38 37 Q16 41 8 35 M37 45 Q18 49 8 43 M202 104 Q220 100 233 105 M202 112 Q220 108 233 113',
      class: 'town-ink-line',
    }),
    shape('ellipse', { cx: 119, cy: 80, rx: 51, ry: 33, class: 'town-table' }),
    shape('ellipse', { cx: 119, cy: 77, rx: 47, ry: 29, class: 'town-table-top' }),
    shape('path', { d: 'M99 67 L129 62 L140 84 L110 90 Z', class: 'town-paper' }),
    shape('path', { d: 'M109 70 L127 67 M112 75 L130 72 M115 80 L127 78', class: 'town-fine-line' }),
    ...[
      [119, 20],
      [172, 48],
      [172, 105],
      [119, 132],
      [65, 105],
      [65, 48],
    ].map(([cx, cy]) => shape('circle', { cx, cy, r: 9, class: 'town-chair' })),
  );
  return svg;
}
function officeArt(agents) {
  const svg = illustration('town-place-art', '0 0 240 150');
  add(
    svg,
    shape('path', { d: 'M22 38 L119 10 L218 38 V127 L119 147 L22 127 Z', class: 'town-office-floor' }),
    shape('path', { d: 'M119 15 V142 M27 82 L213 82', class: 'town-office-seam' }),
    shape('path', {
      d: 'M37 53 L99 40 V69 L37 80 Z M140 40 L202 53 V80 L140 69 Z',
      class: 'town-board',
    }),
    shape('path', {
      d: 'M47 57 L88 49 M47 63 L75 58 M151 49 L191 58 M151 55 L180 62',
      class: 'town-fine-line',
    }),
    shape('path', {
      d: 'M42 96 L91 89 L99 106 L50 114 Z M141 89 L190 96 L183 114 L134 106 Z',
      class: 'town-desk',
    }),
    shape('rect', { x: 63, y: 96, width: 13, height: 9, rx: 2, class: 'town-paper' }),
    shape('rect', { x: 155, y: 96, width: 13, height: 9, rx: 2, class: 'town-paper' }),
    shape('circle', { cx: 69, cy: 120, r: 8, class: 'town-chair' }),
    shape('circle', { cx: 167, cy: 120, r: 8, class: 'town-chair' }),
    shape('path', { d: 'M23 38 L119 10 L218 38', class: 'town-office-roof' }),
  );
  agents.forEach((agent, index) => {
    if (['running', 'waiting', 'unknown'].includes(agent.status)) {
      const x = svg.querySelector('g') ? 168 : 70;
      svg.append(residentArt(agent.color ?? index, x, 110));
    }
  });
  return svg;
}
function mailArt() {
  const svg = illustration('town-mail-art', '0 0 80 65');
  add(
    svg,
    shape('path', { d: 'M17 26 H62 V54 H17 Z', class: 'town-envelope' }),
    shape('path', { d: 'M17 27 L39.5 42 L62 27 M17 54 L33 40 M62 54 L46 40', class: 'town-ink-line' }),
    shape('circle', { cx: 40, cy: 40, r: 4, class: 'town-seal' }),
    shape('path', { d: 'M9 15 H29 M5 21 H24 M55 14 L60 8 M62 19 L71 17', class: 'town-fine-line' }),
  );
  return svg;
}

/** Render the town into container. Selection changes are owned by the caller. */
export function renderTown(container, project = {}, selectedId, onSelect = () => {}) {
  if (!container) return;
  const agents = Array.isArray(project.agents) ? project.agents : [];
  const pods = Array.isArray(project.pods) ? project.pods : [];
  const meetings = Array.isArray(project.meetings) ? project.meetings : [];
  const mail = Array.isArray(project.mail) ? project.mail : [];
  const unread = mail.filter((item) => !item.read).length;
  const root = el('section', 'town', '');
  root.setAttribute('aria-label', `${project.name || 'Project'} town`);
  const map = el('div', 'town-map');
  const houses = el('section', 'town-houses');
  add(houses, el('h3', 'town-section-label', 'The neighbourhood'));
  const grid = el('div', 'town-house-grid');
  agents.forEach((agent, index) => {
    const status = statuses.has(agent.status) ? agent.status : 'unknown';
    const button = makeButton(
      'town-house',
      `${agent.name || 'Unnamed agent'}, ${agent.role || 'agent'}, ${status}${agent.task ? `, ${agent.task}` : ''}`,
      selectedId === agent.id,
      () => onSelect(agent.id),
    );
    const count = mail.filter((m) => !m.read && m.to === agent.id).length;
    button.append(houseArt(agent, agent.color ?? index, count));
    if (count)
      button.setAttribute('aria-label', button.getAttribute('aria-label') + ', ' + count + ' unread');
    const caption = el('span', 'town-house-caption');
    add(
      caption,
      el('span', 'town-house-name', agent.name || 'Unnamed agent'),
      el('span', `town-status town-status-${status}`, status),
    );
    button.append(
      caption,
      el(
        'span',
        'town-house-role',
        ['running', 'waiting'].includes(status)
          ? 'At the Office'
          : agent.chief && agent.role && agent.role.toLowerCase() !== 'chief'
            ? `${agent.role} · Chief`
            : agent.role || (agent.chief ? 'Chief' : 'Agent'),
      ),
    );
    grid.append(button);
  });
  if (!agents.length) grid.append(el('p', 'town-empty', 'No residents yet.'));
  houses.append(grid);
  map.append(houses);

  const places = el('div', 'town-places');
  const meeting = makeButton(
    'town-place town-meeting',
    `Town Center, ${countLabel(meetings.length, 'meeting')}`,
    selectedId === 'meeting',
    () => onSelect('meeting'),
  );
  add(
    meeting,
    el('span', 'town-place-kicker', 'Gather & decide'),
    meetingArt(),
    el('span', 'town-place-title', 'Town Center'),
    el(
      'span',
      'town-place-detail',
      meetings.length
        ? `${countLabel(meetings.length, 'meeting')} · ${meetings[0].agenda || 'Agenda available'}`
        : 'The table is ready',
    ),
  );
  const office = makeButton(
    'town-place town-office',
    `Office pods, ${countLabel(Math.min(pods.length, 2), 'active pod')}, ${countLabel(Math.max(0, pods.length - 2), 'queued')}`,
    selectedId === 'pods',
    () => onSelect('pods'),
  );
  add(
    office,
    el('span', 'town-place-kicker', 'Make things together'),
    officeArt(agents),
    el('span', 'town-place-title', 'The Office'),
    el(
      'span',
      'town-place-detail',
      `${countLabel(Math.min(pods.length, 2), 'active pod')} · ${Math.max(0, pods.length - 2)} queued`,
    ),
  );
  places.append(meeting, office);
  map.append(places);
  const post = makeButton(
    'town-post',
    `Mail, ${countLabel(unread, 'unread message')}`,
    selectedId === 'mail',
    () => onSelect('mail'),
  );
  add(
    post,
    mailArt(),
    add(
      el('span', 'town-post-copy'),
      el('span', 'town-post-title', 'Post office'),
      el(
        'span',
        'town-post-detail',
        unread ? `${countLabel(unread, 'unread message')}` : 'All caught up',
      ),
    ),
    el('span', 'town-post-arrow', '↗'),
  );
  map.append(post);
  root.append(map);
  container.replaceChildren(root);
}
