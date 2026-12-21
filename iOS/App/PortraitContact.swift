import Foundation
import simd

/// Camera-clock seconds since the first retained frame. The uncertainty
/// estimates describe sensitivity to projection and sampling assumptions,
/// not calibrated probabilities or a measured clubface contact time.
struct PortraitContact: Codable {
  struct Flight: Codable {
    let seconds: Double
    let uncertainty: Double
    let observations: Int
    let hiddenFrames: Double
    let medianErrorPixels: Double
  }

  let ball: Flight
  let clubSeconds: Double?
  let soundSeconds: Double?
  let seconds: Double?
  let uncertainty: Double
  let conflict: Bool

  func needsReview(at burstTime: Double, hint: Double? = nil) -> Bool {
    guard let seconds, seconds.isFinite, burstTime.isFinite else { return true }
    // The burst can sit between the trigger and fitted time. Check all
    // three directly so two adjacent-frame allowances cannot accumulate.
    if let hint, !hint.isFinite || abs(seconds - hint) * Self.hz > 1.5 { return true }
    // The learned launch fit expects an early observation. A later track
    // can time a review without validating a shot for scoring.
    return conflict || uncertainty * Self.hz > 1 || ball.hiddenFrames > 3
      || abs(seconds - burstTime) * Self.hz > 1.5
  }

  static let diameterRatio = 0.4...1.3
  private static let hz = 240.0

  private static func median(_ values: [Double]) -> Double {
    let a = values.sorted()
    return (a[(a.count - 1) / 2] + a[a.count / 2]) / 2
  }

  // The upright crop reverses sensor scan direction. This is the same
  // row correction as PortraitSolver.launch, in absolute movie seconds.
  private static func time(_ frame: Double, x: Double, offset: Int, scan: Double) -> Double {
    frame - scan * ((x + Double(offset) + 0.5) / 540 - 0.5)
  }

  /// Back-project an outward path to a previously verified address. At
  /// constant 3D velocity the pixel radius is proportional to (t-contact)
  /// divided by depth. Search a bounded range of receding depth rates.
  /// For each rate fit the depth-corrected radii by median pairwise slope.
  static func flight(
    track: [[Double]], times: [Double], address: Pixel, diameter: Double,
    offset: Int, scan: Double, range: Double
  ) -> Flight? {
    guard (2...60).contains(diameter), (0...0.01).contains(scan), (0...76).contains(offset),
      (0.25...20).contains(range), (0..<464).contains(address.x),
      (0..<192).contains(address.y), track.count >= 3
    else { return nil }
    var seconds = [Double]()
    var radii = [Double]()
    var points = [SIMD2<Double>]()
    for row in track.prefix(7) {
      guard row.count >= 5, row.prefix(5).allSatisfy(\.isFinite),
        let index = Int(exactly: row[0]), times.indices.contains(index),
        (0..<464).contains(row[1]), (0..<192).contains(row[2]),
        diameterRatio.contains(row[3] / diameter), row[4] >= 0.18
      else { return nil }
      let t = time(times[index], x: row[1], offset: offset, scan: scan)
      let xy = SIMD2(row[1] - address.x, row[2] - address.y)
      let radius = length(xy)
      guard t.isFinite, radius > (radii.last ?? 0) else { return nil }
      if let last = seconds.last, !(0.4...3.6).contains((t - last) * hz) { return nil }
      seconds.append(t)
      radii.append(radius)
      points.append(xy)
    }
    let end = radii.count - 1
    let distance = radii[end] - radii[0]
    guard distance >= 0.8 * diameter else { return nil }
    let axis = points[end] / radii[end]
    guard
      points.allSatisfy({
        dot($0, axis) > 0 && abs($0.x * axis.y - $0.y * axis.x) <= max(3, 0.35 * diameter)
      })
    else { return nil }

    let ticks = seconds.map { ($0 - seconds[0]) * hz }
    var fits: [(loss: Double, error: Double, back: Double, slope: Double)] = []
    for step in 0...20 {
      // 110 m/s is also the solver's upper bound on forward velocity.
      let rate = Double(step) / 20 * min(0.2, 110 / (hz * range))
      let scaled = ticks.indices.map { radii[$0] * (1 + rate * ticks[$0]) }
      var slopes = [Double]()
      for i in 0..<end {
        for j in (i + 1)...end {
          slopes.append((scaled[j] - scaled[i]) / (ticks[j] - ticks[i]))
        }
      }
      let slope = median(slopes)
      guard slope >= 1 else { continue }
      let intercept = median(ticks.indices.map { scaled[$0] - slope * ticks[$0] })
      let errors = ticks.indices.map {
        abs((slope * ticks[$0] + intercept) / (1 + rate * ticks[$0]) - radii[$0])
      }
      // With only three samples, two endpoints fit exactly at every
      // candidate rate. A bounded mean term also uses the middle sample.
      let error = median(errors)
      let mean = errors.reduce(0.0) { $0 + min(6, $1) } / Double(errors.count)
      fits.append((error + 0.25 * mean, error, intercept / slope, slope))
    }
    guard let best = fits.min(by: { $0.loss < $1.loss }), best.error <= 2,
      (0...6).contains(best.back)
    else { return nil }
    // Similar fits can agree within a pixel yet cross the origin at
    // different times. Carry this ambiguity forward rather than picking
    // the most convenient timestamp for the trigger.
    let spread =
      fits.filter { $0.error <= best.error + 0.6 }
      .map { abs($0.back - best.back) }.max() ?? 0
    let sampling = max(0.7, best.error * 1.48) * (1 + best.back / ticks[end]) / best.slope
    let uncertainty = max(0.25, spread + sampling)
    if best.back > 4 {
      guard ticks.count >= 4, distance >= 1.5 * diameter, uncertainty <= 1.25 else { return nil }
    }
    let contact = seconds[0] - best.back / hz
    guard contact.isFinite, contact >= 0 else { return nil }
    return Flight(
      seconds: contact, uncertainty: uncertainty / hz, observations: ticks.count,
      hiddenFrames: best.back, medianErrorPixels: best.error)
  }

  /// Fit the local swing arc to the five pre-strike silhouettes, with
  /// no ball-flight samples. The closest projected point is only a proxy
  /// for the clubface. Reject broad misses and stationary or receding heads.
  static func approach(
    _ trace: PortraitClubTrace.Approach, times: [Double], address: Pixel, diameter: Double,
    offset: Int, scan: Double
  ) -> Double? {
    guard trace.points.count == 5, times.count >= 5, (4...24).contains(diameter),
      (0...0.24 * diameter).contains(trace.rmsPixels), (0...0.01).contains(scan)
    else { return nil }
    let t = trace.points.indices.map {
      time(times[$0], x: trace.points[$0].x, offset: offset, scan: scan)
    }
    guard zip(t, t.dropFirst()).allSatisfy({ (0.4...1.6).contains(($1 - $0) * hz) })
    else { return nil }
    var matrix = simd_double3x3(diagonal: .zero)
    var x = SIMD3<Double>.zero
    var y = x
    for i in t.indices {
      let tick = (t[i] - t[4]) * hz
      let basis = SIMD3(1, tick, tick * tick)
      for j in 0..<3 { matrix[j] += basis * basis[j] }
      x += basis * (trace.points[i].x - address.x)
      y += basis * (trace.points[i].y - address.y)
    }
    let a = matrix.inverse * x
    let b = matrix.inverse * y
    let speed = hypot(a.y, b.y)
    guard speed > 0.15 * diameter, a.x * a.y + b.x * b.y < 0 else { return nil }
    func separation(_ dt: Double) -> Double {
      let p = SIMD3(1, dt, dt * dt)
      return hypot(dot(p, a), dot(p, b))
    }
    let offsets = (0...80).map { Double($0) / 16 }
    guard let nearest = offsets.min(by: { separation($0) < separation($1) }),
      nearest > 0, nearest < 5, separation(nearest) <= 1.25 * diameter,
      separation(0) - separation(nearest) > 0.5 * diameter
    else { return nil }
    return t[4] + nearest / hz
  }

  static func combine(
    _ ball: Flight, club: Double?, hint: Double?, soundDelta: Double?, range: Double
  ) -> Self {
    // A remote input is excluded at capture. Correct only propagation
    // delay at nominal air temperature. Device latency remains uncertain.
    var sound: Double?
    if let hint, let soundDelta, hint.isFinite, (-0.375...0.04).contains(soundDelta),
      (0.25...20).contains(range)
    {
      let corrected = hint + soundDelta - range / 343
      if corrected >= 0 { sound = corrected }
    }
    let club = club.flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
    var weight = 1 / pow(max(0.25, ball.uncertainty * hz), 2)
    var sum = weight * ball.seconds
    var conflict = false
    if let club, let sound, abs(club - sound) * hz > 2.5 { conflict = true }
    var uncertainty = ball.uncertainty
    for (value, noise) in [(club, 1.25), (sound, 1.5)] {
      guard let value else { continue }
      let delta = abs(value - ball.seconds)
      if delta * hz > 2.5 { conflict = true }
      uncertainty = max(uncertainty, delta / 2)
      weight += 1 / (noise * noise)
      sum += value / (noise * noise)
    }
    return Self(
      ball: ball, clubSeconds: club, soundSeconds: sound,
      seconds: conflict ? nil : sum / weight, uncertainty: uncertainty, conflict: conflict)
  }
}
