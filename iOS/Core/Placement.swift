import Foundation
import simd

/// A movable crop with an optional mat footprint, in native 960 × 540 pixels.
struct PlacementZone: Equatable {
  static let half = 100.0
  let center: Pixel
  var footprint: GroundFootprint?
  init(_ p: Pixel = Pixel(480, 385)) {
    center = Pixel(min(849, max(110, p.x)), min(429, max(130, p.y)))
  }

  func contains(_ p: Pixel) -> Bool {
    abs(p.x - center.x) <= Self.half && abs(p.y - center.y) <= Self.half
      && (footprint?.contains(p) ?? true)
  }

  func ground(_ calibration: Calibration, ball: Pixel? = nil) -> GroundGuide? {
    guard calibration.up.y > 0.7 else { return nil }
    var placed = calibration
    placed.ball = previewPoint(in: calibration) ?? center
    let measured = placed.matStart == nil ? nil : try? placed.solve().forward
    // Before aim is marked the walls show the camera heading, not a saved shot line.
    let forward = measured ?? V3(0, 0, 1)
    return GroundGuide(calibration: calibration, center: center, half: Self.half,
      forward: forward, ball: ball, length: 2.6, wallHeight: 0.38)
  }

  func projected(in calibration: Calibration) -> PlacementZone {
    var area = self
    area.footprint = ground(calibration)?.footprint
    return area
  }

  // Use the same grid as the striped overlay when the center falls outside
  // camera range. This point only anchors the preview, never the trigger.
  static let cell = 2 * half / 16
  func sample(row: Int, column: Int) -> Pixel {
    Pixel(center.x - Self.half + (Double(column) + 0.5) * Self.cell,
          center.y - Self.half + (Double(row) + 0.5) * Self.cell)
  }

  func previewPoint(in calibration: Calibration) -> Pixel? {
    if calibration.inRange(center) { return center }
    var nearest: Pixel?
    for row in 0..<16 {
      for column in 0..<16 {
        let point = sample(row: row, column: column)
        if point.distance(center) < (nearest?.distance(center) ?? .infinity),
          contains(point), calibration.inRange(point) {
          nearest = point
        }
      }
    }
    return nearest
  }

  struct Correction {
    let message: String
    var suggestedCenter: Pixel?
  }

  // A missing projection is not evidence that the measured lens height is wrong.
  // Offer an in-range preview at the same horizontal position. Only the player
  // can confirm which part of the image is the actual hitting surface.
  func correction(in c: Calibration) -> Correction? {
    guard c.focal > 100, c.focal < 4000, abs(simd_length(c.up) - 1) < 0.01 else {
      return Correction(message: "Waiting for camera and motion data…")
    }
    guard c.height > c.tee + c.ballRadius + 0.02 else {
      return Correction(message: "The lens is too low for this tee. Check the tee or raise the phone and remeasure.")
    }
    func usable(_ area: PlacementZone) -> Bool {
      guard let guide = area.ground(c) else { return false }
      var projected = area
      projected.footprint = guide.footprint
      return projected.previewPoint(in: c) != nil
    }
    if usable(self) { return nil }

    let nearer = c.groundRange(at: center).map { $0 < Calibration.trailRange.lowerBound } ?? false
    let rows = stride(from: 130.0, to: 430.0, by: 15.0)
    let points = rows.map { Pixel(center.x, $0) } + [Pixel(center.x, 429)]
    // Prefer a center away from the range boundary so small motion won't
    // immediately put the entire preview out of reach again.
    let candidates = points.filter { c.inRange($0) }
    let preferred = candidates.filter { (1...4).contains(c.groundRange(at: $0) ?? 0) }
    let best = (preferred.isEmpty ? candidates : preferred).min {
      abs($0.y - center.y) < abs($1.y - center.y)
    }
    // Even when no center is in range, a strip at the edge of the
    // allowed box can be usable. Test only the two vertical extremes.
    let extremes = nearer ? [130.0, 429.0] : [429.0, 130.0]
    let options = [best].compactMap { $0 } + extremes.map { Pixel(center.x, $0) }
    if let point = options.first(where: { usable(PlacementZone($0)) }) {
      let direction = point.y > center.y ? "lower" : "higher"
      return Correction(message: "Move the box \(direction) in the picture, over the hitting spot.",
        suggestedCenter: point)
    }
    return Correction(message: nearer
      ? "Hitting area too close. Move the phone farther back and recheck the mat."
      : "Aim the camera farther down until the mat is in view.")
  }

  func candidate(_ points: [Pixel], near previous: Pixel? = nil) -> Pixel? {
    let focus = previous ?? center
    return points.filter(contains).min { $0.distance(focus) < $1.distance(focus) }
  }
}

/// Two consistent scans are needed before sampling a new point for impact.
struct BallAlignment {
  // The live preview and trigger must agree on the age of usable evidence.
  static let freshness = 0.55
  private(set) var candidate: Pixel?
  mutating func update(_ points: [Pixel], in zone: PlacementZone) -> Pixel? {
    let previous = candidate
    candidate = zone.candidate(points, near: previous)
    guard let candidate, let previous, candidate.distance(previous) <= 3 else { return nil }
    return candidate
  }
  static func verified(_ points: [Pixel], at mark: Pixel) -> Bool {
    points.contains { $0.distance(mark) < 6 }
  }
}

extension Calibration {
  func inRange(_ point: Pixel) -> Bool {
    guard let range = groundRange(at: point) else { return false }
    return Self.trailRange.contains(range)
  }

  fileprivate func groundRange(at point: Pixel) -> Double? {
    guard focal > 100, up.y > 0.7, abs(simd_length(up) - 1) < 0.01, height > tee + ballRadius else {
      return nil
    }
    let line = ray(point)
    let slope = simd_dot(line, up)
    guard slope < -0.005 else { return nil }
    return simd_length(line / (-slope) + up) * (height - tee - ballRadius)
  }

  /// Keep both mat markers fixed. Only legacy aim uses a target relative to the ball.
  func placed(at point: Pixel) -> Calibration? {
    guard let pose = try? solve(), pose.sensitivity <= 2 else { return nil }
    let line = ray(point)
    let slope = simd_dot(line, pose.up)
    guard slope < -0.005 else { return nil }
    let newCenter = line * (-(height - tee - ballRadius) / slope)
    var adjusted = self
    adjusted.ball = point
    if matStart == nil {
      let aim = ray(target)
      let aimed = aim * (-height / simd_dot(aim, pose.up)) + (newCenter - pose.center)
      guard aimed.z > 0 else { return nil }
      adjusted.target = project(aimed)
    }
    guard let checked = try? adjusted.solve(), checked.sensitivity <= 2 else { return nil }
    return adjusted
  }
}

extension Calibration {
  /// Compare two sightings of the same ball directly above the same mat spot.
  /// A single image cannot distinguish extra range from a raised ball.
  func clearance(above mat: Calibration) -> Double? {
    guard height == mat.height, ballRadius == mat.ballRadius, height > ballRadius + 0.01,
      focal > 100, abs(focal - mat.focal) < 0.5, k1 == mat.k1,
      abs(simd_length(up) - 1) < 0.01, simd_distance(up, mat.up) < 0.003,
      mat.up.y > 0.7, mat.inRange(mat.ball)
    else { return nil }
    let vertical = simd_normalize(mat.up)
    let baseRay = mat.ray(mat.ball)
    let base = baseRay * ((ballRadius - height) / simd_dot(baseRay, vertical))
    let direction = simd_normalize(ray(ball))
    // Closest point on the vertical through the reference ball to the new ray.
    let normal = vertical - direction * simd_dot(vertical, direction)
    guard simd_length_squared(normal) > 0.25 else { return nil }
    let lift = -simd_dot(base, normal) / simd_length_squared(normal)
    // Keep the two-sighting method's noise floor. Smaller gaps can be set by hand.
    let rounded = (lift * 1000).rounded() / 1000
    guard (0.003...Self.maximumTee).contains(rounded), height > ballRadius + rounded + 0.01,
      project(base + vertical * lift).distance(ball) < 2 else { return nil }
    return rounded
  }
}

/// Ball centers lie on a plane one radius plus tee height above the mat.
/// The four edges are kept with the shot so replay never uses a later phone pose.
struct GroundFootprint: Codable, Equatable {
  let corners: [Pixel]

  func contains(_ p: Pixel) -> Bool {
    guard corners.count == 4, p.x.isFinite, p.y.isFinite else { return false }
    var positive = false, negative = false
    for i in 0..<4 {
      let a = corners[i], b = corners[(i + 1) % 4]
      let cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
      guard cross.isFinite else { return false }
      if cross > 1e-6 { positive = true }
      if cross < -1e-6 { negative = true }
      if positive && negative { return false }
    }
    return positive || negative
  }
}

/// Perspective in the native 960 × 540 sensor, before display rotation.
/// Measurements stay in metres until the last projection. A visible ground
/// patch is evidence for placement, never a substitute for the measured height.
struct GroundGuide {
  let footprint: GroundFootprint
  let floor, roof: [Pixel]
  let grid: [[Pixel]]
  let left, right, axis: [Pixel]
  let chevrons: [[Pixel]]
  let sections: [[Pixel]]
  let ball: Pixel?
  let diameter: Double
  var corners: [Pixel] { footprint.corners }
  func contains(_ p: Pixel) -> Bool { footprint.contains(p) }

  init?(calibration c: Calibration, center: Pixel, half: Double, forward: V3,
        ball: Pixel?, length: Double, wallHeight: Double,
        intrinsics: (fx: Double, fy: Double, cx: Double, cy: Double)? = nil) {
    let lift = c.ballRadius + c.tee
    guard (100...4000).contains(c.focal), (0.1...3).contains(c.height),
      (0.001...0.2).contains(lift), lift + 0.02 < c.height, c.k1.isFinite,
      (5...255).contains(half), (0.1...12).contains(length), (0.01...1).contains(wallHeight),
      abs(simd_length(c.up) - 1) < 0.025, (0...959).contains(center.x),
      (0...539).contains(center.y)
    else { return nil }
    let up = simd_normalize(c.up)
    let flat = forward - up * simd_dot(forward, up)
    guard simd_length(flat).isFinite, simd_length(flat) > 0.001 else { return nil }
    let heading = simd_normalize(flat)
    let across = simd_cross(up, heading)
    let drop = c.height - lift
    // Measured sensor intrinsics describe the actual preview. Keep the centered
    // calibration and its radial model for cameras without a matrix.
    func project(_ p: V3) -> Pixel {
      guard let k = intrinsics else { return c.project(p) }
      return Pixel(k.cx + k.fx * p.x / p.z, k.cy - k.fy * p.y / p.z)
    }
    func intersect(_ p: Pixel) -> V3? {
      let ray = intrinsics.map { V3((p.x - $0.cx) / $0.fx, ($0.cy - p.y) / $0.fy, 1) } ?? c.ray(p)
      let slope = -simd_dot(ray, up)
      guard slope > 0.01 else { return nil }
      let point = ray * (drop / slope)
      guard point.z > 0.05, simd_length(point) < 12 else { return nil }
      return point
    }
    guard let center3 = intersect(center) else { return nil }

    // Follow the horizon even on a rolled or portrait device. Each end of the
    // zone is back-projected to the ball plane. Limit the far edge near a
    // grazing horizon rather than drawing an unbounded patch above the floor.
    let level = SIMD2(up.y, up.x * (intrinsics.map { $0.fy / $0.fx } ?? 1))
    let x = simd_length(level) > 0.001 ? simd_normalize(level) : SIMD2(1.0, 0)
    let y = SIMD2(x.y, -x.x)
    let span = half / (abs(x.x) + abs(x.y))
    func pixel(_ a: Double, _ b: Double) -> Pixel {
      Pixel(center.x + a * x.x + b * y.x, center.y + a * x.y + b * y.y)
    }
    let near = -span
    var far = span
    for _ in 0..<12 {
      if let p = intersect(pixel(0, far)), p.z <= 1.85 * center3.z,
        intersect(pixel(-span, far)) != nil, intersect(pixel(span, far)) != nil { break }
      far *= 0.80
    }
    guard let a = intersect(pixel(-span, near)), let b = intersect(pixel(span, near)),
      let f = intersect(pixel(0, far)), let n = intersect(pixel(0, near)),
      far > 3 else { return nil }
    // Start with a constant world width, then flare the far side on a
    // shallow view. Preserve at least 90% of the selected image width so
    // off-centre placements stay inside the visible, searchable patch.
    let farWidth = span * max(0.90, min(1, n.z / f.z))
    guard let d = intersect(pixel(-farWidth, far)), let e = intersect(pixel(farWidth, far))
    else { return nil }
    let volume = [a, b, e, d]
    let mask = GroundFootprint(corners: volume.map(project))
    guard mask.contains(center) else { return nil }
    let base = volume.map { $0 - up * lift }
    let height = min(c.height * 0.34, max(lift + c.ballRadius, min(0.18, simd_distance(a, b) * 0.25)))
    let top = base.map { $0 + up * height }
    guard (base + top).allSatisfy({ $0.z > 0.025 }) else { return nil }
    self.footprint = mask
    self.floor = base.map(project)
    self.roof = top.map(project)
    var lines = [[Pixel]]()
    for t in [0.25, 0.5, 0.75] {
      func blend(_ i: Int, _ j: Int) -> Pixel {
        project(base[i] + (base[j] - base[i]) * t)
      }
      lines.append([blend(0, 1), blend(3, 2)])
      lines.append([blend(0, 3), blend(1, 2)])
    }
    self.grid = lines

    // The aim belongs to the detected ball, while the detector stays fixed.
    let actual = ball.flatMap { mask.contains($0) ? $0 : nil }
    self.ball = actual
    let anchor = actual.flatMap(intersect) ?? center3
    let focal = intrinsics.map { sqrt($0.fx * $0.fy) } ?? c.focal
    self.diameter = 2 * c.ballRadius * focal / anchor.z
    let origin = anchor - up * lift
    let width = min(0.30, max(0.09, simd_distance(a, b) * 0.42))
    // At overhead mounts a tall near panel can cover the arrows. Bound its
    // height relative to lane width while retaining full height at low pitch.
    let clearance = 0.70 * width / max(0.01, abs(up.z))
    let rise = up * min(wallHeight, c.height * 0.60, clearance)
    // Limit the lane before any vertex could pass behind the phone.
    var run = length
    let start = origin - across * width, finish = origin + across * width
    for p in [start, finish, start + rise, finish + rise] {
      guard p.z > 0.035 else { return nil }
      if heading.z < 0 { run = min(run, (p.z - 0.035) / -heading.z) }
    }
    guard run > 0.05 else { return nil }
    func wall(_ p: V3) -> [Pixel] {
      let end = p + heading * run
      return [p, end, end + rise, p + rise].map(project)
    }
    self.left = wall(start)
    self.right = wall(finish)
    self.axis = [origin, origin + heading * run].map(project)
    // Project equally spaced cross-sections in metres. Their uprights
    // distinguish a side-on view of two walls from flat parallel stripes.
    let spacing = length > 3 ? 1.0 : (length > 2 ? 0.5 : 0.25)
    self.sections = stride(from: spacing, to: run, by: spacing).map { distance in
      let offset = heading * distance
      let a = start + offset, b = finish + offset
      return [a + rise, a, b, b + rise].map(project)
    }
    var arrows = [[Pixel]]()
    // Space arrows along the visible part of the projected line. A close
    // camera often sees only the first few decimetres after impact.
    var visible = run
    for _ in 0..<16 {
      let end = project(origin + heading * visible)
      if (6...953).contains(end.x), (6...533).contains(end.y) { break }
      visible *= 0.80
    }
    for fraction in [0.23, 0.50, 0.82] {
      let base = origin + heading * (visible * fraction)
      let arm = min(width * 0.35, visible * 0.095)
      arrows.append([base - across * arm, base + heading * arm, base + across * arm].map(project))
    }
    self.chevrons = arrows
  }
}
