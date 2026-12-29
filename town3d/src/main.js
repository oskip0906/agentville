import { palette } from './appearance.js'
import { residents } from './residents.js'
import { labels, navigation } from './controls.js'

import * as T from 'three'
import { materials } from './art.js'
import { village } from './village.js'
import { river } from './river.js'

const canvas = document.querySelector('canvas')
const post = (message) => window.ipc?.postMessage(JSON.stringify(message))
let failed = false
function fail() {
  if (failed) return
  failed = true
  document.querySelector('#failure').hidden = false
  canvas.style.display = 'none'
  document.querySelectorAll('#pins,nav,#people').forEach((el) => (el.style.display = 'none'))
  post({ type: 'failed' })
}
canvas.addEventListener('webglcontextlost', fail)
try {
  start()
} catch (error) {
  console.error(error)
  fail()
}

function start() {
  const renderer = new T.WebGLRenderer({ canvas, antialias: true, alpha: false })
  const scene = new T.Scene()
  scene.fog = new T.Fog(0xffebca, 42, 77)
  const sun = new T.DirectionalLight(0xffdfaa, 4.05)
  sun.position.set(-29, 25, 14)
  sun.castShadow = true
  sun.shadow.mapSize.set(2048, 2048)
  Object.assign(sun.shadow.camera, { left: -32, right: 32, top: 32, bottom: -32, near: 0.1, far: 91 })
  sun.shadow.normalBias = 0.023
  sun.shadow.bias = -0.00027
  sun.shadow.radius = 2
  scene.add(new T.HemisphereLight(0xd7e7ff, 0xead3ac, 1.72), sun)
  renderer.shadowMap.enabled = true
  renderer.shadowMap.type = T.PCFShadowMap
  renderer.shadowMap.autoUpdate = false
  renderer.shadowMap.needsUpdate = true
  const mats = materials()
  village(scene, mats)
  const water = river(scene, renderer)
  const camera = new T.PerspectiveCamera(34, 1, 0.2, 180)
  const target = new T.Vector3()
  const people = residents(scene, mats)
  const reduced = matchMedia('(prefers-reduced-motion: reduce)')
  let state = { agents: [], selected: '', paused: false },
    items = [],
    time = 0
  let width = 0,
    height = 0,
    pixelRatio = 0
  let dirty = true,
    queued = false,
    last = 0,
    scale = Math.min(Math.max(1.28, devicePixelRatio), 1.6),
    slow = 0
  let appearance
  const pins = labels(select)
  const controls = navigation(canvas, target, invalidate, (p) => {
    const id = people.pick(p, camera)
    if (id) select(id, false)
  })
  function select(id, center) {
    const a = items.find((a) => a.id === id)
    if (!a) return
    if (center) controls.focus(a)
    update({ ...state, selected: id })
    post({ type: 'select', id })
  }
  function update(next) {
    if (failed) return
    if (!appearance || next.palette !== state.palette) {
      appearance = palette(next.palette)
      const root = document.documentElement
      root.style.colorScheme = appearance.scheme
      root.dataset.scheme = appearance.scheme
      for (const [name, color] of Object.entries(appearance.colors))
        root.style.setProperty('--' + name, color)
      scene.background = new T.Color(appearance.haze)
      scene.fog.color = new T.Color(appearance.haze)
      sun.color = new T.Color(appearance.sunlight)
      people.tint(appearance.colors)
    }
    const changed = next.projectId !== state.projectId
    const selectionChanged = next.selected !== state.selected
    if (changed) {
      controls.reset()
      time = 0
    }
    state = next
    items = people.update(state, time)
    if (selectionChanged && !changed) {
      const a = items.find((item) => item.id === state.selected)
      if (a) {
        const p = new T.Vector3(a.x, a.height, a.z).project(camera)
        if (Math.abs(p.x) > 0.8 || Math.abs(p.y) > 0.8 || Math.abs(p.z) > 1) controls.focus(a)
      }
    }
    pins.update(items, state.selected, changed)
    invalidate()
  }
  function schedule() {
    if (queued || failed || document.hidden) return
    queued = true
    requestAnimationFrame(frame)
  }
  function invalidate() {
    dirty = true
    schedule()
  }
  function draw() {
    if (dirty) {
      controls.position(camera)
      const w = Math.max(1, innerWidth),
        h = Math.max(1, innerHeight)
      const ratio = Math.min(scale, Math.sqrt(2400000 / (w * h)))
      if (w !== width || h !== height || pixelRatio !== ratio) {
        width = w
        height = h
        pixelRatio = ratio
        renderer.setPixelRatio(ratio)
        renderer.setSize(w, h, false)
      }
      const eyeDistance = camera.position.distanceTo(target)
      scene.fog.near = eyeDistance - 1
      scene.fog.far = eyeDistance + 35
    }
    people.animate(time, camera)
    water(camera, target, time, dirty)
    renderer.render(scene, camera)
    if (dirty) pins.layout(camera)
    dirty = false
  }
  function frame(now) {
    queued = false
    if (failed || document.hidden) return
    const animate = !state.paused && !reduced.matches
    const elapsed = last ? now - last : 0
    last = animate ? now : 0
    if (animate) {
      time += Math.min(0.08, elapsed / 1000)
      slow = elapsed > 27 ? slow + 1 : Math.max(0, slow - 1)
      if (slow >= 18 && scale > 1) {
        scale = Math.max(1, scale * 0.82)
        dirty = true
        slow = 0
      }
    }
    try {
      if (animate || dirty) draw()
    } catch (error) {
      console.error(error)
      fail()
    }
    if (animate) schedule()
  }
  addEventListener('resize', invalidate)
  document.addEventListener('visibilitychange', () => {
    last = 0
    invalidate()
  })
  reduced.addEventListener('change', invalidate)
  window.agentvilleUpdate = update
  update(state)
  draw()
  if (!failed) post({ type: 'ready' })
}
