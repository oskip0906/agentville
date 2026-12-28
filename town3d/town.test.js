import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import * as T from 'three'
import { village } from './src/village.js'
import { residents } from './src/residents.js'
import { placeLabel, position } from './src/layout.js'
import { bindPin } from './src/controls.js'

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
