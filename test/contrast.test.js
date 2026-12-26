import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = ['app', 'town']
  .map((name) => readFileSync(new URL('../public/' + name + '.css', import.meta.url), 'utf8'))
  .join('\n');
const colors = new Map(
  [...css.matchAll(/(--[\w-]+):\s*(#[\da-f]{6});/gi)].map(([, key, value]) => [key, value]),
);

// Check the actual foreground declarations, including any later overrides
// for the secondary label, against their lightest/darkest relevant surfaces.
function luminance(hex) {
  const channels = hex
    .slice(1)
    .match(/../g)
    .map((pair) => {
      const value = parseInt(pair, 16) / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

function checkText(selector, background) {
  const rules = [...css.matchAll(/([^{}]+)\{([^{}]+)\}/g)].filter(
    ([, selectors, body]) => selector.test(selectors) && /\scolor:/.test(body),
  );
  assert.ok(rules.length, 'Missing label styles for ' + selector);
  for (const [, selectors, body] of rules) {
    const value = body.match(/\scolor:\s*([^;]+);/)[1];
    const foreground = colors.get(value.slice(4, -1)) ?? value;
    assert.match(foreground, /^#[\da-f]{6}$/i);
    const ratio = (luminance(background) + 0.05) / (luminance(foreground) + 0.05);
    assert.ok(ratio >= 4.5, selectors.trim() + ' contrast ' + ratio.toFixed(2));
  }
}

test('secondary labels, keyboard hints and map captions meet normal text contrast', () => {
  checkText(/\.section-caption|\.activity-heading > span|\.roster-count/, '#f3f0e6');
  checkText(/\.search kbd|\.search input::placeholder|\.brand small|\.meta-grid small/, '#fffef8');
  checkText(/\.status-queued|\.status-stopped|\.status-blocked/, '#f2f5ec');
  // The darkest speckles in the map's paper texture sit behind these labels.
  checkText(/\.town-section-label|\.town-house-role/, '#d3cbb4');
});
