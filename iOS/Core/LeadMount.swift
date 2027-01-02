import Foundation
import simd

/// Lead angles are degrees. All address coordinates and diameters here use
/// the preview grid. The native detector and sphere fit work at twice that scale.
enum LeadMount {
  static let standardTilt = 45.0...75.0
  static let standardRoll = 1.5
  static let fieldTilt = 38.0...47.0
  static let fieldRoll = 6.0
  static let fieldDiameter = 17.0...22.0
  static let fieldX = 0.19...0.44
  static let fieldY = 0.38...0.76
  static let fieldAddress = Pixel(
    (fieldX.lowerBound + fieldX.upperBound) * 480 - 0.5,
    (fieldY.lowerBound + fieldY.upperBound) * 270 - 0.5)
  // Leave room for the rolled ground polygon and its narrower far edge.
  // The final test uses the visible rectangle on the original sensor axes.
  static let fieldRadius = Int(ceil(1.35 * max(
    (fieldX.upperBound - fieldX.lowerBound) * 480,
    (fieldY.upperBound - fieldY.lowerBound) * 270)))
  static let minimumFlightDiameters = 31.5

  static func insideBox(_ p: Pixel) -> Bool {
    fieldX.contains((p.x + 0.5) / 960) && fieldY.contains((p.y + 0.5) / 540)
  }

  /// The ball supplies a position, not yaw. Use the gravity-level direction
  /// toward screen right at constant optical depth on the Main sensor.
  static func cameraLine(through p: Pixel, up: V3) -> (Pixel, Pixel)? {
    guard insideBox(p), up.y > 0.20, up.z < 0, abs(simd_length(up) - 1) < 0.02 else { return nil }
    let slope = up.x / up.y
    guard abs(slope) <= 0.6 else { return nil }
    func mark(_ x: Double) -> Pixel { Pixel(x, p.y + (x - p.x) * slope) }
    let a = mark(100), b = mark(860)
    guard (0..<540).contains(a.y), (0..<540).contains(b.y) else { return nil }
    return (a, b)
  }

  static func standard(tilt: Double, roll: Double) -> Bool {
    standardTilt.contains(tilt) && abs(roll) <= standardRoll
  }

  static func extended(tilt: Double, roll: Double) -> Bool {
    !standard(tilt: tilt, roll: roll) && fieldTilt.contains(tilt) && abs(roll) <= fieldRoll
  }

  static func staleAim(from marks: SIMD2<Double>?, tilt: Double, roll: Double) -> Bool {
    guard let marks, extended(tilt: marks.x, roll: marks.y) || extended(tilt: tilt, roll: roll)
    else { return false }
    return !tilt.isFinite || !roll.isFinite || abs(tilt - marks.x) > 2 || abs(roll - marks.y) > 2
  }

  static func tiltRange(flexible: Bool) -> ClosedRange<Double> {
    flexible ? fieldTilt.lowerBound...standardTilt.upperBound : standardTilt
  }

  static func rollLimit(tilt: Double, flexible: Bool) -> Double {
    flexible && fieldTilt.contains(tilt) ? fieldRoll : standardRoll
  }

  // Preview thresholding can shrink the contour. Use it for acquisition only.
  // The independent native fit determines whether the shot can be scored.
  static func framingIssue(point: Pixel, diameter: Double, preview: Bool = false) -> LeadBallIssue? {
    guard insideBox(point) else { return .outside }
    if preview { return LeadBallIssue.size(diameter) }
    if let issue = LeadBallIssue.size(diameter, range: fieldDiameter) { return issue }
    return (959.5 - point.x) / diameter < minimumFlightDiameters ? .room : nil
  }

  /// Check each new address. Even within the box, moving right or raising
  /// the ball onto a tee can consume the room needed for early flight.
  static func projectedIssue(at point: Pixel, camera: Calibration) -> LeadBallIssue? {
    guard let size = diameter(point: point, up: camera.up, height: camera.height - camera.tee,
      focal: 2 * camera.focal, areaEquivalent: true) else { return .height }
    return framingIssue(point: point, diameter: size)
  }

  /// Reconstruct the observed sphere diameter from an unteed height reading.
  /// Also used to verify the six stored samples when reopening a field shot.
  static func diameter(point: Pixel, up: V3, height: Double, focal: Double, areaEquivalent: Bool = false) -> Double? {
    guard height > radius, focal > 0 else { return nil }
    let f = 0.5 * focal
    let ray = V3((point.x - 479.5) / f, (269.5 - point.y) / f, 1)
    let down = -simd_dot(ray, up)
    guard down > 0 else { return nil }
    let depth = (height - radius) / down
    guard depth > radius else { return nil }
    // Match LeadRestScale's circular fit to the off-axis sphere for new poses.
    if areaEquivalent { return 2 * radius * f * sqrt(simd_length(ray)) / depth }
    return 2 * radius * f / sqrt(depth * depth - radius * radius)
  }
}

enum LeadBallIssue: Equatable {
  case crowded, small, large, outside, room, height
  static let usableDiameter = 13.0...26.0

  static func size(_ diameter: Double, range: ClosedRange<Double> = usableDiameter) -> Self? {
    if !diameter.isFinite || diameter < range.lowerBound { return .small }
    return diameter > range.upperBound ? .large : nil
  }

  var hint: String {
    switch self {
    case .crowded: "Leave just one ball in the marked area."
    case .small: "Move the phone closer until the ball is larger."
    case .large: "Move the phone back to leave room for flight."
    case .outside: "Frame the ball inside the dashed box for this camera angle."
    case .room: "Frame the ball farther left or move the phone back to leave room for flight."
    case .height: "Ball size disagrees with lens height. Measure vertically from the mat and check the tee."
    }
  }

  var shortHint: String {
    switch self {
    case .crowded: "One ball only"
    case .small: "Move closer"
    case .large: "Move back"
    case .outside: "Use the dashed box"
    case .room: "Frame the ball farther left or move back"
    case .height: "Check lens and tee heights"
    }
  }
}
