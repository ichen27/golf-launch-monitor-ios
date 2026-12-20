import assert from 'node:assert/strict'
import test from 'node:test'
import {
  checkOrder,
  estimate,
  evaluate,
  predict,
  profiles,
  rankSession,
  stats,
} from '../vision/spin_study.mjs'

const delivery = {
  club: '7 Iron',
  clubSpeed: 76,
  dynamicLoft: 24,
  attack: -4,
  path: 0,
  face: 1,
  side: 2,
  height: -1,
}
const reference = { spin: 4000, axis: 179, speed: 100, loft: 18, direction: 1 }
const row = {
  id: 'p',
  day: '2026-02-02',
  delivery,
  clip: { club: '7 iron', orientation: 'wide' },
  phone: reference,
}
const frozen = { split: { ids: ['z'], lastDay: '2026-01-30' }, profile: {}, weights: [4100, 0] }
const base = { strike: () => ({ ...reference, axis: -179 }) }

test('sessions, identities and labels cannot cross into future prediction', () => {
  for (const change of [{ id: 'z' }, { day: '2026-01-30' }, { day: '2026-02-30' }, { reference }]) {
    assert.throws(() => predict([{ ...row, ...change }], frozen, base))
  }
  assert.throws(() => checkOrder([row, row]))
  assert.throws(() => evaluate([row], [{ ...row, day: '2026-03-02', reference }]))
})

test('no club delivery or selected club mismatch keeps the correct coverage', () => {
  const [a, b] = predict(
    [
      { ...row, delivery: null },
      { ...row, id: 'b', clip: { club: '4 iron' } },
    ],
    frozen,
    base,
  )
  assert.equal(a.reason, 'missing delivery')
  assert.equal(a.proposed.spin, 4100)
  assert.equal(a.contact, undefined)
  assert.equal(b.phoneReason, 'club mismatch')
  assert.equal(b.proposed, undefined)
  assert.ok(b.contact.spin > 0)
  const [c] = predict([{ ...row, phone: null }], frozen, base)
  assert.ok(c.phoneReason)
  assert.equal(c.proposed, undefined)
  assert.equal(estimate({ speed: null, loft: 0 }, frozen.weights), null)
})

test('phone estimator has no dependency on monitor delivery or current spin', () => {
  const [a] = predict([row], frozen, base)
  const [b] = predict(
    [{ ...row, phone: { ...reference, spin: 8700 }, delivery: { ...delivery, attack: 1 } }],
    frozen,
    base,
  )
  assert.equal(a.proposed.spin, b.proposed.spin)
  assert.notEqual(a.contact.spin, b.contact.spin)
  assert.equal(a.proposed.axis, reference.axis)
  assert.equal(a.current.spin, 4000)
})

test('axis error wraps, missing references stay absent, percentile interpolates', () => {
  const r = predict([row], frozen, base)
  const e = evaluate(r, [{ ...row, reference }]).all
  assert.equal(e.delivery.baseline.axis.mae, 2)
  assert.equal(e.phone.candidate.spin.bias, 100)
  assert.equal(e.phone.candidate.spin.n, 1)
  assert.equal(
    evaluate(r, [{ ...row, reference: { ...reference, spin: null } }]).all.delivery.baseline.spin.n,
    0,
  )
  assert.equal(stats([-10, 0]).p95, 9.5)
  assert.throws(() => stats([NaN]))
})

test('worst session and launch budgets constrain profile choice', () => {
  assert.equal(new Set([...profiles()].map((x) => JSON.stringify(x))).size, 420)
  const result = (rpm, loft) =>
    Object.fromEntries(
      Object.keys(reference).map((k) => [k, { n: 4, mae: k === 'spin' ? rpm : k === 'loft' ? loft : 2 }]),
    )
  const a = { baseline: result(1000, 1), candidate: result(600, 1.2) }
  const b = { baseline: result(400, 1), candidate: result(600, 1.8) }
  assert.deepEqual(rankSession([a, b]), [1, 1.5, 1.05])
  b.baseline.spin.n = 5
  assert.throws(() => rankSession([a, b]), /Coverage/)
})
