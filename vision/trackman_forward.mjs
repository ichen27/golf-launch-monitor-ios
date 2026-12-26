// Each simulation sees either a launch or a delivery. No endpoints enter this bridge.
import { readFileSync } from 'node:fs'
import { loadEngine, revision } from './material_replay.mjs'

const { createShot, golfStudy, simulateShot } = await loadEngine(process.argv[2])
const { requests, study: profile } = JSON.parse(readFileSync(0, 'utf8'))
const defaults = { fps: 240, ball: 'golf', surface: 'fairway' }
let study = profile
let withGeometry
const flight = {}
// Validate both profiles before any jobs, including launch-only batches.
if (study !== undefined) {
  const probe = {
    ...defaults,
    delivery: {
      club: '7 Iron', clubSpeed: 81, dynamicLoft: 25, attack: -4,
      path: 0, face: 0, side: 0, height: 0,
    },
  }
  if (profile && Object.hasOwn(profile, 'impactWithGeometry')) {
    const { impactWithGeometry, ...base } = profile
    if (!Object.hasOwn(base, 'impact')) throw Error('Geometry study requires a base impact profile.')
    study = base
    withGeometry = { ...base, impact: impactWithGeometry }
  }
  golfStudy(probe, study)
  if (withGeometry) {
    golfStudy(probe, withGeometry)
    for (const family of ['iron', 'wood'])
      if (Object.hasOwn(study.impact, family) !== Object.hasOwn(withGeometry.impact, family))
        throw Error('Impact profiles must cover identical club families.')
    const { byClub: regular = {} } = study.impact
    const { byClub: alternate = {} } = withGeometry.impact
    if (Object.keys(regular).length !== Object.keys(alternate).length ||
        Object.keys(regular).some((name) => !Object.hasOwn(alternate, name)))
      throw Error('Impact profiles must cover identical club overrides.')
  }
  for (const key of ['aero', 'tee', 'ballProperties']) if (key in study) flight[key] = study[key]
}

// Match the raw input checks in trackman_inputs.py, also for direct bridge calls.
function hasGeometry(lie, radius) {
  return Number.isFinite(lie) && lie >= 20 && lie <= 90 &&
    Number.isFinite(radius) && radius >= 0.25 && radius <= 3
}

const simulations = requests.map((request) => {
  const keys = Object.keys(request)
  if (keys.length !== 1 || !['delivery', 'launch'].includes(keys[0]))
    throw Error('Supply a single launch or delivery.')
  let options = { ...request, ...defaults }
  if (request.delivery) {
    // Arc Lab receives its usual delivery and a single validated impact law.
    const { dynamicLie, swingRadius, ...delivery } = request.delivery
    options.delivery = delivery
    const chosen = withGeometry && hasGeometry(dynamicLie, swingRadius) ? withGeometry : study
    if (chosen !== undefined) options = golfStudy(options, chosen)
  } else if (Object.keys(flight).length) {
    options = golfStudy(options, flight)
  }
  try {
    return { ...simulateShot(options), velocity: createShot(options).state.velocity }
  } catch (error) {
    if (request.delivery && error instanceof RangeError &&
        ['Check club, strike and delivery inputs.',
          'No forward contact. Reduce dynamic loft or steepness.',
          'Ground contact stopped the club before ball impact.',
          'Contact requires an approaching sphere.'].includes(error.message)) return null
    throw error
  }
})
process.stdout.write(JSON.stringify({ revision, simulations }))
