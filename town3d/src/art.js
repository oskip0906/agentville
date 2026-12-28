import * as T from 'three'

export const tau = 2 * Math.PI
let seed = 715
export const random = () => (seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) / 4294967296
export const pick = (a) => a[Math.floor(random() * a.length)]

function texture(draw, size = 512) {
  const canvas = document.createElement('canvas')
  canvas.width = canvas.height = size
  const c = canvas.getContext('2d')
  draw(c, size)
  const map = new T.CanvasTexture(canvas)
  map.wrapS = map.wrapT = T.RepeatWrapping
  map.colorSpace = T.SRGBColorSpace
  map.anisotropy = 2
  return map
}

function masonry(kind) {
  return texture((c, n) => {
    c.fillStyle = kind === 'brick' ? '#f1dfc9' : '#827972'
    c.fillRect(0, 0, n, n)
    const rows = kind === 'tile' ? 20 : 24
    const h = n / rows
    for (let j = 0; j < rows; j++) {
      const width = n / (kind === 'tile' ? 18 : kind === 'brick' ? 11 : 11 + Math.floor(random() * 6))
      for (let x = -width + ((j % 2) * width) / 2; x < n; x += width) {
        const y = j * h
        const light = 65 + random() * 32
        const g = c.createLinearGradient(x, y, x + (kind === 'tile' ? width : 2), y + h)
        g.addColorStop(0, 'hsl(36 18% ' + (light + 9) + '%)')
        g.addColorStop(0.22, 'hsl(36 12% ' + light + '%)')
        g.addColorStop(1, 'hsl(36 10% ' + (light - (kind === 'tile' ? 26 : 7)) + '%)')
        c.fillStyle = g
        c.beginPath()
        c.roundRect(x + 1, y + 1, width - 1.6, h - 1.5, kind === 'stone' ? 5 : 1)
        c.fill()
      }
    }
    grain(c, n)
  })
}
function grain(c, n) {
  const img = c.getImageData(0, 0, n, n)
  for (let i = 0; i < img.data.length; i += 4) {
    const k = (random() - 0.5) * 48
    for (let j = 0; j < 3; j++) img.data[i + j] += k
  }
  c.putImageData(img, 0, 0)
}
function spray(c, n) {
  // Layers of branchlets with light filtering through the tips.
  for (let j = 0; j < 30; j++) {
    const a = random() * tau,
      r = random() * n * 0.37
    const x = n / 2 + r * Math.cos(a),
      y = n / 2 + r * Math.sin(a)
    c.strokeStyle = '#826b47'
    c.lineWidth = 1.5
    c.beginPath()
    c.moveTo(n / 2, n / 2)
    c.lineTo(x, y)
    c.stroke()
    for (let i = 0; i < 60; i++) {
      const b = random() * tau,
        d = random() * n * 0.128
      c.fillStyle = 'hsl(65 26% ' + (55 + random() * 42 + d * 0.28) + '%)'
      c.beginPath()
      c.ellipse(x + d * Math.cos(b), y + d * Math.sin(b), 3 + random() * 4, 2.5, b, 0, tau)
      c.fill()
    }
  }
}
export function materials() {
  const result = {}
  for (const key of ['tile', 'brick', 'stone', 'plaster', 'lawn']) {
    const map =
      key === 'plaster' || key === 'lawn'
        ? texture((c, n) => {
            c.fillStyle = '#e9e7de'
            c.fillRect(0, 0, n, n)
            for (let i = 0; i < 14000; i++) {
              c.fillStyle = i % 2 ? '#806a4110' : '#51443510'
              const w = key === 'lawn' ? random() * 13 : random() * 6
              c.fillRect(random() * n, random() * n, w, w)
            }
            grain(c, n)
          })
        : masonry(key)
    result[key] = new T.MeshStandardMaterial({
      vertexColors: true,
      map,
      bumpMap: map,
      bumpScale: key === 'plaster' ? 0.025 : 0.09,
      roughness: 0.87,
      side: T.DoubleSide,
    })
  }
  result.detail = new T.MeshStandardMaterial({ vertexColors: true, roughness: 0.78, side: T.DoubleSide })
  result.glass = new T.MeshStandardMaterial({
    vertexColors: true,
    metalness: 0.2,
    roughness: 0.18,
    side: T.DoubleSide,
  })
  result.lit = new T.MeshBasicMaterial({ vertexColors: true, side: T.DoubleSide })
  result.leaf = new T.MeshLambertMaterial({
    map: texture(spray, 256),
    alphaTest: 0.29,
    side: T.DoubleSide,
    vertexColors: true,
  })
  result.shade = new T.MeshBasicMaterial({
    map: texture((c) => {
      const g = c.createRadialGradient(64, 64, 0, 64, 64, 64)
      g.addColorStop(0, '#180f08cc')
      g.addColorStop(0.58, '#24171062')
      g.addColorStop(1, '#24171000')
      c.fillStyle = g
      c.fillRect(0, 0, 128, 128)
    }, 128),
    transparent: true,
    depthWrite: false,
    side: T.DoubleSide,
  })
  return result
}

// Bake static details into one indexed geometry per surface. Coordinates in
// each frame are local, with +Z facing the street and Y measured from grade.
export class Model {
  constructor() {
    this.batches = new Map()
    this.frame(0, 0)
  }
  frame(x, z, a = 0) {
    const s = Math.sin(a),
      c = Math.cos(a)
    this.point = ([u, v, w]) => [x + u * c + w * s, v, z + w * c - u * s]
  }
  face(points, color, kind = 'detail', w = 1, h = 1, shade = 1) {
    if (!this.batches.has(kind)) this.batches.set(kind, { position: [], uv: [], color: [], index: [] })
    const b = this.batches.get(kind),
      base = b.position.length / 3
    const { r, g, b: blue } = new T.Color(color)
    for (let i = 0; i < points.length; i++) {
      const k = i < 2 ? shade : 1
      b.position.push(...this.point(points[i]))
      b.color.push(k * r, k * g, k * blue)
      b.uv.push(i === 1 || i === 2 ? w : 0, i >= 2 ? h : 0)
    }
    b.index.push(base, base + 1, base + 2)
    if (points.length === 4) b.index.push(base, base + 2, base + 3)
  }
  box(x, y, z, w, h, d, color, kind = 'detail', ao = 1) {
    const l = x - w / 2,
      r = x + w / 2,
      f = z + d / 2,
      b = z - d / 2,
      t = y + h
    const scale = kind === 'brick' ? 3.4 : 5
    this.face(
      [
        [l, y, f],
        [r, y, f],
        [r, t, f],
        [l, t, f],
      ],
      color,
      kind,
      w / scale,
      h / scale,
      ao,
    )
    this.face(
      [
        [r, y, b],
        [l, y, b],
        [l, t, b],
        [r, t, b],
      ],
      color,
      kind,
      w / scale,
      h / scale,
      ao,
    )
    this.face(
      [
        [r, y, f],
        [r, y, b],
        [r, t, b],
        [r, t, f],
      ],
      color,
      kind,
      d / scale,
      h / scale,
      ao,
    )
    this.face(
      [
        [l, y, b],
        [l, y, f],
        [l, t, f],
        [l, t, b],
      ],
      color,
      kind,
      d / scale,
      h / scale,
      ao,
    )
    this.face(
      [
        [l, t, f],
        [r, t, f],
        [r, t, b],
        [l, t, b],
      ],
      color,
      kind,
      w / scale,
      d / scale,
    )
    if (y > 0.08)
      this.face(
        [
          [l, y, b],
          [r, y, b],
          [r, y, f],
          [l, y, f],
        ],
        color,
        kind,
        w / scale,
        d / scale,
      )
  }
  column(x, y, z, r, h, top, color, n = 10, dx = 0, dz = 0, kind = 'detail') {
    const p = (i, t) => [
      x + t * dx + (t ? top : r) * Math.cos((i * tau) / n),
      y + h * t,
      z + t * dz + (t ? top : r) * Math.sin((i * tau) / n),
    ]
    for (let i = 0; i < n; i++) {
      this.face([p(i + 1, 0), p(i, 0), p(i, 1), p(i + 1, 1)], color, kind, 1, 1, 0.72)
      if (top) this.face([[x + dx, y + h, z + dz], p(i + 1, 1), p(i, 1)], color, kind)
    }
  }
  shadow(x, z, w, d, y = 0.038) {
    this.face(
      [
        [x - w, y, z + d],
        [x + w, y, z + d],
        [x + w, y, z - d],
        [x - w, y, z - d],
      ],
      0xffffff,
      'shade',
    )
  }
  build(parent, mats) {
    for (const [type, b] of this.batches) {
      const g = new T.BufferGeometry()
      for (const attr of ['position', 'color', 'uv'])
        g.setAttribute(attr, new T.Float32BufferAttribute(b[attr], attr === 'uv' ? 2 : 3))
      g.setIndex(b.index)
      g.computeVertexNormals()
      const mesh = new T.Mesh(g, mats[type])
      mesh.castShadow = type !== 'shade' && type !== 'lit'
      mesh.receiveShadow = type !== 'shade'
      parent.add(mesh)
    }
    this.batches.clear()
  }
}
