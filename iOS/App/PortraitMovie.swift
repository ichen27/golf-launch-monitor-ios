import AVFoundation
import Foundation

/// Read luma directly from native 1920 × 1080 sensor frames. Keep only a small
/// address patch while looking for departures, then decode one short burst.
enum PortraitMovie {
  typealias Patch = [UInt8]

  static func window(at i: Int, times: [Double]) throws -> Range<Int> {
    guard i >= 6, i + 9 < times.count else { throw Issue("Leave more video around impact.") }
    let range = i - 6..<i + 10
    for j in range {
      guard abs((times[j] - times[i]) * 240 - Double(j - i)) <= 0.15,
        j == range.lowerBound || abs((times[j] - times[j - 1]) * 240 - 1) <= 0.05
      else { throw Issue("Dropped frames near impact. Try another take.") }
    }
    return range
  }

  // A motion peak alone can be a waggle. Require a changed patch well after
  // the club has passed and a relatively stable view before the transition.
  static func departures(_ patches: [Patch]) -> [Int] {
    guard patches.count > 35, let first = patches.first, !first.isEmpty,
      patches.allSatisfy({ $0.count == first.count })
    else { return [] }
    func diff(_ i: Int, _ j: Int) -> Double {
      let a = patches[i]
      let b = patches[j]
      var sum = 0
      for k in a.indices { sum += abs(Int(a[k]) - Int(b[k])) }
      return Double(sum) / Double(a.count)
    }
    var peaks = [(Int, Double)]()
    for i in 10..<(patches.count - 24) {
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
    var images: [Patch] = []
    while images.count < range.count, let sample = output.copyNextSampleBuffer() {
      try Task.checkCancellation()
      let t = CMSampleBufferGetPresentationTimeStamp(sample).seconds - start
      let expected = clock.seconds[range.lowerBound + images.count]
      if burst != nil && images.isEmpty && t < expected - 0.00002 { continue }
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
      var image = Patch(repeating: 0, count: h * w)
      for u in 0..<w {
        let row = (539 - origin[0] - u) * 2 * stride + origin[1] * 2
        for v in 0..<h {
          let j = row + 2 * v
          let sum = Int(y[j]) + Int(y[j + 1]) + Int(y[j + stride]) + Int(y[j + stride + 1])
          image[v * w + u] = UInt8((sum + 2) / 4)
        }
      }
      images.append(image)
    }
    guard images.count == range.count else { throw reader.error ?? Issue("Incomplete video.") }
    return images
  }
}
