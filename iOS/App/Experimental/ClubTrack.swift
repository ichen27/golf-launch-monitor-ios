import AVFoundation
import Accelerate

/// The delivery model uses only the original pre-impact window. Replay extends it independently.
enum ClubTrack {
  static let width = 120
  static let height = 72
  static let steps = 12

  struct Candidate {
    let point: Pixel
    let strength: Double
  }

  struct Edge {
    let center: Pixel
    let slope: Double
    // Positive rises to the right in the camera view. This is not face-to-target.
    var tilt: Double { -atan(slope) * 180 / .pi }
  }

  typealias Segment = (top: Pixel, bottom: Pixel)

  struct Sample {
    let point: Pixel
    let time: Double
    var edge: Edge?
    var interpolated = false
    var takeaway = false
    var shaft: Segment?
  }

  struct Window {
    let delivery: [Sample]
    let background: [UInt8]
  }

  static func decode(
    _ url: URL, ball: Pixel, impact: Double, includeLastFrame: Bool = false,
    portrait: Bool = false
  ) async throws -> Window {
    let asset = AVURLAsset(url: url)
    guard impact.isFinite, impact > 0.01, ball.x.isFinite, ball.y.isFinite,
      (0...960).contains(ball.x), (0...540).contains(ball.y),
      let video = try await asset.loadTracks(withMediaType: .video).first,
      (230...250).contains(try await video.load(.nominalFrameRate))
    else { throw Issue("Club analysis needs a 240 fps video and a timed launch.") }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: video,
      outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA
      ])
    guard reader.canAdd(output) else { throw Issue("Unable to decode this video.") }
    reader.add(output)
    // Full-swing clocks are relative to the first video sample.
    let origin = portrait ? try await video.load(.timeRange).start.seconds : 0
    let end = includeLastFrame ? impact : impact - 0.5 / 240
    let start = max(0, end - 0.14)
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: origin + start, preferredTimescale: 60000),
      duration: CMTime(seconds: end - start, preferredTimescale: 60000))
    guard reader.startReading() else { throw Issue("Video unavailable.") }
    defer { reader.cancelReading() }
    // In the upright view the club approaches from below the ball,
    // toward decreasing sensor x. Leave most of the crop on that side.
    let x0 = max(0, min(960 - width * 4, Int(ball.x) - (portrait ? 164 : 320)))
    let y0 = max(0, min(540 - height * 4, Int(ball.y) - 132))
    var image = [UInt8](repeating: 0, count: 960 * 540 * 4)
    var frames = [[Int]]()
    var times = [Double]()
    var background = [UInt8]()
    var closeups = [[UInt8]]()
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds - origin
      guard t >= start, t <= end, t < impact, let buffer = CMSampleBufferGetImageBuffer(sample) else {
        continue
      }
      try Detector.resize(buffer, into: &image)
      // Keep the bright rim at full analysis resolution for the last few frames.
      if background.isEmpty || t >= end - 0.015 {
        var luma = [UInt8](repeating: 0, count: 960 * 540)
        for i in luma.indices {
          let k = i * 4
          luma[i] = UInt8((Int(image[k]) + 2 * Int(image[k + 1]) + Int(image[k + 2])) / 4)
        }
        if background.isEmpty { background = luma } else { closeups.append(luma) }
      }
      var frame = [Int](repeating: 0, count: width * height)
      for j in 0..<height {
        for i in 0..<width {
          var sum = 0
          for y in 0..<4 {
            var index = ((j * 4 + y + y0) * 960 + i * 4 + x0) * 4
            for _ in 0..<4 {
              sum += Int(image[index]) + 2 * Int(image[index + 1]) + Int(image[index + 2])
              index += 4
            }
          }
          frame[j * width + i] = sum / 64
        }
      }
      frames.append(frame)
      times.append(t - impact)
    }
    guard reader.status == .completed, frames.count >= 21, let last = times.last, last >= -0.007,
      zip(times.suffix(steps), times.suffix(steps - 1)).allSatisfy({
        (0.0035...0.0049).contains($1 - $0)
      })
    else { throw Issue("Too few consecutive frames before impact.") }
    let peaks = candidates(frames, x0: x0, y0: y0, ball: ball)
    guard let path = bestPath(peaks, ball: ball) else {
      throw Issue("No clear clubhead path. Try brighter lighting or a clearer view of the club.")
    }
    var samples = zip(path, times.suffix(path.count)).map {
      Sample(point: $0.0, time: impact + $0.1)
    }
    let count = min(closeups.count, samples.count)
    for (i, luma) in zip(samples.indices.suffix(count), closeups.suffix(count)) {
      samples[i].edge = edge(near: samples[i].point, luma: luma, background: background)
    }
    return Window(delivery: consistentEdges(samples), background: background)
  }

  // Ignore isolated glints and edges that disagree with the motion of the head.
  static func consistentEdges(_ samples: [Sample]) -> [Sample] {
    var result = samples
    for (i, sample) in samples.enumerated() {
      guard let edge = sample.edge else { continue }
      let match = [i - 1, i + 1].contains { j in
        guard samples.indices.contains(j), let other = samples[j].edge else { return false }
        guard abs(samples[j].time - sample.time) < 0.005 else { return false }
        let dx = other.center.x - edge.center.x
        let dy = other.center.y - edge.center.y
        return abs(edge.tilt - other.tilt) < 12 && hypot(dx, dy) > 3
          && hypot(
            dx - samples[j].point.x + sample.point.x,
            dy - samples[j].point.y + sample.point.y) < 13
      }
      if !match { result[i].edge = nil }
    }
    return result
  }

  // Search for a moving, bright, near-horizontal ridge on a dark clubhead.
  // A projected edge is a visual guide only. Never feed it to the delivery model.
  static func edge(near point: Pixel, luma: [UInt8], background: [UInt8]) -> Edge? {
    guard luma.count == 960 * 540, background.count == luma.count,
      (18..<942).contains(point.x), (24..<516).contains(point.y)
    else { return nil }
    var best: Edge?
    var bestScore = 42
    for rise in -8...8 {
      let slope = Double(rise) / 16
      let offsets = (-8...8).map { $0 + Int((Double($0) * slope).rounded()) * 960 }
      for y in (Int(point.y) - 13)...(Int(point.y) + 8) {
        for x in (Int(point.x) - 7)...(Int(point.x) + 7) {
          var score = 0
          var support = 0
          for offset in offsets {
            let i = y * 960 + x + offset
            let ridge = Int(luma[i]) - Int(max(luma[i - 3840], luma[i + 3840], background[i]))
            if ridge > 25 { support += 1 }
            score += min(140, max(0, ridge))
          }
          score = score / offsets.count
          if support >= 13, score > bestScore {
            bestScore = score
            best = Edge(center: Pixel(Double(x), Double(y)), slope: slope)
          }
        }
      }
    }
    return best
  }

  static func candidates(_ frames: [[Int]], x0: Int, y0: Int, ball: Pixel) -> [[Candidate]] {
    let recent = frames.suffix(steps)
    let n = width * height
    var contrast = Array(repeating: [Double](repeating: 0, count: n), count: steps)
    for i in 0..<n {
      let background = frames.prefix(7).map { $0[i] }.sorted()[3]
      let median = recent.map { $0[i] }.sorted()[steps / 2]
      for (t, frame) in recent.enumerated() {
        contrast[t][i] = sqrt(Double(abs(frame[i] - background) * abs(frame[i] - median)))
      }
    }
    // Box-filter moving regions. Keep alternate peaks for reflections and shaft crossings.
    return contrast.enumerated().map { t, values in
      var scores = [Double](repeating: 0, count: n)
      for y in 2..<(height - 2) {
        for x in 2..<(width - 2) {
          var sum = 0.0
          for dy in -2...2 {
            let j = (y + dy) * width + x
            for dx in -2...2 { sum += values[j + dx] }
          }
          scores[y * width + x] = sum / 25
        }
      }
      var peaks = [Candidate]()
      for _ in 0..<12 {
        guard let j = scores.indices.max(by: { scores[$0] < scores[$1] }), scores[j] >= 10 else {
          break
        }
        let x = j % width
        let y = j / width
        peaks.append(
          Candidate(
            point: Pixel(Double(x0 + 4 * x) + 1.5, Double(y0 + 4 * y) + 1.5), strength: scores[j]))
        for row in max(0, y - 3)...min(height - 1, y + 3) {
          for col in max(0, x - 3)...min(width - 1, x + 3) { scores[row * width + col] = 0 }
        }
      }
      // A moving leg can occupy all twelve global peaks just before contact.
      // Preserve the strongest remaining local candidate without relaxing the path checks.
      if t >= steps - 3, !peaks.contains(where: { $0.point.distance(ball) < 50 }) {
        var local: Candidate?
        for j in scores.indices where scores[j] >= 10 && scores[j] > (local?.strength ?? 0) {
          let point = Pixel(Double(x0 + 4 * (j % width)) + 1.5, Double(y0 + 4 * (j / width)) + 1.5)
          if point.distance(ball) < 50 { local = Candidate(point: point, strength: scores[j]) }
        }
        if let local { peaks.append(local) }
      }
      return peaks
    }
  }

  // Search backward from impact, preserving several possible paths until motion separates them.
  static func bestPath(_ frames: [[Candidate]], ball: Pixel) -> [Pixel]? {
    search(frames, ball: ball, slow: false) ?? search(frames, ball: ball, slow: true)
  }

  // At 240 fps a chip can occupy the same 4-pixel cell twice. Allow
  // repeated cells only in a longer track with sustained approach.
  private static func search(_ frames: [[Candidate]], ball: Pixel, slow: Bool) -> [Pixel]? {
    struct Path {
      var points: [Pixel]
      var score: Double
    }
    guard let last = frames.last else { return nil }
    var paths = last.filter { $0.point.distance(ball) < 50 }.map {
      Path(points: [$0.point], score: log($0.strength / 12) - pow($0.point.distance(ball) / 38, 2))
    }
    var best: Path?
    for frame in frames.dropLast().reversed() {
      var next = [Path]()
      for p in paths {
        let a = p.points.last!
        for candidate in frame {
          let b = candidate.point
          let d = a.distance(b)
          guard slow ? d <= 12 : (d >= 4 && d < 68) else { continue }
          var penalty = 0.0
          if p.points.count >= 2 {
            let prev = p.points[p.points.count - 2]
            let change = hypot(prev.x + b.x - 2 * a.x, prev.y + b.y - 2 * a.y)
            guard change < (slow ? 10 : 22) else { continue }
            penalty = change * change / 180
          }
          let path = Path(
            points: p.points + [b], score: p.score + log(candidate.strength / 12) - penalty)
          next.append(path)
          let approach = b.distance(ball) - path.points[0].distance(ball)
          guard path.points.count >= (slow ? 8 : 5), approach > (slow ? 14 : 20),
            path.score > (best?.score ?? 0) else { continue }
          if slow {
            let middle = path.points[path.points.count / 2].distance(ball)
            let travel = zip(path.points, path.points.dropFirst()).reduce(0.0) {
              $0 + $1.0.distance($1.1)
            }
            guard path.points[0].distance(ball) < 30, travel < approach * 1.6,
              middle - path.points[0].distance(ball) >= 5, b.distance(ball) - middle >= 5
            else { continue }
          }
          best = path
        }
      }
      paths = Array(next.sorted { $0.score > $1.score }.prefix(32))
      if paths.isEmpty { break }
    }
    guard let best else { return nil }
    return best.points.reversed()
  }
}

// A second, luminance-only pass follows the head outside the model window.
// Stop at an occlusion instead of attaching the trail to a shoe, ball or shaft.
extension ClubTrack {
  struct Follower {
    var path: [Sample]
    var velocity: SIMD2<Double>
    var misses = [Double]()
    private var interrupted = false
    var lost: Bool { interrupted || misses.count > 2 }

    init(_ seed: [Sample]) {
      path = seed
      let first = seed[max(0, seed.count - 3)].point
      let last = seed[seed.count - 1].point
      velocity = SIMD2(last.x - first.x, last.y - first.y) / Double(max(1, min(2, seed.count - 1)))
    }

    mutating func advance(
      _ luma: [UInt8], background: [UInt8], time: Double,
      avoid: Pixel?, slow: Bool = false, upright: Bool = false
    ) {
      guard let last = path.last, !lost else { return }
      let dt = abs(time - last.time) * 240
      guard dt > 0.5, dt <= 3.3 else {
        interrupted = true
        return
      }
      let predicted = Pixel(last.point.x + velocity.x * dt, last.point.y + velocity.y * dt)
      let radius = slow ? 9 : 14
      guard
        let point = ClubTrack.movingHead(
          near: predicted, search: radius,
          luma: luma, background: background, avoid: avoid, upright: upright, takeaway: slow),
        slow || point.distance(last.point) >= 3 * dt
      else {
        misses.append(time)
        return
      }
      let step = SIMD2(point.x - last.point.x, point.y - last.point.y) / dt
      if upright && slow && simd_length(velocity) > 5
        && simd_dot(velocity, step) < 0.25 * simd_length_squared(velocity)
      {
        misses.append(time)
        return
      }
      if !slow && simd_dot(velocity, step) <= 0 {
        misses.append(time)
        return
      }
      let next = Sample(
        point: point, time: time,
        edge: slow ? nil : ClubTrack.movingEdge(
          near: point, luma: luma, background: background, width: upright ? 540 : 960),
        takeaway: slow)
      path += ClubTrack.bridge(last, next, times: misses)
      path.append(next)
      velocity = velocity * 0.4 + step * 0.6
      misses.removeAll()
    }
  }

  static func bridge(_ a: Sample, _ b: Sample, times: [Double]) -> [Sample] {
    let span = b.time - a.time
    guard !a.interpolated, !b.interpolated, times.count <= 2, abs(span) > 0, abs(span) < 3.3 / 240,
      a.takeaway == b.takeaway
    else { return [] }
    return times.compactMap { t in
      let f = (t - a.time) / span
      guard f > 0 && f < 1 else { return nil }
      return Sample(
        point: Pixel(
          a.point.x + f * (b.point.x - a.point.x),
          a.point.y + f * (b.point.y - a.point.y)),
        time: t, interpolated: true, takeaway: a.takeaway)
    }
  }

  // Favor a compact moving surface near the predicted position. Exclude the
  // independently detected ball, especially when it crosses the head at launch.
  static func movingHead(
    near point: Pixel, search: Int, luma: [UInt8], background: [UInt8],
    avoid: Pixel?, upright: Bool = false, takeaway: Bool = false
  ) -> Pixel? {
    let width = upright ? 540 : 960
    let height = upright ? 960 : 540
    guard luma.count == width * height, background.count == luma.count else { return nil }
    let px = Int(point.x.rounded())
    let py = Int(point.y.rounded())
    let left = max(13, px - search)
    let right = min(width - 14, px + search)
    let top = max(13, py - search)
    let bottom = min(height - 14, py + search)
    guard left <= right, top <= bottom else { return nil }
    var best = 8.0
    var center: Pixel?
    for y in stride(from: top, through: bottom, by: 2) {
      for x in stride(from: left, through: right, by: 2) {
        var total = 0
        var count = 0
        var texture = 0
        for j in stride(from: y - 6, through: y + 6, by: 2) {
          for i in stride(from: x - 8, through: x + 8, by: 2) {
            if let avoid {
              let dx = Double(i) - avoid.x
              let dy = Double(j) - avoid.y
              if dx * dx + dy * dy < 64 { continue }
            }
            let k = j * width + i
            let change = abs(Int(luma[k]) - Int(background[k]))
            if change > 21 {
              count += 1
              total += min(110, change)
              if upright && takeaway {
                // A cast shadow can move faster than the head. Prefer a
                // sharp, moving edge over a broad, smoothly darkened patch.
                let dx = abs(Int(luma[k + 2]) - Int(luma[k - 2]))
                let dy = abs(Int(luma[k + 2 * width]) - Int(luma[k - 2 * width]))
                texture += min(80, max(0, max(dx, dy) - 30))
              }
            }
          }
        }

        let score = Double(total + texture / 3) / 63 - 0.083 * Double((x - px) * (x - px) + (y - py) * (y - py))
        if count >= 10, score > best {
          // Broad changes (clothing, a shifting mat) are not isolated heads.
          var outer = 0
          for dy in [-12, 12] {
            for dx in stride(from: -12, through: 12, by: 4) {
              let k = (y + dy) * width + x + dx
              if abs(Int(luma[k]) - Int(background[k])) > 24 { outer += 1 }
            }
          }
          guard outer < 8 else { continue }
          center = Pixel(Double(x), Double(y))
          best = score
        }
      }
    }
    return center
  }

  // The rim can change from bright on the mat to dark against a light floor.
  static func movingEdge(
    near point: Pixel, luma: [UInt8], background: [UInt8], width: Int = 960
  ) -> Edge? {
    guard width >= 40, background.count == luma.count else { return nil }
    let height = luma.count / width
    guard height >= 46 else { return nil }
    guard (18..<Double(width - 18)).contains(point.x), (22..<Double(height - 22)).contains(point.y) else { return nil }
    var best: Edge?
    var bestScore = 29
    for rise in -14...14 {
      let slope = Double(rise) / 16
      let offsets = (-8...8).map { $0 + Int((Double($0) * slope).rounded()) * width }
      for y in (Int(point.y) - 7)...(Int(point.y) + 7) {
        for x in (Int(point.x) - 6)...(Int(point.x) + 6) {
          var score = 0
          var support = 0
          for offset in offsets {
            let i = y * width + x + offset
            let v = Int(luma[i])
            let high = Int(max(luma[i - 5 * width], luma[i + 5 * width], background[i]))
            let low = Int(min(luma[i - 5 * width], luma[i + 5 * width], background[i]))
            let contrast = max(v - high, low - v)
            if contrast > 20 { support += 1 }
            score += min(120, max(0, contrast))
          }
          score /= offsets.count
          if support >= 12,
            score > bestScore || (score == bestScore && abs(slope) < abs(best?.slope ?? 0))
          {
            bestScore = score
            best = Edge(center: Pixel(Double(x), Double(y)), slope: slope)
          }
        }
      }
    }
    return best
  }

  static func grayscale(_ pixel: CVPixelBuffer, upright: Bool = false) throws -> [UInt8] {
    guard CVPixelBufferGetPlaneCount(pixel) >= 1,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else {
      throw Issue("Club frame unavailable.")
    }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    var src = vImage_Buffer(
      data: CVPixelBufferGetBaseAddressOfPlane(pixel, 0),
      height: vImagePixelCount(CVPixelBufferGetHeightOfPlane(pixel, 0)),
      width: vImagePixelCount(CVPixelBufferGetWidthOfPlane(pixel, 0)),
      rowBytes: CVPixelBufferGetBytesPerRowOfPlane(pixel, 0))
    var luma = [UInt8](repeating: 0, count: 960 * 540)
    let code = luma.withUnsafeMutableBytes { bytes in
      var dst = vImage_Buffer(data: bytes.baseAddress, height: 540, width: 960, rowBytes: 960)
      return vImageScale_Planar8(&src, &dst, nil, vImage_Flags(kvImageNoFlags))
    }
    guard code == kvImageNoError else { throw Issue("Club frame unavailable.") }
    guard upright else { return luma }
    var image = [UInt8](repeating: 0, count: luma.count)
    let rotated = luma.withUnsafeMutableBytes { bytes in
      var input = vImage_Buffer(data: bytes.baseAddress, height: 540, width: 960, rowBytes: 960)
      return image.withUnsafeMutableBytes { dst in
        var output = vImage_Buffer(data: dst.baseAddress, height: 960, width: 540, rowBytes: 540)
        return vImageRotate90_Planar8(&input, &output, UInt8(kRotate90DegreesClockwise), 0, 0)
      }
    }
    guard rotated == kvImageNoError else { throw Issue("Unable to orient club frame.") }
    return image
  }

  static func expanded(
    _ window: Window, url: URL, ball: Pixel, flight: [Detection], upright: Bool = false,
    shaft: ((Pixel, [UInt8]) -> Segment?)? = nil
  ) async throws
    -> [Sample]
  {
    let seed = window.delivery
    guard let first = seed.first, let last = seed.last else { return [] }
    let asset = AVURLAsset(url: url)
    guard let video = try await asset.loadTracks(withMediaType: .video).first else { return seed }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: video,
      outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
      ])
    guard reader.canAdd(output) else { return seed }
    reader.add(output)
    let origin = upright ? try await video.load(.timeRange).start.seconds : 0
    if upright {
      let start = max(0, first.time - 1.75)
      reader.timeRange = CMTimeRange(
        start: CMTime(seconds: origin + start, preferredTimescale: 60000),
        duration: CMTime(seconds: last.time + 0.34 - start, preferredTimescale: 60000))
    }
    guard reader.startReading() else { return seed }
    defer { reader.cancelReading() }
    var after = Follower(seed)
    var before = Follower(Array(seed.reversed()))
    // Buffer just the approach to search backwards from the known delivery.
    var earlier = [(Double, [UInt8])]()
    var away: Follower?
    var takeaway = [Sample]()
    while let buffer = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(buffer).seconds - origin
      guard let pixel = CMSampleBufferGetImageBuffer(buffer) else { continue }
      if t < first.time - 0.15 {
        if !takeaway.isEmpty { continue }
        let luma = try grayscale(pixel, upright: upright)
        if away == nil {
          let address = Pixel(ball.x, ball.y + 12)
          if let p = movingHead(
            near: address, search: 12, luma: luma, background: window.background, avoid: ball, upright: upright, takeaway: true)
          {
            away = Follower([Sample(point: p, time: t, takeaway: true)])
          }
        } else {
          away?.advance(luma, background: window.background, time: t, avoid: ball, slow: true, upright: upright)
          if let track = away, track.lost {
            if track.path.count >= 12, let end = track.path.last, end.point.distance(ball) > (upright ? 55 : 75) {
              takeaway = track.path
            }
            away = nil
          }
        }
      } else if t < first.time - 0.0001 {
        if earlier.count >= 38 { earlier.removeFirst() }
        earlier.append((t, try grayscale(pixel, upright: upright)))
      } else if t > last.time + 0.0001 {
        if after.lost { break }
        let avoid = flight.first { abs($0.time - t) < 0.0021 }?.pixel
        let luma = try grayscale(pixel, upright: upright)
        after.advance(luma, background: window.background, time: t, avoid: avoid, upright: upright)
        if let shaft, t - last.time < 0.04, let head = after.path.last, head.time == t {
          after.path[after.path.count - 1].shaft = shaft(head.point, luma)
        }
      } else if let shaft, let i = seed.firstIndex(where: { abs($0.time - t) < 0.0001 }),
        !seed[i].interpolated {
        // These are the original delivery frames. Keep visible segments on the
        // replay copy only. Never pass them to the delivery or spin models.
        after.path[i].shaft = shaft(seed[i].point, try grayscale(pixel, upright: upright))
      }
    }
    if reader.status == .failed { return seed }
    for (t, luma) in earlier.reversed() {
      if before.lost { break }
      before.advance(luma, background: window.background, time: t, avoid: upright ? ball : nil, upright: upright)
      if let shaft, first.time - t < 0.04, let head = before.path.last, head.time == t {
        before.path[before.path.count - 1].shaft = shaft(head.point, luma)
      }
    }
    if upright, takeaway.isEmpty, let path = away?.path, path.count >= 12,
      let end = path.last, end.point.distance(ball) > 55 {
      takeaway = path
    }
    if let start = takeaway.lastIndex(where: { $0.point.distance(ball) < 20 }) {
      takeaway = Array(takeaway[start...])
    }
    if upright { takeaway = movingTakeaway(takeaway, ball: ball) }
    let swing = Array(before.path.dropFirst(seed.count).reversed()) + after.path
    // Do not let a moving arm or shirt prolong the trail after the head
    // disappears. Require repeated edge support within each short run.
    let replay = takeaway + supported(swing, through: last.time)
    return shaft == nil ? replay : consistentShafts(replay)
  }

  /// A single high-contrast mat edge can look like a shaft. Require a
  /// coherent run of three actual frames at 240 fps. Keep the original
  /// segments and all head samples, without smoothing or bridging a miss.
  static func consistentShafts(_ samples: [Sample]) -> [Sample] {
    var output = samples
    var run = 0
    var previous: Double?
    for (i, sample) in samples.enumerated() {
      output[i].shaft = nil
      guard let line = sample.shaft, !sample.interpolated,
        line.top.distance(line.bottom) > 1 else {
        previous = nil
        run = 0
        continue
      }
      let angle = atan2(line.bottom.x - line.top.x, line.bottom.y - line.top.y)
      if let previous, i > 0, sample.time > samples[i - 1].time,
        sample.time - samples[i - 1].time <= 0.005,
        abs((angle - previous).remainder(dividingBy: .pi)) <= 18 * .pi / 180 {
        run += 1
      } else {
        run = 1
      }
      previous = angle
      if run >= 3 {
        for j in (i - 2)...i { output[j].shaft = samples[j].shaft }
      }
    }
    return output
  }

  // Trim waggles at address. End the trace if it sticks to the player's
  // clothing or descends far below the ball with a shadow on the mat.
  static func movingTakeaway(_ samples: [Sample], ball: Pixel) -> [Sample] {
    guard let departure = samples.firstIndex(where: { $0.point.distance(ball) > 36 }) else { return [] }
    let start = max(0, departure - 18)
    var end = samples.endIndex
    var left = ball.x, right = ball.x
    for i in departure..<samples.count {
      let p = samples[i].point
      left = min(left, p.x)
      right = max(right, p.x)
      // A sudden reversal across the torso usually means the tracker
      // switched to the hands. Handle a mirrored setup symmetrically.
      let reversed = (left < ball.x - 85 && p.x > left + 16)
        || (right > ball.x + 85 && p.x < right - 16)
      if p.y > ball.y + 85 || reversed {
        end = i
        break
      }
      if i >= departure + 6, p.distance(ball) > 65, p.distance(samples[i - 6].point) < 5 {
        end = i - 5
        break
      }
    }
    guard end - start >= 12, samples[end - 1].point.distance(ball) > 55 else { return [] }
    return Array(samples[start..<end])
  }

  static func supported(_ swing: [Sample], through lastDelivery: Double) -> [Sample] {
    let checked = consistentEdges(swing)
    var end = lastDelivery
    for sample in checked where sample.time > lastDelivery {
      if sample.time - end > 6.5 / 240 { break }
      if sample.edge != nil { end = sample.time }
    }
    return Array(checked.prefix { $0.time <= end })
  }
}
