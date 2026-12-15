import Foundation
import simd

/// Upright half-resolution calibration for a single, right-handed trail-arm setup.
/// Aiming and range use the two taps, gravity and lens height. No shot outcome is used.
struct PortraitGeometry {
  let eye: [Double]
  let matrix: [[Double]]
  let offset: [Int]
  let address: [Double]
  let focal, scan: Double
  let club: String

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

  init(_ clip: FullSwingClip) throws {
    let info = clip.capture
    guard clip.viewpoint == .trailArm, clip.mount == .portrait,
      !clip.interrupted, !clip.mountChanged, !info.demo,
      info.fps == 240, info.width == 1920, info.height == 1080
    else { throw Issue("Use an uninterrupted upright trail-arm recording at 1080p and 240 fps.") }
    guard let label = Self.clubKey(clip.club) else {
      throw Issue("Supported clubs are driver, 3 or 5 wood, 4–9 iron, PW, GW, SW and LW.")
    }
    let tee = label == "Driver" ? 35 : 0
    guard clip.teeMM == tee else { throw Issue("Use \(tee) mm tee height for this club.") }
    guard let fix = clip.alignment, let height = clip.lensCM, clip.upRaw.count == 3 else {
      throw Issue("Before recording, tap the ball and then a ground mark along the target line.")
    }
    let f = clip.focalPixels / 2
    guard (655...700).contains(f) else {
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
    guard abs(simd_length(up) - 1) < 0.02, abs(up.x) < 0.055,
      abs(up.z + sin(3 * Double.pi / 180)) < 0.035
    else {
      throw Issue("Straighten the phone and tilt the lens about 3° down.")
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
    guard abs(yaw) <= .pi / 60, abs(back - 2.5) <= 0.15, abs(across + 0.48) <= 0.08,
      (82...98).contains(height)
    else {
      throw Issue(
        "Check alignment. Set the phone 2.5 m back, 48 cm toward your feet and 90 cm high. Aim parallel to the target line."
      )
    }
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
    club = label
    focal = f
    scan = readout
  }
}
