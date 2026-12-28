import { random, pick, tau } from './art.js'

const sill = 0xf7e7c7,
  timber = 0x49372d,
  slate = 0x48545b,
  copper = 0x44786c
const walls = [0xd58b63, 0xf5dfb8, 0xc87049, 0xede1c8, 0xd4a16c, 0xa44832, 0xede5d5]
const roofs = [0x994025, 0xc25934, 0xaa4b2b, slate, 0x4a4140]

function windowBay(m, x, y, z, w, h, trim, shutters) {
  const warm = random() < 0.32
  m.box(x, y - 0.07, z, w + 0.19, h + 0.17, 0.1, timber)
  m.box(x, y, z + 0.04, w + 0.08, h + 0.08, 0.09, trim)
  m.box(
    x,
    y + 0.05,
    z + 0.09,
    w - 0.07,
    h - 0.07,
    0.03,
    warm ? pick([0xffcb78, 0xffde97]) : pick([0x344952, 0x4b5b5d, 0x233037]),
    warm ? 'lit' : 'glass',
  )
  m.box(x, y, z + 0.12, 0.041, h, 0.044, trim)
  for (const k of [0.36, 0.7]) m.box(x, y + h * k, z + 0.12, w, 0.035, 0.043, trim)
  m.box(x, y - 0.11, z + 0.085, w + 0.27, 0.11, 0.29, sill)
  if (shutters)
    for (const s of [-1, 1]) {
      const u = x + s * (w * 0.7 + 0.08)
      m.box(u, y - 0.02, z, w * 0.35, h + 0.1, 0.105, shutters)
      for (const t of [0.14, 0.82]) m.box(u, y + h * t, z + 0.055, w * 0.35, 0.052, 0.05, timber)
    }
}

function clock(m, y, z) {
  for (const [r, d, col] of [
    [0.83, 0, timber],
    [0.75, 0.04, 0xeab569],
    [0.69, 0.06, 0x263c41],
  ]) {
    for (let i = 0; i < 32; i++) {
      const pt = (t) => [Math.sin((t * tau) / 32) * r, y + Math.cos((t * tau) / 32) * r, z + d]
      m.face([[0, y, z + d], pt(i + 1), pt(i)], col)
    }
  }
  for (let i = 0; i < 12; i++)
    m.box(
      0.57 * Math.sin((i * tau) / 12),
      y - 0.05 + 0.57 * Math.cos((i * tau) / 12),
      z + 0.08,
      0.05,
      0.09,
      0.04,
      sill,
    )
  m.column(0, y, z + 0.1, 0.034, 0.46, 0.03, sill, 5, 0.24)
  m.column(0, y, z + 0.11, 0.04, 0.23, 0.035, sill, 5, -0.32)
}

export function house(m, x, z, angle, w, d, h, variant = 'home') {
  m.frame(x, z, angle)
  const hall = variant === 'clock',
    mail = variant === 'mail',
    office = variant === 'pod',
    far = variant === 'far'
  const brick = mail || office || random() < 0.44
  const wall = mail ? 0xb54c35 : office ? 0xbd6a4a : hall ? 0xffe3aa : pick(walls)
  const roof = mail || hall ? slate : office ? copper : pick(roofs)
  const shutter = pick([copper, 0x384f53, 0x723526, 0x576545])
  const trim = random() < 0.8 ? sill : timber
  const a = w / 2,
    b = d / 2,
    rise = office ? 1.25 : w * (0.42 + random() * 0.25)
  m.shadow(0, 0, w * 0.87, d * 0.91)
  m.box(0, 0, 0, w, h, d, wall, brick ? 'brick' : 'plaster', 0.59)
  m.box(0, 0, 0, w + 0.14, 0.46, d + 0.14, 0xa49481, 'stone', 0.38)
  for (const side of [-1, 1]) {
    const l = side * (a + 0.28),
      ridge = h + rise
    m.face(
      [
        [-a, h, side * b],
        [a, h, side * b],
        [0, ridge, side * b],
      ],
      wall,
      brick ? 'brick' : 'plaster',
      w / 3.4,
      rise / 3.4,
    )
    m.face(
      [
        [l, h - 0.21, b + 0.25],
        [l, h - 0.21, -b - 0.25],
        [0, ridge + 0.08, -b - 0.25],
        [0, ridge + 0.08, b + 0.25],
      ],
      roof,
      'tile',
      d / 4,
      rise / 3,
    )
    m.box(l, h - 0.31, 0, 0.12, 0.16, d + 0.55, timber)
    for (const end of [-1, 1]) {
      const f = end * (b + 0.26)
      m.face(
        [
          [l, h - 0.32, f],
          [0, ridge - 0.08, f],
          [0, ridge + 0.09, f],
          [l, h - 0.16, f],
        ],
        sill,
      )
    }
    if (office) {
      for (let j = -2; j <= 2; j++) {
        const p = (t, k) => [t * l, ridge + 0.11 - (rise + 0.29) * t, j * 1.18 + k]
        m.face([p(0.82, -0.54), p(0.82, 0.54), p(0.18, 0.54), p(0.18, -0.54)], 0x72949a, 'glass')
      }
    }
  }
  m.box(0, h + rise, 0, 0.19, 0.14, d + 0.62, roof)
  m.box(0, h - 0.23, 0, w + 0.16, 0.18, d + 0.16, trim)
  if (far) return
  const cx = a * 0.53,
    cz = -b * 0.48
  m.box(cx, h + 0.15, cz, 0.61, rise + 0.3, 0.66, 0xb05d44, 'brick')
  m.box(cx, h + rise + 0.41, cz, 0.73, 0.14, 0.78, sill)
  for (const s of [-1, 1]) m.column(cx + s * 0.16, h + rise + 0.55, cz, 0.115, 0.27, 0.137, timber, 8)
  if (hall) {
    clock(m, h + 0.92, b + 0.08)
    m.box(0, h + rise - 0.89, 0, 1.47, 2.1, 1.47, sill)
    for (const side of [-1, 1]) {
      m.box(0, h + rise + 0.14, side * 0.74, 0.8, 0.86, 0.04, timber)
      m.box(side * 0.74, h + rise + 0.14, 0, 0.04, 0.86, 0.8, timber)
    }
    m.box(0, h + rise + 1.1, 0, 1.81, 0.18, 1.81, timber)
    m.column(0, h + rise + 1.28, 0, 1.28, 0.8, 0.57, copper, 8)
    m.column(0, h + rise + 2.08, 0, 0.59, 1.26, 0.07, copper, 8)
    m.column(0, h + rise + 3.34, 0, 0.074, 0.65, 0.04, 0xfcc56b)
  } else if (rise > 1.75) windowBay(m, 0, h + 0.15, b, 0.57, 0.81, trim, false)
  const floors = h >= 4.3 ? 2 : 1
  for (let i = 0; i < floors; i++) {
    const y = (i * h) / floors + 0.76
    if (i) m.box(0, y - 0.84, 0, w + 0.1, 0.11, d + 0.1, trim)
    const bays = w > 4.6 ? 3 : 2
    for (let j = 0; j < bays; j++) {
      const u = ((j - (bays - 1) / 2) * w) / bays
      if (!i && j === (bays === 3 ? 1 : 0)) {
        m.box(u, 0.04, b, 1.29, 2.11, 0.27, sill)
        m.box(u, 0.07, b + 0.12, 1.05, 1.97, 0.12, timber)
        m.box(u, 0.08, b + 0.19, 0.9, 1.85, 0.07, shutter)
        m.box(u, 1.16, b + 0.24, 0.63, 0.57, 0.03, 0xf5be76, 'lit')
        m.box(u, 0.23, b + 0.25, 0.65, 0.68, 0.03, timber)
        m.box(u, 0.02, b + 0.33, 1.57, 0.15, 0.65, 0xb9aca0)
        if (mail || office) {
          for (let k = -5; k <= 5; k++) {
            const l = u + k * 0.28
            const col = k % 2 ? sill : mail ? 0xae3925 : copper
            m.face(
              [
                [l, 2.08, b + 0.95],
                [l + 0.28, 2.08, b + 0.95],
                [l + 0.28, 2.55, b],
                [l, 2.55, b],
              ],
              col,
            )
            m.box(l + 0.14, 1.92, b + 0.95, 0.28, 0.16, 0.045, col)
          }
        }
      } else {
        windowBay(m, u, y, b, 0.82, 1.21, trim, bays === 2 && shutter)
        if (!i) {
          m.box(u, y - 0.29, b + 0.16, 0.98, 0.22, 0.32, 0x87402b)
          for (let k = 0; k < 12; k++)
            m.box(
              u + random() * 0.91 - 0.45,
              y - 0.14,
              b + 0.24,
              0.12,
              0.11 + random() * 0.18,
              0.13,
              pick([0xee7155, 0xe8bb40, 0x406627]),
            )
        }
      }
    }
    for (const side of [-1, 1]) {
      for (let j = -1; j <= 1; j++) {
        const t = j * d * 0.3
        m.box(side * a, y, t, 0.12, 1.29, 0.94, trim)
        m.box(side * (a + 0.055), y + 0.07, t, 0.06, 1.13, 0.79, 0x35494b, 'glass')
        m.box(side * (a + 0.1), y + 0.06, t, 0.04, 1.18, 0.045, trim)
        m.box(side * (a + 0.1), y + 0.7, t, 0.04, 0.04, 0.85, trim)
      }
      m.column(side * (a - 0.13), 0, b + 0.07, 0.055, h - 0.16, 0.065, slate, 6)
    }
  }
  if (mail) {
    m.column(-1.53, 0, b + 1, 0.31, 1.32, 0.31, 0xb1281c)
    m.column(-1.53, 1.32, b + 1, 0.36, 0.16, 0.26, 0xd64a32)
    m.box(-1.53, 0.98, b + 1.31, 0.38, 0.11, 0.05, timber)
  }
}
