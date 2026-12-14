import AVFoundation
import CoreText
import Foundation

/// A side elevation from the archived trajectory, for shots without a camera.
enum FlightMovie {
  static let width = 960, height = 540, fps = 24
  static var format: CaptureInfo {
    CaptureInfo(
      fps: fps, width: width, height: height, exposure: 0, iso: 0, camera: "Simulated flight",
      demo: true)
  }
  static func write(_ shot: GameStroke, to url: URL) async throws {
    let file = url.deletingLastPathComponent().appendingPathComponent(UUID().uuidString + ".mov")
    defer { try? FileManager.default.removeItem(at: file) }
    let writer = try AVAssetWriter(outputURL: file, fileType: .mov)
    let input = AVAssetWriterInput(
      mediaType: .video,
      outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height,
      ])
    let adapter = AVAssetWriterInputPixelBufferAdaptor(
      assetWriterInput: input,
      sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
        kCVPixelBufferCGImageCompatibilityKey as String: true,
        kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
      ])
    guard writer.canAdd(input) else { throw Issue("Video encoder unavailable.") }
    writer.add(input)
    guard writer.startWriting() else {
      throw writer.error ?? Issue("Could not start flight replay.")
    }
    defer {
      // Stop a failed export before removing its temporary movie.
      if writer.status == .writing { writer.cancelWriting() }
    }
    writer.startSession(atSourceTime: .zero)
    let points = shot.trace
    let origin = points[0]
    let distances = points.map { hypot($0[1] - origin[1], $0[2] - origin[2]) }
    let scaleX = 830 / max(1, distances.max() ?? 1)
    let floor = points.map { $0[3] }.min() ?? 0
    let scaleY = 265 / max(1, (points.map { $0[3] }.max() ?? 1) - floor)
    let xy = points.indices.map {
      CGPoint(x: 65 + distances[$0] * scaleX, y: 128 + (points[$0][3] - floor) * scaleY)
    }
    let orange = CGColor(red: 1, green: 0.541, blue: 0.122, alpha: 1)
    let white = CGColor(red: 0.957, green: 0.925, blue: 0.867, alpha: 1)
    var index = 0
    for frame in 0..<96 {
      try Task.checkCancellation()
      let deadline = ContinuousClock.now + .seconds(10)
      while writer.status == .writing && !input.isReadyForMoreMediaData {
        guard ContinuousClock.now < deadline else { throw Issue("Flight encoder stalled.") }
        try await Task.sleep(for: .milliseconds(5))
      }
      guard writer.status == .writing, let pool = adapter.pixelBufferPool else {
        throw writer.error ?? Issue("Flight encoder stalled.")
      }
      var buffer: CVPixelBuffer?
      guard CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == kCVReturnSuccess, let buffer
      else { throw Issue("Video frame unavailable.") }
      let time = shot.time * min(1, Double(frame) / 76)
      while index + 1 < points.count, points[index + 1][0] <= time { index += 1 }
      try autoreleasepool {
        guard CVPixelBufferLockBaseAddress(buffer, []) == kCVReturnSuccess else {
          throw Issue("Cannot write frame.")
        }
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        guard
          let ctx = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer), width: width, height: height,
            bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue
              | CGImageAlphaInfo.premultipliedFirst.rawValue)
        else { throw Issue("Cannot render frame.") }
        func label(_ str: String, _ x: Double, _ y: Double, _ size: Double, _ color: CGColor) {
          let line = NSAttributedString(
            string: str,
            attributes: [
              .init(kCTFontAttributeName as String): CTFontCreateWithName(
                "HelveticaNeue-Medium" as CFString, size, nil),
              .init(kCTForegroundColorAttributeName as String): color,
            ])
          ctx.textPosition = CGPoint(x: x, y: y)
          CTLineDraw(CTLineCreateWithAttributedString(line), ctx)
        }
        ctx.setFillColor(CGColor(red: 0.059, green: 0.047, blue: 0.039, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        ctx.setStrokeColor(white.copy(alpha: 0.13) ?? white)
        for i in 0...4 {
          let x = 65 + Double(i) * 207.5
          ctx.move(to: .init(x: x, y: 105))
          ctx.addLine(to: .init(x: x, y: 413))
        }
        ctx.move(to: .init(x: 65, y: 128))
        ctx.addLine(to: .init(x: 895, y: 128))
        ctx.strokePath()
        label("DIMPLE    /    SIMULATED FLIGHT", 65, 476, 21, orange)
        label(String(format: "%.0f yd", distances[index] / 0.9144), 730, 467, 39, white)
        label(
          String(
            format:
              "Carry   %.0f yd        Total   %.0f yd        Peak   %.0f ft        Air   %.2f s",
            shot.carry / 0.9144, shot.total / 0.9144, shot.peak / 0.3048, shot.hang), 65, 61, 25,
          white)
        label(
          "Side view  ·  scaled height  ·  condensed time", 65, 25, 17, CGColor(red: 0.769, green: 0.733, blue: 0.682, alpha: 1)
        )
        ctx.setStrokeColor(orange)
        ctx.setLineWidth(4)
        ctx.setLineJoin(.round)
        ctx.addLines(between: Array(xy.prefix(index + 1)))
        ctx.strokePath()
        let center = xy[index]
        ctx.setFillColor(orange.copy(alpha: 0.2) ?? orange)
        ctx.fillEllipse(in: .init(x: center.x - 15, y: center.y - 15, width: 30, height: 30))
        ctx.setFillColor(white)
        ctx.fillEllipse(in: .init(x: center.x - 8, y: center.y - 8, width: 16, height: 16))
      }
      guard
        adapter.append(
          buffer, withPresentationTime: CMTime(value: Int64(frame), timescale: Int32(fps)))
      else { throw writer.error ?? Issue("Could not save frame.") }
    }
    input.markAsFinished()
    await writer.finishWriting()
    guard writer.status == .completed else {
      throw writer.error ?? Issue("Could not finalize flight replay.")
    }
    try FileManager.default.moveItem(at: file, to: url)
  }
}
