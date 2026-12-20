import Foundation
import simd

/// Upright half-resolution calibration for the right-handed trail-arm camera.
/// A zone uses camera heading unless the player marked a floor line.
struct PortraitGeometry {
  let eye: [Double]
  let matrix: [[Double]]
  let offset: [Int]
  let address: [Double]
  let focal, scan: Double
  let club: String
  let teeMM: Int
  static let teeRange = Calibration.teeRangeMM
  static let trainedFocal = 655.0...700.0

  // Aim the preview at the lower stance line. No digital crop or sensor translation.
  static let stanceRow = 0.75
  static let zoneStanceRow = 0.86

  /// Signed lens tilt at the nominal trail-arm station. Positive points down.
  static func stancePitch(
    focal: Double, lensCM: Int, teeMM: Int, row: Double = stanceRow
  ) -> Double {
    let drop = Double(lensCM) / 100 - radius - Double(teeMM) / 1000
    let belowCenter = (row - 0.5) * 960
    return (atan2(drop, 2.5) - atan2(belowCenter, focal)) * 180 / .pi
  }
  let alignment: FullSwingAlignment

  // Detector crops are upright. The foam fit, rolling shutter and club
  // tracker all operate in the original 960 × 540 sensor coordinates.
  func foamSetup(_ clip: FullSwingClip, refinedBall: Pixel? = nil) throws -> Calibration {
    guard let profile = clip.foam, profile.isValid, clip.upRaw.count == 3,
      let height = clip.lensCM, let tee = clip.teeMM
    else { throw Issue("Check the foam ball and camera setup.") }
    var alignment = self.alignment
    if let refinedBall {
      guard let zone = clip.automatic?.zone, zone.contains(refinedBall),
        refinedBall.distance(alignment.ballRaw) <= 6
      else { throw Issue("Invalid refined foam position.") }
      alignment = try Self.zoneAlignment(
        ballRaw: refinedBall, up: V3(clip.upRaw), focal: focal, lensCM: height,
        teeMM: tee, targetLine: zone.targetLine)
    }
    return Calibration(
      up: V3(clip.upRaw), focal: focal, height: Double(height) / 100,
      tee: Double(tee) / 1000, k1: 0, readout: scan, ball: alignment.ballRaw,
      target: alignment.targetRaw, foam: profile, portraitFoam: true)
  }

  func foamDetections(_ rows: [[Double]], times: ArraySlice<Double>) throws -> [Detection] {
    try rows.map { row in
      guard row.count == 5, row.allSatisfy(\.isFinite), let index = Int(exactly: row[0]),
        (0..<times.count).contains(index), (0..<464).contains(row[1]),
        (0..<192).contains(row[2]), row[3] > 0
      else { throw Issue("Invalid portrait ball track.") }
      let p = Pixel(Double(offset[1]) + row[2], 539 - Double(offset[0]) - row[1])
      let seconds = times[times.startIndex + index] + scan * ((p.y + 0.5) / 540 - 0.5)
      return Detection(pixel: p, diameter: row[3], time: seconds, probability: row[4])
    }
  }

  static func clubKey(_ name: String) -> String? {
    switch name {
    case "Driver", "PW", "GW", "SW", "LW": return name
    case "PW 46°", "GW 50°", "SW 56°", "LW 60°": return String(name.prefix(2))
    case "3 wood", "5 wood": return String(name.prefix(1)) + "W"
    default:
      if (4...9).contains(where: { name == "\($0) iron" }) { return String(name.prefix(1)) + "i" }
      return nil
    }
  }

  /// Mat projection also works in video-only practice outside the trained lens range.
  /// Intersect both rays with the mat before subtracting. A line parallel
  /// to the intended shot works anywhere on the mat, independent of the tee.
  static func zoneForward(
    _ line: PortraitTargetLine?, up: V3, focal: Double, lensCM: Int
  ) throws -> V3 {
    guard FullSwingMount(up: up) == .portrait, abs(simd_length(up) - 1) < 0.02,
      (30...160).contains(lensCM), (100...4000).contains(focal)
    else { throw Issue("Check the portrait camera and lens height.") }
    let normal = simd_normalize(up)
    let axis = V3(0, 0, 1)
    let heading = simd_normalize(axis - normal * simd_dot(axis, normal))
    guard let line else { return heading }
    var sensor = Calibration.initial
    sensor.focal = focal
    func floorPoint(_ p: Pixel) throws -> V3 {
      guard (0..<960).contains(p.x), (0..<540).contains(p.y) else {
        throw Issue("Keep both line marks inside the preview.")
      }
      let ray = sensor.ray(p)
      let slope = simd_dot(ray, normal)
      guard slope < -0.01 else { throw Issue("Tap the floor below the horizon.") }
      return ray * (-Double(lensCM) / 100 / slope)
    }
    let direction = try floorPoint(line.farRaw) - floorPoint(line.nearRaw)
    guard simd_length(direction) >= 0.5, line.nearRaw.distance(line.farRaw) >= 20 else {
      throw Issue("Spread the two floor marks farther apart, ideally 1–2 m.")
    }
    let forward = simd_normalize(direction)
    guard simd_dot(forward, heading) > 0.7 else {
      throw Issue("Mark the floor from near to far, toward the target.")
    }
    return forward
  }

  /// Angle of the marked target relative to the camera on the ground plane.
  /// Positive is right in the upright preview, even with a tilted mount.
  static func floorAimDegrees(
    _ line: PortraitTargetLine, up: V3, focal: Double, lensCM: Int
  ) throws -> Double {
    let aim = try zoneForward(line, up: up, focal: focal, lensCM: lensCM)
    let heading = try zoneForward(nil, up: up, focal: focal, lensCM: lensCM)
    let right = simd_cross(simd_normalize(up), heading)
    return atan2(simd_dot(aim, right), simd_dot(aim, heading)) * 180 / .pi
  }

  /// Preview only. Intersect the upright anchor with the ball-center plane,
  /// then draw a six-meter lane on the mat using the measured target heading.
  /// Keep projected vertices outside the image so the preview can clip edges.
  static func aimLane(
    ball: Pixel, line: PortraitTargetLine?, up: V3, focal: Double, lensCM: Int, teeMM: Int
  ) -> (left: [Pixel], right: [Pixel], end: Pixel)? {
    guard (0...1).contains(ball.x), (0...1).contains(ball.y), teeRange.contains(teeMM),
      let forward = try? zoneForward(line, up: up, focal: focal, lensCM: lensCM)
    else { return nil }
    var sensor = Calibration.initial
    sensor.focal = focal
    let normal = simd_normalize(up)
    let ray = sensor.ray(FullSwingViewpoint.trailArm.rawPoint(ball))
    let slope = simd_dot(ray, normal)
    guard slope < -0.01 else { return nil }
    let height = Double(lensCM) / 100
    let elevation = radius + Double(teeMM) / 1000
    let origin = ray * ((elevation - height) / slope) - normal * elevation
    let distance = simd_length(origin + normal * height)
    guard distance > 0.3, distance < 10, simd_dot(origin, forward) > 0 else { return nil }
    let end = origin + forward * 6
    let side = simd_normalize(simd_cross(normal, forward)) * 0.30
    let rise = normal * 0.48
    func upright(_ point: V3) -> Pixel {
      let raw = sensor.project(point)
      return Pixel((539.5 - raw.y) / 540, (raw.x + 0.5) / 960)
    }
    func wall(_ offset: V3) -> [Pixel]? {
      let near = origin + offset
      let far = end + offset
      let vertices = [near, far, far + rise, near + rise]
      guard vertices.allSatisfy({ $0.z > 0.01 }) else { return nil }
      return vertices.map(upright)
    }
    guard let left = wall(-side), let right = wall(side) else { return nil }
    return (left, right, upright(end))
  }

  /// Translate the chosen heading to the detected ball on every swing.
  static func zoneAlignment(
    ballRaw: Pixel, up: V3, focal: Double, lensCM: Int, teeMM: Int,
    targetLine: PortraitTargetLine? = nil
  ) throws -> FullSwingAlignment {
    guard trainedFocal.contains(focal) else {
      throw Issue("This lens is outside the trained field of view.")
    }
    let forward = try zoneForward(targetLine, up: up, focal: focal, lensCM: lensCM)
    guard teeRange.contains(teeMM) else { throw Issue("Check the tee height.") }
    guard (20...939).contains(ballRaw.x), (20...519).contains(ballRaw.y) else {
      throw Issue("Keep the ball inside the hitting zone, clear of the frame edges.")
    }
    let normal = simd_normalize(up)
    var sensor = Calibration.initial
    sensor.focal = focal
    let ray = sensor.ray(ballRaw)
    let slope = simd_dot(ray, normal)
    guard slope < -0.01 else { throw Issue("Keep the ball below the horizon.") }
    let elevation = radius + Double(teeMM) / 1000
    let center = ray * ((elevation - Double(lensCM) / 100) / slope)
    let origin = center - normal * elevation
    let target = origin + forward * 1.5
    guard simd_dot(origin, forward) > 0, target.z > 0 else {
      throw Issue("Aim the camera downrange with the ball in front of the phone.")
    }
    do {
      return try FullSwingAlignment(
        ball: ballRaw, projectedTarget: sensor.project(target),
        up: up, focal: focal, lensCM: lensCM, teeMM: teeMM)
    } catch {
      throw Issue("Check the camera height and keep the hitting zone in view.")
    }
  }

  // Project the nominal station onto the live portrait preview for framing only.
  static func guide(up: V3, focal: Double, lensCM: Int, teeMM: Int) -> (ball: Pixel, line: Pixel)? {
    guard FullSwingMount(up: up) == .portrait, focal.isFinite, focal > 100 else { return nil }
    let normal = simd_normalize(V3(up.y, -up.x, up.z))
    let right = simd_normalize(simd_cross(normal, V3(0, 0, 1)))
    let forward = simd_cross(right, normal)
    func project(_ distance: Double, _ elevation: Double) -> Pixel {
      let v = forward * distance + right * 0.48 + normal * (elevation - Double(lensCM) / 100)
      return Pixel(0.5 + focal * v.x / (540 * v.z), 0.5 - focal * v.y / (960 * v.z))
    }
    let ball = project(2.5, radius + Double(teeMM) / 1000)
    let line = project(4, 0)
    guard [ball, line].allSatisfy({ (0...1).contains($0.x) && (0...1).contains($0.y) }) else {
      return nil
    }
    return (ball, line)
  }

  static func tiltCorrection(_ up: V3) -> String? {
    guard abs(simd_length(up) - 1) < 0.02 else { return "Wait for the phone to settle." }
    guard abs(up.y) < 0.055 else {
      return String(
        format: "Side lean %.1f°. Level the phone to 0° and re-tap.",
        abs(atan2(up.y, -up.x)) * 180 / .pi)
    }
    let pitch = asin(max(-1, min(1, -up.z))) * 180 / .pi
    // Keep legacy two-mark captures readable. Zone mode uses the actual
    // measured pose and never gates recording on the framing suggestion.
    guard (-3.5...5.1).contains(pitch) else {
      let preferred = FullSwingViewpoint.trailArm.pitch
      return String(
        format: "Tilt the lens %.1f° %@ for lower framing, then re-tap.", abs(pitch - preferred),
        pitch < preferred ? "down" : "up")
    }
    return nil
  }

  // Use the same physical limits in setup and in the offline solver.
  static func correction(height: Int, back: Double, across: Double, yaw: Double) -> String? {
    guard back.isFinite, across.isFinite, yaw.isFinite, abs(back) < 1000, abs(across) < 1000 else {
      return "Check the two marks and phone height."
    }
    guard (82...98).contains(height) else {
      return "Set the lens 90 cm above the mat and enter its height in the guide."
    }
    guard abs(back - 2.5) <= 0.15 else {
      let cm = Int((abs(back - 2.5) * 100).rounded())
      let way = back < 2.5 ? "farther back" : "closer to the ball"
      return
        "Estimated depth \(Int((back * 100).rounded())) cm. Move the phone \(cm) cm \(way), then re-tap."
    }
    guard abs(across + 0.48) <= 0.08 else {
      let cm = Int((abs(across + 0.48) * 100).rounded())
      let way = across > -0.48 ? "toward your feet" : "toward the ball line"
      return "Slide the phone about \(cm) cm \(way), then re-tap."
    }
    guard abs(yaw) <= .pi / 60 else {
      let way = yaw > 0 ? "left" : "right"
      return String(
        format: "Aim %.1f° %@ or check the target tap 1–2 m beyond the ball.", abs(yaw) * 180 / .pi,
        way)
    }
    return nil
  }

  init(_ clip: FullSwingClip) throws {
    let info = clip.capture
    guard clip.viewpoint == .trailArm, clip.mount == .portrait,
      !clip.interrupted, !clip.mountChanged, !info.demo,
      info.fps == 240, info.width == 1920, info.height == 1080
    else { throw Issue("Use an uninterrupted upright trail-arm recording at 1080p and 240 fps.") }
    guard !clip.club.isEmpty, ClubBag.valid(clip.club) else { throw Issue("Choose a club from the bag.") }
    let label = Self.clubKey(clip.club)
    guard clip.foam == nil || label != nil else { throw Issue("No foam model for this club.") }
    guard let tee = clip.teeMM, Self.teeRange.contains(tee) else {
      throw Issue("Enter the height from the mat to the bottom of the ball, 0–\(Self.teeRange.upperBound) mm.")
    }
    teeMM = tee
    let zone = clip.automatic?.zone
    guard let saved = clip.alignment, let height = clip.lensCM, clip.upRaw.count == 3 else {
      if zone != nil { throw Issue("Check the hitting zone and lens height.") }
      throw Issue("Before recording, tap the ball and then a ground mark along the target line.")
    }
    let f = clip.focalPixels / 2
    guard Self.trainedFocal.contains(f) else {
      throw Issue("This lens is outside the trained field of view.")
    }
    guard (0.00028...0.0026).contains(info.exposure) else {
      throw Issue("Exposure outside 0.28–2.60 ms. Check the lighting and shutter speed.")
    }
    // An unset sweep is disclosed in the result. Never borrow timing from a different camera.
    let readout = clip.configuredReadoutSeconds ?? 0
    guard (0...info.readoutLimit).contains(readout) else {
      throw Issue("Unsupported sensor timing. Repeat the timing sweep with the phone upright.")
    }
    let up = V3(clip.upRaw[1], -clip.upRaw[0], clip.upRaw[2])
    let fix: FullSwingAlignment
    if let zone {
      let ball = clip.automatic?.ballRaw ?? saved.ballRaw
      guard zone.contains(ball), ball.distance(saved.ballRaw) < 0.001 else {
        throw Issue("The detected ball does not match this hitting zone.")
      }
      // A saved alignment's second point is synthetic, even on legacy clips.
      // Only explicit floor taps are a measured reference.
      fix = try Self.zoneAlignment(
        ballRaw: ball, up: V3(clip.upRaw), focal: f, lensCM: height, teeMM: tee,
        targetLine: zone.targetLine)
    } else {
      if let correction = Self.tiltCorrection(V3(clip.upRaw)) { throw Issue(correction) }
      fix = saved
    }
    let n = simd_normalize(up)
    func ground(_ p: Pixel, elevation: Double) throws -> V3 {
      let ray = V3((269.5 - p.y) / f, (479.5 - p.x) / f, 1)
      let slope = simd_dot(ray, n)
      guard slope < -0.01 else { throw Issue("Place both marks below the horizon.") }
      return ray * ((elevation - Double(height) / 100) / slope) - n * elevation
    }
    let origin = try ground(fix.ballRaw, elevation: radius + Double(tee) / 1000)
    let target = try ground(fix.targetRaw, elevation: 0)
    guard simd_length(target - origin) > 0.25 else {
      throw Issue("Choose a ground mark farther down the target line.")
    }
    let forward = simd_normalize(target - origin)
    let right = simd_normalize(simd_cross(n, forward))
    let yaw = atan2(right.z, forward.z)
    let x = -simd_dot(origin, forward)
    let y = -simd_dot(origin, right)
    let back = -(x * cos(yaw) + y * sin(yaw))
    let across = y * cos(yaw) - x * sin(yaw)
    if zone == nil,
      let correction = Self.correction(height: height, back: back, across: across, yaw: yaw)
    {
      throw Issue(correction)
    }
    alignment = fix
    let xy = [539 - fix.ballRaw.y, fix.ballRaw.x]
    guard (16..<524).contains(xy[0]), (16..<944).contains(xy[1]) else {
      throw Issue("The resting ball is too close to the edge of the picture.")
    }
    let crop = [
      min(76, max(0, Int(xy[0].rounded()) - 232)),
      min(768, max(0, Int(xy[1].rounded()) - 146)),
    ]
    eye = [x, y, Double(height) / 100]
    matrix = (0..<3).map { [forward[$0], right[$0], n[$0]] }
    offset = crop
    address = [xy[0] - Double(crop[0]), xy[1] - Double(crop[1])]
    // Keep the actual selection for geometric launch when no forest exists.
    club = label ?? clip.club
    focal = f
    scan = readout
  }
}
