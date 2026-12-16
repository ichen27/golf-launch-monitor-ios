import Foundation

/// A captured attempt is deliberately independent of the scored session.
struct StrikeAttempt {
  let burst: StrikeCapture
  let launch: Launch?
  let club: StrikeClub?
  let optical: StrikeRotation?
  let spin: SpinReading
  let flight: RegulationProjection?

  var readings: [String: Any] {
    var values = [String: Any]()
    values["ballMPH"] = launch?.mph
    values["launchDegrees"] = launch?.elevation
    values["directionDegrees"] = launch?.direction
    values["impactSeconds"] = launch?.impactSeconds
    values["clubSpeedMPS"] = club?.speedMPS
    values["pathDegrees"] = club?.pathDeg
    values["edgeDegrees"] = club?.faceDeg
    values["edgeOffsetMM"] = club?.lateralMM
    values["clubPoints"] = club?.points.map { ["x": $0.x, "y": $0.y, "time": $0.time] }
    values["spinRPM"] = spin.rpm
    values["axisDegrees"] = spin.axisDegrees
    values["spinSource"] = spin.source.rawValue
    values["spinDetails"] = spin.reason
    values["carryYards"] = flight?.carryYards
    values["sideYards"] = flight?.sideYards
    return values
  }

  // Texture and local brightness affect the apparent resting-ball diameter.
  // Extract a few scale cues before discarding the pre-impact frames.
  static func scaleFeatures(_ burst: StrikeCapture, _ launch: StrikeLaunch) -> [Double]? {
    guard let ball = burst.samples.first, let frame = burst.frames.first,
      frame.pixels.count == burst.width * burst.height, (10...40).contains(ball.diameter)
    else { return nil }
    let r = ball.diameter / 2
    var values = [Double]()
    for y in max(0, Int(ball.y - r))...min(burst.height - 1, Int(ball.y + r)) {
      for x in max(0, Int(ball.x - r))...min(burst.width - 1, Int(ball.x + r)) {
        if hypot(Double(x) - ball.x, Double(y) - ball.y) < 0.75 * r {
          values.append(Double(frame.pixels[y * burst.width + x]))
        }
      }
    }
    guard !values.isEmpty else { return nil }
    let mean = values.reduce(0, +) / Double(values.count)
    let spread = sqrt(values.reduce(0) { $0 + ($1 - mean) * ($1 - mean) } / Double(values.count))
    let texture = min(1, spread / 32)
    let light = (mean - 180) / 60
    return [1, 16 / ball.diameter, texture, light, texture * light, launch.elevationDeg / 30]
  }

  init(_ burst: StrikeCapture, opticalEnabled: Bool = false) {
    self.burst = burst
    let estimate = burst.launch
    let head = StrikeClub.detect(burst, launch: estimate)
    // The spin regressions are fit to raw club detections. Do not chain their
    // inputs through a second fit that already incorporates launch evidence.
    club = StrikeFit.current?.refine(head, estimate, tilt: burst.tilt) ?? head
    launch = estimate.map {
      let ratio = StrikeFit.current?.scale(burst, $0) ?? 1
      return Launch(
        mph: $0.speedMPS * ratio / 0.44704, elevation: $0.elevationDeg, direction: $0.azimuthDeg,
        impactSeconds: $0.impactSeconds, medianPixelError: $0.medianPixelError)
    }
    optical = opticalEnabled ? estimate.flatMap { StrikeRotation.measure(burst, launch: $0) } : nil
    if let optical {
      spin = SpinReading(
        source: .optical, rpm: optical.rpm, axisDegrees: optical.axisDeg,
        reason: "Experimental · optical markers")
    } else if let launch {
      let baseline = SpinModels.current?.estimate(launch)
      spin =
        StrikeFit.current?.predict(launch, head) ?? baseline
        ?? .none("No supported spin estimate.")
    } else {
      spin = .none("No reliable launch.")
    }
    if let launch, let rpm = spin.rpm, let axis = spin.axisDegrees {
      flight = RegulationFlight.flight(
        .init(
          mph: launch.mph, elevation: launch.elevation, direction: launch.direction,
          rpm: rpm, axis: axis), optical: spin.source == .optical)
    } else {
      flight = nil
    }
  }
}

/// Optional regressions trained on predictions from rendered shots. No training
/// labels or reference club data are inputs. Prefer the richest supported branch.
struct StrikeFit: Decodable {
  struct Branch: Decodable {
    let count: Int
    let rpm, axis: [Double]
  }
  let version: Int
  let branches: [Branch]
  let scaleWeights: [Double]
  let clubWeights: [String: [Double]]

  // These residuals compensate for projecting a descending head onto a
  // horizontal plane. They require an independently resolved ball launch.
  func refine(_ club: StrikeClub?, _ launch: StrikeLaunch?, tilt: Double) -> StrikeClub? {
    guard let club, let launch, (45...65).contains(tilt),
      (15...82).contains(launch.speedMPS), (3...45).contains(launch.elevationDeg),
      abs(launch.azimuthDeg) < 16
    else { return nil }
    let v = launch.speedMPS / 50
    let e = launch.elevationDeg / 25
    let a = launch.azimuthDeg / 10
    let s = club.speedMPS / 40
    let p = club.pathDeg / 10
    let t = (58 - tilt) / 13
    let n = Double(club.points.count - 4)
    let x = [1, v, e, a, s, p, e * e, s * e, v * s, t, t * e, t * v, n, n * e, n * s]
    func delta(_ key: String, _ limit: Double) -> Double {
      guard let weights = clubWeights[key], weights.count == x.count else { return 0 }
      let y = zip(weights, x).reduce(0.0) { $0 + $1.0 * $1.1 }
      return abs(y) <= limit ? y : 0
    }
    return StrikeClub(
      speedMPS: club.speedMPS + delta("club_mps", 4), pathDeg: club.pathDeg + delta("path_deg", 10),
      faceDeg: club.faceDeg, lateralMM: club.lateralMM.map { $0 + delta("lateral_mm", 18) },
      points: club.points)
  }

  func scale(_ capture: StrikeCapture, _ launch: StrikeLaunch) -> Double {
    guard let x = StrikeAttempt.scaleFeatures(capture, launch), x.count == scaleWeights.count,
      let d = capture.samples.first?.diameter, (13...23).contains(d)
    else { return 1 }
    let correction = zip(x, scaleWeights).reduce(0.0) { $0 + $1.0 * $1.1 }
    return abs(correction) < 0.06 ? 1 + correction : 1
  }
  static let current: StrikeFit? = {
    guard let data = try? Data(contentsOf: Assets.file("../Experimental/StrikeFit.json")),
      let fit = try? JSONDecoder().decode(StrikeFit.self, from: data), fit.version == 1
    else { return nil }
    return fit
  }()

  /// Keep feature ordering identical between development, export and inference.
  static func features(_ launch: Launch, _ head: StrikeClub?) -> [Double] {
    let v = launch.mph * 0.44704 / 50
    let e = launch.elevation / 25
    let a = launch.direction / 10
    var x = [1.0, v, e, a, v * e, e * e, v * v, a * e, a * v]
    if let head {
      let speed = head.speedMPS / 40
      let p = head.pathDeg / 10
      x += [speed, p, p * e, p * v, speed * e]
      if let face = head.faceDeg {
        let f = face / 10
        x += [f, f * e, f * v]
        if let impact = head.lateralMM { x += [impact / 20, impact * v / 20] }
      }
    }
    return x
  }

  func predict(_ launch: Launch, _ head: StrikeClub?) -> SpinReading? {
    guard version == 1, (25...185).contains(launch.mph), (3...45).contains(launch.elevation),
      abs(launch.direction) <= 16
    else { return nil }
    let x = Self.features(launch, head)
    for branch in branches where [9, 14, 17, 19].contains(branch.count) && branch.count <= x.count {
      guard branch.rpm.count == branch.count, branch.axis.count == branch.count else { continue }
      func dot(_ weights: [Double]) -> Double { zip(weights, x).reduce(0) { $0 + $1.0 * $1.1 } }
      let rate = dot(branch.rpm)
      let axis = dot(branch.axis)
      guard (500...13000).contains(rate), abs(axis) <= 50 else { continue }
      let source = [
        9: "launch", 14: "club path", 17: "path and face", 19: "path, face and contact",
      ]
      return SpinReading(
        source: .estimated, rpm: rate, axisDegrees: axis,
        reason: "Synthetic estimate · \(source[branch.count] ?? "launch")")
    }
    return nil
  }
}
