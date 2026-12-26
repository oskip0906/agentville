import test from 'node:test';
import assert from 'node:assert/strict';
import { Drafts } from '../public/drafts.js';

function field(name, value = '') {
  return { name, value, type: 'text' };
}

function mount(drafts, type, elements, panel = 'ada', project = 'garden', id) {
  const form = { dataset: { form: type, id }, elements };
  drafts.mount(form, project, panel);
  return form;
}

test('running work and sending mail clear only their own form, preserving unsaved role fields', () => {
  const drafts = new Drafts();
  const role = mount(drafts, 'saveAgent', [field('instructions', 'Saved role'), field('memory')]);
  role.elements[0].value = 'Unsent role';
  drafts.edit(role);
  for (const type of ['dispatch', 'agentMail']) {
    const form = mount(drafts, type, [field('text')]);
    form.elements[0].value = 'Submit this';
    drafts.edit(form);
    const complete = drafts.submission(form);
    complete();
    assert.equal(mount(drafts, type, [field('text')]).elements[0].value, '');
    const restored = mount(drafts, 'saveAgent', [
      field('memory', 'Updated note'),
      field('instructions', 'Saved role'),
    ]);
    assert.deepEqual(
      restored.elements.map((f) => f.value),
      ['Updated note', 'Unsent role'],
    );
  }
  assert.equal(mount(drafts, 'saveAgent', [field('instructions')], 'kit').elements[0].value, '');
  assert.equal(
    mount(drafts, 'saveAgent', [field('instructions')], 'ada', 'station').elements[0].value,
    '',
  );
  drafts.submission(role)();
  assert.equal(drafts.has('garden', 'ada', 'saveAgent'), false);
});

test('binding a project leaves the project memory draft in its own town', () => {
  const drafts = new Drafts();
  const memory = mount(drafts, 'saveMemory', [field('memory', 'Saved')], 'settings');
  memory.elements[0].value = 'Check keyboard access';
  drafts.edit(memory);
  const bind = mount(drafts, 'bind', [field('t3Project')], 'settings');
  bind.elements[0].value = 'native';
  drafts.edit(bind);
  drafts.submission(bind)();
  assert.equal(drafts.has('garden', 'settings', 'bind'), false);
  assert.equal(
    mount(drafts, 'saveMemory', [field('memory')], 'settings', 'station').elements[0].value,
    '',
  );
  assert.equal(
    mount(drafts, 'saveMemory', [field('memory')], 'settings').elements[0].value,
    'Check keyboard access',
  );
});

test('failed requests and older acknowledgements preserve newer edits', () => {
  const drafts = new Drafts();
  const form = mount(drafts, 'dispatch', [field('text')]);
  form.elements[0].value = 'First';
  drafts.edit(form);
  const complete = drafts.submission(form);
  assert.equal(mount(drafts, 'dispatch', [field('text')]).elements[0].value, 'First');
  form.elements[0].value = 'Follow-up';
  drafts.edit(form);
  complete();
  assert.equal(mount(drafts, 'dispatch', [field('text')]).elements[0].value, 'Follow-up');
  form.elements[0].value = '';
  drafts.edit(form);
  assert.equal(drafts.has('garden', 'ada', 'dispatch'), false);
});

test('reordering meetings or residents never moves edits to another item', () => {
  const drafts = new Drafts();
  const decision = (id) => mount(drafts, 'decide', [field('decision')], 'meeting', 'garden', id);
  const first = decision('first');
  first.elements[0].value = 'Keep';
  drafts.edit(first);
  assert.equal(decision('second').elements[0].value, '');
  assert.equal(decision('first').elements[0].value, 'Keep');
  const member = (value) => ({ name: 'members', value, type: 'checkbox', checked: false });
  const meeting = mount(drafts, 'meeting', [member('ada'), member('kit')], 'meeting');
  meeting.elements[0].checked = true;
  drafts.edit(meeting);
  const reordered = mount(drafts, 'meeting', [member('kit'), member('ada')], 'meeting');
  assert.deepEqual(
    reordered.elements.map((f) => f.checked),
    [false, true],
  );
});
