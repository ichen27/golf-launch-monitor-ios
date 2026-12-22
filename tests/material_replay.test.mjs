import assert from 'node:assert/strict'
import test from 'node:test'
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { replay } from '../vision/material_replay.mjs'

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
  for (const name of ['engine', 'air', 'equipment', 'contact', 'terrain'])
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
    assert.equal(run.engine, 'arc-lab/materials-v1')
    assert.deepEqual(run.events.slice(0, 3).map(e => e.kind), ['club', 'barrier', 'ground'])
    assert.deepEqual(run.positions_m[0], [0, 0, 0])
    assert.equal(run.positions_m.length, Math.ceil(run.summary.restS * 240 - 1e-8) + 1)
    assert.ok(run.positions_m.every(([x]) => x <= 2 - run.properties.ball.radiusM + 1e-8))
  }
  assert.notEqual(golf.launch.speed, foam.launch.speed)
})
