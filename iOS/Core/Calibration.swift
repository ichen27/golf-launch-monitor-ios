import Foundation
import simd

typealias V3 = SIMD3<Double>
let radius = 0.021335

struct Pixel: Codable, Equatable {
  var x: Double
  var y: Double
  init(_ x: Double, _ y: Double) {
    self.x = x
    self.y = y
  }
  func distance(_ other: Pixel) -> Double { hypot(other.x - x, other.y - y) }
}

/// Regulation experiments are independent and disabled on legacy recordings.
struct StudyOptions: Codable, Equatable {
  var detector = false
  var spin = false
  var flight = false

  var enabled: Bool { detector || spin || flight }
}

struct Calibration: Codable {
  /// Accepted ground distance in metres from the lens projection to the ball.
  static let trailRange = 0.8...5.0

  /// Vertical clearance from the local hitting surface to the ball bottom.
  /// A tee's buried length never enters camera projection.
  static let teeRangeMM = 0...102
  static let maximumTee = Double(teeRangeMM.upperBound) / 1000

  // Camera coordinates are image right, image up and optical forward.
  // All pixel coordinates use the 960 × 540 analysis image.
  var up: V3
  var focal: Double
  var height: Double
  var tee: Double
  var k1: Double
  var readout: Double
  var ball: Pixel
  var target: Pixel
  // First ground marker. Missing on legacy recordings and in the manual recorder.
  var matStart: Pixel?
  // A transverse screen edge is marked left to right. Missing means legacy or mat aim.
  var screenEdge: Bool?
  var opticalOnly: Bool?
  var study: StudyOptions?
  // Missing on legacy shots and regulation profiles.
  var foam: PracticeBall?
  // Only calibrated trail-arm clips opt into the clockwise sensor orientation.
  var portraitFoam: Bool?
  var ballRadius: Double { foam.map { $0.diameterMM / 2000 } ?? radius }
  var ballName: String { foam == nil ? "Regulation" : "Foam" }
  static let initial = Calibration(
    up: V3(0, 0, 0), focal: 0, height: 0.9, tee: 0, k1: 0, readout: 0, ball: Pixel(450, 400),
    target: Pixel(660, 300))

  func ray(_ p: Pixel) -> V3 {
    let uv = SIMD2((p.x - 479.5) / focal, (269.5 - p.y) / focal)
    var v = uv
    for _ in 0..<5 { v = uv / (1 + k1 * simd_length_squared(v)) }
    return V3(v.x, v.y, 1)
  }
  func project(_ p: V3) -> Pixel {
    let x = p.x / p.z
    let y = p.y / p.z
    let s = focal * (1 + k1 * (x * x + y * y))
    return Pixel(479.5 + s * x, 269.5 - s * y)
  }
  func solve() throws -> Pose {
    let upright = portraitFoam == true
    let mounted = upright ? (foam != nil && up.x < -0.7) : up.y > 0.7
    guard abs(simd_length(up) - 1) < 0.01, mounted, focal > 100, focal < 4000 else {
      if upright { throw Issue("Check the upright foam camera setup.") }
      throw Issue("Hold the phone level in landscape with the top edge on the left.")
    }
    guard foam?.isValid != false else { throw Issue("Check foam weight and diameter.") }
    let radius = ballRadius
    guard height > tee + radius + 0.01, height <= 2, (0...Self.maximumTee).contains(tee) else {
      throw Issue("Check lens and tee height.")
    }
    let normal = simd_normalize(up)
    func intersect(_ p: Pixel, _ h: Double) throws -> V3 {
      let r = ray(p)
      let slope = simd_dot(r, normal)
      guard slope < -0.005 else {
        throw Issue("Place both markers below the horizon on the hitting surface.")
      }
      return r * (-h / slope)
    }
    let center = try intersect(ball, height - tee - radius)
    let origin = center - normal * (tee + radius)
    let range = simd_length(origin + height * normal)
    guard Self.trailRange.contains(range) else {
      throw Issue("Place the ball 0.8–5 m from the phone on the mat.")
    }
    let start = try matStart.map { try intersect($0, height) } ?? origin
    let end = try intersect(target, height)
    func heading(_ edge: V3) -> V3 {
      screenEdge == true ? simd_cross(edge, normal) : edge
    }
    if screenEdge == true {
      guard let matStart, target.x - matStart.x >= 100 else {
        throw Issue("Mark a wide, level screen edge from left to right.")
      }
    }
    let arrow = heading(end - start)
    guard simd_length(arrow) > 0.4, simd_length(arrow) < 12 else {
      if screenEdge == true { throw Issue("Check the width and height of the screen edge.") }
      if matStart != nil { throw Issue("Place the two mat points 0.4–12 m apart.") }
      throw Issue("Drag the arrow to a point on the ground 0.4–12 m beyond the ball.")
    }
    let forward = simd_normalize(arrow)
    guard simd_dot(forward, origin) > 0 else {
      if screenEdge == true { throw Issue("The phone must face the screen.") }
      if matStart != nil { throw Issue("Place point 2 farther down the mat toward your target.") }
      throw Issue("Point the arrow away from the phone toward your target.")
    }
    let right = simd_normalize(simd_cross(normal, forward))
    var spread = 0.0
    for delta in [Pixel(2, 0), Pixel(-2, 0), Pixel(0, 2), Pixel(0, -2)] {
      // Perturb each endpoint separately. The ball is not an aim marker in mat mode.
      func measure(_ edge: V3) {
        let v = heading(edge)
        spread = max(spread, abs(atan2(simd_dot(v, right), simd_dot(v, forward)) * 180 / .pi))
      }
      measure(try intersect(Pixel(target.x + delta.x, target.y + delta.y), height) - start)
      if let matStart {
        measure(end - (try intersect(Pixel(matStart.x + delta.x, matStart.y + delta.y), height)))
      }
    }
    return Pose(
      center: center, forward: forward, right: right, up: normal, range: range, sensitivity: spread)
  }
}

struct Pose {
  let center, forward, right, up: V3
  let range, sensitivity: Double
}
struct Issue: LocalizedError {
  let message: String
  init(_ message: String) { self.message = message }
  var errorDescription: String? { message }
}
