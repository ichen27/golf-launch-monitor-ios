import Foundation

/// A segment supported by image contrast, in displayed camera pixels.
/// Top means toward the grip, even if the clubhead is above the hands.
struct SwingShaft: Codable {
  let top: Pixel
  let bottom: Pixel

  /// Clockwise from screen up. This is neither forward lean nor dynamic loft.
  var tilt: Double { atan2(top.x - bottom.x, bottom.y - top.y) * 180 / .pi }

  private struct Candidate {
    let angle: Double
    let offset: Double
    let score: Int
    let first: Int
    let last: Int
    let continuesPastHead: Bool
  }

  static func detect(
    luma: [UInt8], head: Pixel, grip: Pixel?, ballDiameter d: Double,
    width: Int = 540, height: Int = 960
  )
    -> SwingShaft?
  {
    func inside(_ p: Pixel) -> Bool {
      (0..<Double(width)).contains(p.x) && (0..<Double(height)).contains(p.y)
    }
    guard (width == 540 && height == 960) || (width == 960 && height == 540),
      luma.count == width * height, inside(head), (4...24).contains(d)
    else { return nil }

    // With no wrist observation, limit the search to upright approaches.
    // A foreshortened shaft will not reliably distinguish itself from clutter.
    var length = 21 * d
    var center = 0.0
    var span = 70.0
    if let grip {
      length = head.distance(grip)
      guard inside(grip), (8 * d...34 * d).contains(length) else { return nil }
      center = atan2(grip.x - head.x, head.y - grip.y) * 180 / .pi
      span = 12
    }
    // Allow for the hosel being offset from the clubhead center. Skip
    // the wide head and the hand itself when sampling the narrow shaft.
    let start = 1.6 * d
    let step = max(2, d * 0.35)
    let count = Int((length - 0.8 * d - start) / step) + 1
    let offsetLimit = Int((1.5 * d).rounded())
    let margin = max(3, Int((0.46 * d).rounded()))
    var candidates = [Candidate]()
    var best: Candidate?
    for degrees in stride(from: center - span, through: center + span, by: 1.0) {
      let angle = degrees * .pi / 180
      let u = sin(angle), v = -cos(angle)
      let flank = Int((-v * Double(margin)).rounded()) + width * Int((u * Double(margin)).rounded())
      let gripOffset = length * sin((center - degrees) * .pi / 180)
      for delta in -offsetLimit...offsetLimit {
        let offset = Double(delta)
        if grip != nil && abs(gripOffset - offset) > 2.1 * d { continue }
        let x = head.x - v * offset, y = head.y + u * offset

        // Measure signed contrast against both flanks of a thin ridge.
        // Polarity can reverse when steel passes from the mat to the screen.
        func ridge(_ t: Double) -> Int {
          let i = Int((x + t * u).rounded()), j = Int((y + t * v).rounded())
          guard i >= margin, i < width - margin, j >= margin, j < height - margin else { return 0 }
          let k = j * width + i
          let a = Int(luma[k - flank]), b = Int(luma[k]), c = Int(luma[k + flank])
          if b > max(a, c) { return b - max(a, c) }
          if b < min(a, c) { return b - min(a, c) }
          return 0
        }

        var score = 0, support = 0, first = count, last = -1
        var run = 0, longest = 0, previous = 0
        for i in 0..<count {
          let contrast = ridge(start + Double(i) * step)
          let strength = abs(contrast)
          guard strength >= 15 else {
            run = 0
            continue
          }
          run = contrast * previous > 0 ? run + 1 : 1
          previous = contrast
          longest = max(longest, run)
          support += 1
          first = min(first, i)
          last = i
          score += min(70, strength)
        }
        // Some of a fast shaft can disappear in motion blur. Require a
        // contiguous segment as well as support over a substantial span.
        guard longest >= max(5, count / 8), support * 100 >= count * (grip == nil ? 56 : 33),
          first <= count * (grip == nil ? 3 : 4) / 10, last >= 2 * count / 3, last - first >= count * 4 / 10
        else { continue }

        // Mat seams often continue through the head into the opposite half
        // of the image. Require the line to terminate near the club.
        let behind = (0..<10).filter { abs(ridge(-start - Double($0) * step)) >= 15 }
        let hit = Candidate(
          angle: angle, offset: offset, score: score, first: first, last: last,
          continuesPastHead: behind.count >= 5)
        candidates.append(hit)
        if score > (best?.score ?? 0) { best = hit }
      }
    }
    guard let best, !best.continuesPastHead else { return nil }
    // Decline ambiguous frames instead of jumping between similar lines.
    for other in candidates where other.score * 10 >= best.score * 9 {
      if abs(other.angle - best.angle) > 5 * .pi / 180
        || abs(other.offset - best.offset) > 0.85 * d
      { return nil }
    }
    let u = sin(best.angle), v = -cos(best.angle)
    func point(_ index: Int) -> Pixel {
      let t = start + Double(index) * step
      return Pixel(head.x + u * t - v * best.offset, head.y + v * t + u * best.offset)
    }
    return SwingShaft(top: point(best.last), bottom: point(best.first))
  }
}
