// Each simulation sees either a launch or a delivery. No endpoints enter this bridge.
import { readFileSync } from 'node:fs'
import { loadEngine, revision } from './material_replay.mjs'

const { createShot, golfStudy, simulateShot } = await loadEngine(process.argv[2])
const { requests, study } = JSON.parse(readFileSync(0, 'utf8'))
// Validate even an impact-only profile in batches with no club delivery.
const flight = {}
if (study !== undefined) {
  golfStudy({ delivery: { club: '7 Iron' } }, study)
  for (const key of ['aero', 'tee']) if (key in study) flight[key] = study[key]
}
const simulations = requests.map((request) => {
  const keys = Object.keys(request)
  if (keys.length !== 1 || !['delivery', 'launch'].includes(keys[0]))
    throw Error('Supply a single launch or delivery.')
  let options = { ...request, fps: 240, ball: 'golf', surface: 'fairway' }
  if (study !== undefined) {
    if (request.delivery) options = golfStudy(options, study)
    else if (Object.keys(flight).length) options = golfStudy(options, flight)
  }
  try {
    return { ...simulateShot(options), velocity: createShot(options).state.velocity }
  } catch (error) {
    if (request.delivery && error instanceof RangeError &&
        error.message === 'Check club, strike and delivery inputs.') return null
    throw error
  }
})
process.stdout.write(JSON.stringify({ revision, simulations }))
