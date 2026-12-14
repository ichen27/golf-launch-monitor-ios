import AVFoundation

/// Pre-impact only. Work in a 4-pixel grid around the calibrated ball, away from live capture.
enum ClubTrack {
  static let width = 120
  static let height = 72
  static let steps = 12

  struct Candidate {
    let point: Pixel
    let strength: Double
  }

  static func decode(_ url: URL, ball: Pixel, impact: Double) async throws -> ([Pixel], [Double]) {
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
    let end = impact - 0.5 / 240
    let start = max(0, end - 0.14)
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: start, preferredTimescale: 60000),
      duration: CMTime(seconds: end - start, preferredTimescale: 60000))
    guard reader.startReading() else { throw Issue("Video unavailable.") }
    defer { reader.cancelReading() }
    let x0 = max(0, min(960 - width * 4, Int(ball.x) - 320))
    let y0 = max(0, min(540 - height * 4, Int(ball.y) - 132))
    var image = [UInt8](repeating: 0, count: 960 * 540 * 4)
    var frames = [[Int]]()
    var times = [Double]()
    while let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      guard t >= start, t <= end, let buffer = CMSampleBufferGetImageBuffer(sample) else {
        continue
      }
      try Detector.resize(buffer, into: &image)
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
    let peaks = candidates(frames, x0: x0, y0: y0)
    guard let path = bestPath(peaks, ball: ball) else {
      throw Issue("No clear clubhead path. Try brighter lighting or a clearer view of the club.")
    }
    return (path, Array(times.suffix(path.count)))
  }

  static func candidates(_ frames: [[Int]], x0: Int, y0: Int) -> [[Candidate]] {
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
    return contrast.map { values in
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
      return peaks
    }
  }

  // Search backward from impact, preserving several possible paths until motion separates them.
  static func bestPath(_ frames: [[Candidate]], ball: Pixel) -> [Pixel]? {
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
          guard d >= 4, d < 68 else { continue }
          var penalty = 0.0
          if p.points.count >= 2 {
            let prev = p.points[p.points.count - 2]
            let change = hypot(prev.x + b.x - 2 * a.x, prev.y + b.y - 2 * a.y)
            guard change < 22 else { continue }
            penalty = change * change / 180
          }
          let path = Path(
            points: p.points + [b], score: p.score + log(candidate.strength / 12) - penalty)
          next.append(path)
          if path.points.count >= 5, b.distance(ball) - path.points[0].distance(ball) > 20,
            path.score > (best?.score ?? 0)
          {
            best = path
          }
        }
      }
      paths = Array(next.sorted { $0.score > $1.score }.prefix(32))
      if paths.isEmpty { break }
    }
    guard let best else { return nil }
    return best.points.reversed()
  }
}
