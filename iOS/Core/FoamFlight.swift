import Foundation
import JavaScriptCore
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
  var engine: String?
  // Earlier records end at first landing. Never infer their roll from a new model.
  var totalYards: Double?
  var restMeters: V3?
  var totalSideYards: Double? { restMeters.map { $0.y / 0.9144 } }
  var carryDeviationDegrees: Double? { deviation(at: points.last) }
  var totalDeviationDegrees: Double? { deviation(at: restMeters) }

  private func deviation(at point: V3?) -> Double? {
    guard let point, hypot(point.x, point.y) > 0.0001 else { return nil }
    return atan2(point.y, point.x) * 180 / .pi
  }

  var usesLegacyTranslation: Bool { modelVersion == 1 || modelVersion == 2 }
}

// Only the signed, local engine resource can execute. Calls may come from
// capture and review at the same time. Serialize use of the context, including
// the exception state, and return no reading if loading or evaluation fails.
private enum NativePhysics {
  static let engine = "Dimple engine v1"
  private static let lock = NSLock()
  private static let context: JSContext? = {
    guard let script = try? String(contentsOf: Assets.file("NativePhysics.js"), encoding: .utf8),
      let context = JSContext()
    else { return nil }
    context.evaluateScript(script)
    guard context.exception == nil else { return nil }
    return context
  }()

  static func call<T: Decodable>(_ method: String, _ arguments: [Any]) -> T? {
    lock.lock()
    defer { lock.unlock() }
    guard let context else { return nil }
    defer { context.exception = nil }
    guard let api = context.objectForKeyedSubscript("NativePhysics"), api.isObject,
      let result = api.invokeMethod(method, withArguments: arguments),
      context.exception == nil, result.isString, let json = result.toString()
    else { return nil }
    return try? JSONDecoder().decode(T.self, from: Data(json.utf8))
  }
}

/// Model 5 uses pre-impact delivery and the measured foam angles to estimate
/// face and loft. The shared contact model supplies the regulation launch.
/// Models 1–3 remain read-only. Version 4 is the optional regulation study.
enum ClubImpact {
  static let version = 5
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
  private static func referenceVelocity(_ velocity: V3, _ normal: V3, _ head: Double, foam: Bool)
    -> V3?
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
    return (normal * impulse + tangent) / mass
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
      guard let v = referenceVelocity(velocity, normal, head, foam: foam) else { return nil }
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
    // The picker also offers wedge loft labels. Loft comes from the inverse
    // fit. An unmodeled club must never silently become a different club.
    let key = club.hasSuffix("°") ? String(club.prefix(2)) : club
    guard let launch: RegulationProjection.LaunchState = NativePhysics.call(
      "impact", [key, delivery.speed, delivery.path, delivery.attack, angles.face, angles.loft]),
      (1...230).contains(launch.mph), launch.elevation > 0, launch.elevation < 90,
      abs(launch.direction) < 90, (0...16000).contains(launch.rpm), abs(launch.axis) <= 90
    else { return nil }
    return launch
  }
}

enum RegulationFlight {
  /// Back and right components, rpm relative to centered contact.
  static func ironSpinDelta(
    speed: Double, path: Double, attack: Double, face: Double, loft: Double,
    lateralMM: Double, heightMM: Double
  ) -> SIMD2<Double>? {
    guard let v: [Double] = NativePhysics.call("ironSpinDelta",
      [speed, path, attack, face, loft, lateralMM, heightMM]),
      v.count == 2, v.allSatisfy(\.isFinite)
    else { return nil }
    return SIMD2(v[0], v[1])
  }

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

  private struct Trace: Decodable {
    let carryYards, sideYards, peakFeet, seconds, landingAngle, stepSeconds: Double
    let totalYards: Double
    let restMeters: V3
    let points: [V3]
  }

  static func flight(
    _ shot: RegulationProjection.LaunchState, optical: Bool,
    coefficients: [Double] = flightProfile, version: Int = 0
  ) -> RegulationProjection? {
    let launch = [
      "speed": shot.mph, "loft": shot.elevation, "direction": shot.direction,
      "spin": shot.rpm, "axis": shot.axis,
    ]
    guard validProfile(coefficients),
      let trace: Trace = NativePhysics.call("project", [launch, coefficients]),
      trace.points.count >= 2, trace.seconds > 0, trace.points.last?.z == 0
    else { return nil }
    return RegulationProjection(
      launch: shot, usedOpticalSpin: optical,
      carryYards: trace.carryYards, sideYards: trace.sideYards, peakFeet: trace.peakFeet,
      seconds: trace.seconds, landingAngle: trace.landingAngle, points: trace.points,
      stepSeconds: trace.stepSeconds, modelVersion: version, engine: NativePhysics.engine,
      totalYards: trace.totalYards, restMeters: trace.restMeters)
  }
}
