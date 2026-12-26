// Keep unsaved fields in this tab only. Forms can move or disappear when
// discovery updates the inspector or a new meeting changes the list order.
function key(project, panel, type, id = '') {
  return JSON.stringify([project, panel, type, id]);
}

function values(form) {
  const result = new Map();
  for (const field of form.elements) {
    if (!field.name) continue;
    if (field.type === 'checkbox') result.set(field.name + ':' + field.value, field.checked);
    else result.set(field.name, field.value);
  }
  return result;
}

export class Drafts {
  #edits = new Map();
  #forms = new WeakMap();

  mount(form, project, panel) {
    const id = key(project, panel, form.dataset.form, form.dataset.id);
    this.#forms.set(form, { id, initial: values(form) });
    const edits = this.#edits.get(id);
    if (!edits) return;
    for (const field of form.elements) {
      const checkbox = field.type === 'checkbox';
      const name = checkbox ? field.name + ':' + field.value : field.name;
      if (!edits.has(name)) continue;
      if (checkbox) field.checked = edits.get(name);
      else field.value = edits.get(name);
    }
  }

  edit(form) {
    const { id, initial } = this.#forms.get(form);
    const changes = values(form);
    for (const [name, value] of changes) {
      if (initial.get(name) === value) changes.delete(name);
    }
    if (changes.size) this.#edits.set(id, changes);
    else this.#edits.delete(id);
  }

  has(project, panel, type, item) {
    return this.#edits.has(key(project, panel, type, item));
  }

  // Resolve the original form even if the user navigates away. Never erase a
  // later revision that was typed while the submitted request was in flight.
  submission(form) {
    const { id } = this.#forms.get(form);
    const submitted = this.#edits.get(id);
    return () => {
      if (this.#edits.get(id) === submitted) this.#edits.delete(id);
    };
  }
}
