// Thin, review-only bridge. Scene geometry goes in. Arc Lab owns the full
// contact, flight and ground calculation, including the sampling clock.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { equipmentStudy } from './equipment_study.mjs'

const modules = [
  'air.js', 'compression.js', 'contact.js', 'curvature.js', 'engine.js', 'equipment.js',
  'face.js', 'head.js', 'setups.js', 'shaft.js', 'sole.js', 'terrain.js', 'turf.js',
]
export const revision = 'eef856239b8ebe65d33ea343e26bac33f57e0f2b4dadb8ff8d364b75b22e61fb'

export function fingerprint(root) {
  const hash = createHash('sha256')
  for (const name of modules)
    hash.update(name + '\0').update(readFileSync(resolve(root, 'packages/physics', name))).update('\0')
  return hash.digest('hex')
}

export async function loadEngine(root) {
  if (fingerprint(root) !== revision) throw Error('Unexpected Arc Lab material engine revision.')
  return import(pathToFileURL(resolve(root, 'packages/physics/engine.js')))
}

export async function replay(root, input) {
  if (input.fps !== 240 || !input.delivery || input.launch !== undefined ||
      !['golf', 'foam'].includes(input.ball) ||
      !['fairway', 'mat', 'wood'].includes(input.surface) ||
      (input.barrier && !['pad', 'screen'].includes(input.barrier.material)))
    throw RangeError('Expected a 240 Hz material review with club inputs and known materials.')
  const study = input.golfStudy !== undefined
  if (study && input.golfAero !== undefined)
    throw RangeError('Choose a golf study or a separate aerodynamic calibration.')
  if ((study || input.golfAero !== undefined) && input.ball !== 'golf')
    throw RangeError('A golf calibration cannot be used for foam.')
  if (study && (input.surface !== 'fairway' || input.barrier != null))
    throw RangeError('Golf studies require outdoor fairway geometry without a barrier.')
  const engine = await loadEngine(root)
  const { simulateShot, golfWithAero, golfStudy } = engine
  const select = equipmentStudy(engine, input.golfStudy)
  if (!select && Object.hasOwn(input, 'setupId'))
    throw RangeError('A setupId requires an equipment study.')
  const setup = select?.(input.setupId, input.delivery.club)
  const { delivery, surface, barrier, heightM, terrain, fps } = input
  const ball = input.golfAero === undefined ? input.ball : golfWithAero(input.golfAero)
  const options = { delivery, ball, surface, barrier, heightM, terrain, fps }
  const result = simulateShot(study ? golfStudy(options, setup?.study ?? input.golfStudy) : options)
  if (setup) result.setupId = setup.id
  return { ...result, source_sha256: revision, review_only: true }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3) throw Error('Supply one trusted Arc Lab checkout.')
  const result = await replay(process.argv[2], JSON.parse(readFileSync(0, 'utf8')))
  process.stdout.write(JSON.stringify(result) + '\n')
}
