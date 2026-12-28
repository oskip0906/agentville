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

export function placeLabel(x, y, w, h, width, height, taken) {
  for (const dy of [0, -h - 8, -2 * h - 16]) {
    const left = Math.round(x - w / 2),
      top = Math.round(y - h + dy)
    const rect = { left, top, right: left + w, bottom: top + h }
    if (left < 5 || top < 5 || rect.right > width - 5 || rect.bottom > height - 5) continue
    if (
      taken.some(
        (p) => left < p.right + 7 && rect.right + 7 > p.left && top < p.bottom + 7 && rect.bottom + 7 > p.top,
      )
    )
      continue
    taken.push(rect)
    return rect
  }
}
