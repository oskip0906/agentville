import * as T from 'three'
import { placeLabel, priority } from './layout.js'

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
  const detail = document.querySelector('#detail')
  let labels = []
  let selectedFace
  function describe() {
    const focused = pins.querySelector('button:focus-visible')
    const button = focused || pins.querySelector('button:hover')
    const name = button?.querySelector('b')
    detail.hidden = !name || button.style.visibility === 'hidden' ||
      (!focused && name.scrollWidth <= name.clientWidth)
    if (detail.hidden) return
    detail.textContent = button.getAttribute('aria-label')
    const rect = button.getBoundingClientRect()
    const left = Math.max(8, Math.min(rect.left, innerWidth - detail.offsetWidth - 8))
    const above = rect.top - detail.offsetHeight - 8
    const bottom = innerHeight - detail.offsetHeight - 52
    let top = above
    if (above < 8 || (selectedFace && rect.top > selectedFace.top && above <= selectedFace.bottom))
      top = selectedFace && selectedFace.bottom >= bottom ? 8 : bottom
    detail.style.left = left + 'px'
    detail.style.top = top + 'px'
  }
  for (const event of ['focusin', 'focusout', 'pointerover', 'pointerout'])
    pins.addEventListener(event, () => requestAnimationFrame(describe))
  menu.onchange = () => {
    if (menu.value) select(menu.value, true)
    menu.selectedIndex = 0
  }
  function createPin({ id, model }) {
    const button = document.createElement('button')
    button.dataset.id = id
    bindPin(button, () => select(id, false))
    const badge = model ? document.createElement('i') : null
    const status = model ? document.createElement('span') : null
    if (badge) button.append(badge)
    else {
      button.className = 'venue'
      button.innerHTML =
        '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + icons[id] + '"/></svg>'
    }
    const name = document.createElement('b')
    button.append(name)
    if (status) button.append(status)
    pins.append(button)
    return { button, badge, name, status }
  }
  function update(items, selected, projectChanged) {
    // A host refresh can land between pointerdown and pointerup. Keep each
    // visible target attached so the browser can finish its click normally.
    const previous = new Map(labels.map(({ a, pin }) => [a.id, pin]))
    if (projectChanged) {
      pins.replaceChildren()
      previous.clear()
    }
    if (!menu.length) menu.add(new Option('Find in town', ''))
    labels = items
      .map((a, index) => {
        const active = a.id === selected
        const pin = previous.get(a.id) || createPin(a)
        previous.delete(a.id)
        const { button, badge, name, status } = pin
        if (badge) {
          badge.dataset.status = a.status
          status.hidden = !active || !a.status
          status.textContent = '· ' + a.status
        }
        name.textContent = a.name
        const description = [a.name, a.role, a.status].filter(Boolean).join(' · ')
        button.setAttribute('aria-label', description)
        button.classList.toggle('active', active)
        button.setAttribute('aria-pressed', String(active))
        const option = menu.options[index + 1]
        if (option?.value !== a.id || option.textContent !== description)
          menu.options[index + 1] = new Option(description, a.id)
        return { pin, a, active, priority: priority(a, selected) }
      })
      .sort((a, b) => b.priority - a.priority)
    menu.length = items.length + 1
    for (const { button } of previous.values()) button.remove()
  }
  function layout(camera) {
    const taken = [nav.getBoundingClientRect(), menu.getBoundingClientRect()]
    // In the foreground a label can cover a neighbour's face. Reserve heads
    // before placing plates, even when their own names cannot fit.
    selectedFace = null
    for (const entry of labels) {
      const { a, active, pin } = entry
      entry.w = pin.button.offsetWidth
      entry.h = pin.button.offsetHeight
      const point = new T.Vector3(a.x, a.model ? 1.63 : a.height, a.z)
      const radius = a.model ? (0.3 * innerHeight) / (0.61 * camera.position.distanceTo(point)) : 0
      point.project(camera)
      entry.visible = Math.abs(point.z) <= 1
      const x = (1 + point.x) * innerWidth * 0.5
      const y = (1 - point.y) * innerHeight * 0.5
      entry.x = x
      entry.y = y
      if (entry.visible && a.model) {
        const r = active ? radius : Math.max(0, radius - 4)
        const head = { left: x - r, right: x + r, top: y - r, bottom: y + r }
        taken.push(head)
        if (active) selectedFace = head
        entry.y = Math.floor(head.top) - (active ? 8 : 6)
      }
    }
    for (const { pin: { button }, a, active, x, y, w, h, visible } of labels) {
      const box = visible && placeLabel(x, y, w, h, innerWidth, innerHeight, taken, {
        landmark: !a.model,
        selected: active,
      })
      button.style.visibility = box ? 'visible' : 'hidden'
      if (box) button.style.transform = 'translate(' + box.left + 'px,' + box.top + 'px)'
    }
    describe()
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
