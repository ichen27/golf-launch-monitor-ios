// Thin, review-only bridge. Scene geometry goes in. Arc Lab owns the full
// contact, flight and ground calculation, including the sampling clock.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const modules = ['air.js', 'contact.js', 'engine.js', 'equipment.js', 'terrain.js']
const revision = '730fc37d2ec956b19c1d4c8257b2fcc47382a20c60a9a281201d8856bd3ebe5a'

export function fingerprint(root) {
  const hash = createHash('sha256')
  for (const name of modules)
    hash.update(name + '\0').update(readFileSync(resolve(root, 'packages/physics', name))).update('\0')
  return hash.digest('hex')
}

export async function replay(root, input) {
  if (input.fps !== 240 || !input.delivery || input.launch !== undefined ||
      !['golf', 'foam'].includes(input.ball) ||
      !['fairway', 'mat', 'wood'].includes(input.surface) ||
      (input.barrier && !['pad', 'screen'].includes(input.barrier.material)))
    throw RangeError('Expected a 240 Hz material review with club inputs and known materials.')
  if (fingerprint(root) !== revision) throw Error('Unexpected Arc Lab material engine revision.')
  const { simulateShot } = await import(pathToFileURL(resolve(root, 'packages/physics/engine.js')))
  const { delivery, ball, surface, barrier, heightM, terrain, fps } = input
  const result = simulateShot({ delivery, ball, surface, barrier, heightM, terrain, fps })
  return { ...result, source_sha256: revision, review_only: true }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3) throw Error('Supply one trusted Arc Lab checkout.')
  const result = await replay(process.argv[2], JSON.parse(readFileSync(0, 'utf8')))
  process.stdout.write(JSON.stringify(result) + '\n')
}
