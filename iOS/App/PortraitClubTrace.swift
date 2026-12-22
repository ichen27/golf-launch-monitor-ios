import AVFoundation
import Foundation

/// Track head-sized patches in upright portrait crops for review and diagnostics.
/// A pre-impact trace can corroborate ball timing. It does not measure 3D delivery.
enum PortraitClubTrace {
  static let width = 464
  static let height = 192

  static func positions(
    frames: [[UInt8]], impact: Int, address: Pixel, ball: [Int: Pixel], diameter: Double
  ) -> [Int: Pixel] {
    let count = width * height
    guard impact >= 6, impact + 9 < frames.count, frames.allSatisfy({ $0.count == count }),
      (0..<Double(width)).contains(address.x), (0..<Double(height)).contains(address.y),
      (4...24).contains(diameter)
    else { return [:] }
    // The club moves through both ends of the burst. Trim the brightest and
    // darkest of four reference frames to suppress its imprint on the mat.
    var background = [Int](repeating: 0, count: count)
    for i in background.indices {
      let a = Int(frames[0][i])
      let b = Int(frames[3][i])
      let c = Int(frames[frames.count - 4][i])
      let d = Int(frames[frames.count - 1][i])
      background[i] = (a + b + c + d - min(a, b, c, d) - max(a, b, c, d)) / 2
    }

    let d = min(16, max(7, diameter))
    func locate(_ frame: Int, near center: Pixel, radius: Double) -> Pixel? {
      let x = Int(center.x.rounded())
      let y = Int(center.y.rounded())
      let half = Int(1.15 * d)
      let high = Int(0.65 * d)
      let r = Int(radius)
      let left = max(0, x - r - half)
      let right = min(width - 1, x + r + half)
      let top = max(0, y - r - high)
      let bottom = min(height - 1, y + r + high)
      guard right - left >= 2 * half, bottom - top >= 2 * high else { return nil }
      // Summed area table for local motion. Ignore the departing ball, its
      // old footprint and small changes from sensor noise and soft shadows.
      let stride = right - left + 2
      var sum = [Int](repeating: 0, count: stride * (bottom - top + 2))
      let moving = ball[frame] ?? address
      for v in top...bottom {
        var row = 0
        for u in left...right {
          let i = v * width + u
          let delta = abs(Int(frames[frame][i]) - background[i])
          if delta > 22 {
            let p = Pixel(Double(u), Double(v))
            if p.distance(address) > d * 0.6 && p.distance(moving) > d * 0.7 {
              // A shadow can be larger than the head as they separate.
              // Favor the moving highlight on the crown or leading edge.
              let highlight = Int(frames[frame][i]) > background[i]
              let gain = frame >= impact && highlight ? 4 : 1
              row += gain * min(45, delta - 18)
            }
          }
          let j = (v - top + 1) * stride + u - left + 1
          sum[j] = sum[j - stride] + row
        }
      }
      func energy(_ x: Int, _ y: Int, _ w: Int, _ h: Int) -> Int {
        let i = (y - top) * stride + x - left
        let j = i + h * stride
        return sum[j + w] - sum[j] - sum[i + w] + sum[i]
      }
      var best = 0.0
      var head: Pixel?
      for v in (top + high)...(bottom - high) {
        for u in (left + half)...(right - half) {
          let dist = center.distance(Pixel(Double(u), Double(v))) / radius
          guard dist <= 1 else { continue }
          let weight = energy(u - half, v - high, 2 * half + 1, 2 * high + 1)
          let score = Double(weight) / (1 + 2 * dist * dist)
          guard score > best, Double(weight) > 6 * d * d else { continue }
          best = score
          head = Pixel(Double(u), Double(v))
        }
      }
      guard let head else { return nil }
      var sx = 0
      var sy = 0
      var total = 0
      var highlights = 0
      for v in (Int(head.y) - high)...(Int(head.y) + high) {
        for u in (Int(head.x) - half)...(Int(head.x) + half) {
          let w = energy(u, v, 1, 1)
          sx += u * w
          sy += v * w
          total += w
          if w > 0, Int(frames[frame][v * width + u]) > background[v * width + u] {
            highlights += 1
          }
        }
      }
      guard frame < impact + 2 || highlights >= 4 else { return nil }
      return Pixel(Double(sx) / Double(total), Double(sy) / Double(total))
    }

    var points = [Int: Pixel]()
    let seed = impact - 2
    guard let start = locate(seed, near: Pixel(address.x, address.y + 1.5 * d), radius: 3.5 * d)
    else { return [:] }
    points[seed] = start
    for step in [-1, 1] {
      var last = start
      var velocity = Pixel(0, 0)
      var i = seed + step
      while frames.indices.contains(i) {
        let next = Pixel(last.x + velocity.x, last.y + velocity.y)
        // Stop at the edge of the impact area before the shaft,
        // shoes or mat edge become a stronger signal than the head.
        guard next.distance(address) < 12 * d, next.y >= d,
          let p = locate(i, near: next, radius: 2.6 * d),
          p.distance(last) < 4.5 * d, p.y >= d,
          p.distance(next) < 2.3 * d
        else { break }
        points[i] = p
        velocity = Pixel(p.x - last.x, p.y - last.y)
        last = p
        i += step
      }
    }
    guard points.count >= 4, points.values.contains(where: { $0.distance(address) < 2 * d }),
      points.values.contains(where: { $0.distance(start) > 1.5 * d })
    else { return [:] }
    return points
  }
}

extension PortraitClubTrace {
  /// Five consecutive upright crop centers before the nominal impact window.
  /// Positions are in working pixels. The fit residual describes smoothness,
  /// not confidence in a physical club speed, attack angle or face direction.
  struct Approach: Codable {
    let points: [Pixel]
    let rmsPixels: Double
    var detector: String?
  }

  /// A 16-frame analysis burst nominally has contact at index 6. Omit the
  /// immediately preceding frame as well as all subsequent frames so ball
  /// departure cannot create a club track. This does not require a ball flight.
  static func approach(frames: [[UInt8]], address: Pixel, diameter d: Double) -> Approach? {
    guard frames.count == 16, frames.prefix(5).allSatisfy({ $0.count == width * height }),
      (4...24).contains(d), (0..<Double(width)).contains(address.x),
      (0..<Double(height)).contains(address.y)
    else { return nil }
    let x = Int(address.x.rounded())
    let y = Int(address.y.rounded())
    let half = Int((1.2 * d).rounded())
    let high = Int((0.65 * d).rounded())
    let radius = Int((5.5 * d).rounded())
    let left = max(0, x - radius)
    let right = min(width - 1, x + radius)
    let top = max(0, y - 2 * high - 4)
    let bottom = min(height - 1, y + radius)
    let w = right - left + 1
    let h = bottom - top + 1
    guard w > 2 * half, h > 2 * high else { return nil }

    // In a close rear view the head can overlap its own previous positions.
    // Score local contrast where the image has changed across the approach.
    // The temporal mask excludes stationary logos. The gap around address
    // suppresses the resting ball even if a passing shaft changes its pixels.
    var moving = [Bool](repeating: false, count: w * h)
    for j in top...bottom {
      for i in left...right where Pixel(Double(i), Double(j)).distance(address) > 0.6 * d {
        let k = j * width + i
        var lo = frames[0][k]
        var hi = lo
        for frame in 1...4 {
          lo = min(lo, frames[frame][k])
          hi = max(hi, frames[frame][k])
        }
        moving[(j - top) * w + i - left] = hi - lo > 16
      }
    }
    let stride = w + 1
    var sum = [Int](repeating: 0, count: stride * (h + 1))
    func total(_ x0: Int, _ y0: Int, _ x1: Int, _ y1: Int) -> Int {
      let a = y0 * stride
      let b = (y1 + 1) * stride
      return sum[b + x1 + 1] - sum[b + x0] - sum[a + x1 + 1] + sum[a + x0]
    }
    var energy = [Int](repeating: 0, count: w * h)
    var points = [Pixel]()
    var center = Pixel(address.x, address.y + 1.5 * d)
    for frame in (0...4).reversed() {
      let image = frames[frame]
      func integrate(_ values: [UInt8]?) {
        for j in 0..<h {
          var row = 0
          for i in 0..<w {
            if let values {
              row += Int(values[(j + top) * width + left + i])
            } else {
              row += energy[j * w + i]
            }
            let k = (j + 1) * stride + i + 1
            sum[k] = sum[k - stride] + row
          }
        }
      }
      integrate(image)
      let r = Int((0.85 * d).rounded())
      for j in 0..<h {
        for i in 0..<w where moving[j * w + i] {
          let x0 = max(0, i - r)
          let x1 = min(w - 1, i + r)
          let y0 = max(0, j - r)
          let y1 = min(h - 1, j + r)
          let mean = total(x0, y0, x1, y1) / ((x1 - x0 + 1) * (y1 - y0 + 1))
          let k = (j + top) * width + left + i
          let luma = Int(image[k])
          let above = Int(image[max(0, j + top - 3) * width + left + i])
          let below = Int(image[min(height - 1, j + top + 3) * width + left + i])
          let edge = (abs(luma - above) + abs(luma - below)) * 2 / 5
          energy[j * w + i] = min(55, max(0, max(abs(luma - mean), edge) - 9))
        }
      }
      integrate(nil)
      var best = 0.0
      var head: (Int, Int)?
      let search = (frame == 4 ? 3.5 : 2.5) * d
      for j in high..<(h - high) {
        for i in half..<(w - half) {
          let dx = Double(i + left) - center.x
          let dy = Double(j + top) - center.y
          let dist = (dx * dx + dy * dy) / (search * search)
          guard dist <= 1 else { continue }
          let weight = Double(total(i - half, j - high, i + half, j + high))
          let score = weight / (1 + 2 * dist)
          guard weight > 6 * d * d, score > best else { continue }
          best = score
          head = (i, j)
        }
      }
      guard let (u, v) = head else { return nil }
      var sx = 0
      var sy = 0
      var mass = 0
      for j in (v - high)...(v + high) {
        for i in (u - half)...(u + half) {
          let e = energy[j * w + i]
          sx += (i + left) * e
          sy += (j + top) * e
          mass += e
        }
      }
      let p = Pixel(Double(sx) / Double(mass), Double(sy) / Double(mass))
      guard p.y + 0.55 * d < Double(height), p.distance(address) < 5.5 * d else { return nil }
      if let last = points.last {
        guard p.distance(last) < 2.6 * d else { return nil }
        center = Pixel(2 * p.x - last.x, 2 * p.y - last.y)
      } else {
        center = p
      }
      points.append(p)
    }
    points.reverse()
    // A visible swing traces a short arc. Reject stationary texture, crop
    // edges and tracks jumping between independent moving components.
    guard points[4].distance(address) < 3.5 * d,
      points.contains(where: { $0.distance(points[4]) > 0.8 * d }),
      points[4].y < points[3].y + 0.25 * d
    else { return nil }
    let rms = fitResidual(points)
    guard rms < 0.16 * d else { return nil }
    return Approach(points: points, rmsPixels: rms)
  }

  static func fitResidual(_ points: [Pixel]) -> Double {
    guard points.count == 5 else { return .infinity }
    // Orthogonal cubic and quartic contrasts span the residual of a least
    // squares quadratic on five equally spaced observations.
    func residual(_ a: [Double]) -> Double {
      let cubic = a[0] - 2 * a[1] + 2 * a[3] - a[4]
      let quartic = a[0] - 4 * a[1] + 6 * a[2] - 4 * a[3] + a[4]
      return cubic * cubic / 10 + quartic * quartic / 70
    }
    return sqrt((residual(points.map(\.x)) + residual(points.map(\.y))) / 5)
  }
}

#if !CLUB_APPROACH_REPLAY
extension ClubReplay {
  /// A valid trigger can have no flight fit. Restrict this recovery to the
  /// five pre-impact images so a departing ball cannot create a club path.
  static func unscoredPortrait(
    _ clip: FullSwingClip, frame: Int, geometry: PortraitGeometry, diameter: Double
  ) async -> Self? {
    guard let times = clip.clock?.seconds, !clip.manuallyKept,
      let window = try? PortraitMovie.window(at: frame, times: times, foam: clip.foam != nil),
      (4...24).contains(diameter),
      let burst = try? await PortraitMovie.readFrames(
        clip: clip, origin: geometry.offset, burst: window, color: false, club: clip.foam == nil),
      !Task.isCancelled
    else { return nil }
    let address = Pixel(geometry.address[0], geometry.address[1])
    let detected = clip.foam == nil
      ? try? PortraitClubHead.bundled?.approach(frames: burst.club, address: address, diameter: diameter)
      : nil
    guard let approach = detected ?? PortraitClubTrace.approach(
      frames: burst.luma, address: address, diameter: diameter), approach.points.count == 5
    else { return nil }
    let samples = zip(times[window].prefix(5), approach.points).map { time, p in
      let point = Pixel(p.x + Double(geometry.offset[0]), p.y + Double(geometry.offset[1]))
      return ClubTrack.Sample(point: point, time: time)
    }
    return Self(samples: samples, reading: nil, failure: nil)
  }

  /// Decode a bounded burst from the original recording. Only observed
  /// positions get a timestamp. Do not bridge dropped frames or infer speed.
  static func portrait(_ clip: FullSwingClip, result: PortraitAnalysis, geometry: PortraitGeometry)
    async -> Self?
  {
    #if os(iOS)
      if let live = result.live3D {
        guard let space = live.verifiedSpace(for: clip.id, at: .behind, mount: clip.capture.stereo),
          let address = space.project(space.rest),
          let approach = try? await ClubTrack.decode(clip.movie, ball: address,
            impact: live.launch?.impactSeconds ?? live.event, portrait: true) else { return nil }
        let samples = approach.delivery.filter { !$0.interpolated }.map {
          ClubTrack.Sample(point: Pixel(539 - $0.point.y, $0.point.x), time: $0.time)
        }
        return Self(samples: samples, reading: nil, failure: nil)
      }
    #endif
    guard let times = clip.clock?.seconds,
      let window = try? PortraitMovie.window(at: result.frame, times: times, foam: result.foam != nil),
      let first = result.track.first, first.count >= 4
    else { return nil }
    let range = max(0, result.frame - 14)..<min(times.count, result.frame + 14)
    // A teed driver can dip below the launch crop on approach.
    var origin = geometry.offset
    origin[1] = min(960 - PortraitClubTrace.height, origin[1] + 24)
    let shift = Double(origin[1] - geometry.offset[1])
    var ball = [Int: Pixel]()
    for row in result.track {
      guard row.count >= 3, (0..<Double(window.count)).contains(row[0]) else { return nil }
      ball[window.lowerBound + Int(row[0]) - range.lowerBound] = Pixel(row[1], row[2] - shift)
    }
    guard
      let frames = try? await PortraitMovie.read(clip: clip, origin: origin, burst: range),
      !Task.isCancelled
    else { return nil }
    var positions = PortraitClubTrace.positions(
      frames: frames, impact: result.frame - range.lowerBound,
      address: Pixel(geometry.address[0], geometry.address[1] - shift), ball: ball,
      diameter: first[3])
    // Measured centers take precedence over the replay-only motion search.
    // The launch crop and the shifted replay crop have different origins.
    if result.foam == nil, let trace = result.clubApproach, trace.points.count == 5 {
      for (i, point) in trace.points.enumerated() {
        guard (0..<464).contains(point.x), (0..<256).contains(point.y),
          point.y + Double(geometry.offset[1]) < 960 else { continue }
        positions[window.lowerBound + i - range.lowerBound] = Pixel(point.x, point.y - shift)
      }
    }
    let samples = positions.sorted { $0.key < $1.key }.map { index, p in
      // Use a distant frame for contrast so the moving rim cannot be
      // mistaken for a stationary mat seam. Work in upright image axes.
      let reference = index < frames.count / 2 ? frames.count - 1 : 0
      let edge = ClubTrack.movingEdge(
        near: p, luma: frames[index], background: frames[reference],
        width: PortraitClubTrace.width)
      let moving = edge.flatMap { hit -> ClubTrack.Edge? in
        guard hit.center.distance(ball[index] ?? Pixel(geometry.address[0], geometry.address[1] - shift)) > 0.6 * first[3] else { return nil }
        return ClubTrack.Edge(
          center: Pixel(hit.center.x + Double(origin[0]), hit.center.y + Double(origin[1])),
          slope: hit.slope)
      }
      return ClubTrack.Sample(
        point: Pixel(p.x + Double(origin[0]), p.y + Double(origin[1])),
        time: times[range.lowerBound + index], edge: moving)
    }
    return Self(samples: ClubTrack.consistentEdges(samples), reading: nil, failure: nil)
  }

  // The launch crop is too short to include the takeaway. Reuse the
  // horizontal follower on upright full frames, seeded by the impact burst.
  func extendedPortrait(_ clip: FullSwingClip, address: Pixel, flight: [Detection]) async throws -> Self {
    guard let first = samples.first else { return self }
    let asset = AVURLAsset(url: clip.movie)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else { return self }
    let start = try await track.load(.timeRange).start.seconds
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
      kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
    ])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { return self }
    reader.add(output)
    reader.timeRange = CMTimeRange(
      start: CMTime(seconds: start + max(0, first.time - 0.16), preferredTimescale: 60000),
      duration: CMTime(seconds: 0.035, preferredTimescale: 60000))
    guard reader.startReading(), let sample = output.copyNextSampleBuffer(),
      let pixel = CMSampleBufferGetImageBuffer(sample) else { return self }
    let background = try ClubTrack.grayscale(pixel, upright: true)
    reader.cancelReading()
    try Task.checkCancellation()
    let expanded = try await ClubTrack.expanded(
      .init(delivery: samples, background: background), url: clip.movie,
      ball: address, flight: flight, upright: true)
    return Self(samples: expanded, reading: nil, failure: nil)
  }
}
#endif
