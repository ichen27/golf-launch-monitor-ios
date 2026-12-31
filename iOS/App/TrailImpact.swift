import Foundation

/// The close, right-handed camera looks forward from the trail side.
/// Estimate contact from the moving silhouette on both sides of the ball.
/// Coordinates are metres along the shot and towards the toe. The reference
/// plane passes through the resting ball. Height and loft are not observed.
struct TrailImpact {
  let values: [Double]
  let points: [StrikeSample]

  // Reject missing exposure metadata and frames with excessive motion blur.
  // Allow some rounding of the camera's requested 1/6000 s shutter.
  static func usableExposure(_ seconds: Double) -> Bool {
    seconds > 0 && seconds <= 1.0 / 5000
  }

  private struct Sample {
    let point: StrikeSample
    let time, along, across, toe, slope, span, thickness: Double
  }

  private static func line(_ x: [Double], _ y: [Double]) -> (Double, Double) {
    let n = Double(x.count)
    let mx = x.reduce(0, +) / n
    let my = y.reduce(0, +) / n
    var xx = 0.0
    var xy = 0.0
    for i in x.indices {
      xx += (x[i] - mx) * (x[i] - mx)
      xy += (x[i] - mx) * (y[i] - my)
    }
    let slope = xy / max(xx, 1e-12)
    return (my - slope * mx, slope)
  }

  // Use the estimated approach only to locate the moving pixels. Mask the
  // resting ball and the actual flight samples, including through overlap.
  private static func sample(
    _ shot: StrikeCapture, frame: StrikeCapture.Frame, base: UnsafeRawBufferPointer,
    rest: StrikeSample, plane: StrikeClub.Plane, launch: StrikeLaunch
  ) -> Sample? {
    let dt = frame.time - launch.impactSeconds
    guard abs(dt) <= 0.018, usableExposure(frame.exposure) else { return nil }
    let wood = shot.closeDriver
    let speed = launch.speedMPS / (wood ? 1.44 : 1.32)
    let scale = rest.diameter / 0.04267
    let moving = shot.samples.first { $0.time == frame.time && $0.time > rest.time }
    let yaw = StrikeCapture.closeYaw * .pi / 180
    let c = cos(yaw)
    let s = sin(yaw)
    // Reference to target basis after removing sensor roll and tilt.
    func project(_ x: Double, _ y: Double) -> SIMD2<Double> {
      let p = plane.project(x, y)
      return SIMD2(c * p.x - s * p.y, s * p.x + c * p.y)
    }
    let u = speed * dt * (dt < 0 ? 1 : (wood ? 0.67 : 0.77))
    let cx = rest.x + (u - (wood ? 0.062 : 0.032)) * scale * c
    let cy = rest.y + (-s * u - 0.43 * u * u) * scale * plane.s
    let x0 = max(1, Int(cx - 0.175 * scale))
    let x1 = min(958, Int(cx + 0.175 * scale))
    let y0 = max(1, Int(cy - 0.155 * scale))
    let y1 = min(538, Int(cy + 0.140 * scale))
    guard x0 < x1, y0 < y1 else { return nil }
    // Find the broad moving silhouette. A reflection can split the crown
    // into disjoint bright and dark regions. Use capped contrast and the
    // change in local texture so a smooth displaced shadow gets less weight.
    let half = wood ? 0.058 : 0.033
    let baseOffset = wood ? 0.061 : 0.034
    let ratio = wood ? 0.67 : 0.77
    var cloud: [(Double, Double, Double, Double, Double)] = []
    cloud.reserveCapacity(2500)
    frame.pixels.withUnsafeBytes { (image: UnsafeRawBufferPointer) in
      for j in y0...y1 {
        let y = Double(j)
        let row = j * 960
        let rowTime = dt + (y - 269.5) * shot.assumedReadoutSeconds / 540
        let travel = speed * rowTime * (rowTime < 0 ? 1 : ratio)
        for i in x0...x1 {
          let index = row + i
          let delta = Int(image[index]) - Int(base[index])
          if abs(delta) < 15 { continue }
          let x = Double(i)
          if hypot(x - rest.x, y - rest.y) < 0.61 * rest.diameter { continue }
          if let moving, hypot(x - moving.x, y - moving.y) < 0.64 * moving.diameter { continue }
          let p = project(x, y)
          // Compensate the moving row and subtract the nominal swing arc.
          let a = p.x - travel + baseOffset - 0.3 * travel * travel * travel
          let b = p.y + 0.48 * travel * travel
          guard abs(a) < half + 0.080, abs(b) < 0.13 else { continue }
          let horizontal = Int(image[index + 1]) - Int(image[index - 1])
          let vertical = Int(image[index + 960]) - Int(image[index - 960])
          let edge = min(1.0, Double(abs(horizontal) + abs(vertical)) / 38)
          let change = min(1.0, Double(abs(delta) - 13) / 36)
          let w = change * (0.36 + 0.64 * edge)
          cloud.append((a, b, w, x, y))
        }
      }
    }
    let needed = (wood ? 0.25 : 0.105) * rest.diameter * rest.diameter
    guard Double(cloud.count) >= needed else { return nil }
    // Recenter on strong motion, giving less influence to a shaft joining
    // the heel. The search never uses a known strike point or club speed.
    var ax = 0.0
    var ay = 0.0
    for pass in 0...2 {
      let sx = half + (pass == 0 ? 0.048 : 0.012)
      let sy = pass == 0 ? 0.095 : (wood ? 0.074 : 0.059)
      var nx = 0.0
      var ny = 0.0
      var n = 0.0
      for (x, y, w, _, _) in cloud {
        let dx = (x - ax) / sx
        let dy = (y - ay) / sy
        let weight = w * max(0, 1 - 0.65 * (dx * dx + dy * dy))
        nx += x * weight
        ny += y * weight
        n += weight
      }
      guard n >= needed * 0.32 else { return nil }
      ax = nx / n
      ay = ny / n
    }
    var mass = 0.0
    var xx = 0.0
    var yy = 0.0
    var xy = 0.0
    var px = 0.0
    var py = 0.0
    var toe = 0.0
    var top = 0.0
    for (x, y, w, u, v) in cloud {
      let dx = x - ax
      let dy = y - ay
      guard abs(dx) < half + 0.008, abs(dy) < (wood ? 0.071 : 0.056) else { continue }
      mass += w
      xx += w * dx * dx
      xy += w * dx * dy
      yy += w * dy * dy
      px += w * u
      py += w * v
      toe += w * max(0, dy)
      top += w * max(0, -dy)
    }
    guard mass >= needed, yy / mass > 0.00008, xx / mass > 0.000012,
      min(toe, top) > 0.002 * mass
    else { return nil }
    let width = sqrt(xx / mass) * 3.6
    let span = sqrt(yy / mass) * 3.6
    let time = dt + (py / mass - 269.5) * shot.assumedReadoutSeconds / 540
    let travel = speed * time * (time < 0 ? 1 : ratio)
    guard (0.0016...0.015).contains(abs(time)) else { return nil }
    let point = StrikeSample(x: px / mass, y: py / mass, diameter: span * scale, time: frame.time)
    return Sample(
      point: point, time: time, along: travel + ax - baseOffset,
      across: ay - 0.48 * travel * travel, toe: ay + toe * 4 / mass - 0.48 * travel * travel,
      slope: xy / yy, span: span, thickness: width)
  }

  private static func features(_ rows: [Sample], wood: Bool) -> [Double]? {
    guard rows.count >= 2, let first = rows.first, let last = rows.last,
      last.time - first.time >= 0.003, min(abs(first.time), abs(last.time)) <= 0.009,
      zip(rows, rows.dropFirst()).allSatisfy({ $0.along < $1.along })
    else { return nil }
    let times = rows.map(\.time)
    let dist = rows.map { $0.along + (wood ? 0.062 : 0.032) }
    let (x, speed) = line(times, dist)
    guard (8...68).contains(speed) else { return nil }
    let (center, path) = line(
      dist, rows.enumerated().map { $0.element.across + 0.50 * dist[$0.offset] * dist[$0.offset] })
    let (toe, toePath) = line(
      dist, rows.enumerated().map { $0.element.toe + 0.5 * dist[$0.offset] * dist[$0.offset] })
    let (edge, turn) = line(dist, rows.map(\.slope))
    let (span, _) = line(dist, rows.map(\.span))
    let (width, _) = line(dist, rows.map(\.thickness))
    return [x, speed, center, path, toe, toePath, edge, turn, span, width]
  }

  static func measure(_ shot: StrikeCapture, launch: StrikeLaunch) -> TrailImpact? {
    guard shot.close, shot.width == 960, shot.height == 540, shot.direction == 1,
      shot.assumedReadoutSeconds > 0, (30...100).contains(shot.fov),
      abs(shot.tilt - StrikeCapture.closeTilt) <= 3, abs(shot.roll) <= 1.5,
      let rest = shot.samples.first, (12...40).contains(rest.diameter),
      (0..<960).contains(rest.x), (0..<540).contains(rest.y),
      (15...90).contains(launch.speedMPS), launch.impactSeconds.isFinite,
      let first = shot.frames.first, first.time < launch.impactSeconds - 0.025,
      shot.frames.allSatisfy({ $0.pixels.count == 960 * 540 && $0.time.isFinite })
    else { return nil }
    let plane = StrikeClub.Plane(shot, rest)
    let samples = first.pixels.withUnsafeBytes { (base: UnsafeRawBufferPointer) in
      shot.frames.compactMap { frame in
        sample(shot, frame: frame, base: base, rest: rest, plane: plane, launch: launch)
      }
    }
    guard let before = features(samples.filter { $0.time < 0 }, wood: shot.closeDriver),
      let after = features(samples.filter { $0.time > 0 }, wood: shot.closeDriver)
    else { return nil }
    let x =
      [
        launch.speedMPS, launch.elevationDeg, launch.azimuthDeg, rest.diameter, rest.x, rest.y,
        shot.tilt, shot.fov,
      ] + before + after
    guard x.allSatisfy(\.isFinite) else { return nil }
    return TrailImpact(values: x, points: samples.map(\.point))
  }
}

/// Optional export from the archived Trail fit in rust/lead/src/portrait/views/trail/fit.rs.
/// The regressions estimate likely deliveries from synthetic training examples.
struct TrailFit: Decodable {
  struct Regression: Decodable {
    let columns: [Int]
    let vector: Bool
    let center, scale, bias: [Double]
    let weights: [[Double]]

    func evaluate(_ features: [Double]) -> [Double]? {
      let n = columns.count
      guard (1...34).contains(n), Set(columns).count == n,
        features.count == 34, scale.count == n, center.count == n,
        bias.count == 8, weights.count == 8, weights.allSatisfy({ $0.count == n }),
        columns.allSatisfy({ features.indices.contains($0) }),
        scale.allSatisfy({ $0 > 0 && $0.isFinite }),
        features.allSatisfy(\.isFinite)
      else { return nil }
      var result = bias
      for (i, k) in columns.enumerated() {
        let z = (features[k] - center[i]) / scale[i]
        guard z.isFinite else { return nil }
        let v = min(2.5, max(-2.5, z))
        for j in result.indices { result[j] += v * weights[j][i] }
      }
      if vector {
        let back = result[6]
        let side = result[7]
        result[6] = hypot(back, side) * features[0]
        result[7] = atan2(side, back) * 180 / .pi
      }
      return result.allSatisfy(\.isFinite) ? result : nil
    }
  }
  struct Family: Decodable {
    let simple, motion: Regression
    let use: [Bool]
    let speedScale: Double
    func resolve(_ shot: StrikeCapture, launch: StrikeLaunch, track: TrailImpact?) -> (
      StrikeClub?, SpinReading
    )? {
      let v = launch.speedMPS
      let e = launch.elevationDeg
      let a = launch.azimuthDeg
      guard use.count == 8, abs(a) <= 16,
        (shot.closeDriver ? 42...80 : 25...60).contains(v),
        (shot.closeDriver ? 5...20 : 10...30).contains(e),
        let track, track.values.count == 28
      else { return nil }
      let x = track.values
      let features = x + [v * e, e * a, v * a, (x[9] - x[19]) / v, x[20] - x[10], x[24] - x[14]]
      guard let prior = simple.evaluate(features), let sensed = motion.evaluate(features) else {
        return nil
      }
      // The development split decides which outputs benefit from the
      // silhouette. Never fill missing contact estimates with a center hit.
      let y = use.indices.map { use[$0] ? sensed[$0] : prior[$0] }
      let speed = y[0]
      let path = y[1]
      let face = y[2]
      guard (45...130).contains(speed), abs(path) <= 15, abs(face) <= 20,
        abs(y[3]) <= 30, abs(y[4]) <= 18, (3...45).contains(y[5])
      else { return nil }
      let club = StrikeClub(
        speedMPS: speed * 0.44704, pathDeg: path, faceDeg: face,
        lateralMM: use[3] ? y[3] : nil, points: track.points, heightMM: use[4] ? y[4] : nil,
        loftDeg: y[5])
      guard (400...12000).contains(y[6]), abs(y[7]) <= 65 else {
        return (club, .none("Spin outside the tested range."))
      }
      let cue: String
      switch (use[6], use[7]) {
      case (true, true): cue = "Launch and club motion"
      case (false, true): cue = "Launch rate · club motion for axis"
      case (true, false): cue = "Club motion for rate · launch axis"
      default: cue = "Launch and selected club"
      }
      return (
        club,
        SpinReading(
          source: .estimated, rpm: y[6], axisDegrees: y[7], reason: "Synthetic fit · " + cue)
      )
    }
  }
  let version: Int
  let driver, iron: Family
  static let current: TrailFit? = {
    guard let data = try? Data(contentsOf: Assets.file("../Experimental/TrailFit.json")),
      data.count <= 512_000, let fit = try? JSONDecoder().decode(TrailFit.self, from: data),
      fit.version == 2,
      [fit.driver, fit.iron].allSatisfy({
        (0.94...1.06).contains($0.speedScale) && $0.use.count == 8
      })
    else { return nil }
    return fit
  }()
}
