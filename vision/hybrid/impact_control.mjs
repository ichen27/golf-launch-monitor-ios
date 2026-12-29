// Call the original, independent browser solver. Unsupported inputs stay visible
// in the denominator. This never screens the data used to fit a model.
import { readFileSync } from 'node:fs'
import { strike } from '../../course/range/impact.js'

const shots = JSON.parse(readFileSync(0, 'utf8'))
const outputs = shots.map(([club, speed, attack, path, face, loft, side, height]) => {
  try {
    const j = strike({ club, speed, attack, path, face, loft, side, height })
    return [j.speed, j.loft, j.direction, j.spin, j.axis]
  } catch (e) {
    if (!/^(Check the delivery|No forward contact|No airborne shot|Beyond the flight)/.test(e.message))
      throw e
    return Array(5).fill(null)
  }
})
process.stdout.write(JSON.stringify(outputs))
