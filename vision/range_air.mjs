// A fitted response for normalized, still-air range replays. Only the
// initial ball state and the declared study can affect the air coefficients.
const clamp = (x, max = 1) => Math.max(-max, Math.min(x, max))
const drag = ['dragBase', 'dragSpin', 'dragSlow']
const lift = ['liftSpin', 'liftLow']

export function checkRangeAir(profile) {
  if (!profile || Object.keys(profile).length !== 2 ||
      profile.version !== 'normalized-range-air-v1' ||
      !Array.isArray(profile.coefficients) || profile.coefficients.length !== 90 ||
      profile.coefficients.some(row => !Array.isArray(row) || row.length !== 2 ||
        row.some(x => !Number.isFinite(x) || Math.abs(x) > 1)))
    throw RangeError('Expected 90 bounded drag and lift pairs for normalized-range-air-v1.')
  return profile.coefficients
}

export function multipliers(coefficients, { speed, loft, spin, axis }) {
  if (![speed, loft, spin, axis].every(Number.isFinite) || speed <= 0 ||
      spin < 0 || Math.abs(axis) > 180 || Math.abs(loft) > 90)
    throw RangeError('Invalid outgoing ball state.')
  const rad = Math.PI / 180
  const v = speed * 0.44704
  const ratio = spin * Math.PI / 30 * 0.021335 / v
  const z = Math.log1p(ratio / 0.05)
  const spacing = 2.25 / 8
  const basis = Array.from({ length: 9 }, (_, i) =>
    Math.exp(-0.5 * ((z - 0.5 - i * spacing) / (0.8 * spacing)) ** 2))
  // Cosine makes left and right curvature symmetric. Heading is immaterial.
  const s = clamp((v - 40) / 20, 1.25)
  const a = clamp((Math.sin(loft * rad) - 0.25) * 3)
  const cosine = Math.cos(axis * rad)
  const t = clamp((cosine - 0.9) * 3)
  const w = clamp((0.95 - cosine ** 2) * 3)
  let i = 0, d = 0, l = 0
  for (const term of [1, s, a, t, w, s*s, a*a, s*a, s*w, a*w]) {
    for (const weight of basis) {
      const [cd, cl] = coefficients[i++]
      d += term * weight * cd
      l += term * weight * cl
    }
  }
  return [Math.exp(clamp(d, 0.04)), Math.exp(clamp(l, 0.04))]
}

export function rangeAir(engine, options, coefficients) {
  const { ball } = options
  if (ball?.radiusM !== 0.021335 || ball.massKg !== 0.04593 ||
      options.air !== undefined || options.terrain !== undefined ||
      options.barrier != null || (options.heightM ?? 0) !== 0 ||
      !Object.hasOwn(ball.aero, 'liftLow'))
    throw RangeError('Expected a level, calm regulation ball study with an explicit low-spin fit.')

  // For a delivery this runs contact before compiling the flight, without
  // access to the comparison launch, landing point or any shot identifier.
  const { initial } = engine.createShot(options)
  const [dragScale, liftScale] = multipliers(coefficients, initial)
  const { transitionMps, spinDecayPerS, ...response } = ball.aero
  for (const k of drag) response[k] *= dragScale
  for (const k of lift) response[k] *= liftScale
  const { aero } = engine.golfWithAero(response)
  return { ...options, ball: { ...ball, aero: { ...aero, transitionMps, spinDecayPerS } } }
}
