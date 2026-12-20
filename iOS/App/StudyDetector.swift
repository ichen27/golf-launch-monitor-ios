import CoreML
import CoreVideo
import Foundation

/// Upright coordinates are 540 × 960 in portrait and 960 × 540 in landscape.
/// All timestamps and Detection positions use the native, unrotated sensor grid.
struct StudyWindow {
  static let width = 464, height = 192
  let portrait: Bool
  let offset: Pixel
  let address: Pixel

  init(portrait: Bool, ball: Pixel) throws {
    guard (0..<960).contains(ball.x), (0..<540).contains(ball.y) else {
      throw Issue("Mark the ball inside the camera frame.")
    }
    self.portrait = portrait
    let p = portrait ? Pixel(539 - ball.y, ball.x) : ball
    let lastX = Double((portrait ? 540 : 960) - Self.width)
    let lastY = Double((portrait ? 960 : 540) - Self.height)
    // Match dual_data.crop_at, including ties to even and clipping at the sensor edge.
    offset = Pixel(min(lastX, max(0, p.x.rounded(.toNearestOrEven) - 232)),
      min(lastY, max(0, p.y.rounded(.toNearestOrEven) - 146)))
    address = Pixel(p.x - offset.x, p.y - offset.y)
    guard (12..<Double(Self.width - 12)).contains(address.x),
      (12..<Double(Self.height - 12)).contains(address.y)
    else { throw Issue("The marked ball is too close to the frame edge.") }
  }

  func raw(_ point: Pixel) -> Pixel {
    let x = point.x + offset.x, y = point.y + offset.y
    return portrait ? Pixel(y, 539 - x) : Pixel(x, y)
  }

  func detection(_ row: [Double], at time: Double, readout: Double) -> Detection? {
    guard row.count >= 4, (0..<Double(Self.width)).contains(row[0]),
      (0..<Double(Self.height)).contains(row[1]), row[2] > 3, row[2] < 36,
      (0.18...1).contains(row[3]), time.isFinite, readout.isFinite
    else { return nil }
    let point = raw(Pixel(row[0], row[1]))
    return Detection(pixel: point, diameter: row[2],
      time: time + readout * ((point.y + 0.5) / 540 - 0.5), probability: row[3],
      pixelErrors: row.count == 7 && row.suffix(3).allSatisfy({ $0.isFinite && $0 > 0 })
        ? SIMD3(portrait ? row[5] : row[4], portrait ? row[4] : row[5], row[6]) : nil)
  }

  /// Match INTER_AREA before upright rotation and BGR-to-gray conversion.
  /// Read only the requested patch. The full 1080p raster stays on the sensor axes.
  func grayscale(_ buffer: CVPixelBuffer) throws -> [UInt8] {
    guard CVPixelBufferGetPixelFormatType(buffer) == kCVPixelFormatType_32BGRA,
      CVPixelBufferGetWidth(buffer) == 1920, CVPixelBufferGetHeight(buffer) == 1080,
      CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess
    else { throw Issue("Expected a native landscape 1080p BGRA frame.") }
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    guard let bytes = CVPixelBufferGetBaseAddress(buffer)?.assumingMemoryBound(to: UInt8.self)
    else { throw Issue("Unable to read the camera frame.") }
    let stride = CVPixelBufferGetBytesPerRow(buffer)
    let start = raw(Pixel(0, 0))
    let stepX = portrait ? -2 * stride : 8
    let stepY = portrait ? 8 : 2 * stride
    let base = Int(start.y) * 2 * stride + Int(start.x) * 8
    func half(_ i: Int) -> Int {
      let top = Int(bytes[i]) + Int(bytes[i + 4])
      let bottom = Int(bytes[i + stride]) + Int(bytes[i + stride + 4])
      return (top + bottom + 2) >> 2
    }
    var out = [UInt8](repeating: 0, count: Self.width * Self.height)
    for y in 0..<Self.height {
      let row = base + y * stepY
      for x in 0..<Self.width {
        let i = row + x * stepX
        let b = half(i), g = half(i + 1), r = half(i + 2)
        out[y * Self.width + x] = UInt8((3735 * b + 19235 * g + 9798 * r + 16384) >> 15)
      }
    }
    return out
  }
}

/// One instance per impact burst, with an independent first-frame reference.
/// These specialized networks are separate from the general RGB trajectory pair.
final class StudyDetector {
  private struct Models {
    let dense: MLModel
    let detail: MLModel

    init(portrait: Bool) throws {
      let mode = portrait ? "portrait" : "horizontal"
      func load(_ name: String) throws -> (MLModel, String) {
        let url = StudyDetector.file(portrait: portrait, name: name)
        let net = try Assets.loadNetwork(at: url, units: .cpuOnly)
        let info = net.modelDescription.metadata[.creatorDefinedKey] as? [String: String]
        guard info?["studyMode"] == mode, info?["studyNetwork"] == name,
          let id = info?["studyPair"], id.count == 64
        else { throw Issue("Wrong detector for this camera position.") }
        return (net, id)
      }
      let coarse = try load("DenseBall"), fine = try load("PrecisionNet")
      guard coarse.1 == fine.1 else { throw Issue("Mismatched camera models.") }
      dense = coarse.0
      detail = fine.0
    }
  }

  private static func file(portrait: Bool, name: String) -> URL {
    let prefix = portrait ? "Portrait" : "Horizontal"
    return (Bundle.main.resourceURL ?? Bundle.main.bundleURL)
      .appendingPathComponent("Experimental/\(prefix)\(name).bin")
  }

  static func available(portrait: Bool) -> Bool {
    ["DenseBall", "PrecisionNet"].allSatisfy {
      FileManager.default.fileExists(atPath: file(portrait: portrait, name: $0).path)
    }
  }

  private static let side = try? Models(portrait: true)
  private static let angled = try? Models(portrait: false)
  private let models: Models
  private let window: StudyWindow
  private let pair: MLMultiArray
  private let crop: MLMultiArray
  private var reference: [UInt8]?
  var offset: Pixel { window.offset }
  var address: Pixel { window.address }

  init(portrait: Bool, ball: Pixel) throws {
    window = try StudyWindow(portrait: portrait, ball: ball)
    guard let loaded = portrait ? Self.side : Self.angled else {
      throw Issue("The detector pair for this camera is unavailable.")
    }
    models = loaded
    pair = try MLMultiArray(shape: [1, 6, 96, 232], dataType: .float32)
    crop = try MLMultiArray(shape: [1, 6, 32, 32], dataType: .float32)
  }

  func grayscale(_ buffer: CVPixelBuffer) throws -> [UInt8] { try window.grayscale(buffer) }

  func detections(_ buffer: CVPixelBuffer, at time: Double, readout: Double) throws -> [Detection] {
    try candidates(buffer).compactMap { window.detection($0, at: time, readout: readout) }
  }

  func candidates(_ buffer: CVPixelBuffer) throws -> [[Double]] {
    try candidates(gray: grayscale(buffer))
  }

  private func fill(_ pixels: [UInt8], offset: Int) {
    let data = pair.dataPointer.assumingMemoryBound(to: Float.self)
    let area = 96 * 232
    for y in 0..<96 {
      for x in 0..<232 {
        let i = 2 * (y * StudyWindow.width + x)
        let top = Int(pixels[i]) + Int(pixels[i + 1])
        let bottom = Int(pixels[i + 464]) + Int(pixels[i + 465])
        let value = Float((top + bottom + 2) >> 2)
        for k in 0..<3 { data[(offset + k) * area + y * 232 + x] = value }
      }
    }
  }

  /// Local center, diameter, probability and three positive uncertainty scales.
  func candidates(gray: [UInt8]) throws -> [[Double]] {
    guard gray.count == StudyWindow.width * StudyWindow.height else {
      throw Issue("Expecting one upright 464 × 192 grayscale crop.")
    }
    if reference == nil {
      reference = gray
      fill(gray, offset: 3)
    }
    guard let reference else { return [] }
    fill(gray, offset: 0)
    let heat = try TrajectoryDetector.predict(models.dense, pair)
    let peaks = try TrajectoryDetector.peaks(heat, study: true)
    return try peaks.map { peak in
      let cx = Int(floor(peak.x)), cy = Int(floor(peak.y))
      let data = crop.dataPointer.assumingMemoryBound(to: Float.self)
      for y in 0..<32 {
        let row = min(191, max(0, cy + y - 15)) * StudyWindow.width
        for x in 0..<32 {
          let index = row + min(463, max(0, cx + x - 15))
          for k in 0..<3 {
            let dst = k * 1024 + y * 32 + x
            data[dst] = Float(gray[index])
            data[dst + 3072] = Float(reference[index])
          }
        }
      }
      let out = try TrajectoryDetector.predict(models.detail, crop)
      guard out.count == 6 else { throw Issue("Unexpected study refinement shape.") }
      let v = (0..<6).map { out[$0].doubleValue }
      guard v.allSatisfy(\.isFinite) else { throw Issue("Invalid study refinement.") }
      return [Double(cx) + 0.5 + v[0], Double(cy) + 0.5 + v[1], 12 + v[2], peak.score]
        + v.suffix(3).map { exp(max(-4.5, min(2, $0))) }
    }
  }
}
