import Foundation
import simd

struct RegulationProjection: Codable {
  struct LaunchState: Codable, Equatable {
    let mph, elevation, direction, rpm, axis: Double
  }
  let launch: LaunchState
  let usedOpticalSpin: Bool
  let carryYards, sideYards, peakFeet, seconds, landingAngle: Double
  // Sampled in forward, right and up meters. The last point is first landing.
  let points: [V3]
  let stepSeconds: Double
  let modelVersion: Int
  var usesLegacyTranslation: Bool { modelVersion == 1 || modelVersion == 2 }
}

/// Version 3 uses tracked delivery and two launch angles. Foam speed and spin
/// are intentionally absent. Earlier versions are read-only historical data.
enum ClubImpact {
  static let version = 3
  private static let rad = Double.pi / 180

  struct Delivery: Codable {
    let speed, path, attack, speedError: Double
    let count: Int
  }

  // Effective head masses in kg from vision.curriculum.BAG. Use the same
  // family equations for the extra irons and wedge labels in the picker.
  static func headMass(_ club: String) -> Double? {
    if club == "Driver" { return 0.203 }
    let parts = club.split(separator: " ")
    guard let first = parts.first else { return nil }
    if ["PW", "GW", "SW", "LW"].contains(first) { return 0.291 }
    guard parts.count == 2, let n = Int(first) else { return nil }
    switch parts[1] {
    case "iron" where (2...9).contains(n): return 0.217 + 0.007 * Double(n)
    case "hybrid" where (2...9).contains(n): return 0.225 + 0.004 * Double(n)
    case "wood" where (3...9).contains(n): return 0.207 + 0.003 * Double(n - 3)
    default: return nil
    }
  }

  private static func direction(_ yaw: Double, _ pitch: Double) -> V3 {
    let y = yaw * rad
    let p = pitch * rad
    return V3(cos(y) * cos(p), sin(y) * cos(p), sin(p))
  }

  // Same impulse and slip cap as vision.paired_contact. The foam response is
  // the fixed 7 g EVA scenario used to infer orientation in the paired study.
  private static func strike(_ velocity: V3, _ normal: V3, _ head: Double, foam: Bool)
    -> (velocity: V3, rotation: V3)?
  {
    let closing = simd_dot(velocity, normal)
    guard closing > 0 else { return nil }
    let mass = foam ? 0.007 : 0.04593
    let inverse = 1 / head + 1 / mass
    var rebound = 0.755
    if foam {
      let load = closing * closing / (inverse * 22000 * 0.0426 * 0.0426)
      let strain = sqrt(2 * load / (1 + sqrt(1 + 32 * load)))
      guard strain < 1 else { return nil }
      rebound = 0.495 * exp(-0.65 * strain)
    }
    let impulse = (1 + rebound) * closing / inverse
    var tangent = (velocity - normal * closing) * ((foam ? 0.775 : 1) / (inverse + 2.5 / mass))
    tangent *= min(1, 0.2 * impulse / max(1e-10, simd_length(tangent)))
    let rotation = simd_cross(-normal, tangent) * (2.5 / ((foam ? 0.0213 : radius) * mass))
    return ((normal * impulse + tangent) / mass, rotation)
  }

  struct Orientation {
    let face, loft, faceToPath: Double
  }

  // Invert the direction of the collision impulse, assuming centered impact.
  // This cannot identify the actual location of the strike on the club.
  static func orientation(
    head: Double, delivery: Delivery, elevation: Double, direction yaw: Double, foam: Bool
  ) -> Orientation? {
    guard head.isFinite, (0.15...0.4).contains(head), (5...12).contains(delivery.count),
      (3...117).contains(delivery.speed),
      delivery.speed >= 18
        || (delivery.count >= 8 && delivery.speedError <= 3),
      abs(delivery.path) <= 19,
      (-10...7).contains(delivery.attack), delivery.speedError > 0,
      delivery.speedError <= min(8, delivery.speed / 4),
      (0.1...60).contains(elevation), abs(yaw) < 30
    else { return nil }
    let velocity = direction(delivery.path, delivery.attack) * (delivery.speed * 0.44704)
    var loft = elevation
    var face = yaw
    for _ in 0..<14 {
      let normal = direction(face, loft)
      guard let ball = strike(velocity, normal, head, foam: foam) else { return nil }
      let v = ball.velocity
      let dy = yaw - atan2(v.y, v.x) / rad
      let dp = elevation - atan2(v.z, hypot(v.x, v.y)) / rad
      if max(abs(dy), abs(dp)) < 0.001 {
        guard (0...80).contains(loft), abs(face) < 45 else { return nil }
        return Orientation(face: face, loft: loft, faceToPath: face - delivery.path)
      }
      face += dy
      loft += dp
    }
    return nil
  }

  static func launch(
    club: String, delivery: Delivery, elevation: Double, direction yaw: Double
  ) -> RegulationProjection.LaunchState? {
    guard let head = headMass(club),
      let angles = orientation(head: head, delivery: delivery, elevation: elevation,
        direction: yaw, foam: true) else { return nil }
    let velocity = direction(delivery.path, delivery.attack) * (delivery.speed * 0.44704)
    let normal = direction(angles.face, angles.loft)
    guard let regular = strike(velocity, normal, head, foam: false) else { return nil }
    let forward = simd_normalize(regular.velocity)
    let right = simd_normalize(simd_cross(V3(0, 0, 1), forward))
    let up = simd_cross(forward, right)
    let w = regular.rotation
    let rpm = simd_length(w) * 30 / Double.pi
    let axis = atan2(simd_dot(w, up), -simd_dot(w, right)) / rad
    let mph = simd_length(regular.velocity) / 0.44704
    guard (1...230).contains(mph), (0...16000).contains(rpm), abs(axis) <= 90 else {
      return nil
    }
    return .init(mph: mph, elevation: elevation, direction: yaw, rpm: rpm, axis: axis)
  }
}

enum RegulationFlight {
  // Use one aerodynamic profile for all captured launches, independent of
  // the network that supplied launch conditions. Keep private fits on device.
  static let defaults = [0.21, 0.18, 0.1, 1.6, 3.0]
  static let flightProfile = loadProfile() ?? defaults

  private static func loadProfile() -> [Double]? {
    guard let data = try? Data(contentsOf: Assets.file("FlightProfile.json")),
      let coefficients = try? JSONDecoder().decode([Double].self, from: data),
      validProfile(coefficients)
    else { return nil }
    return coefficients
  }

  static func validProfile(_ values: [Double]) -> Bool {
    let bounds = [0.12...0.38, 0.0...0.55, 0.0...0.35, 0.4...3.0, 0.25...10.0]
    return values.count == bounds.count && zip(bounds, values).allSatisfy { $0.contains($1) }
  }

  // Same still-air integrator and fitted drag/lift terms as flight.py.
  static func flight(
    _ shot: RegulationProjection.LaunchState, optical: Bool,
    coefficients: [Double] = flightProfile, version: Int = 0
  )
    -> RegulationProjection?
  {
    guard validProfile(coefficients) else { return nil }
    let rad = Double.pi / 180
    let a = shot.elevation * rad
    let b = shot.direction * rad
    let c = shot.axis * rad
    let forward = V3(cos(a) * cos(b), cos(a) * sin(b), sin(a))
    let right = V3(-sin(b), cos(b), 0)
    let axis = simd_cross(forward, right) * sin(c) - right * cos(c)
    let surface = shot.rpm * Double.pi / 30 * radius
    let force = 0.5 * 1.184 * Double.pi * radius * radius / 0.04593
    let co = coefficients
    func acceleration(_ v: V3, _ t: Double) -> V3 {
      let speed = max(1e-7, simd_length(v))
      let ratio = min(0.6, surface * exp(-0.04 * t) / speed)
      let drag = co[0] + co[1] * ratio + co[2] / (1 + pow(speed / 28, 6))
      let lift = co[3] * ratio / (1 + co[4] * ratio)
      let air = simd_cross(axis, v) * lift - v * drag
      return air * (force * speed) - V3(0, 0, 9.80665)
    }
    let dt = 0.01
    var v = forward * (shot.mph * 0.44704)
    var p = V3.zero
    var peak = 0.0
    var points = [p]
    for i in 0..<2000 {
      let t = Double(i) * dt
      let mid = v + acceleration(v, t) * (dt * 0.5)
      let dv = acceleration(mid, t + dt * 0.5) * dt
      let next = p + mid * dt
      if next.z <= 0 {
        let az = (mid.z - v.z) * 2 / dt
        let root = sqrt(max(0, v.z * v.z - 2 * az * p.z))
        let cross = v.z > 0 ? (v.z + root) / max(1e-10, -az) : 2 * p.z / max(1e-10, root - v.z)
        let h = min(dt, max(0, cross))
        var landing = p + (v + (mid - v) * (h / dt)) * h
        landing.z = 0
        let end = v + dv * (h / dt)
        points.append(landing)
        return RegulationProjection(
          launch: shot, usedOpticalSpin: optical,
          carryYards: hypot(landing.x, landing.y) / 0.9144, sideYards: landing.y / 0.9144,
          peakFeet: peak / 0.3048, seconds: t + h,
          landingAngle: atan2(-end.z, hypot(end.x, end.y)) / rad,
          points: points, stepSeconds: dt * 5, modelVersion: version)
      }
      peak = max(peak, next.z)
      p = next
      v += dv
      if (i + 1) % 5 == 0 { points.append(p) }
    }
    return nil
  }
}
