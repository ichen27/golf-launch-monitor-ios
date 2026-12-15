import Accelerate
import CoreVideo
import Foundation

struct ContrastHit {
  let pixel: Pixel
  let diameter, major, contrast, green, threshold: Double
}

/// Store only packed image bytes. Decoder-owned buffers can go straight back to their pool.
struct ContrastFrame {
  private let width: Int
  private var height: Int { width * 9 / 16 }
  private var bgra: [UInt8]

  init?(_ pixel: CVPixelBuffer) {
    let w = CVPixelBufferGetWidth(pixel)
    let h = CVPixelBufferGetHeight(pixel)
    guard w == 960 || w == 1920, h == w * 9 / 16,
      CVPixelBufferGetPixelFormatType(pixel) == kCVPixelFormatType_32BGRA,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
    else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let source = CVPixelBufferGetBaseAddress(pixel) else { return nil }
    let stride = CVPixelBufferGetBytesPerRow(pixel)
    width = w
    bgra = [UInt8](unsafeUninitializedCapacity: w * h * 4) { dest, count in
      let bytes = dest.baseAddress!
      for row in 0..<h {
        memcpy(bytes + row * w * 4, source + row * stride, w * 4)
      }
      count = dest.count
    }
  }

  static func median(_ a: Self, _ b: Self, _ c: Self) -> Self? {
    guard a.width == b.width, b.width == c.width else { return nil }
    var result = a
    result.bgra.withUnsafeMutableBytes { dst in
      b.bgra.withUnsafeBytes { left in
        c.bgra.withUnsafeBytes { right in
          typealias Block = SIMD16<UInt8>
          for offset in stride(from: 0, to: dst.count, by: 16) {
            let x = dst.loadUnaligned(fromByteOffset: offset, as: Block.self)
            let y = left.loadUnaligned(fromByteOffset: offset, as: Block.self)
            let z = right.loadUnaligned(fromByteOffset: offset, as: Block.self)
            let mid = pointwiseMax(pointwiseMin(x, y), pointwiseMin(pointwiseMax(x, y), z))
            dst.storeBytes(of: mid, toByteOffset: offset, as: Block.self)
          }
        }
      }
    }
    return result
  }

  // Fixed-point coefficients of the 5x5, sigma 1 Gaussian used in vision/contrast.py.
  private static let kernel: [Int16] = {
    let taps: [Int16] = [14, 62, 104, 62, 14]
    return taps.flatMap { a in taps.map { a * $0 } }
  }()

  func candidates(against background: Self) -> [ContrastHit] {
    guard width == background.width else { return [] }
    return bgra.withUnsafeBufferPointer { image in
      background.bgra.withUnsafeBufferPointer { back in
        detect(image.baseAddress!, back.baseAddress!)
      }
    }
  }

  private func detect(_ image: UnsafePointer<UInt8>, _ back: UnsafePointer<UInt8>) -> [ContrastHit]
  {
    let w = width
    let h = height
    let scale = w / 960
    let pitch = w + 4
    let gray = UnsafeMutablePointer<UInt8>.allocate(capacity: pitch * (h + 4))
    let blur = UnsafeMutablePointer<UInt8>.allocate(capacity: w * h)
    let mask = UnsafeMutablePointer<UInt8>.allocate(capacity: pitch * (h + 4))
    defer {
      gray.deallocate()
      blur.deallocate()
      mask.deallocate()
    }
    mask.initialize(repeating: 0, count: pitch * (h + 4))
    for y in 0..<h {
      let row = gray + (y + 2) * pitch + 2
      for x in 0..<w {
        let i = (y * w + x) * 4
        let b = abs(Int(image[i]) - Int(back[i]))
        let g = abs(Int(image[i + 1]) - Int(back[i + 1]))
        let r = abs(Int(image[i + 2]) - Int(back[i + 2]))
        row[x] = UInt8((3735 * b + 19235 * g + 9798 * r + 16384) >> 15)
      }
      // Reflect without repeating the boundary pixel.
      row[-2] = row[2]
      row[-1] = row[1]
      row[w] = row[w - 2]
      row[w + 1] = row[w - 3]
    }
    for k in 1...2 {
      memcpy(gray + (2 - k) * pitch, gray + (2 + k) * pitch, pitch)
      memcpy(gray + (h + 1 + k) * pitch, gray + (h + 1 - k) * pitch, pitch)
    }
    var src = vImage_Buffer(
      data: gray, height: UInt(h + 4), width: UInt(w + 4), rowBytes: pitch)
    var dst = vImage_Buffer(data: blur, height: UInt(h), width: UInt(w), rowBytes: w)
    guard
      vImageConvolve_Planar8(
        &src, &dst, nil, 2, 2, Self.kernel, 5, 5, 65536, 0, vImage_Flags(kvImageEdgeExtend))
        == kvImageNoError
    else { return [] }

    // A zero border allows eight-neighbour flood filling without row wrap.
    let start = mask + 2 * pitch + 2
    var binary = vImage_Buffer(data: start, height: UInt(h), width: UInt(w), rowBytes: pitch)
    var hits = [ContrastHit]()
    var pending = [Int]()
    var pixels = [Int]()
    let areaLimit = 525 * scale * scale
    for level in [23, 47] {
      let table: [UInt8] = (0...255).map { $0 > level ? 1 : 0 }
      guard vImageTableLookUp_Planar8(&dst, &binary, table, 0) == kvImageNoError else { return [] }
      var cursor = 0
      var components = 0
      while cursor < h * pitch, let seed = memchr(start + cursor, 1, h * pitch - cursor) {
        let first = seed.assumingMemoryBound(to: UInt8.self) - start
        cursor = first + 1
        components += 1
        guard components <= 8192 else { return [] }
        var left = w
        var right = 0
        var top = h
        var bottom = 0
        pixels.removeAll(keepingCapacity: true)
        pending.append(first)
        start[first] = 0
        while let p = pending.popLast() {
          if pixels.count < areaLimit {
            pixels.append(p)
            let x = p % pitch
            let y = p / pitch
            left = min(left, x)
            right = max(right, x)
            top = min(top, y)
            bottom = max(bottom, y)
          }
          for dy in -1...1 {
            let center = p + dy * pitch
            for q in (center - 1)...(center + 1) where start[q] != 0 {
              start[q] = 0
              pending.append(q)
            }
          }
          guard pending.count <= 65536 else { return [] }
        }
        let dx = right - left + 1
        let dy = bottom - top + 1
        guard pixels.count > 12 * scale * scale, pixels.count < areaLimit,
          dx < 35 * scale, dy * 2 < 75 * scale, min(dx, dy) * 2 > 5 * scale
        else { continue }
        if let hit = measure(pixels, pitch: pitch, image: image, back: back, level: level) {
          hits.append(hit)
          guard hits.count <= 1024 else { return [] }
        }
      }
    }
    return hits
  }

  private func measure(
    _ pixels: [Int], pitch: Int, image: UnsafePointer<UInt8>, back: UnsafePointer<UInt8>, level: Int
  ) -> ContrastHit? {
    var sum = 0
    var green = 0
    func difference(_ i: Int) -> Int {
      Int(image[i]) + Int(image[i + 1]) + Int(image[i + 2])
        - Int(back[i]) - Int(back[i + 1]) - Int(back[i + 2])
    }
    for p in pixels {
      let i = (p / pitch * width + p % pitch) * 4
      sum += difference(i)
      green += Int(image[i + 1])
    }

    // The common factor of three cancels in the weighted moments.
    let sign = sum > 0 ? 1 : -1
    var total = 0
    var sx = 0
    var sy = 0
    var xx = 0
    var xy = 0
    var yy = 0
    for p in pixels {
      let x = p % pitch
      let y = p / pitch
      let weight = min(300, max(0, sign * difference((y * width + x) * 4)))
      total += weight
      sx += weight * x
      sy += weight * y
      xx += weight * x * x
      xy += weight * x * y
      yy += weight * y * y
    }
    guard total > 0 else { return nil }
    let mass = Double(total)
    let scale = Double(width / 960)
    let x = Double(sx) / mass
    let y = Double(sy) / mass
    let a = Double(xx) / mass - x * x
    let b = Double(xy) / mass - x * y
    let d = Double(yy) / mass - y * y
    let mean = (a + d) / 2
    let radius = hypot((a - d) / 2, b)
    guard mean - radius >= 0.25 * scale * scale else { return nil }
    return ContrastHit(
      pixel: Pixel((x + 0.5) / scale - 0.5, (y + 0.5) / scale - 0.5),
      diameter: 4 * sqrt(mean - radius) / scale, major: 4 * sqrt(mean + radius) / scale,
      contrast: Double(sum) / Double(3 * pixels.count), green: Double(green) / Double(pixels.count),
      threshold: Double(level))
  }
}
