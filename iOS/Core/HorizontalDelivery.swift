import Foundation

/// Regulation ball only. Club speed is mph. Angles are degrees at the face
/// center. Positive offsets are toward the toe and above center, in mm.
/// Keep camera estimates separate from fields inferred by the contact model.
struct HorizontalDelivery: Codable, Equatable {
  let speed, path: Double
  let attack, face, loft, lateralMM, heightMM: Double?
  let source: String
  enum Field: String, Codable { case attack, face, loft, lateralMM, heightMM }
  let inferred: Set<Field>
  let usesOpticalSpin: Bool

  // Keep the spin conditional on the original inputs. Re-fitting the reported
  // means as independent observations would erase uncertainty in the strike.
  private struct SpinFit: Codable, Equatable {
    let club: String
    let mph, elevation, direction, rpm, axis: Double
  }
  private let rotation: SpinFit?

  func spin(launch: Launch, club: String) -> SpinReading? {
    guard let fit = rotation, fit.club == club, fit.mph == launch.mph,
      fit.elevation == launch.elevation, fit.direction == launch.direction,
      (250...16000).contains(fit.rpm), abs(fit.axis) <= 65
    else { return nil }
    let contact = lateralMM != nil && heightMM != nil
      ? "Estimated strike location." : "Strike location uncertain."
    return SpinReading(
      source: .estimated, rpm: fit.rpm, axisDegrees: fit.axis,
      reason: "Impact estimate from ball launch and club motion. " + contact)
  }

  private static let adjustment = "Launch-based spin adjusted for estimated strike location."

  /// Standard Trail only. The caller supplies the untouched launch-only
  /// estimate. A centered strike is a counterfactual for subtraction only.
  /// Adding the change in signed components keeps the baseline's calibration
  /// and avoids adding the entire delivery spin a second time.
  func adjustedSpin(launch: Launch, club: String, baseline: SpinReading?) -> SpinReading? {
    guard let baseline, baseline.source == .estimated, baseline.reason != Self.adjustment,
      inferred == [.face, .loft], !usesOpticalSpin, let attack, let lateralMM, let heightMM,
      lateralMM != 0 || heightMM != 0,
      let impact = spin(launch: launch, club: club), baseline != impact,
      let center = Self.fit(
        launch: launch, club: club, speed: speed, path: path, attack: attack,
        face: nil, loft: nil, lateralMM: 0, heightMM: 0, source: source
      )?.spin(launch: launch, club: club)
    else { return nil }
    func components(_ reading: SpinReading) -> SIMD2<Double>? {
      guard let rpm = reading.rpm, let axis = reading.axisDegrees,
        (250...16000).contains(rpm), abs(axis) <= 65 else { return nil }
      let angle = axis * .pi / 180
      return SIMD2(cos(angle), sin(angle)) * rpm
    }
    guard let initial = components(baseline), let offset = components(impact),
      let reference = components(center) else { return nil }
    let corrected = initial + (offset - reference)
    let rpm = hypot(corrected.x, corrected.y)
    let axis = atan2(corrected.y, corrected.x) * 180 / .pi
    guard (250...16000).contains(rpm), abs(axis) <= 65 else { return nil }
    return SpinReading(
      source: .estimated, rpm: rpm, axisDegrees: axis, reason: Self.adjustment)
  }

  static func headGeometry(_ club: String) -> (mass: Double, depth: Double)? {
    Head(club).map { ($0.mass, $0.depth) }
  }

  private static let attacksSupported = -15.0...12.0

  private static func head(_ club: String, speed: Double, path: Double) -> Head? {
    guard (5...150).contains(speed), abs(path) <= 20 else { return nil }
    return Head(club)
  }

  /// One dry collision from a complete delivery. No ball observations or
  /// spin prior enter this prediction. A missing input is not a center hit.
  static func forward(
    club: String, speed: Double, path: Double, attack: Double, face: Double,
    loft: Double, lateralMM: Double, heightMM: Double
  ) -> (mph: Double, elevation: Double, direction: Double, rpm: Double, axis: Double)? {
    guard let head = head(club, speed: speed, path: path), attacksSupported.contains(attack),
      Contact.supports(side: lateralMM, high: heightMM),
      let hit = Contact(head, side: lateralMM, high: heightMM).match(
        speed: speed, path: path, attack: attack, face: face, loft: loft)
    else { return nil }
    return (hit.mph, hit.elevation, hit.direction, hit.rpm, hit.axis)
  }

  static func fit(
    launch: Launch, club: String, speed: Double, path: Double, attack: Double?, face: Double?,
    loft: Double?, lateralMM: Double?, heightMM: Double?, source: String,
    opticalSpin: SpinReading? = nil, projectedEdge: Bool = false
  ) -> HorizontalDelivery? {
    guard (3...157).contains(speed), abs(path) <= 30, !source.isEmpty else { return nil }
    // A failed collision fit must not erase independently tracked cues. Retain
    // projected edge measurements even outside the modeled area of the face.
    let observed = Self(
      speed: speed, path: path, attack: attack.flatMap { attacksSupported.contains($0) ? $0 : nil },
      face: face.flatMap { abs($0) <= 30 ? $0 : nil },
      loft: loft.flatMap { (3...75).contains($0) ? $0 : nil },
      lateralMM: lateralMM.flatMap { abs($0) <= 55 ? $0 : nil },
      heightMM: heightMM.flatMap { abs($0) <= 18 ? $0 : nil },
      source: source, inferred: [], usesOpticalSpin: false, rotation: nil)
    // An image edge has no calibrated transform to the physical face center.
    guard !projectedEdge else { return observed }
    guard let head = head(club, speed: speed, path: path),
      (1...230).contains(launch.mph), (0.1...60).contains(launch.elevation),
      abs(launch.direction) < 30, (0...3).contains(launch.medianPixelError),
      launch.impactSeconds.isFinite, attack == observed.attack, face == observed.face,
      loft == observed.loft, lateralMM == observed.lateralMM, heightMM == observed.heightMM
    else { return observed }
    var optical: (rate: Double, tilt: Double)?
    if let reading = opticalSpin {
      guard reading.source == .optical, let rpm = reading.rpm, let axis = reading.axisDegrees,
        (250...16000).contains(rpm), abs(axis) <= 90 else { return observed }
      optical = (rpm, axis)
    }

    // Integrate across plausible unknowns instead of substituting a center
    // strike. Full-swing contact widths come from vision/shot_matrix.py.
    let attacks = attack.map { [$0] } ?? (-6...6).map { head.attack + Double($0) }
    let sides = lateralMM.map { [$0] } ?? (-6...6).map { Double($0) * 4 }
    let heights = heightMM.map { [$0] } ?? (-5...5).map { Double($0) * 3 }
    var pitch = Moment(), yaw = Moment(), dynamic = Moment()
    var across = Moment(), vertical = Moment(), rate = Moment(), tilt = Moment()
    // A calibrated loft with both offsets fixes the vertical face normal.
    // Use tighter launch tolerances only for a complete contact observation.
    let fullFace = face != nil && loft != nil && lateralMM != nil && heightMM != nil
    let speedScale = min(0.15 * launch.mph, fullFace ? 2.0 : max(2.5, 0.03 * launch.mph))
    let elevationScale = fullFace ? 0.75 : 1.0
    var best = Double.infinity
    for side in sides {
      for high in heights where Contact.supports(side: side, high: high) {
        let contact = Contact(head, side: side, high: high)
        let prior = (lateralMM == nil ? square(side / 9) : 0)
          + (heightMM == nil ? square(high / 5) : 0)
        for angle in attacks {
          guard let hit = contact.match(
            launch, speed: speed, path: path, attack: angle, face: face, loft: loft)
          else { continue }
          // Approximate noise scales for consistency screening, not measured
          // device confidence. Include weak solutions when measuring spread.
          var error = square((hit.mph - launch.mph) / speedScale)
            + square((hit.direction - launch.direction) / 1.5)
            + square((hit.elevation - launch.elevation) / elevationScale)
          if let optical {
            error += square((hit.rpm - optical.rate) / 350) + square((hit.axis - optical.tilt) / 5)
          }
          guard error < 36 else { continue }
          best = min(best, error)
          let w = exp(-0.5 * (error + prior))
          pitch.add(angle, w)
          yaw.add(hit.face, w)
          dynamic.add(hit.loft, w)
          across.add(side, w)
          vertical.add(high, w)
          rate.add(hit.rpm, w)
          tilt.add(hit.axis, w)
        }
      }
    }
    guard best <= 9 else { return observed }
    // Resolve a missing offset only with independent orientation evidence.
    // A speed loss alone does not distinguish a heel from a toe strike.
    var inferred = Set<Field>()
    func resolve(_ input: Double?, _ value: Moment, _ field: Field, _ limit: Double) -> Double? {
      if let input { return input }
      guard value.spread <= limit else { return nil }
      inferred.insert(field)
      return value.mean
    }
    let side = face == nil && optical == nil
      ? lateralMM : resolve(lateralMM, across, .lateralMM, 5)
    let high = loft == nil && optical == nil
      ? heightMM : resolve(heightMM, vertical, .heightMM, 3)
    var rotation: SpinFit?
    // A symmetric mixture of draws and fades must never become a confident
    // straight shot. Reject excessive axis spread before using a mean angle.
    // An optical constraint is exclusively for recovering missing delivery
    // fields. It must never leak into an unmarked spin comparison.
    if optical == nil, (!head.wood || lateralMM != nil || face != nil),
      tilt.spread <= 10, rate.spread <= min(800, max(400, 0.20 * rate.mean)),
      (250...16000).contains(rate.mean), abs(tilt.mean) <= 65
    {
      rotation = SpinFit(
        club: club, mph: launch.mph, elevation: launch.elevation,
        direction: launch.direction, rpm: rate.mean, axis: tilt.mean)
    }
    return Self(
      speed: speed, path: path, attack: resolve(attack, pitch, .attack, 2.7),
      face: resolve(face, yaw, .face, 2.5), loft: resolve(loft, dynamic, .loft, 2.5),
      lateralMM: side, heightMM: high, source: source, inferred: inferred,
      usesOpticalSpin: optical != nil && !inferred.isEmpty, rotation: rotation)
  }

  private static func square(_ v: Double) -> Double { v * v }

  private struct Moment {
    var weight = 0.0, sum = 0.0, sum2 = 0.0
    mutating func add(_ x: Double, _ w: Double) {
      weight += w
      sum += w * x
      sum2 += w * x * x
    }
    var mean: Double { sum / weight }
    var spread: Double { sqrt(max(0, sum2 / weight - mean * mean)) }
  }

  /// Dry, stationary-ball case of course/engine/mechanics.js. Only clubs
  /// with explicit physical profiles in course/range/impact.js are eligible.
  private struct Head {
    let mass, depth, attack, compliance: Double
    let inertia: SIMD3<Double>
    var wood: Bool { depth >= 0.03 }

    init?(_ club: String) {
      let profile: (Double, Double, Double)
      switch club {
      case "Driver": profile = (0.203, 0.040, 3)
      case "3 wood": profile = (0.216, 0.030, 0)
      case "5 wood": profile = (0.222, 0.030, -1)
      case "4 iron", "5 iron", "6 iron", "7 iron", "8 iron", "9 iron":
        guard let n = club.first?.wholeNumberValue else { return nil }
        profile = (0.217 + 0.007 * Double(n), 0.008, n <= 5 ? -3 : n == 9 ? -5 : -4)
      case "PW", "GW", "SW", "LW", "PW 44°", "PW 46°", "PW 48°", "GW 50°", "GW 52°",
        "SW 54°", "SW 56°", "LW 58°", "LW 60°", "LW 62°", "LW 64°":
        profile = (0.291, 0.006, -5)
      default: return nil
      }
      (mass, depth, attack) = profile
      let isWood = depth >= 0.03
      let base = isWood ? SIMD3(0.00032, 0.00029, 0.00045) : SIMD3(0.00027, 0.00009, 0.00025)
      inertia = base * (mass / (isWood ? 0.203 : 0.266))
      compliance = 1 / (club == "Driver" ? 7.0 : isWood ? 9.0 : 16.0)
    }
  }

  private struct Hit {
    let face, loft, mph, direction, elevation, rpm, axis: Double
  }

  /// Effective inverse mass at the patch in [normal, left, up] coordinates.
  /// Eliminate normal impulse as in course/range/freeHead.js. Body torque,
  /// grass, moisture and pre-impact head rotation are unknown in this view.
  private struct Contact {
    let bulge, roll, compliance: Double
    let a, b, c, d, e, f: Double
    let ball = 0.04593
    let rad = Double.pi / 180

    static func supports(side: Double, high: Double) -> Bool {
      hypot(side / 32, high / 17) <= 1.04
    }

    init(_ head: Head, side: Double, high: Double) {
      bulge = head.wood ? atan(side / 310) / rad : 0
      roll = head.wood ? atan(high / 330) / rad : 0
      compliance = head.compliance
      let x = head.depth, y = -side / 1000, z = high / 1000
      let i = head.inertia
      let mass = 1 / head.mass + 1 / ball
      a = mass + y * y / i.z + z * z / i.y
      b = -x * y / i.z
      c = -x * z / i.y
      d = mass + 2.5 / ball + x * x / i.z + z * z / i.x - b * b / a
      e = -y * z / i.x - b * c / a
      f = mass + 2.5 / ball + x * x / i.y + y * y / i.x - c * c / a
    }

    // Series compliances in micrometres/N. The common frequency cancels
    // in the exponent of the Kelvin–Voigt restitution formula.
    func restitution(_ normal: Double) -> Double {
      let loss = 0.4 * (0.053 + 0.00055 * normal) + 0.125 * 0.055
        + 0.1 * 0.092 + compliance * 0.032
      let z = loss / (0.625 + compliance)
      return exp(-2 * z * acos(z) / sqrt(1 - z * z))
    }

    func match(
      _ launch: Launch? = nil, speed: Double, path: Double, attack: Double, face: Double?, loft: Double?
    ) -> Hit? {
      // Iterate only unobserved local angles. Subtract wood curvature once
      // when reporting the face center. Supplied angles stay fixed, so a
      // complete delivery returns on the first pass through the contact law.
      let targetYaw = face == nil ? launch?.direction : nil
      let targetPitch = loft == nil ? launch?.elevation : nil
      guard var yaw = face.map({ $0 + bulge }) ?? targetYaw,
        var pitch = loft.map({ $0 + roll }) ?? targetPitch else { return nil }
      let horizontal = speed * 0.44704 * cos(attack * rad)
      let vertical = speed * 0.44704 * sin(attack * rad)
      for _ in 0..<16 {
        let sl = sin(pitch * rad), cl = cos(pitch * rad)
        let along = horizontal * cos((yaw - path) * rad)
        let closing = along * cl + vertical * sl
        guard closing > 0 else { return nil }
        let j0 = (1 + restitution(closing)) * closing / a
        let x = horizontal * sin((yaw - path) * rad) - b * j0
        let y = vertical * cl - along * sl - c * j0
        let grip = 0.78 / (d * f - e * e)
        let left = grip * (f * x - e * y), up = grip * (d * y - e * x)
        let change = (b * left + c * up) / a
        let tangent = hypot(left, up)
        let k = tangent <= 0.23 * (j0 - change) ? 1 : 0.23 * j0 / (tangent + 0.23 * change)
        let normal = j0 - k * change, l = k * left, u = k * up
        let forward = normal * cl - u * sl
        let flat = hypot(forward, l), rise = normal * sl + u * cl
        let length = hypot(flat, rise)
        guard normal > 0, flat > 0 else { return nil }
        let direction = yaw - atan2(l, forward) / rad
        let elevation = atan2(rise, flat) / rad
        let dy = targetYaw.map { $0 - direction } ?? 0
        let dp = targetPitch.map { $0 - elevation } ?? 0
        if max(abs(dy), abs(dp)) < 0.001 {
          guard abs(yaw - bulge) <= 30, (4...75).contains(pitch - roll),
            abs(yaw) <= 30, (4...75).contains(pitch) else { return nil }
          // Uniform sphere. Project [0, u, -l] into the actual launch frame.
          let rpm = hypot(l, u) * 2.5 / (0.021335 * ball) * 30 / .pi
          let axis = atan2(l * cl * length, l * l * sl - u * forward) / rad
          return Hit(face: yaw - bulge, loft: pitch - roll, mph: length / ball / 0.44704,
            direction: direction, elevation: elevation, rpm: rpm, axis: axis)
        }
        yaw += dy
        pitch += dp
      }
      return nil
    }
  }
}
