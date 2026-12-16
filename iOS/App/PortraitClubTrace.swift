import Foundation
import AVFoundation

/// Replay only. Find a moving, head-sized patch near contact in the upright
/// portrait crop. No club delivery or simulated trajectory enters this search.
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

extension ClubReplay {
  /// Decode a bounded burst from the original recording. Only observed
  /// positions get a timestamp. Do not bridge dropped frames or infer speed.
  static func portrait(_ clip: FullSwingClip, result: PortraitAnalysis, geometry: PortraitGeometry)
    async -> Self?
  {
    guard let times = clip.clock?.seconds,
      let window = try? PortraitMovie.window(at: result.frame, times: times),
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
    let positions = PortraitClubTrace.positions(
      frames: frames, impact: result.frame - range.lowerBound,
      address: Pixel(geometry.address[0], geometry.address[1] - shift), ball: ball,
      diameter: first[3])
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
