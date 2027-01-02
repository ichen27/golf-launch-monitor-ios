import Foundation

/// Coordinates are in luma pixels (integers denote pixel centers). Diameter is
/// the diameter of a disk with the same projected area. Time is sensor PTS in s.
struct StrikeSample {
  let x, y, diameter, time: Double
}

/// One shot on the camera queue. The projected mat footprint constrains acquisition only.
/// After lock, check the measured footprint, then track across the whole frame.
/// The caller retains the luma plane only for the duration of process().
final class StrikeTracker {
  private let seedX, seedY, direction: Double
  private let zoneRadius: Int
  private var candidate: StrikeSample?
  var detected: StrikeSample? { placementError == nil ? locked : candidate }

  // Only inspect the small setup area at preview cadence. The normal trigger
  // ranks the closest candidate, which can hide a second ball from the player.
  static func hasSecondBall(in luma: UnsafePointer<UInt8>, width: Int, height: Int,
    stride: Int, x: Double, y: Double, radius: Int, beside ball: StrikeSample,
    searchBox: Bool = false) -> Bool {
    guard width == 960, height == 540, stride >= width, (0..<960).contains(x),
      (0..<540).contains(y), (1...270).contains(radius) else { return true }
    let frame = Frame(image: luma, width: width, height: height, pitch: stride, time: ball.time)
    let u = Int(x), v = Int(y)
    let levels = frame.localThresholds(x: u, y: v, radius: radius + 10)
    func another(_ threshold: UInt8) -> Bool {
      frame.find(x: (u - radius)...(u + radius), y: (v - radius)...(v + radius),
        sizes: 9.0...40.0, threshold: threshold) { other in
        if searchBox && !LeadMount.insideBox(Pixel(other.x, other.y)) { return nil }
        let separation = hypot(other.x - ball.x, other.y - ball.y)
        // A second regulation ball at the same depth or closer should
        // have comparable scale. Keep smaller candidates higher in the
        // frame where perspective can explain the difference.
        if searchBox, other.y >= ball.y - 3 * ball.diameter,
          other.diameter < LeadBallIssue.usableDiameter.lowerBound,
          other.diameter < 0.7 * ball.diameter { return nil }
        return separation > 0.6 * max(ball.diameter, other.diameter) ? separation : nil
      } != nil
    }
    return another(levels.normal) || (levels.shade < levels.normal && another(levels.shade))
      || (searchBox && levels.bright > levels.normal && another(levels.bright))
      || (searchBox && levels.middle < levels.normal && levels.middle > levels.shade && another(levels.middle))
  }
  private let foam: Bool
  private let ultraWide: Bool
  let extendedLead: Bool
  let boxed: Bool
  private let searchBox: Bool
  private var stableSince = 0.0
  private var lastTime: Double?
  private var threshold: UInt8 = 0
  private var background = [UInt8]()
  var restingLuma: [UInt8] { background }
  private var frameWidth = 0
  private var partialFrames = 0
  private var framesSinceRest = 0
  private var lastCover: Double?
  private var leadCandidate: Double?
  private var delayedByCue = false
  private(set) var confirmedLeadCue: Double?
  private var outgoing = [StrikeSample]()
  private var coveredTrack = [StrikeSample]()
  private var exposedFrames = 0
  private(set) var recoveredCover = false
  // One frame only. A likely departure may justify keeping video even
  // when the moving samples cannot support a launch.
  private(set) var reviewRest: StrikeSample?
  private(set) var locked: StrikeSample?
  private(set) var placementError: String?

  init(seedX: Double, seedY: Double, direction: Double, zoneRadius: Int = 32, foam: Bool = false,
    ultraWide: Bool = false, extendedLead: Bool = false, boxed: Bool = false, searchBox: Bool = false) {
    self.extendedLead = extendedLead
    self.boxed = boxed
    self.searchBox = searchBox
    self.foam = foam
    self.ultraWide = ultraWide && !foam
    self.zoneRadius = max(1, min(270, zoneRadius))
    self.seedX = seedX
    self.seedY = seedY
    self.direction = direction < 0 ? -1 : 1
  }

  /// When the original ball stays absent, return its last stationary observation
  /// followed by any airborne observations. An empty flight is still a result,
  /// so the app can explain a no-read and rearm for the next shot.
  func process(
    luma: UnsafePointer<UInt8>, width: Int, height: Int, stride: Int, time: Double,
    closeFOV: Double? = nil, inZone: ((StrikeSample) -> Bool)? = nil, leadCue: Bool = false
  ) -> [StrikeSample]? {
    confirmedLeadCue = nil
    recoveredCover = false
    reviewRest = nil
    guard width > 0, height > 0, time.isFinite, (0..<Double(width)).contains(seedX),
      (0..<Double(height)).contains(seedY),
      stride >= width
    else { return nil }
    if let lastTime {
      guard time > lastTime else { return nil }
      if time - lastTime > 0.035 || width != frameWidth
        || (!background.isEmpty && background.count != width * height)
      {
        reset()
      }
    }
    frameWidth = width
    lastTime = time
    let frame = Frame(image: luma, width: width, height: height, pitch: stride, time: time)
    // An updated camera pose must not manufacture a launch out of a stale lock.
    if let locked, inZone?(locked) == false { reset() }
    guard let rest = locked else {
      acquire(frame, closeFOV: closeFOV, inZone: inZone)
      return nil
    }

    // Test the stationary silhouette first, even after a possible departure.
    // A passing club or shadow can temporarily obscure a ball that never moved.
    let sameBall = frame.measure(x: rest.x, y: rest.y, radius: rest.diameter / 2).map {
      hypot($0.x - rest.x, $0.y - rest.y) < 0.12 * rest.diameter
        && abs($0.diameter - rest.diameter) < 0.12 * rest.diameter
    } ?? false
    // A single partial rim may be the first moving frame. Let the flight
    // search use the last full silhouette unless the same rim persists.
    let partial = !sameBall && frame.hasRestingRim(rest, threshold: threshold, reference: background)
    partialFrames = partial ? partialFrames + 1 : 0
    if sameBall || partialFrames >= 3 || (foam && frame.hasRestingPatch(rest, threshold: threshold)) {
      framesSinceRest = 0
      lastCover = nil
      leadCandidate = nil
      delayedByCue = false
      coveredTrack.removeAll(keepingCapacity: true)
      exposedFrames = 0
      outgoing.removeAll(keepingCapacity: true)
      locked = StrikeSample(x: rest.x, y: rest.y, diameter: rest.diameter, time: time)
      return nil
    }
    framesSinceRest += 1
    let absence = time - rest.time
    if !foam && closeFOV == nil {
      // A temporal vote starts an additional short optical search. The ball
      // still has to disappear, clear the club and pass physical track checks.
      if leadCue { leadCandidate = time }
      // Lead only. A change beyond the ball silhouette means a foreground
      // object can explain the missing ball. Keep the original address and
      // its actual PTS. Never advance the clock with a fabricated sighting.
      switch frame.cover(at: rest, reference: background) {
      case .wide:
        reset()
        return nil
      case .local:
        lastCover = time
      case .clear:
        break
      }
      // A club present when the lock was acquired can leave a permanent
      // difference beside the ball. Check the newly exposed surface and
      // follow a separate series of bright moving disks during that cover.
      if lastCover != nil {
        if absence < 0.075, let point = coveredBall(frame, rest: rest) {
          coveredTrack.append(point)
        }
        exposedFrames = !partial && frame.exposed(at: rest, reference: background,
          smallBall: ultraWide, corroborated: ultraWide && max(outgoing.count, coveredTrack.count) >= 4)
          ? exposedFrames + 1 : 0
      }
    }
    // The first missing frame is tick 0, so the temporal window through
    // tick +24 needs 25 samples after rest. Cap the wait on dropped frames.
    let ready = ultraWide ? (framesSinceRest >= 25 || absence >= 0.120) : absence >= 0.075
    if ready {
      // A moving reflection on the head can resemble a flight. After cover
      // require the spot to stay clear and at least two outgoing sightings.
      // Otherwise hold the lock briefly for a resting ball to reappear.
      let confirmed = lastCover.map {
        time - $0 >= 0.008 && !partial && outgoing.count >= 2
      } ?? true
      if confirmed {
        // A lone late reflection cannot turn an optical no-read into a trajectory.
        let result = delayedByCue && outgoing.count < 2 ? [rest] : [rest] + outgoing
        if result.count >= 3 { confirmedLeadCue = leadCandidate }
        reset()
        return result
      }
      if absence >= 0.120 {
        // Fast balls can leave the frame before there are enough samples
        // to fit. Keep the video only after a full return window, exposed
        // turf and corroborating motion away from the original address.
        func movedAway(_ track: [StrikeSample]) -> Bool {
          track.dropFirst().contains {
            $0.time - rest.time < 0.075 && ($0.x - rest.x) * direction > 2 * rest.diameter
          }
        }
        if exposedFrames >= 3, movedAway(coveredTrack) || movedAway(outgoing) {
          reviewRest = rest
        }
        // Wait through the complete return window. The processor must also
        // verify the ordinary geometric launch fit before committing a burst.
        // Retain the original optical samples for compact, slow launches
        // that never separated enough to measure a moving foreground disk.
        let track = coveredTrack.count >= 4 ? coveredTrack
          : Array(outgoing.prefix { $0.time - rest.time < 0.075 })
        let separation = ultraWide ? max(6 * rest.diameter, Double(width) * 0.10) : Double(width) * 0.20
        if exposedFrames >= 3, track.count >= 4, let last = track.last,
          (last.x - rest.x) * direction > separation {
          let result = [rest] + track
          recoveredCover = true
          confirmedLeadCue = leadCandidate
          reset()
          return result
        }
        // A short, corroborated departure qualifies only as a trigger on
        // Ultra Wide. Give the temporal model the video and true address.
        // These weak motion samples must never become launch observations.
        if ultraWide, reviewRest != nil {
          recoveredCover = true
          reset()
          return [rest]
        }
        reset()
        return nil
      }
    }
    // Coverage can delay the first sighting. Allow a local search shortly
    // after a documented cover, never for unrelated motion long after it.
    // Subsequent samples and the launch solver keep their 18 ms gap limits.
    if lastCover != nil || delayedByCue, outgoing.count == 1, let first = outgoing.first,
      time - first.time > 0.018
    {
      outgoing.removeAll(keepingCapacity: true)
    }
    let recentCover = lastCover.map { time - $0 <= 0.018 } == true
    let recentCue = leadCandidate.map { time - $0 <= 0.018 } == true
    let retry = outgoing.isEmpty && absence > 0.018 && absence <= 0.100
      && (recentCover || recentCue)
    if retry || time - (outgoing.last ?? rest).time <= 0.018,
      let next = flight(frame, rest: rest, retry: retry)
    {
      if outgoing.isEmpty { delayedByCue = retry && !recentCover }
      outgoing.append(next)
    }
    return nil
  }

  private func reset() {
    coveredTrack.removeAll(keepingCapacity: true)
    exposedFrames = 0
    partialFrames = 0
    framesSinceRest = 0
    leadCandidate = nil
    delayedByCue = false
    lastCover = nil
    candidate = nil
    locked = nil
    background.removeAll()
    outgoing.removeAll(keepingCapacity: true)
  }

  // Close uses the same uncropped 960 × 540 frame as the preview. Check
  // depth using the live focal length, so a different lens FOV doesn't
  // silently turn a fixed pixel diameter into a different camera distance.
  static func closePlacement(_ ball: StrikeSample, fov: Double) -> String? {
    guard (340...460).contains(ball.x), (270...400).contains(ball.y) else {
      return "Frame the ball just left of and below center"
    }
    guard (30...110).contains(fov), ball.diameter > 0 else { return "Check camera framing" }
    let f = 480 / tan(fov * .pi / 360)
    let radius = hypot(ball.x - 479.5, ball.y - 269.5) / f
    let depth = 0.04267 * f * sqrt(sqrt(1 + radius * radius)) / ball.diameter
    if depth < 1.2 { return "Move the camera farther from the ball" }
    if depth > 1.6 { return "Move the camera closer to the ball" }
    return nil
  }

  private func acquire(
    _ frame: Frame, closeFOV: Double?, inZone: ((StrikeSample) -> Bool)?
  ) {
    placementError = nil
    let x = Int(seedX)
    let y = Int(seedY)
    // Blur and sensor sampling can shrink the measured contour of a 7 px ball.
    let sizes = ultraWide ? 6.25...40.0 : 9.0...84.0
    let levels = frame.localThresholds(x: x, y: y, radius: max(65, zoneRadius + 10))
    func find(_ level: UInt8) -> StrikeSample? {
      frame.find(
        x: (x - zoneRadius)...(x + zoneRadius), y: (y - zoneRadius)...(y + zoneRadius),
        sizes: sizes, threshold: level
      ) { ball in
        // Reject each candidate before ranking. A bright ball in an excluded
        // corner must never hide another ball inside the projected boundary.
        guard inZone?(ball) != false else { return nil }
        return hypot(ball.x - self.seedX, ball.y - self.seedY)
      }
    }
    // A reflection or white shoe can be much brighter than a shaded ball.
    // Retry only the proposal threshold. Rim, size and stability still have to pass.
    threshold = levels.normal
    var found = find(threshold)
    let distance = found.map { hypot($0.x - seedX, $0.y - seedY) } ?? .infinity
    if found == nil || (ultraWide && distance > 8), levels.shade < threshold,
      let shaded = find(levels.shade), hypot(shaded.x - seedX, shaded.y - seedY) < distance {
      threshold = levels.shade
      found = shaded
    }
    // A shadow covering part of the larger box can pull both thresholds
    // down into sunlit grass. Separate the rim before the same shape checks.
    if searchBox, found == nil, levels.bright > levels.normal, let bright = find(levels.bright) {
      threshold = levels.bright
      found = bright
    }
    // In partial shade the lower mask can include the turf while the upper
    // mask clips the rim. Retry between them only when both have failed.
    if searchBox, found == nil, levels.middle < levels.normal, levels.middle > levels.shade,
      let middle = find(levels.middle) {
      threshold = levels.middle
      found = middle
    }
    // A bright edge can join a small ball to the surrounding turf. Check
    // the tapped center with the same measured rim and stability tests.
    if ultraWide, (found.map { hypot($0.x - seedX, $0.y - seedY) } ?? .infinity) > 8 {
      for radius in [3.5, 4.5, 5.5, 7, 8] {
        if let ball = frame.measure(x: seedX, y: seedY, radius: radius),
          sizes.contains(ball.diameter), inZone?(ball) != false {
          found = ball
          break
        }
      }
    }
    // Bright turf can merge with the ball in both threshold masks. A recent
    // proposal gives us a center at which to measure this frame directly.
    // Require the same silhouette, zone and stability checks as a fresh find.
    if found == nil, !foam, closeFOV == nil, let candidate,
      let ball = frame.measure(x: candidate.x, y: candidate.y, radius: candidate.diameter / 2),
      sizes.contains(ball.diameter), inZone?(ball) != false
    {
      threshold = levels.normal
      found = ball
    }
    guard let ball = found else {
      candidate = nil
      return
    }
    guard let previous = candidate,
      hypot(previous.x - ball.x, previous.y - ball.y) < 0.12 * ball.diameter,
      abs(previous.diameter - ball.diameter) < 0.12 * ball.diameter
    else {
      candidate = ball
      stableSince = frame.time
      return
    }
    let average = StrikeSample(
      x: (previous.x * 3 + ball.x) / 4, y: (previous.y * 3 + ball.y) / 4,
      diameter: (previous.diameter * 3 + ball.diameter) / 4, time: frame.time)
    candidate = average
    guard frame.time - stableSince >= 0.05 else { return }
    if boxed && !LeadMount.insideBox(Pixel(average.x, average.y)) {
      placementError = LeadBallIssue.outside.hint
      return
    }
    if extendedLead, let issue = LeadMount.framingIssue(point: Pixel(average.x, average.y),
      diameter: average.diameter, preview: true) {
      placementError = issue.hint
      return
    }
    if let closeFOV, let error = Self.closePlacement(average, fov: closeFOV) {
      placementError = error
      return
    }
    locked = average
    // A single reference keeps bright paint, other balls, etc. out of flight.
    // Never retain the camera's pixel buffer or assume its rows are packed.
    background = [UInt8](unsafeUninitializedCapacity: frame.width * frame.height) { bytes, n in
      for row in 0..<frame.height {
        (bytes.baseAddress! + row * frame.width).initialize(
          from: frame.image + row * frame.pitch, count: frame.width)
      }
      n = bytes.count
    }
  }

  private func coveredBall(_ frame: Frame, rest: StrikeSample) -> StrikeSample? {
    let last = coveredTrack.last ?? rest
    let dt = frame.time - last.time
    let d = rest.diameter
    guard dt > 0, dt <= 0.018, ((ultraWide ? 6.25 : 12.0)...40).contains(d) else { return nil }
    let reach = min(16 * d, 110 * dt * max(last.diameter, d) / 0.04267)
    var x = last.x + direction * reach / 2, y = last.y
    var rx = reach / 2, ry = reach
    if coveredTrack.count >= 2 {
      let earlier = coveredTrack[coveredTrack.count - 2]
      let scale = dt / (last.time - earlier.time)
      x = last.x + (last.x - earlier.x) * scale
      y = last.y + (last.y - earlier.y) * scale
      rx = 0.6 * d + 0.25 * hypot(x - last.x, y - last.y)
      ry = rx
    }
    func score(_ p: StrikeSample) -> Double? {
      let dx = direction * (p.x - last.x)
      let dy = p.y - last.y
      guard dx > 0.38 * d, hypot(dx, dy) <= reach, abs(dy) <= 1.8 * dx,
        (p.x - rest.x) * direction > d, abs(p.diameter - last.diameter) < (ultraWide ? 0.48 : 0.32) * d
      else { return nil }
      if !coveredTrack.isEmpty {
        let ax = last.x - rest.x, ay = last.y - rest.y
        guard abs(ax * dy - ay * (p.x - last.x)) < 0.35 * d * hypot(ax, ay) else { return nil }
      }
      return hypot(x - p.x, y - p.y) / rx + abs(p.diameter - last.diameter) / d
    }
    let match = frame.movingDisk(x: x, y: y, rx: rx, ry: ry, rest: rest, reference: background,
      smallBall: ultraWide, score: score)
    // A one-pixel change in observed diameter can move the sampling grid
    // past a departing ball. Retry a missed continuation on a finer grid.
    // Keep the original support radius, shape and kinematic checks.
    guard match == nil, searchBox, !coveredTrack.isEmpty else { return match }
    return frame.movingDisk(x: x, y: y, rx: rx, ry: ry, rest: rest, reference: background,
      smallBall: ultraWide, fine: true, score: score)
  }

  private func flight(_ frame: Frame, rest: StrikeSample, retry: Bool) -> StrikeSample? {
    let prior = outgoing.last ?? rest
    let d = rest.diameter
    let elapsed = frame.time - prior.time
    // Conservative projected search radius at 110 m/s, allowing for
    // perspective. Impact can occur anywhere in the first frame interval.
    let reach = retry ? min(18 * d, 360) : 110 * elapsed / 0.04267 * max(d, prior.diameter)
    let end = prior.x + direction * reach
    var cx = (prior.x + end) / 2
    var cy = prior.y
    var rx = reach / 2
    var ry = reach
    if outgoing.count >= 2 {
      let earlier = outgoing[outgoing.count - 2]
      let ratio = elapsed / (prior.time - earlier.time)
      cx = prior.x + (prior.x - earlier.x) * ratio
      cy = prior.y + (prior.y - earlier.y) * ratio
      rx = 0.7 * d + 0.28 * hypot(cx - prior.x, cy - prior.y)
      ry = rx
    }
    return frame.find(
      x: Int(cx - rx)...Int(cx + rx), y: Int(cy - ry)...Int(cy + ry),
      sizes: (0.79 * prior.diameter)...(1.28 * prior.diameter), threshold: threshold
    ) { ball in
      let dx = (ball.x - prior.x) * self.direction
      let dy = ball.y - prior.y
      guard dx > d * 0.42, hypot(dx, dy) <= reach, abs(dy) < 1.8 * dx + d * 0.5,
        ball.diameter < d * 1.7, ball.diameter > d * 0.72
      else { return nil }
      let x = Int(ball.x.rounded())
      let y = Int(ball.y.rounded())
      // Sample around the center so a dark printed logo cannot hide motion.
      let offset = Int(ball.diameter * 0.2)
      var change = 0
      for row in [y - offset, y + offset] {
        for col in [x - offset, x + offset] {
          change +=
            Int(frame.image[row * frame.pitch + col])
            - Int(self.background[row * frame.width + col])
        }
      }
      guard change > 4 * 20 else { return nil }
      return abs(ball.diameter - prior.diameter) / d + 0.1 * hypot(ball.x - cx, ball.y - cy) / rx
    }
  }
}

extension StrikeTracker {
  private struct Frame {
    let image: UnsafePointer<UInt8>
    let width, height, pitch: Int
    let time: Double

    enum Cover { case clear, local, wide }

    // A textured patch similar to the surrounding mat must replace the
    // bright ball. Reject dark or uniform occluders and a returning ball.
    func exposed(at rest: StrikeSample, reference: [UInt8], smallBall: Bool, corroborated: Bool) -> Bool {
      var center = 0, surroundings = 0, old = 0, squares = 0, count = 0
      var rim = 0, rimSquares = 0
      for v in Self.rays {
        let x = Int((rest.x + 1.6 * rest.diameter * v.x).rounded())
        let y = Int((rest.y + 1.6 * rest.diameter * v.y).rounded())
        guard x >= 0, x < width, y >= 0, y < height else { continue }
        let u = Int((rest.x + 0.28 * rest.diameter * v.x).rounded())
        let w = Int((rest.y + 0.28 * rest.diameter * v.y).rounded())
        let value = Int(image[w * pitch + u])
        center += value
        squares += value * value
        old += Int(reference[w * width + u])
        surroundings += Int(image[y * pitch + x])
        // A patterned patch on a smooth club can mimic turf in the center.
        // Require texture on the same inner ring used by the cover test.
        let rx = Int((rest.x + 0.80 * rest.diameter * v.x).rounded())
        let ry = Int((rest.y + 0.80 * rest.diameter * v.y).rounded())
        let edge = Int(image[ry * pitch + rx])
        rim += edge
        rimSquares += edge * edge
        count += 1
      }
      // A 7–12 px address samples far less turf. On the wide trigger only,
      // allow lower texture while requiring a stronger disappearance.
      let texture = smallBall && old - center >= 35 * count ? (corroborated ? 1 : 2) : 9
      return count >= 16 && old - center >= 20 * count && abs(surroundings - center) < 25 * count
        && count * squares - center * center >= texture * count * count
        && count * rimSquares - rim * rim >= texture * count * count
    }

    // On a bright mat the outline can merge into the turf. Use foreground
    // pixels brighter than the stored frame, never a predicted position.
    func movingDisk(x: Double, y: Double, rx: Double, ry: Double, rest: StrikeSample,
      reference: [UInt8], smallBall: Bool, fine: Bool = false,
      score: (StrikeSample) -> Double?) -> StrikeSample? {
      let d = rest.diameter
      let half = Int(d * 1.3)
      let white = Int(reference[Int(rest.y) * width + Int(rest.x)])
      // A fixed threshold makes the same blurred disk appear to shrink as
      // it crosses from bright mat to dark floor. Use local half contrast.
      let step = smallBall ? max(2, Int(d / 4)) : max(3, Int(d / 3))
      let left = max(half, Int(x - rx)), right = min(width - 1 - half, Int(x + rx))
      let top = max(half, Int(y - ry)), bottom = min(height - 1 - half, Int(y + ry))
      guard left <= right, top <= bottom else { return nil }
      func foreground(_ u: Int, _ v: Int) -> Bool {
        let value = Int(image[v * pitch + u])
        let old = Int(reference[v * width + u])
        if smallBall { return value >= 50 && value - old > 18 && 4 * value >= white + 3 * old }
        return value >= 90 && value - old > 16 && 2 * value >= white + old
      }
      var best: StrikeSample?
      var cost = Double.infinity
      var attempts = 0
      let spacing = fine ? max(2, step / 2) : step
      for j in stride(from: top, through: bottom, by: spacing) {
        for i in stride(from: left, through: right, by: spacing) {
          guard foreground(i, j), foreground(i - step, j), foreground(i + step, j),
            foreground(i, j - step), foreground(i, j + step) else { continue }
          if let best, hypot(best.x - Double(i), best.y - Double(j)) < d { continue }
          attempts += 1
          if attempts > 12 { return best }
          var n = 0, sx = 0, sy = 0, square = 0
          for v in (j - half)...(j + half) {
            for u in (i - half)...(i + half) where foreground(u, v) {
              n += 1
              sx += u - i
              sy += v - j
              square += (u - i) * (u - i) + (v - j) * (v - j)
            }
          }
          let area = Double(n)
          let diameter = sqrt(4 * area / .pi)
          let dx = Double(sx) / area, dy = Double(sy) / area
          // A filled disk has mean squared radius d²/8. A streak or
          // disconnected reflections spread farther around their centroid.
          let variance = Double(square) / area - dx * dx - dy * dy
          guard diameter > (smallBall ? 0.55 : 0.72) * d, diameter < 1.65 * d,
            variance < (smallBall ? 1.9 : 1.4) * diameter * diameter / 8 else { continue }
          let ball = StrikeSample(x: Double(i) + dx, y: Double(j) + dy,
            diameter: diameter, time: time)
          if let value = score(ball), value < cost {
            cost = value
            best = ball
          }
        }
      }
      return best
    }

    // Compare two sparse rings with the stationary camera image. A moving
    // ball by itself covers only a small arc just outside its old position.
    // A foot, trouser leg or displaced camera changes the wider surroundings.
    func cover(at rest: StrikeSample, reference: [UInt8]) -> Cover {
      guard reference.count == width * height else { return .wide }
      func changed(_ scale: Double, minimum: Int) -> Bool {
        var count = 0
        var n = 0, oldSum = 0, sum = 0, oldSquares = 0, squares = 0
        let r = rest.diameter * scale
        for ray in Self.rays {
          let x = Int((rest.x + r * ray.x).rounded())
          let y = Int((rest.y + r * ray.y).rounded())
          guard x >= 0, x < width, y >= 0, y < height else { continue }
          let old = Int(reference[y * width + x])
          let current = Int(image[y * pitch + x])
          if abs(current - old) >= 16 { count += 1 }
          n += 1
          oldSum += old
          oldSquares += old * old
          sum += current
          squares += current * current
        }
        if count >= minimum { return true }
        // A smooth head can have the same mean luma as the turf yet hide
        // its texture. Test for a halving of contrast only on textured rings.
        let original = n * oldSquares - oldSum * oldSum
        let observed = n * squares - sum * sum
        return n >= 12 && original >= 9 * n * n && 4 * observed < original
      }
      guard changed(0.80, minimum: 7) else { return .clear }
      return changed(3.5, minimum: 13) ? .wide : .local
    }

    // A club resting near the ball can obscure part of its edge. Require a
    // compact patch of the reference color signal at the original address.
    func hasRestingPatch(_ ball: StrikeSample, threshold: UInt8) -> Bool {
      let r = ball.diameter / 2
      let x = Int(ball.x)
      let y = Int(ball.y)
      let step = max(1, Int(r / 2))
      let margin = 3 * step
      guard x >= margin, y >= margin, x + margin < width, y + margin < height else {
        return false
      }
      var inner = 0, outer = 0
      for i in -1...1 {
        for j in -1...1 {
          if image[(y + step * i) * pitch + x + step * j] >= threshold { inner += 1 }
          if image[(y + 3 * step * i) * pitch + x + 3 * step * j] >= threshold { outer += 1 }
        }
      }
      return inner >= 4 && outer <= 4
    }

    // A club held at address can cover half the ball for longer than the
    // departure window. Require actual edges at the original radius and
    // brightness, so a plain bright club across the center is insufficient.
    func hasRestingRim(_ ball: StrikeSample, threshold: UInt8, reference: [UInt8]) -> Bool {
      let r = ball.diameter / 2
      let margin = r * 1.4 + 1
      guard ball.x >= margin, ball.y >= margin,
        ball.x < Double(width) - margin, ball.y < Double(height) - margin,
        reference.count == width * height
      else { return false }
      var matches = 0
      for ray in Self.rays {
        let x = Int((ball.x + 0.65 * r * ray.x).rounded())
        let y = Int((ball.y + 0.65 * r * ray.y).rounded())
        let inside = Int(image[y * pitch + x])
        guard inside >= threshold, abs(inside - Int(reference[y * width + x])) <= 28 else { continue }
        let u = Int((ball.x + 1.35 * r * ray.x).rounded())
        let v = Int((ball.y + 1.35 * r * ray.y).rounded())
        if inside - Int(image[v * pitch + u]) >= 28 { matches += 1 }
      }
      return matches >= 10
    }

    func localThresholds(x: Int, y: Int, radius: Int) -> (normal: UInt8, shade: UInt8, bright: UInt8, middle: UInt8) {
      var sum = 0
      var count = 0
      var peak = 0
      for v in stride(from: max(0, y - radius), through: min(height - 1, y + radius), by: 2) {
        for u in stride(from: max(0, x - radius), through: min(width - 1, x + radius), by: 2) {
          let value = Int(image[v * pitch + u])
          peak = max(peak, value)
          sum += value
          count += 1
        }
      }
      let mean = sum / count
      let normal = max(65, (3 * mean + 2 * peak) / 5)
      let shade = min(255, max(65, mean + 18))
      return (UInt8(normal), UInt8(shade), UInt8(max(65, (mean + peak) / 2)), UInt8((normal + shade) / 2))
    }

    /// Bridge only narrow gaps in the threshold mask, e.g. printed alignment
    /// lines. Measure the actual silhouette on the unfiltered image below.
    private func extent(
      bound: Int, origin: Int, step: Int,
      threshold: UInt8
    ) -> Int {
      var n = 0
      var end = 0
      while n < bound && n - end <= 4 {
        n += 1
        if image[origin + n * step] >= threshold { end = n }
      }
      return end
    }

    /// Sparse horizontal runs and perpendicular chords propose centers.
    /// Only pay for a subpixel silhouette fit at plausible scales.
    func find(
      x: ClosedRange<Int>, y: ClosedRange<Int>, sizes: ClosedRange<Double>, threshold: UInt8,
      score: (StrikeSample) -> Double?
    ) -> StrikeSample? {
      let step = max(2, Int(sizes.lowerBound / 3))
      let margin = Int(sizes.upperBound * 0.65) + 2
      let left = max(0, x.lowerBound - margin)
      let right = min(width - 1, x.upperBound + margin)
      var best: StrikeSample?
      var cost = Double.infinity
      for row in stride(
        from: max(0, y.lowerBound), through: min(height - 1, y.upperBound), by: step)
      {
        let pixels = image + row * pitch
        var u = left
        while u <= right {
          guard pixels[u] >= threshold else {
            u += 1
            continue
          }
          let start = u
          let origin = row * pitch + u
          u += 1 + extent(bound: right - u, origin: origin, step: 1, threshold: threshold)
          let dx = u - start
          guard dx >= 2 * step, dx < 2 * margin, start > left, u <= right else { continue }
          let cx = Double(start + u - 1) / 2
          let col = Int(cx)
          guard x.contains(col) else { continue }
          let center = row * pitch + col + (pixels[col] < threshold ? dx / 6 : 0)
          let top =
            row
            - extent(
              bound: min(2 * margin, row), origin: center, step: -pitch, threshold: threshold)
          let bottom =
            row
            + extent(
              bound: min(2 * margin, height - 1 - row), origin: center, step: pitch,
              threshold: threshold)
          let cy = Double(top + bottom) / 2
          let dy = bottom - top + 1
          guard abs(cy - Double(row)) <= Double(step), y.contains(Int(cy)),
            min(dx, dy) * 3 >= 2 * max(dx, dy),
            let ball = measure(x: cx, y: cy, radius: Double(dx + dy) / 4),
            sizes.contains(ball.diameter), let value = score(ball), value < cost
          else { continue }
          best = ball
          cost = value
        }
      }
      return best
    }

    private func value(_ x: Double, _ y: Double) -> Double {
      let u = Int(x)
      let v = Int(y)
      let a = x - Double(u)
      let b = y - Double(v)
      let p = image + v * pitch + u
      let top = Double(p[0]) * (1 - a) + Double(p[1]) * a
      let bottom = Double(p[pitch]) * (1 - a) + Double(p[pitch + 1]) * a
      return top * (1 - b) + bottom * b
    }

    private static let rays = (0..<24).map { i in
      let angle = Double(i) * .pi / 12
      return SIMD2(cos(angle), sin(angle))
    }

    /// Locate half-contrast edges along the radius. Integrate r² over angle
    /// for area and use the first harmonic to refine the center. Reject
    /// incomplete silhouettes, broad streaks and irregular club reflections.
    func measure(x: Double, y: Double, radius: Double) -> StrikeSample? {
      let margin = 1.5 * radius + 1
      guard radius >= 3, x >= margin, x < Double(width) - margin, y >= margin,
        y < Double(height) - margin
      else { return nil }
      var n = 0.0
      var sum = 0.0
      var square = 0.0
      var shift = SIMD2<Double>.zero
      for ray in Self.rays {
        func along(_ r: Double) -> Double { value(x + ray.x * r, y + ray.y * r) }
        let inside = max(along(0.53 * radius), along(0.69 * radius))
        let outside = along(1.5 * radius)
        guard inside >= 65, inside - outside > 28 else { continue }
        let middle = (inside + outside) / 2
        // Scan inward from the background. An ink dot on the near surface
        // can produce multiple crossings on a single radius.
        var r = 1.5 * radius
        var previous = outside
        while r > 0.52 * radius {
          let next = max(0.52 * radius, r - 0.65)
          let current = along(next)
          if current >= middle {
            let edge = r + (next - r) * (previous - middle) / (previous - current)
            n += 1
            shift += ray * (edge - radius)
            sum += edge
            square += edge * edge
            break
          }
          r = next
          previous = current
        }
      }
      guard n >= 17 else { return nil }
      shift *= 2 / n
      let mean = sum / n
      let variance = square / n - mean * mean
      let offset = hypot(shift.x, shift.y)
      guard offset < 0.25 * radius, abs(mean - radius) < 0.25 * radius,
        variance - 0.5 * offset * offset < pow(0.090 * mean + 0.20, 2)
      else { return nil }
      return StrikeSample(
        x: x + shift.x, y: y + shift.y, diameter: 2 * sqrt(square / n), time: time)
    }
  }
}
