import { Model, random, pick, tau } from './art.js'
import { house } from './architecture.js'
import { homes } from './layout.js'

const iron = 0x283641,
  limestone = 0xd7c8ab,
  wood = 0x643e27,
  bank = 0x998e7e
const edge = (x) => 8.2 + Math.sin(x * 0.12) * 0.55 - 0.008 * x * x
const trees = [0xa5be4a, 0x799740, 0x67924f, 0xb8c648, 0xe9ad4b, 0x8fb539]

function crown(m, x, y, z, r, color, amount) {
  for (let j = 0; j < amount; j++) {
    const a = random() * tau,
      b = random() * tau,
      u = random() * r * 0.82
    const cx = x + u * Math.cos(a),
      cz = z + u * Math.sin(a),
      cy = y + (random() - 0.5) * r
    const w = r * (0.42 + random() * 0.36),
      dx = w * Math.cos(b),
      dz = w * Math.sin(b)
    const lean = w * (random() - 0.5)
    m.face(
      [
        [cx - dx, cy - w, cz - dz],
        [cx + dx, cy - w, cz + dz],
        [cx + dx + lean, cy + w, cz + dz + lean],
        [cx - dx + lean, cy + w, cz - dz + lean],
      ],
      color,
      'leaf',
      1,
      1,
      0.32,
    )
  }
}
function tree(m, x, z, h, far = false) {
  const color = pick(trees)
  m.shadow(x, z, h * 0.52, h * 0.44)
  m.column(x, 0, z, h * 0.042, h * 0.69, 0.055, wood, 7)
  for (let i = 0; i < (far ? 3 : 7); i++) {
    const a = i * 2.4,
      u = h * (0.24 - i * 0.024)
    const dx = u * Math.cos(a),
      dz = u * Math.sin(a),
      y = h * (0.55 + i * 0.066)
    if (!far) m.column(x, h * 0.32, z, h * 0.025, y - h * 0.32, 0.035, wood, 5, dx, dz)
    crown(m, x + dx, y, z + dz, h * (far ? 0.43 : 0.256), color, far ? 7 : 17)
  }
}
function garden(m, x, z, w, d) {
  m.box(x, 0, z, w, 0.24, d, bank, 'stone')
  m.box(x, 0.24, z, w - 0.2, 0.07, d - 0.2, 0x564529)
  for (let i = 0; i < w * 3; i++) {
    const u = x + (random() - 0.5) * (w - 0.42),
      v = z + (random() - 0.5) * (d - 0.35)
    crown(m, u, 0.56, v, 0.39, pick(trees), 5)
    for (let k = 0; k < 4; k++)
      m.box(
        u + random() * 0.5 - 0.25,
        0.72 + random() * 0.16,
        v,
        0.093,
        0.096,
        0.1,
        pick([0xffffe2, 0xe56e5a, 0xffb534, 0x9d7bc5]),
      )
  }
}
function lamp(m, x, z, y = 0) {
  m.shadow(x, z, 0.56, 0.56, y + 0.041)
  m.column(x, y, z, 0.14, 0.48, 0.095, iron)
  m.column(x, y + 0.48, z, 0.065, 1.93, 0.043, iron)
  m.column(x, y + 2.41, z, 0.13, 0.43, 0.19, 0xffce7d, 6, 0, 0, 'lit')
  m.column(x, y + 2.84, z, 0.26, 0.24, 0.02, iron, 6)
  for (const i of [-1, 1]) m.box(x + i * 0.13, y + 2.4, z, 0.028, 0.45, 0.032, iron)
}
function bench(m, x, z) {
  m.shadow(x, z, 1.55, 0.75)
  for (const s of [-1, 1]) m.box(x + 0.89 * s, 0, z, 0.088, 0.52, 0.54, iron)
  for (let i = 0; i < 3; i++) {
    m.box(x, 0.52, z + i * 0.2 - 0.2, 2.4, 0.067, 0.18, wood)
    m.box(x, 0.66 + i * 0.16, z - 0.26, 2.4, 0.133, 0.064, wood)
  }
}
function fountain(m) {
  m.shadow(0, 0, 2.65, 2.65)
  m.column(0, 0.03, 0, 1.57, 0.15, 1.51, bank, 32)
  m.column(0, 0.18, 0, 1.29, 0.38, 1.42, limestone, 32)
  m.column(0, 0.56, 0, 1.25, 0.015, 1.25, 0x439394, 32, 0, 0, 'glass')
  m.column(0, 0.59, 0, 0.4, 0.97, 0.19, bank, 16)
  m.column(0, 1.56, 0, 0.25, 0.34, 0.81, limestone, 24)
  m.column(0, 1.9, 0, 0.75, 0.016, 0.75, 0x6ba5a4, 24)
  m.column(0, 1.91, 0, 0.16, 0.52, 0.079, iron)
  for (let i = 0; i < 10; i++) {
    const a = (i * tau) / 10
    m.column(
      0.96 * Math.cos(a),
      0.57,
      0.96 * Math.sin(a),
      0.024,
      1.33,
      0.017,
      0x92cdd5,
      4,
      -0.19 * Math.cos(a),
      -0.19 * Math.sin(a),
      'lit',
    )
  }
}
function bridge(m) {
  const z = 11.43,
    x = -5
  const deck = (t) => 0.074 + 1.09 * Math.cos((t * Math.PI) / 2)
  const arch = (t) => -1.57 + 2.28 * Math.sqrt(1 - t * t)
  for (let i = 0; i < 24; i++) {
    const a = i / 12 - 1,
      b = (i + 1) / 12 - 1
    const p = (s, t, y) => [x + s, y, z + 4.65 * t]
    m.face(
      [p(-1.6, b, deck(b)), p(1.6, b, deck(b)), p(1.6, a, deck(a)), p(-1.6, a, deck(a))],
      limestone,
      'stone',
      0.75,
      0.09,
    )
    for (const s of [-1, 1]) {
      const v = (t, y) => p(s * 1.58, t, y)
      m.face(
        [v(a, arch(a)), v(b, arch(b)), v(b, deck(b) + 0.51), v(a, deck(a) + 0.51)],
        i % 2 ? bank : 0xa39886,
        'stone',
        0.12,
        0.34,
        0.35,
      )
      m.box(
        x + s * 1.47,
        deck((a + b) / 2) - 0.07,
        z + (4.65 * (a + b)) / 2,
        0.29,
        0.59,
        0.392,
        bank,
        'stone',
      )
      m.box(x + s * 1.47, deck((a + b) / 2) + 0.49, z + (4.65 * (a + b)) / 2, 0.38, 0.13, 0.405, limestone)
    }
  }
  for (const s of [-1, 1]) for (const end of [-1, 1]) lamp(m, x + s * 1.48, z + end * 4.48, 0.62)
}

function waterfront(m) {
  for (let i = -70; i < 70; i++) {
    const a = edge(i),
      b = edge(i + 1)
    for (const sign of [-1, 1]) {
      const u = a + (sign === 1 ? 7.4 : 0),
        v = b + (sign === 1 ? 7.4 : 0)
      const limit = sign === 1 ? 88 : -88
      m.face(
        [
          [i, 0, u],
          [i + 1, 0, v],
          [i + 1, 0, limit],
          [i, 0, limit],
        ],
        sign === 1 ? 0x81924b : 0xe1d2b9,
        sign === 1 ? 'lawn' : 'stone',
        0.21,
        Math.abs(limit - u) / 4.8,
      )
      m.face(
        [
          [i, -1.55, u],
          [i + 1, -1.55, v],
          [i + 1, 0, v],
          [i, 0, u],
        ],
        bank,
        'stone',
        0.26,
        0.37,
        0.12,
      )
      if (i < -7 || i >= -3) m.box(i + 0.5, 0, (u + v) / 2, 0.994, 0.14, 0.48, limestone)
    }
    if (i % 2 === 0 && (i < -7 || i >= -2)) {
      m.column(i, -1.48, a + 0.17, 0.125, 1.94, 0.11, wood)
      m.column(i, 0.46, a + 0.17, 0.133, 0.051, 0.133, iron)
    }
  }
  bridge(m)
  for (const x of [-16, 5.5, 18]) {
    const z = edge(x)
    for (let k = 0; k < 11; k++) m.box(x - 1.6 + k * 0.32, -0.45, z + 1.02, 0.307, 0.13, 2.5, wood)
    for (const s of [-1, 1]) m.column(x + s * 1.52, -1.4, z + 2.17, 0.104, 1.43, 0.1, wood)
    m.frame(x, z + 3.2, 0.07)
    for (const s of [-1, 1]) {
      m.face(
        [
          [-1.36, -1.17, s * 0.38],
          [1.36, -1.17, s * 0.38],
          [1.94, -0.62, s * 0.6],
          [-1.94, -0.62, s * 0.6],
        ],
        s === 1 ? 0x365559 : wood,
      )
      for (const e of [-1, 1])
        m.face(
          [
            [e * 1.36, -1.17, s * 0.38],
            [e * 1.87, -1.12, 0],
            [e * 2.65, -0.61, 0],
            [e * 1.94, -0.62, s * 0.6],
          ],
          0xc5a57a,
        )
      m.box(0, -0.63, s * 0.59, 3.91, 0.072, 0.072, limestone)
    }
    m.box(0, -1.18, 0, 3.4, 0.11, 0.92, wood)
    for (const t of [-1, 0, 1]) m.box(t, -0.79, 0, 0.3, 0.09, 1.03, 0xa97549)
    m.frame(0, 0)
  }
}

export function village(scene, mats) {
  const m = new Model()
  waterfront(m)
  m.box(0, 0.001, -0.14, 16.2, 0.023, 9.5, 0xf0dfc3, 'stone')
  for (let j = 0; j < 3; j++) {
    const r = 2.65 + j * 0.37
    for (let i = 0; i < 64; i++) {
      const p = (i, r) => [r * Math.cos((tau * i) / 64), 0.03, r * Math.sin((tau * i) / 64)]
      m.face(
        [p(i, r), p(i + 1, r), p(i + 1, r + 0.365), p(i, r + 0.365)],
        j % 2 ? 0xe9d2aa : bank,
        'stone',
        0.08,
        0.09,
      )
    }
  }
  fountain(m)
  for (const s of [-1, 1]) {
    garden(m, s * 6.89, 6.28, 3.56, 1.35)
    bench(m, s * 4.76, -2.9)
    if (s > 0) bench(m, s * 2.72, 6.8)
    for (const x of [11.8, 16.5, 20.4]) {
      garden(m, x * s, 5.38, 2.89, 1.54)
      tree(m, x * s, 5.44, 4.65 + random() * 2.37)
    }
    for (const [x, z] of [
      [7.45, 4.55],
      [3.95, -2.96],
      [13.8, -2],
      [2, 7.52],
      [16, 4.3],
    ])
      lamp(m, x * s, z)
    for (const [x, z] of [
      [7.97, -3.61],
      [13.96, -2.08],
      [15.71, 2],
      [3.02, -5],
      [12.3, -9.1],
    ]) {
      tree(m, x * s, z, 3.35 + random() * 2.13)
    }
  }
  house(m, 0, -8.04, 0, 5.53, 5.9, 5.58, 'clock')
  house(m, -11, 1.55, Math.PI / 2, 4.93, 5.3, 4.61, 'mail')
  house(m, 11, 1.45, -Math.PI / 2, 5.1, 5.34, 3.81, 'pod')
  for (const [x, z] of homes) house(m, x, z, 0, 4.21, 4.66, 4.4 + random() * 1.22)
  for (const z of [-26, -35, 27, 36]) {
    for (let i = -9; i <= 9; i++) {
      house(m, i * 5.76, z + random() * 2, z > 0 ? Math.PI : 0, 4 + random(), 5, 3 + random() * 5, 'far')
    }
  }
  m.frame(0, 0)
  m.build(scene, mats)
  for (let i = 0; i < 255; i++) {
    const x = random() * 93 - 46
    const z = pick([-43, -30, -21, -12, 19, 30, 41]) + random() * 3 - 1.5
    if (z > 15 && Math.abs(x) < 17) continue
    tree(m, x, z, 3.6 + random() * 6, true)
  }
  for (let i = 0; i < 65; i++) {
    const a = (tau * i) / 65,
      r = 54 + random() * 16
    m.column(r * Math.sin(a), -4, r * Math.cos(a), 15, 10 + random() * 8, 4, 0x657953, 11)
  }
  m.build(scene, mats)
}
