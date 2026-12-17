import Foundation

/// First-flight estimate for a level, high-angle camera across from the golfer.
/// Yaw is the known heading of the long image axis relative to the target
/// (zero for the square setup). Positive azimuth is the golfer's right.
struct StrikeLaunch {
  let speedMPS, elevationDeg, azimuthDeg: Double
  let impactSeconds, medianPixelError: Double
  // Fraction of each fit tolerance used by speed, elevation and azimuth.
  var fitErrors: SIMD3<Double>?

  private struct Observation {
    let center: SIMD2<Double>
    let diameter, time: Double
  }

  private struct Fit {
    let launch: StrikeLaunch
    let impact, cost, maxCenterError, maxSizeError, depthUncertainty: Double
  }

  /// Supply the last stationary ball followed by airborne observations in
  /// sensor pixels and seconds. An unresolved or inconsistent track is a miss.
  static func solve(
    samples: [StrikeSample], width: Int, height: Int, horizontalFOVDegrees: Double,
    downTiltDegrees: Double, direction: Double, yaw: Double = 0
  ) -> StrikeLaunch? {
    guard width > height, height > 0, abs(direction) == 1, yaw.isFinite,
      (30...110).contains(horizontalFOVDegrees), (35...90).contains(downTiltDegrees),
      samples.count >= 5, let rest = samples.first, let last = samples.last,
      (10...90).contains(rest.diameter), last.time - rest.time <= 0.085,
      (last.x - rest.x) * direction > 0.20 * Double(width),
      zip(samples, samples.dropFirst()).allSatisfy({
        $1.time > $0.time && $1.time - $0.time <= 0.018 && ($1.x - $0.x) * direction > 0
      }),
      samples.allSatisfy({
        let r = $0.diameter / 2
        return r >= 4 && $0.x >= r && $0.x <= Double(width) - r && $0.y >= r
          && $0.y <= Double(height) - r
      })
    else { return nil }

    let f = 0.5 * Double(width) / tan(horizontalFOVDegrees * .pi / 360)
    let tilt = downTiltDegrees * .pi / 180
    let s = sin(tilt)
    let c = cos(tilt)
    let principal = SIMD2(Double(width - 1), Double(height - 1)) * 0.5
    func observation(_ sample: StrikeSample) -> Observation {
      let p = SIMD2(sample.x, sample.y) - principal
      // Undo the off-axis enlargement of an area-equivalent sphere diameter.
      let d = sample.diameter / sqrt(sqrt(1 + (p * p).sum() / (f * f)))
      return Observation(center: p, diameter: d, time: sample.time - rest.time)
    }
    let start = observation(rest)
    let flight = samples.dropFirst().map(observation)
    let scale = 0.04267 / start.diameter
    let depth = f * scale
    let gravity = 4.903325 / depth

    // Search the interval between the last stationary and first moving frames.
    // At fixed impact time, cross-multiplying the pinhole equations makes
    // velocity a linear fit. Eliminate image-plane velocity to solve depth rate.
    func fit(impact: Double) -> Fit? {
      var weight = 0.0
      var cross = 0.0
      var norm = 0.0
      var a = SIMD2<Double>.zero
      var b = SIMD2<Double>.zero
      for p in flight {
        let t = p.time - impact
        let g = gravity * t * t
        let residual = p.center * (1 + s * g) - start.center - SIMD2(0, f * c * g)
        let slope = p.center * t
        // Diameter is less reliable under translation blur than the centroid.
        let size = (p.diameter * (1 + s * g) - start.diameter) * 0.5
        let rate = p.diameter * t * 0.5
        a += residual * t
        b += slope * t
        weight += t * t
        cross += (residual * slope).sum() + size * rate
        norm += (slope * slope).sum() + rate * rate
      }
      norm -= (b * b).sum() / weight
      guard norm > 0 else { return nil }
      let zRate = ((a * b).sum() / weight - cross) / norm
      let pixelRate = (a + b * zRate) / weight
      let vx = direction * pixelRate.x * scale
      let vy = pixelRate.y * scale
      let vz = zRate * depth
      let right = direction * (s * vy - c * vz)
      let up = -c * vy - s * vz
      let horizontal = hypot(vx, right)
      var centerErrors = [Double]()
      centerErrors.reserveCapacity(flight.count)
      var cost = 0.0
      var maxCenter = 0.0
      var maxSize = 0.0
      for p in flight {
        let t = p.time - impact
        let g = gravity * t * t
        let ratio = 1 + t * zRate + s * g
        guard ratio > 0.35 else { return nil }
        let predicted = start.center + pixelRate * t + SIMD2(0, f * c * g)
        let error = predicted / ratio - p.center
        let size = start.diameter / ratio - p.diameter
        cost += (error * error).sum() + 0.25 * size * size
        let distance = hypot(error.x, error.y)
        centerErrors.append(distance)
        maxCenter = max(maxCenter, distance)
        maxSize = max(maxSize, abs(size) / p.diameter)
      }
      centerErrors.sort()
      let n = centerErrors.count
      let median = 0.5 * (centerErrors[(n - 1) / 2] + centerErrors[n / 2])
      let launch = StrikeLaunch(
        speedMPS: hypot(horizontal, up),
        elevationDeg: atan2(up, horizontal) * 180 / .pi,
        azimuthDeg: atan2(right, vx) * 180 / .pi + yaw,
        impactSeconds: rest.time + impact, medianPixelError: median)
      // A one-pixel observation error projected onto the fitted depth velocity.
      return Fit(
        launch: launch, impact: impact, cost: cost, maxCenterError: maxCenter,
        maxSizeError: maxSize, depthUncertainty: depth / sqrt(norm))
    }

    let step = flight[0].time / 128
    let trials = (0...128).compactMap { fit(impact: step * Double($0)) }
    guard let coarse = trials.min(by: { $0.cost < $1.cost }) else { return nil }
    var best = coarse
    for i in -16...16 {
      let time = coarse.impact + Double(i) * step / 16
      if time >= 0, time <= flight[0].time, let trial = fit(impact: time), trial.cost < best.cost {
        best = trial
      }
    }

    var result = best.launch
    guard (5...92).contains(result.speedMPS), (0.5...60).contains(result.elevationDeg),
      abs(result.azimuthDeg) < 30, best.maxCenterError < 3, best.maxSizeError < 0.18,
      best.cost / Double(flight.count) < 4,
      best.depthUncertainty < 0.04 * result.speedMPS
    else { return nil }
    // Even with good reprojection, a short arc can permit different impact
    // times and substantially different launch angles within pixel noise.
    let depthFraction = best.depthUncertainty / (0.04 * result.speedMPS)
    var errors = SIMD3(best.maxSizeError / 0.18, depthFraction * s, depthFraction * c)
    for trial in trials where trial.cost <= best.cost + 4 {
      let speed = abs(trial.launch.speedMPS - result.speedMPS)
      let elevation = abs(trial.launch.elevationDeg - result.elevationDeg)
      let direction = abs(trial.launch.azimuthDeg - result.azimuthDeg)
      if speed > 2 || elevation > 3 || direction > 3 { return nil }
      errors.x = max(errors.x, speed / 2)
      errors.y = max(errors.y, elevation / 3)
      errors.z = max(errors.z, direction / 3)
    }
    result.fitErrors = errors
    return result
  }
}
