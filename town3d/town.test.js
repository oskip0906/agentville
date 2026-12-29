import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import * as T from 'three'
import { village } from './src/village.js'
import { residents } from './src/residents.js'
import { placeLabel, position, priority } from './src/layout.js'
import { palette } from './src/appearance.js'
import { bindPin, navigation } from './src/controls.js'

test('a moving pin keeps a stationary press without activating twice or after cancellation', () => {
  let clicks = 0
  const button = { isConnected: true, setPointerCapture(id) { this.captured = id } }
  bindPin(button, () => clicks++)
  const down = { pointerId: 7, button: 0, isPrimary: true, clientX: 80, clientY: 90, offsetY: 12 }
  const release = () => {
    button.onpointerup({ ...down, offsetY: -100 })
    button.onclick({ detail: 1 })
  }
  button.onpointerdown(down)
  assert.equal(button.captured, 7)
  release()
  assert.equal(clicks, 1)

  for (const cancel of ['onpointercancel', 'onlostpointercapture']) {
    button.onpointerdown(down)
    button[cancel](down)
    release()
  }
  button.onpointerdown(down)
  button.onpointermove({ ...down, clientX: 120 })
  release()
  button.onpointerdown(down)
  button.isConnected = false
  release()
  assert.equal(clicks, 1)
  button.isConnected = true
  button.onclick({ detail: 0 })
  assert.equal(clicks, 2)
})

test('single offline classic script, explicit host insertion point and bundled license', () => {
  const html = readFileSync(new URL('index.html', import.meta.url), 'utf8')
  assert.ok(html.includes('<head>'))
  assert.ok(html.includes('The MIT License'))
  assert.ok(html.includes('three.js authors'))
  assert.ok(html.includes("default-src 'none'"))
  assert.equal(html.match(/<script\b/gi).length, 1)
  assert.equal(html.match(/<\/script>/gi).length, 1)
  assert.doesNotMatch(html, /<(?:script|link|img|iframe)\b[^>]*\b(?:src|href)=/i)
  assert.ok(html.length < 700000)
})

test('static mesh batches contain complete, local triangles and finite attributes', () => {
  const scene = new T.Scene()
  village(scene, {})
  assert.ok(scene.children.length > 5 && scene.children.length < 20)
  for (const { geometry: g } of scene.children) {
    const { position, normal, uv, color } = g.attributes
    for (const a of [normal, uv, color, position]) {
      assert.equal(a.count, position.count)
      assert.ok(a.array.every(Number.isFinite))
    }
    const indices = g.index.array
    assert.equal(indices.length % 3, 0)
    for (let i = 0; i < indices.length; i += 3) {
      const [a, b, c] = [indices[i], indices[i + 1], indices[i + 2]]
      assert.ok(a < b && b < c && c - a <= 3 && c < position.count)
    }
  }
})

test('32-person meetings and offices have distinct positions, stable through filtering', () => {
  for (const venue of ['meeting', 'pod', 'home']) {
    const spots = (hidden) => {
      const counts = { meeting: 0, pod: 0 }
      return Array.from({ length: 32 }, (_, i) =>
        position({ venue, visible: i !== hidden }, i, counts).join(','),
      )
    }
    assert.equal(new Set(spots(-1)).size, 32)
    assert.deepEqual(spots(-1), spots(2))
  }
})

test('labels avoid controls, edges and each other, suppressing overflow', () => {
  const taken = [{ left: 85, right: 190, top: 125, bottom: 160 }]
  const labels = Array.from({ length: 32 }, () => placeLabel(130, 150, 80, 26, 300, 200, taken)).filter(
    Boolean,
  )
  assert.equal(labels.length, 2)
  assert.ok(labels[0].top > labels[1].bottom)
  assert.ok(labels[0].bottom < taken[0].top)
  assert.equal(placeLabel(20, 150, 80, 26, 300, 200, taken), undefined)
})

test('pick resident in CSS coordinates, remove hidden figures, route mail only to visible endpoints', (t) => {
  globalThis.innerHeight = 590
  t.after(() => delete globalThis.innerHeight)
  const scene = new T.Scene(),
    camera = new T.PerspectiveCamera(34, 900 / 590, 0.2, 180)
  const town = residents(scene, {})
  camera.position.set(0, 18, 31)
  camera.lookAt(0, 0, 0)
  camera.updateMatrixWorld()
  const state = {
    agents: [{ id: 'ada', venue: 'home', visible: true }],
    selected: 'ada',
    mail: { id: 'm', from: 'mail', to: 'ada' },
  }
  const update = () => {
    const items = town.update(state, 1)
    town.animate(1, camera)
    scene.updateMatrixWorld()
    return items
  }
  const ada = update().find((a) => a.id === 'ada')
  const pointer = new T.Vector3(ada.x, 1, ada.z).project(camera)
  assert.equal(town.pick(pointer, camera), 'ada')
  const mail = scene.children.find((a) => a.userData.id === 'mail')
  assert.equal(mail.visible, true)
  state.agents[0].visible = false
  assert.equal(update().length, 3)
  assert.equal(mail.visible, false)
  assert.equal(town.pick(pointer, camera), undefined)
  assert.equal(town.pick(new T.Vector3(0, 1, 0).project(camera), camera), 'meeting')
})

test('only known palettes change the scene and text stays legible on opaque plates', () => {
  function luminance(hex) {
    const [r, g, b] = hex.slice(1).match(/../g).map((pair) => {
      const c = parseInt(pair, 16) / 255
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
    })
    return 0.2126 * r + 0.7152 * g + 0.0722 * b
  }
  function contrast(a, b) {
    const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y)
    return (high + 0.05) / (low + 0.05)
  }
  const accents = new Set()
  for (const id of ['harbor', 'parchment', 'iris', 'fjord', 'orchard', 'ember']) {
    const { colors } = palette(id)
    accents.add(colors.accent)
    for (const background of [colors.surface, colors.soft]) {
      for (const foreground of [colors.ink, colors.muted, colors.accent])
        assert.ok(contrast(background, foreground) >= 4.5, id)
    }
    assert.ok(contrast(colors.accent, colors['on-accent']) >= 6, id)
  }
  assert.equal(accents.size, 6)
  for (const id of [undefined, {}, 'constructor', '__proto__', 'Iris', '#000', ['fjord']])
    assert.deepEqual(palette(id), palette('harbor'))
})

test('protect selection and attention before other residents and landmarks', () => {
  const resident = { id: 'ada', model: {} }
  const idle = priority(resident, '')
  const landmark = { id: 'mail' }
  assert.ok(idle > priority(landmark, ''))
  for (const status of ['waiting', 'blocked', 'unknown']) {
    const attention = priority({ ...resident, status }, '')
    assert.ok(attention > idle)
    assert.ok(priority(resident, 'ada') > attention)
    assert.ok(priority(landmark, 'mail') > attention)
  }
})

test('compact and wide views keep faces clear and long labels inside the map', () => {
  for (const [width, height] of [[536, 422], [596, 462], [1076, 762]]) {
    const face = { left: 212, right: 224, top: 191, bottom: 203 }
    const taken = [face]
    const side = placeLabel(200, 202, 56, 28, width, height, taken)
    assert.ok(side.right < face.left && side.bottom === 202)
    assert.equal(placeLabel(3, 100, 240, 28, width, height, taken).left, 8)
    assert.equal(placeLabel(width - 1, 150, 240, 28, width, height, taken).right, width - 8)
    assert.ok(placeLabel(100, height, 56, 28, width, height, taken).bottom <= height - 52)
    assert.equal(placeLabel(-1, 100, 60, 28, width, height, taken), undefined)
    assert.equal(placeLabel(width / 2, 35, 60, 28, width, height, taken), undefined)
  }
})

test('keyboard orbit, pan, zoom limits and reset match the camera strip', (t) => {
  const buttons = Array.from({ length: 5 }, () => ({}))
  globalThis.document = { querySelectorAll: () => buttons }
  globalThis.innerWidth = 596
  globalThis.innerHeight = 462
  t.after(() => {
    delete globalThis.document
    delete globalThis.innerWidth
    delete globalThis.innerHeight
  })
  const target = new T.Vector3()
  const camera = new T.PerspectiveCamera(34, 1, 0.2, 180)
  const canvas = { addEventListener() {} }
  const controls = navigation(canvas, target, () => {})
  const position = () => {
    controls.position(camera)
    return camera.position.clone()
  }
  function press(key, shiftKey = false) {
    let handled = false
    canvas.onkeydown({ key, shiftKey, preventDefault() { handled = true } })
    assert.equal(handled, key !== 'Tab')
    return position()
  }
  const start = position()
  const left = press('ArrowLeft')
  assert.notDeepEqual(left, start)
  assert.deepEqual(press('Home'), start)
  buttons[0].onclick()
  assert.deepEqual(position(), left)
  const oldTarget = target.clone()
  press('ArrowDown', true)
  assert.notDeepEqual(target, oldTarget)
  for (const key of ['+', '-']) {
    for (let i = 0; i < 24; i++) press(key)
    const limit = position()
    assert.deepEqual(press(key), limit)
    assert.deepEqual(press('Tab'), limit)
  }
  buttons[4].onclick()
  assert.deepEqual(position(), start)
})

test('the compact map separates Mailroom and Meeting square as their anchors converge', () => {
  for (const mailX of [111, 166, 194, 295]) {
    const taken = []
    const meeting = placeLabel(295, 155, 143, 28, 576, 456, taken, { landmark: true })
    const mail = placeLabel(mailX, 131, 103, 28, 576, 456, taken, { landmark: true })
    assert.ok(meeting && mail)
    assert.ok(mail.right + 12 <= meeting.left || mail.bottom + 12 <= meeting.top)
  }
})

test('only a selected resident can reach above a crowded office pod', () => {
  // Head centers in the default 1076 × 762 camera view, in pod seating order.
  const centers = [
    [760, 377], [755, 390], [750, 403], [745, 416], [739, 430], [733, 445], [728, 460], [722, 475],
    [736, 373], [730, 385], [725, 398], [719, 412], [713, 426], [707, 440], [701, 455], [694, 470],
  ]
  for (const count of [4, 12, 16]) {
    for (let i = 0; i < count; i++) {
      const heads = centers.slice(0, count).map(([x, y], index) => {
        const r = index === i ? 10 : 5
        return { left: x - r, right: x + r, top: y - r, bottom: y + r }
      })
      const place = (selected) =>
        placeLabel(centers[i][0], heads[i].top - 8, 134, 28, 1076, 762, [...heads], { selected })
      const ordinary = place(false)
      const active = place(true)
      if (count >= 12 && (i === 6 || i === 7)) assert.equal(ordinary, undefined)
      if (ordinary || count === 4) assert.deepEqual(active, ordinary)
      assert.ok(active, 'seat ' + i + ' of ' + count)
      assert.ok(active.top >= 8 && active.bottom <= 762 - 52)
      for (const head of heads)
        assert.ok(active.bottom + 6 <= head.top || active.top >= head.bottom + 6 ||
          active.right + 6 <= head.left || active.left >= head.right + 6)
    }
  }
})
