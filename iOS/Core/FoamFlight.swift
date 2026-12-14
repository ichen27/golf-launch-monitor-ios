import Foundation
import simd

struct RegulationProjection: Codable {
  struct LaunchState: Codable {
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

/// Deprecated foam translation, retained for scoring compatibility with existing installs.
struct LegacyFoamTranslation: Decodable {
  let version: Int
  let materials: [String]
  let layers: [SpinModels.Layer]
  let coefficients, mean, scale, outputMean, outputScale, lower, upper: [Double]
  static let standard = load("FoamModel.json", version: 1)
  private static let extended = load("FoamExtended.json", version: 2)

  private static func load(_ file: String, version: Int) -> LegacyFoamTranslation? {
    guard let data = try? Data(contentsOf: Assets.file(file)),
      let model = try? JSONDecoder().decode(LegacyFoamTranslation.self, from: data),
      model.version == version, model.materials.count == 4, model.mean.count == 12,
      model.scale.count == 12,
      model.outputScale.count == 5, model.outputMean.count == 5, model.lower.count == 3,
      model.upper.count == 3,
      RegulationFlight.validProfile(model.coefficients), model.layers.count == 3
    else { return nil }
    return model
  }

  func project(_ ball: PracticeBall, launch: Launch, spin: SpinReading?) -> RegulationProjection? {
    let actual = [launch.mph, launch.elevation, launch.direction]
    guard ball.isValid, materials.contains(ball.material.rawValue) else { return nil }
    guard actual.indices.allSatisfy({ actual[$0] >= lower[$0] && actual[$0] <= upper[$0] }) else {
      // Keep existing in-domain predictions unchanged. Never clip a measured
      // angle to the training bounds or extrapolate beyond both datasets.
      guard version == 1 else { return nil }
      return Self.extended?.project(ball, launch: launch, spin: spin)
    }
    var input = actual + [ball.grams, ball.diameterMM]
    input += materials.map { $0 == ball.material.rawValue ? 1.0 : 0 }
    let rate = spin?.rpm ?? 0
    let tilt = spin?.axisDegrees ?? 0
    let optical = spin?.source == .optical && (600...10000).contains(rate) && abs(tilt) <= 45
    input += optical ? [1, rate, tilt] : [0, 0, 0]
    var z = input.indices.map { (input[$0] - mean[$0]) / scale[$0] }
    for (i, layer) in layers.enumerated() {
      z = layer.run(z, activate: i < 2)
      if z.isEmpty { return nil }
    }
    guard z.count == 5 else { return nil }
    var y = z.indices.map { z[$0] * outputScale[$0] + outputMean[$0] }
    for i in 0...2 { y[i] += actual[i] }
    guard (10...210).contains(y[0]), (0.1...65).contains(y[1]), abs(y[2]) <= 45,
      (100...16000).contains(y[3]), abs(y[4]) <= 65
    else { return nil }
    let estimate = RegulationProjection.LaunchState(
      mph: y[0], elevation: y[1], direction: y[2], rpm: y[3], axis: y[4])
    return RegulationFlight.flight(estimate, optical: optical, version: version)
  }
}

enum RegulationFlight {
  // Use one aerodynamic profile for all captured launches, independent of
  // the network that supplied launch conditions. Keep private fits on device.
  static let defaults = [0.21, 0.18, 0.1, 1.6, 3.0]
  static let flightProfile = loadProfile() ?? defaults

  // Existing packages store the five flight coefficients alongside legacy weights.
  // Decode the profile alone so regulation play never needs a translation network.
  private static func loadProfile() -> [Double]? {
    struct Profile: Decodable {
      let version: Int
      let coefficients: [Double]
    }
    guard let data = try? Data(contentsOf: Assets.file("FoamModel.json")),
      let profile = try? JSONDecoder().decode(Profile.self, from: data),
      profile.version == 1, validProfile(profile.coefficients)
    else { return nil }
    return profile.coefficients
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
