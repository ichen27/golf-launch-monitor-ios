// Thin, review-only bridge. Scene geometry goes in. Arc Lab owns the full
// contact, flight and ground calculation, including the sampling clock.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const modules = ['air.js', 'contact.js', 'engine.js', 'equipment.js', 'head.js', 'terrain.js']
const revision = 'd2c2092d1e6b859474672e420017a93871dc4dc5f7c312b0dd954001a83ee35f'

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
  if (input.golfAero !== undefined && input.ball !== 'golf')
    throw RangeError('A golf calibration cannot be used for foam.')
  if (fingerprint(root) !== revision) throw Error('Unexpected Arc Lab material engine revision.')
  const { simulateShot, golfWithAero } = await import(pathToFileURL(resolve(root, 'packages/physics/engine.js')))
  const { delivery, surface, barrier, heightM, terrain, fps } = input
  const ball = input.golfAero === undefined ? input.ball : golfWithAero(input.golfAero)
  const result = simulateShot({ delivery, ball, surface, barrier, heightM, terrain, fps })
  return { ...result, source_sha256: revision, review_only: true }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3) throw Error('Supply one trusted Arc Lab checkout.')
  const result = await replay(process.argv[2], JSON.parse(readFileSync(0, 'utf8')))
  process.stdout.write(JSON.stringify(result) + '\n')
}
