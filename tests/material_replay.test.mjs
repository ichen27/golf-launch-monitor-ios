import assert from 'node:assert/strict'
import test from 'node:test'
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { loadEngine, replay } from '../vision/material_replay.mjs'

const shot = {
  fps: 240, ball: 'golf', surface: 'wood',
  delivery: { club: '7 Iron', clubSpeed: 75, attack: -4, path: 0, face: 0,
    dynamicLoft: 24, side: 0, height: 0 },
  barrier: { normal: [-1, 0, 0], point: [2, 0, 0], material: 'pad' },
}
test('Reject missing delivery, unrecognized materials, substituted launch and camera clocks', async () => {
  for (const patch of [{ delivery: null }, { ball: 'test' }, { surface: 'unknown' },
    { barrier: {} }, { fps: 30 }, { launch: { speed: 120 } }])
    await assert.rejects(replay('', { ...shot, ...patch }), /240 Hz/)
})

test('Refuse unpinned sources before loading code, with no fallback', async t => {
  const root = mkdtempSync(join(tmpdir(), 'review-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const dir = join(root, 'packages/physics')
  mkdirSync(dir, { recursive: true })
  for (const name of [
    'air', 'compression', 'contact', 'curvature', 'engine', 'equipment', 'face', 'head',
    'setups', 'shaft', 'sole', 'terrain', 'turf',
  ])
    writeFileSync(join(dir, name + '.js'), 'throw Error("loaded")')
  await assert.rejects(replay(root, shot), /Unexpected Arc Lab/)
})

const checkout = process.env.ARC_MATERIAL_CHECKOUT
test('Playback uses the complete Arc Lab result for both balls', { skip: !checkout }, async () => {
  const golf = await replay(checkout, shot)
  const foam = await replay(checkout, { ...shot, ball: 'foam' })
  for (const run of [golf, foam]) {
    assert.equal(run.review_only, true)
    assert.equal(run.fps, 240)
    assert.equal(run.engine, 'arc-lab/materials-v2')
    assert.deepEqual(run.events.slice(0, 3).map(e => e.kind), ['club', 'barrier', 'ground'])
    assert.deepEqual(run.positions_m[0], [0, 0, 0])
    assert.equal(run.positions_m.length, Math.ceil(run.summary.restS * 240 - 1e-8) + 1)
    assert.ok(run.positions_m.every(([x]) => x <= 2 - run.properties.ball.radiusM + 1e-8))
  }
  assert.notEqual(golf.launch.speed, foam.launch.speed)
})

test('A golf calibration is forbidden on foam even before loading the engine', async () => {
  await assert.rejects(replay('', { ...shot, ball: 'foam', golfAero: {} }), /foam/)
})

test('Only bounded golf coefficients reach the pinned engine', { skip: !checkout }, async () => {
  const golfAero = { dragBase: 0.23, dragSpin: 0.18, dragSlow: 0.1, liftSpin: 1.6, liftLimit: 3 }
  for (const value of [null, [], { coefficients: Object.values(golfAero) },
    { ...golfAero, spinDecayPerS: 0.1 }, { ...golfAero, dragBase: NaN },
    { ...golfAero, liftLimit: Infinity }, { ...golfAero, dragSlow: -1 },
    { ...golfAero, liftSpin: '1.6' }, { ...golfAero, dragSpin: 100 }])
    await assert.rejects(replay(checkout, { ...shot, golfAero: value }), /Invalid golf calibration/)
  const normal = await replay(checkout, shot)
  const custom = await replay(checkout, { ...shot, golfAero })
  assert.deepEqual(custom.properties.ball.aero, { ...normal.properties.ball.aero, ...golfAero })
  assert.deepEqual(custom.launch, normal.launch)
  assert.notDeepEqual(custom.positions_m, normal.positions_m)
  assert.deepEqual((await replay(checkout, shot)).properties.ball, normal.properties.ball)
})

const outdoor = { ...shot, surface: 'fairway', barrier: null }
test('A study is exclusively for outdoor golf even before loading the engine', async () => {
  const input = { ...outdoor, golfStudy: {} }
  await assert.rejects(replay('', { ...input, golfAero: {} }), /Choose/)
  await assert.rejects(replay('', { ...input, ball: 'foam' }), /foam/)
  for (const patch of [{ surface: 'mat' }, { surface: 'wood' }, { barrier: shot.barrier }])
    await assert.rejects(replay('', { ...input, ...patch }), /outdoor/)
})

test('Study schema stays in Arc Lab and leaves the fairway control intact', { skip: !checkout }, async () => {
  const aero = { dragBase: 0.23, dragSpin: 0.18, dragSlow: 0.1, liftSpin: 1.6, liftLimit: 3 }
  for (const golfStudy of [null, [], { aero, launch: {} }, { tee: null }, { impact: null },
    { aero: { ...aero, dragSpin: -1 } }])
    await assert.rejects(replay(checkout, { ...outdoor, golfStudy }), RangeError)
  const before = await replay(checkout, outdoor)
  const custom = await replay(checkout, { ...outdoor, golfStudy: { aero } })
  assert.deepEqual(custom, await replay(checkout, { ...outdoor, golfAero: aero }))
  assert.deepEqual(custom.launch, before.launch)
  assert.notDeepEqual(custom.positions_m, before.positions_m)
  assert.deepEqual(await replay(checkout, outdoor), before)
})

test('Pair response, low-spin lift and shear remain separate in review exports', { skip: !checkout }, async () => {
  const impact = { iron: { depthM: 0.005, centerToeM: 0, centerUpM: 0,
    inertiaKgM2: [3e-4, 1.5e-4, 3e-4], normalResponse: { restitution: 0.87, ratePerMps: 0.004 } } }
  const aero = { dragBase: 0.23, dragSpin: 0.18, dragSlow: 0.1, liftSpin: 1.6,
    liftLimit: 3, liftLow: 2, liftScale: 0.03 }
  const tee = { restitution: 0.5, ratePerMps: 0.02, rollLossPerMps: 0.04, friction: 0.5,
    tangentialRestitution: 0.1, slipLossPerMps: 0.01, pitchPerMps: 0.02, shearPerMps2: 0.001 }
  const run = golfStudy => replay(checkout, { ...outdoor, golfStudy })
  const head = await run({ impact })
  const flight = await run({ impact, aero })
  const full = await run({ impact, aero, tee })
  assert.deepEqual(head.properties.club.material.normalResponse, impact.iron.normalResponse)
  assert.deepEqual(head.events[0], full.events[0])
  assert.notEqual(head.summary.carryM, flight.summary.carryM)
  for (const key of ['time', 'position', 'incoming', 'omegaIn'])
    assert.deepEqual(flight.events[1][key], full.events[1][key])
  assert.notDeepEqual(flight.events[1].outgoing, full.events[1].outgoing)
  await assert.rejects(run({ aero: { ...aero, liftScale: 0 } }), RangeError)
  await assert.rejects(run({ tee: { ...tee, shearPerMps2: -1 } }), RangeError)
  await assert.rejects(run({ impact: { iron: { ...impact.iron, stiffnessNPerM: 1e6 } } }), RangeError)
})

test('Equipment selection binds the entire delivery to one setup', { skip: !checkout }, async () => {
  const { exampleSetups: setups } = await loadEngine(checkout)
  const request = {
    ...outdoor,
    delivery: { ...outdoor.delivery, club: 'Driver', side: 12, height: 4 },
    golfStudy: { setups },
  }
  const [a, b] = setups
  const run = setupId => replay(checkout, { ...request, setupId })
  const first = await run(a.id)
  const second = await run(b.id)
  assert.equal(first.setupId, a.id)
  assert.equal(second.setupId, b.id)
  assert.notEqual(first.launch.speed, second.launch.speed)
  assert.deepEqual(first.properties.ball.material.compression, a.ball.compression)
  assert.deepEqual(first.properties.club.rotation.shaft, a.shaft)
  assert.deepEqual(first, await replay(checkout, { ...request, golfStudy: { setups: [a] } }))
  await assert.rejects(replay(checkout, request), /matching equipment/)
  await assert.rejects(run('unknown'), /matching equipment/)
  await assert.rejects(replay(checkout, { ...outdoor, golfStudy: { setups }, setupId: a.id }), /matching equipment/)
  await assert.rejects(replay(checkout, { ...outdoor, setupId: a.id }), /requires an equipment study/)
  await assert.rejects(replay(checkout, {
    ...request, setupId: a.id, golfStudy: { setups: [a, { ...b, ball: { ...b.ball, speed: 80 } }] },
  }), /Invalid equipment/)
})
