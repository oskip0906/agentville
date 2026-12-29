import * as T from 'three'
import { Model } from './art.js'
import { position, venues } from './layout.js'

function person(index, mats) {
  const m = new Model(),
    group = new T.Group()
  const jacket = [0x206b69, 0xc35030, 0x365685, 0xd49c30, 0x633e58, 0x698448][index % 6]
  const skin = [0xffcca1, 0xbd7851, 0xeaa377, 0x915638][index % 4]
  const hair = [0x452819, 0x281c18, 0x945831, 0xe1b973, 0x493931][index % 5]
  const pants = 0x283643
  m.shadow(0, 0, 0.62, 0.35, 0.05)
  for (const s of [-1, 1]) {
    m.box(s * 0.115, 0.05, s * 0.05, 0.16, 0.125, 0.32, 0x312423)
    m.column(s * 0.115, 0.15, s * 0.05, 0.081, 0.65, 0.113, pants, 8, 0, -s * 0.05)
    m.column(s * 0.24, 1.31, 0, 0.092, -0.44, 0.066, jacket, 8, s * 0.055, 0.094)
    m.column(s * 0.295, 0.87, 0.094, 0.069, -0.109, 0.054, skin, 8)
  }
  m.column(0, 0.71, 0, 0.245, 0.56, 0.267, jacket, 12)
  m.column(0, 1.27, 0, 0.267, 0.102, 0.131, jacket, 12)
  m.column(0, 1.37, 0, 0.092, 0.103, 0.092, skin)
  m.column(0, 1.43, 0, 0.115, 0.106, 0.184, skin)
  m.column(0, 1.536, 0, 0.184, 0.154, 0.178, skin)
  m.column(0, 1.65, -0.024, 0.198, 0.12, 0.16, hair)
  m.column(0, 1.77, -0.024, 0.16, 0.055, 0.07, hair)
  m.box(0, 1.52, -0.134, 0.25, 0.2, 0.103, hair)
  m.build(group, mats)
  return group
}
function letter(mats) {
  const m = new Model(),
    group = new T.Group()
  m.box(0, -0.29, 0, 0.89, 0.58, 0.068, 0xfff5dc, 'lit')
  m.face(
    [
      [-0.44, 0.29, 0.039],
      [0, -0.09, 0.039],
      [0.44, 0.29, 0.039],
    ],
    0xc6a97a,
    'lit',
  )
  m.face(
    [
      [-0.44, 0.29, 0.042],
      [0, -0.015, 0.042],
      [0.44, 0.29, 0.042],
    ],
    0xffe3a2,
    'lit',
  )
  m.box(0, -0.096, 0.05, 0.156, 0.15, 0.03, 0xb0412f, 'lit')
  m.build(group, mats)
  return group
}
export function residents(scene, mats) {
  const figures = new Map()
  const envelope = letter(mats)
  envelope.userData.id = 'mail'
  scene.add(envelope)
  const ring = new T.Group()
  for (const [r, w, color] of [
    [0.49, 0.17, 0xfffdf5],
    [0.53, 0.095, 0x17685e],
  ]) {
    const circle = new T.Mesh(new T.RingGeometry(r, r + w, 40), new T.MeshBasicMaterial({ color }))
    circle.rotation.x = -Math.PI / 2
    circle.position.y = r * 0.17
    ring.add(circle)
  }
  function tint({ surface, accent }) {
    ring.children[0].material.color = new T.Color(surface)
    ring.children[1].material.color = new T.Color(accent)
  }
  scene.add(ring)
  const box = new T.BoxGeometry()
  const proxy = new T.MeshBasicMaterial({ visible: false })
  const anchors = venues.map((v) => {
    const hit = new T.Mesh(box, proxy)
    hit.position.set(v.x, v.height * 0.39, v.z)
    hit.scale.set(v.id === 'meeting' ? 3.3 : 5.4, v.height * 0.83, v.id === 'meeting' ? 3.3 : 5)
    hit.userData.id = v.id
    scene.add(hit)
    return { ...v, hit }
  })
  let items = anchors,
    route = null,
    departed = 0
  function update(state, time) {
    const counts = { meeting: 0, pod: 0 }
    const active = new Set()
    items = [...anchors]
    state.agents.forEach((agent, index) => {
      const [x, z] = position(agent, index, counts)
      if (!agent.visible) return
      active.add(agent.id)
      if (!figures.has(agent.id)) {
        const model = person(index, mats)
        const hit = new T.Mesh(box, proxy)
        hit.userData.id = agent.id
        model.add(hit)
        scene.add(model)
        figures.set(agent.id, { model, hit })
      }
      const { model, hit } = figures.get(agent.id)
      items.push({ ...agent, x, z, model, hit, index, height: 2.09 })
    })
    for (const [id, { model, hit }] of figures) {
      if (active.has(id)) continue
      model.remove(hit)
      for (const child of model.children) child.geometry.dispose()
      scene.remove(model)
      figures.delete(id)
    }
    const selected = items.find((a) => a.id === state.selected)
    ring.visible = !!selected
    if (selected) {
      ring.position.set(selected.x, 0, selected.z)
      ring.scale.setScalar(selected.model ? 1 : selected.id === 'meeting' ? 3.2 : 6.8)
    }
    if (state.mail?.id !== route?.id) departed = time
    const endpoint = (id) => items.find((a) => a.id === id)
    route = state.mail && { id: state.mail.id, from: endpoint(state.mail.from), to: endpoint(state.mail.to) }
    envelope.visible = !!(route?.from && route.to)
    return items
  }
  function animate(time, camera) {
    for (const a of items) {
      if (!a.model) continue
      const phase = time * 1.67 + a.index * 4
      const busy = a.status === 'running'
      a.model.position.set(a.x, 0, a.z)
      a.model.rotation.y =
        (a.venue === 'meeting'
          ? Math.atan2(-a.x, -a.z)
          : a.venue === 'pod'
            ? -1.1
            : a.index % 2
              ? -0.46
              : 0.64) +
        0.19 * Math.sin(phase)
      a.model.scale.y = 1 + Math.sin(phase * (busy ? 2 : 1)) * (busy ? 0.023 : 0.009)
      const hitSize = Math.max(0.74, (camera.position.distanceTo(a.model.position) * 0.61 * 30) / innerHeight)
      a.hit.scale.set(hitSize, Math.max(1.9, hitSize), 0.58)
      a.hit.position.y = 0.95
    }
    if (!envelope.visible) return
    const { from, to } = route
    const t = ((time - departed) / 5 + 0.45) % 1
    const y = (a) => (a.model ? 2.08 : a.height)
    envelope.position.set(
      from.x + (to.x - from.x) * t,
      y(from) + (y(to) - y(from)) * t + 3.5 * Math.sin(Math.PI * t),
      from.z + (to.z - from.z) * t,
    )
    envelope.quaternion.copy(camera.quaternion)
  }
  function pick(pointer, camera) {
    const ray = new T.Raycaster()
    ray.setFromCamera(pointer, camera)
    const hits = ray.intersectObjects(
      items.map((a) => a.hit),
      false,
    )
    if (envelope.visible && ray.intersectObject(envelope).length) return 'mail'
    return hits[0]?.object.userData.id
  }
  return { update, animate, pick, tint }
}
