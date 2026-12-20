import test from 'node:test'
import assert from 'node:assert/strict'
import { replay } from '../vision/iron_replay.mjs'
import { strike } from '../vision/compliant_strike.mjs'

const d = {
  club: '7 Iron',
  clubSpeed: 78,
  attack: -4,
  path: -3,
  face: 1,
  dynamicLoft: 23,
  side: -8,
  height: 1,
}
const row = { id: 'a', view: 'trail', delivery: d, launch: { speed: 105, loft: 19 } }
const fitted = { id: 'a', delivery: { ...d, clubSpeed: 74, dynamicLoft: 25, side: -5, height: 3 } }
const fits = { combined: [fitted], optics_only: [fitted], launch_only: [fitted] }
test('every isolated change uses the same physical solver and profile', () => {
  const profile = { friction: 0.19 }
  const [s] = replay([row], fits, profile)
  for (const [mode, x] of Object.entries({
    baseline: d,
    combined: fitted.delivery,
    speed: { ...d, clubSpeed: 74 },
    loft: { ...d, dynamicLoft: 25 },
    strike: { ...d, side: -5, height: 3 },
  })) {
    assert.deepEqual(s[mode].delivery, x)
    assert.equal(s[mode].spin, strike(x, profile).spin)
    assert.equal(s[mode].axis, strike(x, profile).axis)
  }
})
test('rejects leaked references, changed path or reordered events', () => {
  for (const x of [
    { spin: 4210 },
    { reference: {} },
    { launch: { spin: 4000 } },
    { delivery: { ...d, spin: 0 } },
  ]) {
    assert.throws(() => replay([{ ...row, ...x }], fits, {}), /forbidden/)
  }
  assert.throws(() => replay([row], { ...fits, combined: [{ ...fitted, id: 'b' }] }, {}), /Unaligned/)
  assert.throws(
    () => replay([row], { ...fits, combined: [{ ...fitted, delivery: { ...d, path: 2 } }] }, {}),
    /Unexpected/,
  )
  assert.throws(() => replay([row, row], fits, {}), /Duplicate/)
})
test('a missing delivery stays in the replay as an abstention', () => {
  const missing = [{ id: 'a', delivery: null }]
  const [p] = replay(
    [{ ...row, delivery: null, launch: null }],
    { combined: missing, optics_only: missing, launch_only: missing },
    {},
  )
  assert.equal(p.baseline, null)
  assert.equal(p.combined, null)
})
