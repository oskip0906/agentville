export const venues = [
  { id: 'meeting', name: 'Meeting square', x: 0, z: 0, height: 3.56 },
  { id: 'mail', name: 'Mailroom', x: -11, z: 1.55, height: 6.45 },
  { id: 'pod', name: 'Office', x: 11, z: 1.45, height: 5.5 },
]
export const homes = [-1, 1, -2, 2].map((i) => [
  Math.sign(i) * (0.56 + Math.abs(i) * 4.48),
  -7.8 + Math.abs(i) * 0.22,
])
for (const side of [-1, 1]) {
  for (let i = 0; i < 4; i++) homes.push([side * (15.8 + i * 4.63), i % 2 ? -6.9 : -7.52])
  for (let i = 0; i < 4; i++) homes.push([side * (17.4 + i * 4.68), 1.4])
}
for (let i = -6; i <= 6; i++) homes.push([i * 4.65, -16.5])

export function position(agent, index, counts) {
  if (agent.venue === 'meeting') {
    const i = counts.meeting++,
      r = 2.18 + Math.floor(i / 13) * 0.85
    const a = ((((i * 5) % 13) + Math.floor(i / 13) * 0.5) * 2 * Math.PI) / 13
    return [r * Math.sin(a), r * Math.cos(a)]
  }
  if (agent.venue === 'pod') {
    const i = counts.pod++
    return [7.1 - 0.86 * Math.floor(i / 8), -1.8 + (i % 8) * 0.92]
  }
  // Forecourt doors share the square. Keep their residents clear of both wings.
  if (index < 4)
    return [
      [-3.9, 0.34],
      [3.71, -0.48],
      [-4.02, 4.05],
      [6.27, 3.25],
    ][index]
  const [x, z] = homes[index % homes.length]
  return [x - 1 + (index % 2) * 0.55, z + 3.65 + Math.floor(index / homes.length) * 0.84]
}

export function priority(item, selected) {
  if (item.id === selected) return 3
  if (!item.model) return 0
  return ['blocked', 'unknown', 'waiting'].includes(item.status) ? 2 : 1
}

export function placeLabel(x, y, w, h, width, height, taken, { landmark, selected } = {}) {
  if (x < 0 || x > width || y < 0 || y > height) return
  // The wide, dark landmark plates need more room than resident badges.
  const gap = landmark ? 12 : 6
  // Try to keep the anchor beneath the label, even in the compact forecourt.
  const center = Math.round(x - w / 2)
  const shift = Math.min(40, Math.round(w / 2) - 4)
  const beside = Math.min(52, Math.round(w / 2) + 10)
  const step = h + Math.max(8, gap)
  // A dense pod can fill all three normal rows with protected heads.
  // Only the selected resident may search farther above the group.
  const rows = selected && !landmark ? 5 : 3
  for (let row = 0; row < rows; row++) {
    const top = Math.round(y - h - row * step)
    if (top < 8 || top + h > height - 52) continue
    for (const dx of [0, -shift, shift, -beside, beside]) {
      const left = Math.max(8, Math.min(width - w - 8, center + dx))
      const rect = { left, top, right: left + w, bottom: top + h }
      if (rect.right > width - 8) continue
      if (
        taken.some(
          (p) => left < p.right + gap && rect.right + gap > p.left &&
            top < p.bottom + gap && rect.bottom + gap > p.top,
        )
      )
        continue
      taken.push(rect)
      return rect
    }
  }
}
