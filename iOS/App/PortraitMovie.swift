import AVFoundation
import Foundation

/// Read native 1920 × 1080 sensor frames. Keep only a small
/// address patch while looking for departures, then decode one short burst.
enum PortraitMovie {
  typealias Patch = [UInt8]

  struct Frames {
    var luma = [Patch]()
    var club = [Patch]()
    var cb = [Patch]()
    var cr = [Patch]()

    // Convert a distinctive resting ball to a bright disk for the existing
    // grayscale networks. Freeze the mapping before the club reaches the ball.
    // A neutral ball darker than its mat needs the opposite luma polarity.
    func foamContrast(address: [Double], diameter: Double) -> [Patch]? {
      guard address.count == 2, (0..<464).contains(address[0]), (0..<192).contains(address[1]),
        (2...60).contains(diameter),
        [luma, cb, cr].allSatisfy({ $0.count == 16 && $0.allSatisfy { $0.count == 464 * 192 } })
      else { return nil }
      let x = Int(address[0].rounded()), y = Int(address[1].rounded())
      let r = Int(ceil(diameter))
      var core = [Int](), ring = [Int]()
      for v in max(0, y - r)...min(191, y + r) {
        for u in max(0, x - r)...min(463, x + r) {
          let d = hypot(Double(u) - address[0], Double(v) - address[1]) / diameter
          if d <= 0.3 { core.append(v * 464 + u) }
          if (0.65...1).contains(d) { ring.append(v * 464 + u) }
        }
      }
      guard !core.isEmpty, !ring.isEmpty else { return nil }
      func median(_ plane: [Patch], _ indices: [Int]) -> Int {
        let pixels = plane.prefix(3).flatMap { frame in indices.map { frame[$0] } }.sorted()
        return Int(pixels[pixels.count / 2])
      }
      let blue = median(cb, core), red = median(cr, core)
      let contrast = max(abs(blue - median(cb, ring)), abs(red - median(cr, ring)))
      if contrast < 24 {
        guard median(luma, ring) - median(luma, core) >= 24 else { return nil }
        return luma.map { frame in frame.map { 255 - $0 } }
      }
      // Compare both chroma components. Neither the scene brightness nor
      // a named paint color is required to match. Bound amplification of noise.
      let spread = max(32, min(contrast, max(abs(blue - 128), abs(red - 128))))
      return cb.indices.map { i in
        let b = cb[i], r = cr[i]
        return b.indices.map { j in
          let distance = max(abs(Int(b[j]) - blue), abs(Int(r[j]) - red))
          return UInt8(max(32, 232 - 200 * distance / spread))
        }
      }
    }
  }

  // The regulation model expects a fixed 240 fps burst. The foam solver fits
  // actual timestamps, so it can cross one short gap after the club has passed.
  // Require continuous samples through impact and the first two outgoing ticks.
  static func window(at i: Int, times: [Double], foam: Bool = false) throws -> Range<Int> {
    guard i >= 6, i < times.count - 9 else { throw Issue("Leave more video around impact.") }
    let range = i - 6..<i + 10
    var missing = 0.0
    for j in range {
      if j > range.lowerBound {
        let step = (times[j] - times[j - 1]) * 240
        let ticks = step.rounded()
        guard abs(step - ticks) <= 0.05,
          ticks == 1 || (foam && j > i + 2 && missing == 0 && (2...4).contains(ticks))
        else { throw Issue("Dropped frames near impact. Try another take.") }
        missing += ticks - 1
      }
      guard abs((times[j] - times[i]) * 240 - Double(j - i) - missing) <= 0.15 else {
        throw Issue("Irregular camera timing near impact. Try another take.")
      }
    }
    return range
  }

  // A motion peak alone can be a waggle. Require a changed patch well after
  // the club has passed and a relatively stable view before the transition.
  static func departures(
    _ patches: [Patch], cb: [Patch] = [], cr: [Patch] = [], near: Set<Int>? = nil
  ) -> [Int] {
    let planes = [patches, cb, cr].filter { !$0.isEmpty }
    guard patches.count > 35, let first = patches.first, !first.isEmpty,
      planes.allSatisfy({ plane in
        plane.count == patches.count && plane.allSatisfy { $0.count == first.count }
      })
    else { return [] }
    func diff(_ i: Int, _ j: Int) -> Double {
      // A colored ball and the exposed mat can have identical luminance.
      var peak = 0
      for plane in planes {
        let a = plane[i], b = plane[j]
        var sum = 0
        for k in a.indices { sum += abs(Int(a[k]) - Int(b[k])) }
        peak = max(peak, sum)
      }
      return Double(peak) / Double(first.count)
    }
    var peaks = [(Int, Double)]()
    for i in 10..<(patches.count - 24) {
      // Score eligible transitions before ranking. Otherwise three stronger
      // waggles in the rolling buffer can crowd out the actual departure.
      if near?.contains(i) == false { continue }
      let change = diff(i - 1, i + 1)
      if change < 5 { continue }
      let before = diff(i - 10, i - 4)
      // If the ball immediately reappears, the head only occluded it.
      let after = min(
        diff(i - 6, i + 3), diff(i - 6, i + 5), diff(i - 6, i + 12), diff(i - 6, i + 23))
      if after > max(8, 2 * before) {
        peaks.append((i, min(change, after) + 0.5 * after - before))
      }
    }
    var centers = [Int]()
    for (index, _) in peaks.sorted(by: { $0.1 > $1.1 }) {
      if centers.allSatisfy({ abs(index - $0) > 9 }) { centers.append(index) }
      if centers.count == 3 { break }
    }
    return centers
  }

  static func read(
    clip: FullSwingClip, origin: [Int], burst: Range<Int>? = nil
  ) async throws -> [Patch] {
    try await readFrames(clip: clip, origin: origin, burst: burst, color: false).luma
  }

  static func readFrames(
    clip: FullSwingClip, origin: [Int], burst: Range<Int>? = nil, color: Bool, club: Bool = false
  ) async throws -> Frames {
    guard let clock = clip.clock, !clock.seconds.isEmpty, origin.count == 2 else {
      throw Issue("Missing capture timestamps.")
    }
    let w = burst == nil ? 12 : 464
    let h = burst == nil ? 12 : 192
    guard origin[0] >= 0, origin[1] >= 0, origin[0] + w <= 540, origin[1] + h <= 960 else {
      throw Issue("The ball is too close to the edge.")
    }
    let asset = AVURLAsset(url: clip.movie)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("Missing full swing movie.")
    }
    let turn = try await track.load(.preferredTransform)
    guard turn.a == 0, turn.b == 1, turn.c == -1, turn.d == 0 else {
      throw Issue("Expected a clockwise portrait movie.")
    }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(
      track: track,
      outputSettings: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
      ])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Cannot decode this movie.") }
    reader.add(output)
    let range = burst ?? clock.seconds.indices
    guard !range.isEmpty, range.lowerBound >= 0, range.upperBound <= clock.seconds.count else {
      throw Issue("Missing impact frames.")
    }
    let start = try await track.load(.timeRange).start.seconds
    if burst != nil {
      let seconds = max(0, start + clock.seconds[range.lowerBound] - 0.01)
      reader.timeRange = CMTimeRange(
        start: CMTime(seconds: seconds, preferredTimescale: 60000), duration: .positiveInfinity)
    }
    guard reader.startReading() else { throw reader.error ?? Issue("Movie decoder failed.") }
    defer { reader.cancelReading() }
    var images = Frames()
    while images.luma.count < range.count, let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds - start
      let expected = clock.seconds[range.lowerBound + images.luma.count]
      if burst != nil && images.luma.isEmpty && t < expected - 0.00002 { continue }
      guard abs(t - expected) <= 0.00002,
        let pixel = CMSampleBufferGetImageBuffer(sample),
        CVPixelBufferGetWidth(pixel) == 1920, CVPixelBufferGetHeight(pixel) == 1080,
        CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
        CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
      else { throw Issue("Movie frames disagree with the saved camera clock.") }
      defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
      guard let ptr = CVPixelBufferGetBaseAddressOfPlane(pixel, 0) else {
        throw Issue("No image data in impact frame.")
      }
      let y = ptr.assumingMemoryBound(to: UInt8.self)
      let stride = CVPixelBufferGetBytesPerRowOfPlane(pixel, 0)
      // Early club observations need more space under the ball than the
      // launch model. Keep exactly the original top 192 rows for launch.
      let extend = club && burst != nil && images.luma.count < 5
      let rows = extend ? min(h + 64, 960 - origin[1]) : h
      var image = Patch(repeating: 0, count: rows * w)
      for u in 0..<w {
        let row = (539 - origin[0] - u) * 2 * stride + origin[1] * 2
        for v in 0..<rows {
          let j = row + 2 * v
          let sum = Int(y[j]) + Int(y[j + 1]) + Int(y[j + stride]) + Int(y[j + stride + 1])
          image[v * w + u] = UInt8((sum + 2) / 4)
        }
      }
      if extend {
        images.club.append(image)
        images.luma.append(Array(image.prefix(w * h)))
      } else {
        images.luma.append(image)
      }
      // The interleaved 4:2:0 plane already has one Cb/Cr pair per 2 × 2
      // luma sample. Rotate and crop it on the identical sensor grid.
      if color, let chroma = CVPixelBufferGetBaseAddressOfPlane(pixel, 1) {
        let uv = chroma.assumingMemoryBound(to: UInt8.self)
        let rowBytes = CVPixelBufferGetBytesPerRowOfPlane(pixel, 1)
        var cb = Patch(repeating: 0, count: h * w)
        var cr = Patch(repeating: 0, count: h * w)
        for u in 0..<w {
          let row = (539 - origin[0] - u) * rowBytes + origin[1] * 2
          for v in 0..<h {
            cb[v * w + u] = uv[row + 2 * v]
            cr[v * w + u] = uv[row + 2 * v + 1]
          }
        }
        images.cb.append(cb)
        images.cr.append(cr)
      }
    }
    guard images.luma.count == range.count else { throw reader.error ?? Issue("Incomplete video.") }
    return images
  }
}
