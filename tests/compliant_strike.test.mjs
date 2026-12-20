import assert from 'node:assert/strict'
import test from 'node:test'
import { strike, impactShot, profiles } from '../vision/compliant_strike.mjs'

const club = '7 Iron'
const center = { club, clubSpeed: 81, dynamicLoft: 25, attack: -4, face: 0, path: 0, side: 0, height: 0 }
const offCenter = { ...center, side: -5, height: 6, face: -3, path: 4 }
const near = (a, b, eps) => assert.ok(Math.abs(a - b) < eps, `${a} differs from ${b} by at least ${eps}`)

test('frictionless elastic collision agrees with the analytic reduced-mass oscillator', () => {
  const input = { ...center, dynamicLoft: 8, attack: 8 }
  const M = profiles[club][0],
    m = 0.04593,
    mu = 1 / (1 / M + 1 / m)
  const omega = 1 / Math.sqrt(mu * (1 / 2.5e6 + 1 / 8e6 + 1 / 10e6 + 1 / 16e6))
  const a = strike(input, { friction: 0, lossScale: 0, stepUs: 0.25 })
  const d = a.diagnostics
  near(a.speed, ((2 * M) / (M + m)) * input.clubSpeed, 1e-6)
  near(a.loft, 8, 1e-10)
  near(d.compression_mm, (1000 * input.clubSpeed * 0.44704) / omega, 1e-5)
  near(d.contact_ms, (1000 * Math.PI) / omega, 1e-6)
  near(d.restitution, 1, 1e-8)
  near(d.dissipation_j, 0, 1e-9)
  near(a.spin, 0, 1e-12)
})

test('normal loss, peak deformation and contact time follow the analytical damped solution', () => {
  const input = { ...center, dynamicLoft: 8, attack: 8 }
  const M = profiles[club][0],
    m = 0.04593,
    mu = 1 / (1 / M + 1 / m)
  const parts = [1 / 2.5e6, 1 / 8e6, 1 / 10e6, 1 / 16e6]
  const speed = input.clubSpeed * 0.44704
  const losses = [0.053 + 0.00055 * speed, 0.055, 0.092, 0.032]
  const total = parts.reduce((x, y) => x + y, 0)
  const damping = parts.reduce((x, y, i) => x + y * losses[i], 0) / total
  const omega = 1 / Math.sqrt(mu * total)
  const time = (2 * Math.acos(damping)) / (omega * Math.sqrt(1 - damping ** 2))
  const cor = Math.exp(-damping * omega * time)
  const d = strike(input, { stepUs: 0.5 }).diagnostics
  near(d.contact_ms, 1000 * time, 2e-6)
  near(d.restitution, cor, 1e-6)
  near(d.compression_mm, (1000 * speed * Math.sqrt(cor)) / omega, 1e-5)
  assert.ok(d.internal_at_release_j > 0)
})

test('Coulomb bound, slip work and spin impulse hold through compression and release', () => {
  const mu = 0.23
  const a = strike(offCenter, { trace: true, friction: mu })
  const d = a.diagnostics
  assert.ok(d.slip_fraction > 0 && d.slip_fraction < 1)
  assert.ok(d.trace.length > 300)
  let duration = 0,
    n = 0,
    l = 0,
    h = 0
  for (const sample of d.trace) {
    const [x, y] = sample.shear_n
    const [u, v] = sample.slip_mps
    assert.ok(sample.normal_n >= 0 && sample.compression_m >= 0)
    assert.ok(Math.hypot(x, y) <= mu * sample.normal_n + 1e-8)
    assert.ok(x * u + y * v >= -1e-8)
    if (Math.hypot(u, v) > 1e-6) near(Math.hypot(x, y), mu * sample.normal_n, 1e-8)
    n += sample.normal_n * sample.step_s
    l += x * sample.step_s
    h += y * sample.step_s
    duration += sample.step_s
  }
  near(duration * 1000, d.contact_ms, 1e-10)
  near(n, d.normal_impulse_ns, 1e-10)
  near(Math.hypot(l, h), d.tangential_impulse_ns, 1e-10)
  near(a.spin, ((Math.hypot(l, h) / (0.4 * 0.04593 * 0.021335)) * 30) / Math.PI, 1e-8)
  assert.equal(strike(offCenter).diagnostics.trace, undefined)
})

test('momentum and independent loss terms balance on a synthetic strike grid', () => {
  for (const clubSpeed of [19, 81, 119])
    for (const side of [-24, 0, 24])
      for (const height of [-8, 0, 8])
        for (const friction of [0, 0.09, 0.23, 0.6]) {
          const d = strike({ ...offCenter, clubSpeed, side, height }, { friction }).diagnostics
          const terms = [
            d.head_rotation_j,
            d.post_club_j,
            d.ball_translational_j,
            d.ball_rotational_j,
            d.damping_j,
            d.sliding_j,
            d.internal_at_release_j,
          ]
          assert.ok(terms.every((x) => x >= 0))
          near(
            terms.reduce((a, b) => a + b, 0),
            d.pre_club_j,
            1e-7,
          )
          near(d.momentum_error_ns, 0, 1e-10)
          near(d.angular_error_nms, 0, 1e-10)
          assert.ok(d.restitution > 0 && d.restitution < 1)
        }
})

test('toe and heel are mirror images and effects on axis are signed like Arc Lab', () => {
  const toe = strike({ ...center, side: 15 })
  const heel = strike({ ...center, side: -15 })
  assert.ok(toe.axis < 0 && heel.axis > 0)
  near(toe.axis, -heel.axis, 1e-8)
  near(toe.direction, -heel.direction, 1e-8)
  near(toe.spin, heel.spin, 1e-8)
  const fade = strike({ ...center, face: 4 })
  assert.ok(fade.axis > 0 && fade.direction > 0)
  const dry = strike(center)
  const slick = strike(center, { friction: 0 })
  near(slick.spin, 0, 1e-8)
  near(slick.loft, center.dynamicLoft, 1e-10)
  assert.ok(dry.spin > slick.spin && dry.loft < slick.loft)
})

test('the default time step converges to the quarter step for an oblique impact', () => {
  const a = strike(offCenter)
  const b = strike(offCenter, { stepUs: 0.25 })
  near(a.spin, b.spin, 0.1)
  near(a.speed, b.speed, 0.001)
  near(a.axis, b.axis, 0.001)
  near(a.diagnostics.contact_ms, b.diagnostics.contact_ms, 0.00001)
})

test('the adapter passes only launch and environmental inputs to flight', () => {
  const env = { wind: 5 }
  const a = impactShot(env, center, (input) => ({ input }), { friction: 0 })
  const { diagnostics, ...out } = strike(center, { friction: 0 })
  assert.deepEqual(a.input, { ...env, ...out })
  assert.deepEqual(a.diagnostics, diagnostics)
  near(a.delivery.spinLoft, 29, 1e-9)
  near(a.delivery.smash, out.speed / center.clubSpeed, 1e-9)
})

test('invalid geometry, solver settings and unsupported clubs are rejected', () => {
  for (const bad of [
    { club: 'Driver' },
    { side: 26, height: 16 },
    { clubSpeed: NaN },
    { face: 25 },
    { dynamicLoft: 68 },
  ])
    assert.throws(() => strike({ ...center, ...bad }), RangeError)
  for (const p of [
    { friction: -1 },
    { shearRatio: 0 },
    { stepUs: 0 },
    { lossScale: NaN },
    { mu: 0.3 },
    { trace: 1 },
  ])
    assert.throws(() => strike(center, p), RangeError)
})

const checkout = process.env.ARC_LAB_CHECKOUT

test(
  'the trajectory adapter carries a synthetic compliant strike through rest',
  { skip: !checkout },
  async () => {
    const { pathToFileURL } = await import('node:url')
    const { resolve } = await import('node:path')
    const { bakeImpact } = await import('../vision/arc_trajectory.mjs')
    const physics = {
      ...(await import(pathToFileURL(resolve(checkout, 'src/physics.js')).href)),
      ...(await import(pathToFileURL(resolve(checkout, 'packages/physics/ground.js')).href)),
    }
    const solver = await import('../vision/compliant_strike.mjs')
    const delivery = {
      club_speed_mps: center.clubSpeed * physics.mph,
      attack_deg: center.attack,
      path_deg: center.path,
      face_deg: center.face,
      dynamic_loft_deg: center.dynamicLoft,
      toe_mm: center.side,
      high_mm: center.height,
      effective_mass_kg: profiles[club][0],
    }
    const result = bakeImpact(physics, solver, { fps: 240, impact: 324 }, delivery)
    const contact = strike(center)
    near(result.launch.speed_mph, contact.speed, 1e-8)
    near(result.launch.spin_rpm, contact.spin, 1e-8)
    assert.ok(result.summary.carry_yd > 0 && result.summary.rest_s > result.summary.hang_s)
    near(result.impact_result.ball_rotational_j, contact.diagnostics.ball_rotational_j, 1e-8)
  },
)

test('the phone bundle returns the same signed offset response as the finite contact solver', async () => {
  const { readFileSync } = await import('node:fs')
  const { runInNewContext } = await import('node:vm')
  const code = readFileSync(new URL('../iOS/Fixtures/NativePhysics.js', import.meta.url), 'utf8')
  const { ironSpinDelta } = runInNewContext(code + '; NativePhysics')
  const profile = { friction: 0.32, shearRatio: 0.035, shearDamping: 0.65, lossScale: 0.75 }
  function xy(delivery) {
    const { spin, axis } = strike(delivery, profile)
    const angle = (axis * Math.PI) / 180
    return [spin * Math.cos(angle), spin * Math.sin(angle)]
  }
  for (const [side, height] of [[0, 0], [-16, 9], [16, -7], [-14, -9], [7, 11]]) {
    const input = { ...offCenter, side, height }
    const { clubSpeed, path, attack, face, dynamicLoft } = input
    const expected = xy(input)
    const origin = xy({ ...input, side: 0, height: 0 })
    const out = JSON.parse(ironSpinDelta(clubSpeed, path, attack, face, dynamicLoft, side, height))
    for (let i = 0; i < 2; i++) near(out[i], expected[i] - origin[i], 1e-8)
  }
  assert.throws(() => ironSpinDelta(81, 0, -4, 0, 25, -35.5, 3.6), /in-bounds/)
})
