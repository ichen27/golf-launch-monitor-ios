// Finite-contact seven-iron research model. SI throughout the solver.
// Input and launch agree with Arc Lab. Contact basis is [normal, left, up].
import { contactModel, faceBasis, heads } from '../course/range/freeHead.js'
import { profiles as dimpleProfiles } from '../course/range/impact.js'

const mph = 0.44704
const rad = Math.PI / 180
const club = '7 Iron'
const { ballMass: m, ballRadius: r } = contactModel
const { depth, inertia } = heads['7 iron']
const M = dimpleProfiles['7 iron'][0]
const I = 0.4 * m * r ** 2
export const profiles = Object.freeze({ [club]: Object.freeze([M]) })
export const defaults = Object.freeze({
  friction: contactModel.friction,
  shearRatio: 0.55,
  shearDamping: 0.35,
  lossScale: 1,
  stepUs: 1,
  trace: false,
})

const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const scale = (a, k) => a.map((x) => x * k)
const add = (a, b) => a.map((x, i) => x + b[i])
const cross = ([x, y, z], [u, v, w]) => [y * w - z * v, z * u - x * w, x * v - y * u]
const norm = (a) => Math.hypot(...a)
const between = (x, lo, hi) => Number.isFinite(x) && x >= lo && x <= hi

function check(d, p) {
  if (
    d?.club !== club ||
    !between(d.clubSpeed, 15, 135) ||
    !between(d.dynamicLoft, 4, 67) ||
    !between(d.attack, -15, 12) ||
    !between(d.face, -20, 20) ||
    !between(d.path, -20, 20) ||
    !between(d.side, -32, 32) ||
    !between(d.height, -17, 17) ||
    Math.hypot(d.side / 32, d.height / 17) > 1.04
  )
    throw RangeError('Expected an in-bounds Arc Lab seven-iron delivery')
  if (
    Object.keys(p).some((k) => !Object.hasOwn(defaults, k)) ||
    !between(p.friction, 0, 1) ||
    !between(p.shearRatio, 0.01, 2) ||
    !between(p.shearDamping, 0, 1.5) ||
    !between(p.lossScale, 0, 3) ||
    !between(p.stepUs, 0.05, 4) ||
    typeof p.trace !== 'boolean'
  )
    throw RangeError('Check compliance, damping, friction and integration settings')
}

// Four springs in series. Preserve Dimple's reference normal compliance
// and velocity-dependent core loss from course/engine/mechanics.js.
function material(speed, K, p) {
  const compliance = [1 / 2.5e6, 1 / 8e6, 1 / 10e6, 1 / 16e6]
  const kn = 1 / compliance.reduce((a, b) => a + b, 0)
  const losses = [0.053 + 0.00055 * speed, 0.055, 0.092, 0.032]
  const zeta = kn * p.lossScale * compliance.reduce((v, c, i) => v + c * losses[i], 0)
  const kt = kn * p.shearRatio
  const cn = 2 * zeta * Math.sqrt(kn / K[0][0])
  const ct = 2 * p.shearDamping * Math.sqrt((2 * kt) / (K[1][1] + K[2][2]))
  return { kn, kt, cn, ct }
}

// Displacements x,y,z are compression and the two stored shear strains in
// metres. Relative contact rates u,v,w include both bodies' angular response.
// Implicit midpoint integration keeps spring work and momentum consistent.
// A 2-D return map puts a sliding patch on its Coulomb circle, never beyond it.
function integrate(rate, K, p) {
  const [[a, b, c], [, d, e], [, , f]] = K
  let [u, v, w] = rate
  const { kn, kt, cn, ct } = material(u, K, p)
  const dt = p.stepUs * 1e-6
  let x = 0,
    y = 0,
    z = 0,
    n = 0,
    l = 0,
    h = 0,
    time = 0
  let peak = 0,
    maxLoad = 0,
    slide = 0,
    slipLoss = 0,
    dampingLoss = 0
  const trace = p.trace ? [] : undefined
  while (time < 0.002) {
    // With F = k*x + c*u a negative trial force means separation.
    // Stop at the first zero of the unloading force, even within a step.
    const load = kn * x + cn * u
    let step = dt
    if (u < 0) {
      if (load <= 1e-7) break
      step = Math.min(dt, load / (-kn * u))
    }
    const half = step / 2,
      shear = ct + half * kt
    let gn = u,
      gl = v,
      gh = w,
      fn = 0,
      fl = 0,
      fh = 0,
      slipL = 0,
      slipH = 0
    for (let it = 0; it < 16; it++) {
      fn = Math.max(0, kn * x + (cn + half * kn) * gn)
      const tl = kt * y + shear * gl,
        th = kt * z + shear * gh
      const factor = Math.min(1, (p.friction * fn) / Math.max(1e-20, Math.hypot(tl, th)))
      fl = tl * factor
      fh = th * factor
      slipL = (tl - fl) / shear
      slipH = (th - fh) / shear
      const un = u - half * (a * fn + b * fl + c * fh)
      const vl = v - half * (b * fn + d * fl + e * fh)
      const wh = w - half * (c * fn + e * fl + f * fh)
      if (Math.max(Math.abs(un - gn), Math.abs(vl - gl), Math.abs(wh - gh)) < 1e-11) break
      if (it === 15) throw RangeError('Contact iteration failed to converge')
      gn = un
      gl = vl
      gh = wh
    }
    if (trace)
      trace.push({
        time_s: time + half,
        step_s: step,
        compression_m: x + half * gn,
        normal_n: fn,
        shear_n: [fl, fh],
        slip_mps: [slipL, slipH],
      })
    x += step * gn
    y += step * (gl - slipL)
    z += step * (gh - slipH)
    slipLoss += step * (fl * slipL + fh * slipH)
    dampingLoss += step * (cn * gn * gn + ct * ((gl - slipL) ** 2 + (gh - slipH) ** 2))
    if (slipL || slipH) slide += step
    u -= step * (a * fn + b * fl + c * fh)
    v -= step * (b * fn + d * fl + e * fh)
    w -= step * (c * fn + e * fl + f * fh)
    n += step * fn
    l += step * fl
    h += step * fh
    time += step
    maxLoad = Math.max(maxLoad, fn)
    peak = Math.max(peak, x)
  }
  if (!(time < 0.002 && u < 0 && n > 0)) throw RangeError('No resolved separation')
  // Any deformation energy still locked inside the bodies at release
  // does not contribute to their rigid translation or rotation.
  return {
    impulse: [n, l, h],
    contact_ms: time * 1000,
    compression_mm: peak * 1000,
    peak_normal_n: maxLoad,
    slip_fraction: slide / time,
    restitution: -u / rate[0],
    damping_j: dampingLoss,
    sliding_j: slipLoss,
    internal_at_release_j: 0.5 * (kn * x * x + kt * (y * y + z * z)),
    ...(trace && { trace }),
  }
}

export function strike(delivery, options = {}) {
  const p = { ...defaults, ...options }
  check(delivery, p)
  const { clubSpeed, path, attack, face, dynamicLoft, side, height } = delivery
  const basis = faceBasis(face, dynamicLoft)
  const motion = faceBasis(path, attack)[0]
  const speed = clubSpeed * mph
  const incoming = basis.map((axis) => speed * dot(axis, motion))
  if (incoming[0] <= 0) throw RangeError('Face is separating from ball')
  const arm = [depth, -side / 1000, height / 1000],
    ball = [-r, 0, 0]
  const headRate = (j) => cross(arm, j).map((x, i) => x / inertia[i])
  const ballRate = (j) => scale(cross(ball, j), 1 / I)
  // K is symmetric. Each column is the relative contact speed decrease per
  // unit impulse, including the change in both bodies' angular velocities.
  const K = [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ].map((j) => add(scale(j, 1 / m + 1 / M), add(cross(headRate(j), arm), cross(ballRate(j), ball))))
  const { impulse: j, ...contact } = integrate(incoming, K, p)
  const headV = add(incoming, scale(j, -1 / M))
  const headW = scale(headRate(j), -1)
  const ballV = scale(j, 1 / m),
    ballW = ballRate(j)
  const headL = headW.map((v, i) => v * inertia[i])
  const before = 0.5 * M * speed ** 2
  const headJ = 0.5 * M * dot(headV, headV),
    headRot = 0.5 * dot(headW, headL)
  const ballJ = 0.5 * m * dot(ballV, ballV),
    ballRot = 0.5 * I * dot(ballW, ballW)
  const loss = contact.damping_j + contact.sliding_j + contact.internal_at_release_j
  const residual = before - headJ - headRot - ballJ - ballRot - loss
  const dp = scale(add(headV, scale(incoming, -1)), M)
  const momentum = norm(add(dp, scale(ballV, m)))
  const angular = norm(
    add(add(headL, scale(ballW, I)), scale(add(cross(arm, dp), cross(ball, scale(ballV, m))), -1)),
  )
  if (!(Math.abs(residual) < 1e-7 && loss >= 0 && momentum < 1e-9 && angular < 1e-9))
    throw RangeError('Unbalanced contact')
  const world = (v) => basis.map((axis, i) => scale(axis, v[i])).reduce(add)
  const velocity = world(ballV),
    omega = world(ballW)
  const direction = Math.atan2(-velocity[1], velocity[0]) / rad
  const left = faceBasis(direction, 0)[1]
  const up = cross(scale(velocity, 1 / norm(velocity)), left)
  const [forward, lateral, vertical] = world(j)
  return {
    speed: norm(velocity) / mph,
    loft: Math.atan2(velocity[2], Math.hypot(velocity[0], velocity[1])) / rad,
    direction,
    spin: (norm(omega) * 30) / Math.PI,
    axis: norm(omega) < 1e-8 ? 0 : Math.atan2(-dot(omega, up), -dot(omega, left)) / rad,
    diagnostics: {
      ...contact,
      normal_impulse_ns: j[0],
      tangential_impulse_ns: Math.hypot(j[1], j[2]),
      impulse_vector_ns: [forward, -lateral, vertical],
      pre_club_j: before,
      post_club_j: headJ,
      head_rotation_j: headRot,
      ball_translational_j: ballJ,
      ball_rotational_j: ballRot,
      dissipation_j: loss,
      balance_error_j: residual,
      momentum_error_ns: momentum,
      angular_error_nms: angular,
    },
  }
}

// Drop-in for the Arc trajectory adapter with a caller-supplied flight solver.
export function impactShot(settings, delivery, flight, options = {}) {
  const { diagnostics, ...launch } = strike(delivery, options)
  if (
    !between(launch.speed, 10, 200) ||
    !between(launch.loft, 1, 65) ||
    !between(launch.direction, -30, 30) ||
    !between(launch.spin, 0, 14000) ||
    !between(launch.axis, -45, 45)
  )
    throw RangeError('Launch outside the Arc Lab impact envelope')
  const cosine = dot(
    faceBasis(delivery.face, delivery.dynamicLoft)[0],
    faceBasis(delivery.path, delivery.attack)[0],
  )
  return {
    ...flight({ ...settings, ...launch }),
    diagnostics,
    delivery: {
      ...delivery,
      faceToPath: delivery.face - delivery.path,
      spinLoft: Math.acos(Math.min(1, cosine)) / rad,
      smash: launch.speed / delivery.clubSpeed,
    },
  }
}
