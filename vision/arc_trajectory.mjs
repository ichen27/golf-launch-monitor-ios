// Pass a trusted Arc Lab checkout with npm ci already installed. The rig uses
// Y-up velocity. Arc Lab and all position, contact and impulse vectors use
// [forward, right, up]. Time is measured in seconds from ball contact.
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const air = { density: 1.184, windFactor: () => 1 }
const settings = physics => ({ ...physics.initial, engine: 'Dimple', wind: 0, surface: 'Fairway' })
const lastRigTick = 592

function checkTiming({ fps, impact }) {
  if (fps !== 240 || !Number.isInteger(impact) || impact < 0 || impact >= lastRigTick)
    throw RangeError('Expected a 240 Hz rig and an integer impact tick in 0..591')
}

function bakeFlight(physics, shot, airborne, velocity, launch) {
  const { fps, impact } = shot
  const { sample, yard, ballMass, ballRadius } = physics
  const [forward, up, right] = velocity
  const input = airborne.input
  // Preserve flight to first landing, replace the default one-hop tail.
  const flight = physics.groundShot(input, airborne)
  if (!Number.isFinite(flight.end.t) || flight.end.t <= flight.hang || flight.end.speed !== 0)
    throw RangeError('Expected a complete trajectory to rest')
  const at = (seconds) => {
    const { x, y, z } = sample(flight.path, seconds)
    if (![x, y, z].every(Number.isFinite)) throw RangeError('Invalid Arc Lab sample')
    return [x, y, z]
  }
  const restTick = impact + Math.ceil(flight.end.t * fps)
  const positions = Array.from({ length: Math.max(restTick, lastRigTick) + 1 }, (_, tick) =>
    tick <= impact ? [0, 0, 0] : at((tick - impact) / fps))

  // Compare the former 9.81 m/s² projectile only while both paths are airborne.
  const ballisticTime = 2 * up / 9.81
  const differences = [1 / 30, 0.05, 0.12, 0.5, 1]
    .filter(t => t <= Math.min(ballisticTime, flight.hang))
    .map(t => {
      const [x, y, z] = at(t)
      return { time_s: t, distance_m: Math.hypot(x - forward * t, y - right * t, z - up * t + 4.905 * t * t) }
    })

  return {
    fps, impact, velocity_mps: velocity,
    position_axes: ['forward', 'right', 'up'],
    position_origin: 'ball center at impact',
    positions_m: positions,
    launch: {
      speed_mps: Math.hypot(...velocity), speed_mph: input.speed,
      elevation_deg: input.loft, direction_deg: input.direction,
      spin_rpm: input.spin, axis_deg: input.axis,
      sign_convention: 'Positive sidespin tilts lift right. Negative tilts left.',
      ...launch,
    },
    model: {
      name: 'Arc Lab', engine: input.engine, surface: input.surface,
      density_kg_m3: air.density, wind_mps: 0, gravity_mps2: input.gravity,
      mass_kg: ballMass, radius_m: ballRadius, drag_percent: input.drag,
      lift_percent: input.lift, spin_decay_percent_per_s: input.decay,
    },
    ground: {
      ...flight.ground, profile: flight.profile,
      first_velocity_mps: flight.ground.contacts[0].incomingVelocity,
      first_position_m: at(flight.hang), rest_position_m: at(flight.end.t),
    },
    summary: {
      carry_m: flight.carry * yard, carry_yd: flight.carry,
      total_m: flight.total * yard, total_yd: flight.total,
      // Signed net change in radial range including bounces, skid and roll.
      roll_yd: flight.total - flight.carry, rest_s: flight.end.t, rest_tick: restTick,
      hang_s: flight.hang, apex_m: flight.apex.z,
      gravity_only_carry_m: Math.hypot(forward, right) * ballisticTime, gravity_only_hang_s: ballisticTime,
      separation_from_gravity_only: differences,
    },
  }
}

export function bake(physics, shot, backspin, sidespin) {
  checkTiming(shot)
  const velocity = shot.velocity_mps
  if (!Array.isArray(velocity) || velocity.length !== 3 || !velocity.every(Number.isFinite)
      || velocity[0] <= 0 || velocity[1] <= 0)
    throw RangeError('Expected a forward, upward velocity_mps in Y-up coordinates')
  if (!Number.isFinite(backspin) || backspin < 0 || !Number.isFinite(sidespin))
    throw RangeError('Expected nonnegative backspin and signed sidespin in rpm')

  const [forward, up, right] = velocity
  const input = {
    ...settings(physics),
    speed: Math.hypot(...velocity) / physics.mph,
    loft: Math.atan2(up, Math.hypot(forward, right)) / physics.rad,
    direction: Math.atan2(right, forward) / physics.rad,
    spin: Math.hypot(backspin, sidespin),
    axis: Math.atan2(sidespin, backspin) / physics.rad,
  }
  return bakeFlight(physics, shot, physics.simulate(input, air), velocity, {
    backspin_rpm: backspin, sidespin_rpm: sidespin,
    source: 'Supplied launch velocity and spin. No impact solve.',
  })
}

function vector(speed, yaw, pitch) {
  const horizontal = speed * Math.cos(pitch)
  return [horizontal * Math.cos(yaw), horizontal * Math.sin(yaw), speed * Math.sin(pitch)]
}

const dot = (a, b) => a.reduce((sum, value, i) => sum + value * b[i], 0)

// Arc Lab predicts ball launch. Infer free-head recoil from the equal and
// opposite impulse on a stationary ball. This budget excludes shaft work.
// Dissipation includes untracked head rotation and other unmodeled losses.
function ledger(physics, delivery, speed, ball, spin) {
  const { ballMass, ballRadius, rad } = physics
  const mass = delivery.effective_mass_kg
  const pre = vector(speed, delivery.path_deg * rad, delivery.attack_deg * rad)
  const normal = vector(1, delivery.face_deg * rad, delivery.dynamic_loft_deg * rad)
  const impulse = ball.map(v => ballMass * v)
  const normalImpulse = dot(impulse, normal)
  const tangent = impulse.map((v, i) => v - normalImpulse * normal[i])
  const post = pre.map((v, i) => v - impulse[i] / mass)
  const initialJ = 0.5 * mass * delivery.club_speed_mps ** 2
  const preJ = 0.5 * mass * dot(pre, pre)
  const postJ = 0.5 * mass * dot(post, post)
  const translationJ = 0.5 * ballMass * dot(ball, ball)
  const inertia = 0.4 * ballMass * ballRadius ** 2
  const rotationJ = 0.5 * inertia * (spin * Math.PI / 30) ** 2
  const workJ = dot(pre, impulse) - dot(impulse, impulse) / (2 * mass)
  const lossJ = workJ - translationJ - rotationJ
  const errorJ = initialJ - delivery.prior_work_j - postJ - translationJ - rotationJ - lossJ
  if (!(normalImpulse > 0 && lossJ >= 0 && Math.abs(errorJ) < 1e-8))
    throw RangeError('Impact violates positive impulse or energy balance')
  return {
    club_speed_mps: delivery.club_speed_mps,
    pre_club_speed_mps: speed, post_club_speed_mps: Math.hypot(...post),
    pre_club_velocity_mps: pre, post_club_velocity_mps: post,
    impulse_ns: Math.hypot(...impulse), impulse_vector_ns: impulse,
    normal_impulse_ns: normalImpulse, tangential_impulse_ns: Math.hypot(...tangent),
    effective_mass_kg: mass,
    contact_mass_kg: mass / (1 + (delivery.toe_mm / 50) ** 2 + (delivery.high_mm / 38) ** 2),
    prior_work_j: delivery.prior_work_j, initial_club_j: initialJ,
    pre_club_j: preJ, post_club_j: postJ,
    ball_translational_j: translationJ, ball_rotational_j: rotationJ,
    dissipation_j: lossJ, balance_error_j: errorJ, non_creation: true,
    smash_factor: Math.hypot(...ball) / speed,
    assumption: 'Free-head recoil. Residual loss includes untracked head rotation. Uniform sphere inertia.',
  }
}

function contactProfile(defaults, input) {
  if (!defaults || input === null || typeof input !== 'object' || Array.isArray(input)
      || Object.entries(input).some(([key, value]) =>
        key === 'trace' || !Object.hasOwn(defaults, key) || !Number.isFinite(value)))
    throw RangeError('Expected a flat contact profile with numeric solver options and no trace')
  const profile = { ...defaults, ...input }
  delete profile.trace
  return profile
}

// Independently reconstruct impulse and kinetic energy from the launch that
// actually reaches flight. Reconcile before separating rotation from losses.
function checkContact(result, d) {
  const close = (a, b) => Number.isFinite(a) && Math.abs(a - b) < 1e-7
  const shared = ['pre_club_j', 'post_club_j', 'ball_translational_j', 'ball_rotational_j',
    'normal_impulse_ns', 'tangential_impulse_ns']
  if (!d || !shared.every(key => close(d[key], result[key]))
      || !Array.isArray(d.impulse_vector_ns) || d.impulse_vector_ns.length !== 3
      || !result.impulse_vector_ns.every((v, i) => close(d.impulse_vector_ns[i], v))
      || ![d.contact_ms, d.compression_mm, d.peak_normal_n].every(v => Number.isFinite(v) && v > 0)
      || ![d.slip_fraction, d.restitution].every(v => Number.isFinite(v) && v >= 0 && v <= 1 + 1e-9)
      || ![d.head_rotation_j, d.damping_j, d.sliding_j, d.internal_at_release_j]
        .every(v => Number.isFinite(v) && v >= 0)
      || !close(d.dissipation_j, d.damping_j + d.sliding_j + d.internal_at_release_j)
      || !close(result.dissipation_j, d.head_rotation_j + d.dissipation_j)
      || !close(d.balance_error_j, 0) || !close(d.momentum_error_ns, 0) || !close(d.angular_error_nms, 0))
    throw RangeError('Finite-contact diagnostics disagree with launch or energy balance')
  // The empirical offset multiplier only describes the original Arc solver.
  delete result.contact_mass_kg
  result.balance_error_j += result.dissipation_j - d.head_rotation_j - d.dissipation_j
  result.dissipation_j = d.dissipation_j
  result.head_rotation_j = d.head_rotation_j
  result.diagnostics = d
  result.assumption = 'Free head with resolved rotation. Loss includes damping, slip and residual internal energy. Uniform sphere inertia.'
}

// Delivery is the sole strike input. The original shot contributes timing only.
// Pass the combined exports of src/physics.js and packages/physics/ground.js.
export function bakeImpact(physics, impactModule, shot, delivery, contact) {
  checkTiming(shot)
  const club = delivery.club === undefined ? '7 Iron' : delivery.club
  if (!Object.hasOwn(impactModule.profiles, club) || !Array.isArray(impactModule.profiles[club]))
    throw RangeError('Unsupported impact profile')
  const { club_speed_mps, attack_deg, path_deg, face_deg, dynamic_loft_deg,
    toe_mm, high_mm, effective_mass_kg, prior_work_j = 0 } = delivery
  const data = { club_speed_mps, attack_deg, path_deg, face_deg, dynamic_loft_deg,
    toe_mm, high_mm, effective_mass_kg, prior_work_j }
  if (!Object.values(data).every(Number.isFinite) || club_speed_mps <= 0 || prior_work_j < 0)
    throw RangeError('Invalid club delivery or prior work')
  // The Arc solver owns its profile mass and off-center reduction. Reject a
  // contradictory input rather than changing its calibration or charging twice.
  if (effective_mass_kg !== impactModule.profiles[club][0])
    throw RangeError('Expected the selected Arc Lab head mass before contact offset')
  const availableJ = 0.5 * effective_mass_kg * club_speed_mps ** 2 - prior_work_j
  if (!(availableJ > 0)) throw RangeError('No kinetic energy left at impact')
  const speed = Math.sqrt(2 * availableJ / effective_mass_kg)
  const { mph, rad } = physics
  const deliveryArc = {
    club, clubSpeed: speed / mph, attack: attack_deg, path: path_deg,
    face: face_deg, dynamicLoft: dynamic_loft_deg, side: toe_mm, height: high_mm,
  }
  const simulate = input => physics.simulate(input, air)
  const profile = contact === undefined ? undefined : contactProfile(impactModule.defaults, contact)
  const flight = profile
    ? impactModule.impactShot(settings(physics), deliveryArc, simulate, profile)
    : impactModule.impactShot(settings(physics), deliveryArc, simulate)
  const { speed: ballMph, loft, direction, spin, axis } = flight.input
  const ball = vector(ballMph * mph, direction * rad, loft * rad)
  const result = ledger(physics, data, speed, ball, spin)
  const compliant = profile !== undefined || flight.diagnostics !== undefined
  if (compliant) checkContact(result, flight.diagnostics)
  const trajectory = bakeFlight(physics, shot, flight, [ball[0], ball[2], ball[1]], {
    backspin_rpm: spin * Math.cos(axis * rad), sidespin_rpm: spin * Math.sin(axis * rad),
    source: compliant ? `Dimple finite-contact ${club} from supplied club delivery.`
      : `Arc Lab ${club} impact from supplied club delivery.`,
  })
  if (compliant) {
    trajectory.model.impact_model = 'compliant_strike'
    trajectory.model.contact_profile = profile ?? contactProfile(impactModule.defaults, {})
  }
  return { ...trajectory, delivery: data, impact_result: result }
}

function sha256(path) {
  return createHash('sha256').update(readFileSync(path)).digest('hex')
}

async function main(args) {
  const index = args.indexOf('--contact')
  const contactPath = index === -1 ? undefined : args.splice(index, 2)[1]
  if (index !== -1 && (!contactPath?.trim() || args.includes('--contact') || args[2] !== '--delivery'))
    throw Error('--contact requires a profile and --delivery mode')
  if (args.length !== 5 || args.some(arg => !arg.trim()))
    throw Error('Usage: node vision/arc_trajectory.mjs <arc-lab-checkout> <shot.json> (<backspin-rpm> <sidespin-rpm> | --delivery <delivery.json> [--contact <profile.json>]) <output.json>')
  const [checkout, source, mode, value, output] = args
  const flightPath = resolve(checkout, 'src/physics.js')
  const groundPath = resolve(checkout, 'packages/physics/ground.js')
  const physics = {
    ...await import(pathToFileURL(flightPath).href),
    ...await import(pathToFileURL(groundPath).href),
  }
  const shot = JSON.parse(readFileSync(source, 'utf8'))
  let trajectory
  if (mode === '--delivery') {
    const impactPath = contactPath ? new URL('./compliant_strike.mjs', import.meta.url)
      : pathToFileURL(resolve(checkout, 'src/impact.js'))
    const impact = await import(impactPath.href)
    const profile = contactPath ? readFileSync(contactPath) : undefined
    trajectory = bakeImpact(physics, impact, shot, JSON.parse(readFileSync(value, 'utf8')),
      profile && JSON.parse(profile.toString('utf8')))
    if (profile) {
      trajectory.model.contact_profile_sha256 = createHash('sha256').update(profile).digest('hex')
      const dependencies = ['course/range/freeHead.js', 'course/range/impact.js', 'course/scale.js',
        'course/physics.js', 'course/engine/flight.js']
      trajectory.model.contact_dependencies_sha256 = Object.fromEntries(dependencies.map(path =>
        [path, sha256(new URL('../' + path, import.meta.url))]))
    }
    trajectory.model.impact_sha256 = sha256(impactPath)
  } else {
    trajectory = bake(physics, shot, Number(mode), Number(value))
  }
  trajectory.model.physics_sha256 = sha256(flightPath)
  trajectory.model.ground_sha256 = sha256(groundPath)
  writeFileSync(output, JSON.stringify(trajectory) + '\n', { flag: 'wx' })
  console.log(JSON.stringify({ ...trajectory, positions_m: undefined, samples: trajectory.positions_m.length }, null, 2))
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch(error => {
    console.error(error.message)
    process.exitCode = 1
  })
}
