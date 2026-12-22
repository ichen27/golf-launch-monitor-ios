import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { resolve } from 'node:path'
import test from 'node:test'
import { fileURLToPath, pathToFileURL } from 'node:url'
import * as compliant from '../vision/compliant_strike.mjs'
import { bake, bakeImpact } from '../vision/arc_trajectory.mjs'

const shot = { fps: 240, impact: 324, velocity_mps: [32, 11, -2] }
const delivery = {
  club_speed_mps: 34, attack_deg: -4, path_deg: 1, face_deg: 2, dynamic_loft_deg: 25,
  toe_mm: 4, high_mm: -1, effective_mass_kg: 0.266, prior_work_j: 0,
}
const checkout = process.env.ARC_LAB_CHECKOUT
const close = (a, b) => assert.ok(Math.abs(a - b) < 1e-9, a + ' != ' + b)

// Keep unit checks runnable without the external Arc Lab checkout.
const stub = {
  rad: Math.PI / 180, mph: 0.44704, yard: 0.9144, ballMass: 0.04593, ballRadius: 0.021335,
  simulate(input, air) {
    assert.equal(air.density, 1.184)
    assert.equal(input.wind, 0)
    return { input, path: [], carry: 100, hang: 3, apex: { z: 15 } }
  },
  groundShot(input, flight) {
    assert.equal(input.surface, 'Fairway')
    return { ...flight, end: { t: 4, speed: 0 }, total: 110,
      ground: { contacts: [{ incomingVelocity: [20, 0, -10] }] } }
  },
  sample(_path, t) { return { x: 32 * t, y: -2 * t, z: 11 * t } },
}
const impactStub = {
  profiles: { '7 Iron': [0.266] },
  impactShot(settings, request, simulate) {
    return simulate({ ...settings, speed: 1.3 * request.clubSpeed, loft: 18, direction: 2, axis: -3, spin: 4000 })
  },
}

test('maps Y-up rig velocity and starts motion after impact through rest', () => {
  const result = bake(stub, shot, 4000, -3000)
  close(result.launch.speed_mph, Math.hypot(32, 11, -2) / stub.mph)
  close(result.launch.elevation_deg, Math.atan2(11, Math.hypot(32, -2)) / stub.rad)
  close(result.launch.direction_deg, Math.atan2(-2, 32) / stub.rad)
  close(result.launch.spin_rpm, 5000)
  close(result.launch.axis_deg, Math.atan2(-3000, 4000) / stub.rad)
  assert.equal(result.positions_m.length, 325 + 4 * shot.fps)
  for (const point of result.positions_m.slice(0, 325)) assert.deepEqual(point, [0, 0, 0])
  assert.deepEqual(result.positions_m[444], [16, -1, 5.5])
  assert.deepEqual(result.positions_m[564], [32, -2, 11])
  assert.equal(result.summary.roll_yd, 10)
})

test('rejects missing spin, malformed velocity and invalid timing', () => {
  for (const override of [{ fps: 0 }, { impact: 600 }, { velocity_mps: [32, -1, 11] }])
    assert.throws(() => bake({}, { ...shot, ...override }, 4000, 0), RangeError)
  assert.throws(() => bake({}, shot, 4000, undefined), RangeError)
  assert.throws(() => bake({}, shot, -4000, 10), RangeError)
})

test('balances momentum and energy after subtracting prior work exactly once', () => {
  const result = bakeImpact(stub, impactStub, shot, { ...delivery, prior_work_j: 12 })
  const e = result.impact_result
  close(e.initial_club_j - 12, e.pre_club_j)
  close(e.pre_club_j, e.post_club_j + e.ball_translational_j + e.ball_rotational_j + e.dissipation_j)
  close(e.balance_error_j, 0)
  assert.ok(e.dissipation_j > 0 && e.non_creation && e.contact_mass_kg < e.effective_mass_kg)
  close(e.smash_factor, 1.3)
  for (let i = 0; i < 3; ++i) {
    close((e.pre_club_velocity_mps[i] - e.post_club_velocity_mps[i]) * delivery.effective_mass_kg,
      e.impulse_vector_ns[i])
    close(e.impulse_vector_ns[i], result.velocity_mps[[0, 2, 1][i]] * stub.ballMass)
  }
})

test('rejects impossible work, profile mismatch and kinetic energy creation', () => {
  for (const override of [{ prior_work_j: -1 }, { prior_work_j: 500 }, { club_speed_mps: -30 },
    { effective_mass_kg: 0.3 }, { high_mm: Number.NaN }])
    assert.throws(() => bakeImpact(stub, impactStub, shot, { ...delivery, ...override }), RangeError)
  const impossible = { ...impactStub, impactShot(settings, _request, simulate) {
    return simulate({ ...settings, speed: 200, loft: 15, direction: 1, spin: 3000, axis: 2 })
  } }
  assert.throws(() => bakeImpact(stub, impossible, shot, delivery), /energy balance/)
})

async function loadArc() {
  const load = name => import(pathToFileURL(resolve(checkout, name)).href)
  const physics = { ...await load('src/physics.js'), ...await load('packages/physics/ground.js') }
  return { physics, impact: await load('src/impact.js') }
}

function checkSamples(physics, result, flight) {
  const direct = physics.groundShot(flight.input, flight)
  assert.equal(result.positions_m.length, shot.impact + Math.ceil(direct.end.t * shot.fps) + 1)
  for (let tick = shot.impact + 1; tick < result.positions_m.length; tick++) {
    const { x, y, z } = physics.sample(direct.path, (tick - shot.impact) / shot.fps)
    const [forward, right, up] = result.positions_m[tick]
    close(Math.hypot(forward - x, right - y, up - z), 0)
    assert.ok(up >= 0)
  }
  assert.ok(result.ground.contacts.length > 1)
  assert.ok(result.ground.first_velocity_mps[2] < 0)
  for (const contact of result.ground.contacts) assert.ok(contact.absorbedJ >= 0)
  close(result.summary.total_yd, direct.total)
  close(result.summary.rest_s, direct.end.t)
  close(result.positions_m.at(-1)[2], 0)
}

test('supplied shot matches direct flight, bounces, roll and rest', { skip: !checkout }, async () => {
  const { physics } = await loadArc()
  const speed = 36
  const loft = 20
  const angle = loft * physics.rad
  const input = { ...shot, velocity_mps: [speed * Math.cos(angle), speed * Math.sin(angle), 0] }
  const result = bake(physics, input, 5000, 0)
  const direct = physics.simulate({ ...physics.initial, speed: speed / physics.mph, loft, spin: 5000 })
  checkSamples(physics, result, direct)
  const left = bake(physics, input, 5000, -500).positions_m[592]
  const right = bake(physics, input, 5000, 500).positions_m[592]
  assert.ok(left[1] < 0 && right[1] > 0 && Math.abs(left[1] + right[1]) < 1e-9)
})

test('predictive shot matches direct Arc impact and turf without supplied launch', { skip: !checkout }, async () => {
  const { physics, impact } = await loadArc()
  const direct = impact.impactShot(physics.initial, {
    ...impact.stock('7 Iron'), clubSpeed: 34 / physics.mph, path: 1, face: 2, side: 4, height: -1,
  })
  const predicted = bakeImpact(physics, impact, { ...shot, velocity_mps: undefined }, delivery)
  checkSamples(physics, predicted, direct)
  close(predicted.launch.spin_rpm, direct.input.spin)
  close(predicted.launch.axis_deg, direct.input.axis)
  close(predicted.launch.speed_mph, direct.input.speed)
  const worked = bakeImpact(physics, impact, shot, { ...delivery, prior_work_j: 5 })
  assert.ok(worked.launch.speed_mps < predicted.launch.speed_mps)
  assert.throws(() => bakeImpact(physics, impact, shot, { ...delivery, toe_mm: 36 }), RangeError)
})

test('finite-contact export isolates head rotation and checks the actual flight impulse', () => {
  const profile = { shearRatio: 0.42, friction: 0.22 }
  const request = { ...delivery, prior_work_j: 7 }
  const arc = bakeImpact(stub, compliant, shot, request, profile)
  const e = arc.impact_result
  assert.ok(e.diagnostics.contact_ms > 0 && e.diagnostics.compression_mm > 0 && e.head_rotation_j > 0)
  assert.ok(!('contact_mass_kg' in e) && !('trace' in arc.model.contact_profile))
  assert.equal(arc.model.contact_profile.shearRatio, 0.42)
  assert.equal(arc.model.contact_profile.stepUs, compliant.defaults.stepUs)
  close(e.dissipation_j, e.diagnostics.damping_j + e.diagnostics.sliding_j + e.diagnostics.internal_at_release_j)
  close(e.initial_club_j, 7 + e.post_club_j + e.head_rotation_j + e.ball_translational_j
    + e.ball_rotational_j + e.dissipation_j)
  close(e.balance_error_j, 0)
  const altered = { ...stub, simulate(input, air) {
    return stub.simulate({ ...input, direction: input.direction + 0.1 }, air)
  } }
  assert.throws(() => bakeImpact(altered, compliant, shot, request, profile), /diagnostics disagree/)
})

test('export profile allows only bounded numeric options, never trace or inferred launch', () => {
  for (const invalid of [null, [], 'json', { trace: false }, { trace: true }, { spin: 2600 },
    { friction: 1.1 }, { friction: null }, { shearRatio: { value: 0.4 } }, { stepUs: NaN }])
    assert.throws(() => bakeImpact(stub, compliant, shot, delivery, invalid), RangeError)
  assert.throws(() => bakeImpact(stub, impactStub, shot, delivery, {}), RangeError)
})

test('CLI pins contact profile and solver bytes and keeps legacy launch modes separate',
  { skip: !checkout }, () => {
    const dir = mkdtempSync(resolve(tmpdir(), 'strike-export-'))
    const entry = fileURLToPath(new URL('../vision/arc_trajectory.mjs', import.meta.url))
    const digest = path => createHash('sha256').update(readFileSync(path)).digest('hex')
    const input = (name, data) => {
      const path = resolve(dir, name + '.json')
      writeFileSync(path, JSON.stringify(data))
      return path
    }
    try {
      const timing = input('shot', shot)
      const request = input('delivery', delivery)
      const profile = input('profile', { friction: 0.19 })
      const run = (name, ...args) => {
        const out = resolve(dir, name + '.json')
        execFileSync(process.execPath, [entry, checkout, timing, ...args, out], { stdio: 'pipe' })
        return JSON.parse(readFileSync(out, 'utf8'))
      }
      const legacy = run('legacy', '--delivery', request)
      assert.equal(legacy.model.impact_sha256, digest(resolve(checkout, 'src/impact.js')))
      assert.equal(legacy.model.contact_profile, undefined)
      const arc = run('candidate', '--delivery', request, '--contact', profile)
      assert.equal(arc.model.contact_profile.friction, 0.19)
      assert.equal(arc.model.contact_profile_sha256, digest(profile))
      assert.equal(arc.model.impact_sha256, digest(new URL('../vision/compliant_strike.mjs', import.meta.url)))
      assert.equal(arc.model.physics_sha256, legacy.model.physics_sha256)
      assert.equal(arc.model.ground_sha256, legacy.model.ground_sha256)
      assert.equal(arc.model.contact_dependencies_sha256['course/range/freeHead.js'],
        digest(new URL('../course/range/freeHead.js', import.meta.url)))
      assert.ok(arc.impact_result.diagnostics.peak_normal_n > 0)
      assert.throws(() => run('bad', '5000', '0', '--contact', profile), /requires a profile/)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })

test('selects a wedge impact profile and rejects inconsistent equipment', () => {
  const club = 'Pitching wedge'
  const wedge = { ...delivery, club, effective_mass_kg: 0.291 }
  const model = {
    ...impactStub,
    profiles: { ...impactStub.profiles, [club]: [0.291] },
    impactShot(settings, request, simulate) {
      assert.equal(request.club, club)
      return impactStub.impactShot(settings, request, simulate)
    },
  }
  const shotPW = bakeImpact(stub, model, shot, wedge)
  assert.match(shotPW.launch.source, /Pitching wedge/)
  assert.equal(shotPW.impact_result.effective_mass_kg, 0.291)
  for (const invalid of [{ ...delivery, club }, { ...delivery, club: 'Driver' }])
    assert.throws(() => bakeImpact(stub, model, shot, invalid), RangeError)
})
