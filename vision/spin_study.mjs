// Seven-iron development study. Fit, predict and score run as separate processes.
// No camera model training. The trajectory exporter needs only the contact profile.
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { strike } from './compliant_strike.mjs'

const fields = ['spin', 'axis', 'speed', 'loft', 'direction']
const mean = (xs) => xs.reduce((a, b) => a + b, 0) / xs.length
const read = (file) => JSON.parse(readFileSync(file, 'utf8'))
const digest = (file) => createHash('sha256').update(readFileSync(file)).digest('hex')
const save = (file, data) => writeFileSync(file, JSON.stringify(data, null, 2) + '\n', { flag: 'wx' })

export function stats(errors) {
  if (!errors.length) return { n: 0 }
  if (!errors.every(Number.isFinite)) throw Error('Invalid error')
  const a = errors.map(Math.abs).sort((a, b) => a - b)
  const percentile = (p) => {
    const q = p * (a.length - 1),
      i = Math.floor(q)
    return a[i] + (q - i) * (a[Math.ceil(q)] - a[i])
  }
  return {
    n: a.length,
    mae: mean(a),
    bias: mean(errors),
    p90: percentile(0.9),
    p95: percentile(0.95),
    max: a.at(-1),
  }
}

function error(field, estimate, reference) {
  const d = estimate - reference
  return field === 'axis' ? d - 360 * Math.round(d / 360) : d
}

function score(rows, column) {
  return Object.fromEntries(
    fields.map((k) => [
      k,
      stats(
        rows
          .filter((r) => Number.isFinite(r[column]?.[k]) && Number.isFinite(r.reference[k]))
          .map((r) => error(k, r[column][k], r.reference[k])),
      ),
    ]),
  )
}

function eligible(rows, base) {
  return rows.map(({ delivery, ...row }) => {
    if (delivery == null) return { ...row, reason: 'missing delivery' }
    if (delivery.club !== '7 Iron') throw Error('Only seven irons')
    if (
      !['clubSpeed', 'attack', 'dynamicLoft', 'path', 'face', 'side', 'height'].every((k) =>
        Number.isFinite(delivery[k]),
      )
    )
      return { ...row, reason: 'missing delivery' }
    try {
      return { ...row, delivery, arc: base.strike(delivery) }
    } catch (e) {
      if (!(e instanceof RangeError)) throw e
      return { ...row, reason: 'outside Arc envelope' }
    }
  })
}

function contactScores(rows, profile) {
  return score(
    rows.map((r) => ({ ...r, candidate: strike(r.delivery, profile) })),
    'candidate',
  )
}

// Small fixed family. Regularize against extrapolation with a through-origin
// speed term and bounded, dimensionless launch angle feature.
function features({ speed, loft }) {
  if (!Number.isFinite(speed) || speed <= 0 || speed > 200 || !Number.isFinite(loft) || loft < 0 || loft > 70)
    return null
  const v = speed / 100
  return [v, v * Math.max(-2, Math.min(2, (loft - 18) / 10))]
}

export function estimate(input, weights) {
  const x = features(input)
  if (!x) return null
  return Math.max(0, Math.min(14000, weights[0] * x[0] + weights[1] * x[1]))
}

function fitLaunch(rows, penalty) {
  let a = 0,
    b = 0,
    c = penalty,
    d = 0,
    e = 0
  for (const { reference: r } of rows) {
    if (!features(r) || !Number.isFinite(r.spin)) continue
    const [x, y] = features(r)
    a += x * x
    b += x * y
    c += y * y
    d += x * r.spin
    e += y * r.spin
  }
  if (!(a * c > b * b)) throw Error('Degenerate training set')
  return [(d * c - e * b) / (a * c - b * b), (e * a - d * b) / (a * c - b * b)]
}

function cost(s) {
  // Put each launch error on a common scale. Spin is primary.
  return s.spin.mae + 100 * s.speed.mae + 250 * s.loft.mae + 70 * s.axis.mae + 200 * s.direction.mae
}

export function checkOrder(rows, prior = [], lastDay = '') {
  if (!rows.length) throw Error('Empty sample')
  const used = new Set(prior)
  for (const { day, id } of rows) {
    if (
      typeof id !== 'string' ||
      !id ||
      used.has(id) ||
      !/^\d{4}-\d{2}-\d{2}$/.test(day) ||
      !Number.isFinite(Date.parse(day)) ||
      new Date(day).toISOString().slice(0, 10) !== day ||
      day <= lastDay
    )
      throw Error('Duplicate or overlapping observations')
    used.add(id)
  }
  return {
    ids: [...used],
    lastDay: rows
      .map((r) => r.day)
      .sort()
      .at(-1),
  }
}

export function* profiles() {
  for (const friction of [0.105, 0.14, 0.18, 0.23, 0.32])
    for (const shearRatio of [0.035, 0.075, 0.135, 0.22, 0.35, 0.55, 0.8])
      for (const shearDamping of [0.04, 0.16, 0.35, 0.65])
        for (const lossScale of [0.75, 1, 1.25]) {
          const profile = { friction, shearRatio, shearDamping, lossScale }
          yield profile
        }
}

function fit(train, dev, base) {
  const first = checkOrder(train)
  const split = checkOrder(dev, first.ids, first.lastDay)
  const complete = (rows) =>
    eligible(rows, base).filter((r) => r.arc && fields.every((k) => Number.isFinite(r.reference[k])))
  const a = complete(train),
    b = complete(dev)
  if (!a.length || !b.length) throw Error('Need complete labels')
  const grid = []
  for (const profile of profiles()) {
    const metrics = contactScores(a, profile)
    grid.push({ profile, loss: cost(metrics), mae: metrics.spin.mae })
  }
  const shortlist = [{}, ...['mae', 'loss'].map((k) => grid.reduce((x, y) => (y[k] < x[k] ? y : x)).profile)]
  const finalists = shortlist.map((profile) => ({
    profile,
    train: contactScores(a, profile),
    dev: contactScores(b, profile),
  }))
  const best = finalists.reduce((x, y) => (cost(y.dev) < cost(x.dev) ? y : x))
  const launch = [0.1, 1, 10, 100, 1e6].map((penalty) => {
    const weights = fitLaunch(train, penalty)
    const errors = dev
      .map((r) => r.reference)
      .filter((r) => features(r) && Number.isFinite(r.spin))
      .map((r) => estimate(r, weights) - r.spin)
    return { penalty, weights, dev: stats(errors) }
  })
  if (!launch[0].dev.n) throw Error('No launch comparisons')
  return {
    split,
    profile: best.profile,
    weights: launch.reduce((x, y) => (y.dev.mae < x.dev.mae ? y : x)).weights,
    gridSize: grid.length,
    control: { train: score(a, 'arc'), dev: score(b, 'arc') },
    finalists,
    launch,
  }
}

export function predict(rows, frozen, base) {
  checkOrder(rows, frozen.split.ids, frozen.split.lastDay)
  if (rows.some((r) => 'reference' in r)) throw Error('Labels forbidden during prediction')
  return eligible(rows, base).map((r) => {
    const out = { id: r.id, day: r.day, reason: r.reason, arc: r.arc }
    if (r.arc) {
      const { diagnostics, ...shot } = strike(r.delivery, frozen.profile)
      out.contact = shot
      out.contactMs = diagnostics.contact_ms
    }
    if (r.clip) {
      out.view = r.clip.orientation
      if (r.clip.club !== '7 iron') out.phoneReason = 'club mismatch'
      else {
        const p = r.phone,
          spin = p && estimate(p, frozen.weights)
        if (!Number.isFinite(spin)) out.phoneReason = 'missing or invalid launch'
        else if (!Number.isFinite(p.spin)) out.phoneReason = 'missing baseline spin'
        else {
          out.current = p
          out.proposed = { ...p, spin }
        }
      }
    } else out.phoneReason = 'no paired clip'
    return out
  })
}

function compare(rows, a, b) {
  const paired = rows.filter(
    (r) => Number.isFinite(r[a]?.spin) && Number.isFinite(r[b]?.spin) && Number.isFinite(r.reference.spin),
  )
  const gain = paired.map(
    (r) => Math.abs(r[a].spin - r.reference.spin) - Math.abs(r[b].spin - r.reference.spin),
  )
  return {
    attempts: rows.length,
    baseline: score(paired, a),
    candidate: score(paired, b),
    wins: gain.filter((x) => x > 0).length,
    within500: [a, b].map(
      (name) => paired.filter((r) => Math.abs(r[name].spin - r.reference.spin) <= 500).length,
    ),
  }
}

export function evaluate(predictions, labels) {
  checkOrder(predictions)
  checkOrder(labels)
  const refs = new Map(labels.map((r) => [r.id, r]))
  if (refs.size !== predictions.length) throw Error('Unpaired observations')
  const joined = predictions.map((r) => {
    const ref = refs.get(r.id)
    if (!ref || ref.day !== r.day || !ref.reference) throw Error('Missing reference')
    return { ...r, reference: ref.reference }
  })
  const group = (rows) => ({
    delivery: compare(rows, 'arc', 'contact'),
    phone: compare(rows, 'current', 'proposed'),
  })
  const days = [...new Set(joined.map((r) => r.day))]
  return {
    all: group(joined),
    days: Object.fromEntries(days.map((d) => [d, group(joined.filter((r) => r.day === d))])),
    joined,
  }
}

// Exploratory check after the first replay. Select using earlier sessions only.
const limits = { speed: 1, loft: 0.4, direction: 0.5, axis: 1.5 }

export function rankSession(scores) {
  const ratios = scores.map(({ baseline: a, candidate: b }) => {
    if (!a.spin.n || a.spin.n !== b.spin.n || !Number.isFinite(b.spin.mae)) throw Error('Coverage mismatch')
    return b.spin.mae / Math.max(1, a.spin.mae)
  })
  const loss = scores.flatMap(({ baseline: a, candidate: b }) =>
    Object.entries(limits).map(([k, budget]) => {
      if (a[k].n !== a.spin.n || b[k].n !== a.spin.n) throw Error('Missing launch')
      return (b[k].mae - a[k].mae) / budget - 1
    }),
  )
  if (!scores.length || !loss.every(Number.isFinite)) throw Error('Empty or invalid session')
  return [Math.max(0, ...loss), Math.max(...ratios), ratios.reduce((a, b) => a + b, 0) / ratios.length]
}

function compareRank(a, b) {
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] - b[i]
  return 0
}

export function sessionFit(earlier, selection, base) {
  const first = checkOrder(earlier)
  const split = checkOrder(selection, first.ids, first.lastDay)
  const rows = [...earlier, ...selection].filter((r) =>
    ['spin', 'speed', 'axis', 'loft', 'direction'].every((k) => Number.isFinite(r.reference[k])),
  )
  const blind = rows.map(({ id, day, delivery }) => ({ id, day, delivery }))
  const days = [...new Set(rows.map((r) => r.day))].sort()
  if (days.length < 2) throw Error('Need multiple complete days')
  const best = Array.from({ length: days.length }, () => null)
  const viable = days.map(() => 0)
  for (const profile of profiles()) {
    const pred = predict(blind, { profile, split: { ids: [], lastDay: '' } }, base)
    const runs = evaluate(pred, rows).days
    const scores = days.map((d) => runs[d].delivery)
    for (let i = 0; i < days.length; i++) {
      const rank = rankSession(scores.slice(0, i + 1))
      if (!rank[0]) viable[i]++
      if (!best[i] || compareRank(rank, best[i].rank) < 0)
        best[i] = { profile, rank, through: days[i], next: scores[i + 1], observed: scores[i] }
    }
  }
  return { split, profile: best.at(-1).profile, days, viable, best }
}

async function main([mode, dir, checkout]) {
  const file = (k) => resolve(dir, k + '.json')
  if (mode === 'score') return save(file('results'), evaluate(read(file('predictions')), read(file('key'))))
  if (mode === 'rescore') return save(file('recheck'), evaluate(read(file('retry')), read(file('key'))))
  const path = resolve(checkout, 'src/impact.js')
  const base = await import(pathToFileURL(path).href)
  const hashes = [
    path,
    import.meta.url,
    new URL('compliant_strike.mjs', import.meta.url),
    new URL('../course/range/freeHead.js', import.meta.url),
    new URL('../course/range/impact.js', import.meta.url),
  ].map((x) => digest(typeof x === 'string' && x.startsWith('file:') ? new URL(x) : x))
  if (mode === 'fit') {
    const frozen = fit(read(file('train')), read(file('dev')), base)
    save(file('frozen'), { hashes, ...frozen })
    save(file('contact'), frozen.profile)
  } else if (mode === 'sessions') {
    const report = sessionFit(read(file('train')), read(file('dev')), base)
    save(file('sessions'), { hashes, ...report })
    save(file('guarded'), report.profile)
  } else if (mode === 'predict' || mode === 'retry') {
    const frozen = read(file('frozen'))
    if (JSON.stringify(hashes) !== JSON.stringify(frozen.hashes)) throw Error('Solver changed since fitting')
    if (mode === 'retry') {
      const revised = read(file('sessions'))
      if (
        JSON.stringify(revised.hashes) !== JSON.stringify(hashes) ||
        JSON.stringify(frozen.split) !== JSON.stringify(revised.split)
      )
        throw Error('Mismatched session study')
      frozen.profile = revised.profile
    }
    save(file(mode === 'retry' ? 'retry' : 'predictions'), predict(read(file('inputs')), frozen, base))
  } else throw Error('Use fit, predict, score, sessions, retry or rescore')
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  await main(process.argv.slice(2))
