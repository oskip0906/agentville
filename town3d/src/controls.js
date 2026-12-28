import * as T from 'three'
import { placeLabel } from './layout.js'

const icons = {
  meeting: 'M2 20h20M5 17V9m5 8V9m4 8V9m5 8V9M2 7h20L12 2z',
  pod: 'M4 21V3h12v18M16 9h5v12H2M8 7h4m-4 4h4m-4 4h4',
  mail: 'M2 5h20v14H2z M2 5l10 8L22 5',
}

// A workflow update can move a label out from under a stationary pointer.
// Measure the gesture in viewport coordinates, independent of the label.
export function bindPin(button, activate) {
  let press
  const moved = (e) => Math.hypot(e.clientX - press.clientX, e.clientY - press.clientY) >= 4
  button.onpointerdown = (e) => {
    if (!e.isPrimary || e.button !== 0) return
    button.setPointerCapture(e.pointerId)
    press = e
  }
  button.onpointermove = (e) => {
    if (press?.pointerId === e.pointerId && moved(e)) press = null
  }
  button.onpointercancel = button.onlostpointercapture = (e) => {
    if (press?.pointerId === e.pointerId) press = null
  }
  button.onpointerup = (e) => {
    if (press?.pointerId !== e.pointerId) return
    const tap = !moved(e)
    press = null
    if (tap && button.isConnected) activate()
  }
  // Pointer activation already happened on release. Keep keyboard and AT clicks.
  button.onclick = (e) => {
    if (e.detail === 0 && button.isConnected) activate()
  }
}

export function labels(select) {
  const pins = document.querySelector('#pins')
  const menu = document.querySelector('#people')
  const nav = document.querySelector('nav')
  let labels = []
  menu.onchange = () => {
    if (menu.value) select(menu.value, true)
    menu.selectedIndex = 0
  }
  function createPin({ id, model }) {
    const button = document.createElement('button')
    button.dataset.id = id
    bindPin(button, () => select(id, false))
    const badge = model ? document.createElement('i') : null
    if (badge) button.append(badge)
    else {
      button.className = 'venue'
      button.innerHTML =
        '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + icons[id] + '"/></svg>'
    }
    const name = document.createElement('b')
    button.append(name)
    pins.append(button)
    return { button, badge, name }
  }
  function update(items, selected, projectChanged) {
    // A host refresh can land between pointerdown and pointerup. Keep each
    // visible target attached so the browser can finish its click normally.
    const previous = new Map(labels.map(({ a, pin }) => [a.id, pin]))
    if (projectChanged) {
      pins.replaceChildren()
      previous.clear()
    }
    menu.replaceChildren(new Option('Find in town', ''))
    labels = items
      .map((a) => {
        const active = a.id === selected
        const pin = previous.get(a.id) || createPin(a)
        previous.delete(a.id)
        const { button, badge, name } = pin
        if (badge) {
          badge.style.background =
            {
              running: '#21846c',
              waiting: '#cd852f',
              queued: '#cd852f',
              blocked: '#b54229',
              unknown: '#b54229',
              stopped: '#807970',
            }[a.status] || '#819d87'
          const alert = a.status === 'blocked' || a.status === 'unknown'
          badge.style.borderRadius = alert ? '2px' : ''
          badge.style.transform = alert ? 'rotate(45deg)' : ''
        }
        name.textContent = a.name + (active && a.status ? ' · ' + a.status : '')
        button.title = [a.name, a.role, a.status].filter(Boolean).join(' · ')
        button.setAttribute('aria-label', button.title)
        button.classList.toggle('active', active)
        button.setAttribute('aria-pressed', String(active))
        menu.add(new Option(button.title, a.id))
        const priority = active ? 4 : !a.model ? 3 : a.status === 'blocked' ? 2 : 1
        return { pin, a, priority }
      })
      .sort((a, b) => b.priority - a.priority)
    for (const { button } of previous.values()) button.remove()
    for (const entry of labels) {
      entry.w = entry.pin.button.offsetWidth
      entry.h = entry.pin.button.offsetHeight
    }
  }
  function layout(camera) {
    const taken = [nav.getBoundingClientRect(), menu.getBoundingClientRect()]
    for (const { pin: { button }, a, w, h } of labels) {
      const p = new T.Vector3(a.x, a.height, a.z).project(camera)
      const x = (1 + p.x) * innerWidth * 0.5,
        y = (1 - p.y) * innerHeight * 0.5
      const box = Math.abs(p.z) <= 1 && placeLabel(x, y, w, h, innerWidth, innerHeight, taken)
      button.style.visibility = box ? 'visible' : 'hidden'
      if (box) button.style.transform = 'translate(' + box.left + 'px,' + box.top + 'px)'
    }
  }
  return { update, layout }
}

export function navigation(canvas, target, invalidate, pick) {
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(v, hi))
  let yaw, pitch, distance
  function reset() {
    yaw = 0.335
    pitch = 0.529
    distance = 43
    target.set(0, 1.95, 1.55)
    invalidate()
  }
  function focus(a) {
    yaw = 0.2
    pitch = 0.63
    distance = 22
    target.set(a.x, a.model ? 1 : a.height * 0.48, a.z)
    invalidate()
  }
  function position(camera) {
    camera.aspect = Math.max(1, innerWidth) / Math.max(1, innerHeight)
    camera.updateProjectionMatrix()
    const d = distance * clamp(1.26 / camera.aspect, 1, 1.52)
    const r = d * Math.cos(pitch)
    camera.position.set(
      target.x + r * Math.sin(yaw),
      target.y + d * Math.sin(pitch),
      target.z + r * Math.cos(yaw),
    )
    camera.lookAt(target)
  }
  function move(x, y, pan) {
    if (pan) {
      const scale = (distance * 0.65) / Math.max(1, innerHeight)
      const u = -x * scale,
        v = (-y * scale) / Math.sin(pitch)
      target.x = clamp(target.x + u * Math.cos(yaw) + v * Math.sin(yaw), -34, 34)
      target.z = clamp(target.z - u * Math.sin(yaw) + v * Math.cos(yaw), -19, 12)
    } else {
      yaw -= x * 0.006
      pitch = clamp(pitch + y * 0.005, 0.27, 1.26)
    }
    invalidate()
  }
  function zoom(factor) {
    distance = clamp(distance * factor, 10, 58)
    invalidate()
  }
  const actions = [
    () => move(52, 0, false),
    () => move(-52, 0, false),
    () => zoom(1.19),
    () => zoom(1 / 1.19),
    reset,
  ]
  document.querySelectorAll('nav button').forEach((b, i) => (b.onclick = actions[i]))
  canvas.onkeydown = (e) => {
    const delta = { ArrowLeft: [52, 0], ArrowRight: [-52, 0], ArrowUp: [0, 40], ArrowDown: [0, -40] }[e.key]
    if (delta) move(...delta, e.shiftKey)
    else if (e.key === 'Home' || e.key === '0') reset()
    else if (['+', '='].includes(e.key)) zoom(0.86)
    else if (e.key === '-') zoom(1.16)
    else return
    e.preventDefault()
  }
  canvas.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault()
      zoom(Math.exp(clamp(e.deltaY * (e.deltaMode ? 0.04 : 0.0012), -0.35, 0.35)))
    },
    { passive: false },
  )
  canvas.oncontextmenu = (e) => e.preventDefault()
  const pointers = new Map()
  let down
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId)
    pointers.set(e.pointerId, e)
    down = pointers.size === 1 && e.button === 0 ? e : null
  }
  canvas.onpointermove = (e) => {
    const old = pointers.get(e.pointerId)
    if (!old) return
    const dx = e.clientX - old.clientX,
      dy = e.clientY - old.clientY
    pointers.set(e.pointerId, e)
    if (down && Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) < 4) return
    down = null
    if (pointers.size === 2) {
      const other = [...pointers.values()].find((p) => p !== e)
      const distanceTo = (p) => Math.max(1, Math.hypot(p.clientX - other.clientX, p.clientY - other.clientY))
      zoom(distanceTo(old) / distanceTo(e))
      move(dx / 2, dy / 2, true)
    } else move(dx, dy, e.shiftKey || e.buttons !== 1)
  }
  canvas.onpointerup = (e) => {
    pointers.delete(e.pointerId)
    if (down && down.pointerId === e.pointerId)
      pick({ x: (e.clientX / innerWidth) * 2 - 1, y: 1 - (e.clientY / innerHeight) * 2 })
    down = null
  }
  canvas.onpointercancel = (e) => {
    pointers.delete(e.pointerId)
    down = null
  }
  reset()
  return { focus, position, reset }
}
