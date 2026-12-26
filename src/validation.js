export class InputError extends Error {}

export function check(condition, message) {
  if (!condition) throw new InputError(message);
}

// Reject common accidental pastes. This cannot recognize every credential.
export function clean(value, max = 4000, optional = false) {
  check(
    typeof value === 'string' && value.length <= max && !/[\0-\x08\x0b\x0c\x0e-\x1f]/.test(value),
    `Expected text up to ${max} characters.`,
  );
  const trimmed = value.trim();
  check(optional || trimmed, 'Enter a value.');
  check(
    !/(?:-----BEGIN [^\n]*PRIVATE KEY|\b(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-)[\w-]{12,}|\bBearer\s+[\w.-]{8,}|\b(?:password|api[_-]?key|access[_-]?token|secret)\s*[:=]\s*\S+)/i.test(
      trimmed,
    ),
    'This looks like a secret. Remove it and use the native provider settings.',
  );
  return trimmed;
}

export function label(value, max = 64) {
  const result = clean(value, max);
  check(!/[\r\n\t]/.test(result), 'Use a single line.');
  return result;
}
