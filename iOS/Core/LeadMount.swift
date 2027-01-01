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
  static let fieldX = 0.30...0.37
  static let fieldY = 0.50...0.66
  static let fieldAddress = Pixel(0.34 * 960 - 0.5, 0.60 * 540 - 0.5)
  static let minimumFlightDiameters = 31.5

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
    guard fieldX.contains((point.x + 0.5) / 960), fieldY.contains((point.y + 0.5) / 540)
    else { return .outside }
    if preview { return LeadBallIssue.size(diameter) }
    if let issue = LeadBallIssue.size(diameter, range: fieldDiameter) { return issue }
    return (959.5 - point.x) / diameter < minimumFlightDiameters ? .room : nil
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
    case .crowded: "Leave just one ball in the circle."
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
