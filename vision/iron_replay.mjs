// Same contact profile for the original delivery, the complete update, and
// paired sensitivity checks. This step has no access to measured spin.
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { strike } from './compliant_strike.mjs'

function predict(delivery, profile) {
  if (!delivery) return null
  const { spin, axis } = strike(delivery, profile)
  return { delivery, spin, axis }
}
export function replay(rows, fits, profile) {
  const keys = rows.map((r) => r.id)
  if (!keys.length || new Set(keys).size !== keys.length) throw Error('Duplicate or empty inputs')
  const modes = ['combined', 'optics_only', 'launch_only']
  for (const m of modes) {
    if (fits[m].length !== keys.length || fits[m].some((r, i) => r.id !== keys[i]))
      throw Error('Unaligned delivery estimates')
  }
  return rows.map((r, i) => {
    const { id, view, delivery } = r
    if ('reference' in r || 'spin' in r || 'spin' in (r.launch ?? {}) || 'spin' in (r.delivery ?? {}))
      throw Error('Labels forbidden in replay inputs')
    const out = { id, view, baseline: fits.optics_only[i].delivery ? predict(delivery, profile) : null }
    for (const m of modes) out[m] = predict(fits[m][i].delivery, profile)
    const change = out.combined?.delivery
    if (change) {
      for (const key of ['club', 'path', 'attack', 'face'])
        if (delivery[key] !== change[key]) throw Error('Unexpected change to ' + key)
      for (const [k, fields] of Object.entries({
        strike: ['height', 'side'],
        loft: ['dynamicLoft'],
        speed: ['clubSpeed'],
      })) {
        const modified = { ...delivery }
        for (const f of fields) modified[f] = change[f]
        out[k] = predict(modified, profile)
      }
    }
    return out
  })
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [root, out] = process.argv.slice(2)
  const load = (k) => JSON.parse(readFileSync(resolve(root, k + '.json'), 'utf8'))
  const scores = replay(load('blind'), load('frozen'), load('guarded'))
  writeFileSync(out, JSON.stringify(scores, null, 2) + '\n', { flag: 'wx' })
}
