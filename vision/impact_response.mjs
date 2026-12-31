// Optional private replay calibration. Compile bounded material changes from
// a single delivery before the pinned Arc Lab solver resolves the collision.
import { createHash } from 'node:crypto'

const fields = ['club', 'clubSpeed', 'attack', 'path', 'face', 'dynamicLoft', 'side', 'height']
const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v))
const object = v => v && Object.getPrototypeOf(v) === Object.prototype
const exact = (v, keys) => object(v) && Object.keys(v).length === keys.length &&
  keys.every(k => Object.hasOwn(v, k))

export function studyDigest(study) {
  return createHash('sha256').update(JSON.stringify(study)).digest('hex')
}

export function checkImpactResponse(study, file) {
  if (!exact(file, ['version', 'studyDigest', 'byClub']) ||
      file.version !== 'impact-response-v1' ||
      !exact(study?.impact, ['byClub']) || !object(study.impact.byClub) ||
      study.setups !== undefined || study.impactWithGeometry !== undefined ||
      study.setupClub !== undefined || file.studyDigest !== studyDigest(study))
    throw RangeError('Expected impact-response-v1 for the supplied single-setup golf study.')
  const heads = study.impact.byClub
  if (!Object.keys(heads).length || !exact(file.byClub, Object.keys(heads)))
    throw RangeError('Impact response must cover exactly the study clubs.')
  for (const [club, model] of Object.entries(file.byClub)) {
    const head = heads[club]
    const node = head?.faceMap?.nodes?.[0]?.[0]
    if (!head?.normalResponse || !head.strike?.tangent ||
        ![node?.shearCoupling, node?.pressureToeM, node?.pressureUpM].every(Number.isFinite) ||
        !exact(model, ['referenceLoft', 'coefficients']) ||
        !Number.isFinite(model.referenceLoft) || model.referenceLoft < 0 || model.referenceLoft > 70 ||
        !Array.isArray(model.coefficients) || model.coefficients.length !== 5 ||
        model.coefficients.some(row => !Array.isArray(row) || row.length !== 17 ||
          row.some(x => !Number.isFinite(x) || Math.abs(x) > 5)))
      throw RangeError('Expected a mapped impact study and five bounded rows of 17 coefficients.')
  }
  return file.byClub
}

// Project relative translation into the local face frame. The coefficient
// order and units are part of the versioned format in docs/IMPACT-RESPONSE.md.
export function terms(d, referenceLoft) {
  if (!exact(d, fields) || fields.slice(1).some(k => !Number.isFinite(d[k])))
    throw RangeError('Impact response requires a club and seven finite delivery values.')
  const rad = Math.PI / 180
  const v = d.clubSpeed * 0.44704, a = d.attack * rad, l = d.dynamicLoft * rad
  const yaw = (d.face - d.path) * rad, fwd = Math.cos(a) * Math.cos(yaw)
  const normal = clamp(fwd * Math.cos(l) + Math.sin(a) * Math.sin(l), -1, 1)
  const n = (v * normal - 30) / 6
  const t = -v * Math.cos(a) * Math.sin(yaw) / 3
  const r = (v * (fwd * Math.sin(l) - Math.sin(a) * Math.cos(l)) - 12) / 4
  const x = d.side / 12, z = d.height / 7
  const g = (d.attack + 2) / 4, j = (d.dynamicLoft - referenceLoft) / 5
  const o = (Math.acos(normal) / rad - referenceLoft - 3) / 6
  return [1, Math.tanh(g), Math.tanh(j), Math.tanh(t), Math.tanh(n), Math.tanh(z),
    g, j, g * j, n, o, r, x * x - 0.6, z * z - 0.6, x, x * z, z].map(u => clamp(u, -2.7, 2.7))
}

export function impactResponse(options, models) {
  const { delivery: d, head, faceMaterial } = options
  if (!Object.hasOwn(models, d.club))
    throw RangeError('Missing impact response for this club.')
  const { referenceLoft, coefficients } = models[d.club]
  const basis = terms(d, referenceLoft)
  const [bounce, slip, shear, toe, high] = coefficients.map(row =>
    row.reduce((sum, value, i) => sum + value * basis[i], 0))
  const { tangent, facePatch } = head
  const { normalResponse } = faceMaterial
  if (![tangent.up, tangent.shearCoupling, facePatch.pressureToeM,
    facePatch.pressureUpM, normalResponse.restitution].every(Number.isFinite))
    throw RangeError('Impact response needs a pressure and shear map.')
  const updated = (x, change, limit, low, high) =>
    clamp(x + clamp(change, -limit, limit), Math.min(low, x), Math.max(high, x))
  const shearCoupling = updated(tangent.shearCoupling, shear, 0.18, -0.5, 0.5)
  const patch = {
    ...facePatch, shearCoupling,
    pressureToeM: facePatch.pressureToeM + clamp(toe, -1.2, 1.2) / 1000,
    pressureUpM: facePatch.pressureUpM + clamp(high, -1.2, 1.2) / 1000,
  }
  if (Math.hypot(patch.pressureToeM, patch.pressureUpM) > 0.004)
    throw RangeError('Impact response exceeds the 4 mm pressure offset limit.')
  const up = updated(tangent.up, slip, 0.36, -0.9, 0.9)
  const restitution = updated(normalResponse.restitution, bounce, 0.14, 0.5, 1)
  return {
    ...options,
    head: { ...head, facePatch: patch, tangent: { ...tangent, up, shearCoupling } },
    faceMaterial: { ...faceMaterial, normalResponse: { ...normalResponse, restitution } },
  }
}
