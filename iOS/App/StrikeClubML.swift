import Foundation

/// Optional image refinement after the independent geometric track and fit.
/// Keep the existing result if the model, frame support or camera setup is missing.
enum StrikeClubML {
  private static let model = StrikeNetwork.load("club")

  /// Three chronological, mean-centered luma crops. The 32 by 32 field spans
  /// four resting ball diameters with extra space behind the leading edge.
  static func input(_ burst: StrikeCapture, _ head: StrikeClub) -> [Float]? {
    guard burst.width == 960, burst.height == 540, burst.direction == 1,
      (55...61).contains(burst.tilt), abs(burst.roll) <= 1.5,
      let diameter = burst.samples.first?.diameter, (13...23).contains(diameter),
      head.points.count >= 3, burst.frames.count >= 5,
      let first = burst.frames.first, let last = burst.frames.last,
      (0.0039...0.0046).contains((last.time - first.time) / Double(burst.frames.count - 1))
    else { return nil }
    var values = [Float]()
    values.reserveCapacity(3072)
    var previous = -Double.infinity
    for point in head.points.suffix(3) {
      guard (0..<960).contains(point.x), (0..<540).contains(point.y),
        point.time > previous,
        let frame = burst.frames.first(where: { $0.time == point.time }),
        frame.pixels.count == 960 * 540,
        frame.exposure >= 0, frame.exposure <= 1.0 / 3500
      else { return nil }
      previous = point.time
      let start = values.count
      var sum: Float = 0
      for row in 0..<32 {
        let y = Int(floor(point.y + 0.5 + (Double(row) - 15.5) * (diameter / 8)))
        let base = min(539, max(0, y)) * 960
        for col in 0..<32 {
          let x = Int(floor(point.x + 0.5 + (Double(col) - 22.5) * (diameter / 8)))
          let pixel = Float(frame.pixels[base + min(959, max(0, x))])
          values.append(pixel)
          sum += pixel
        }
      }
      let mean = sum / 1024
      for i in start..<values.count { values[i] = (values[i] - mean) / 64 }
    }
    return values
  }

  static func refine(_ burst: StrikeCapture, _ head: StrikeClub?, _ launch: StrikeLaunch?)
    -> StrikeClub?
  {
    guard var club = head, let model, model.side == 32, model.outputs == 7,
      let values = input(burst, club), let output = model.predict(values),
      output.count == 7, output.allSatisfy(\.isFinite)
    else { return head }
    // Logits for background, iron-shaped and wood-shaped patches. The latter
    // two are normalized conditionally on the presence of a clubhead.
    let logits = output.prefix(3).map(Double.init)
    let peak = logits.max()!
    let weights = logits.map { exp($0 - peak) }
    let support = (weights[1] + weights[2]) / weights.reduce(0, +)
    club.imageConfidence = support
    guard support >= 0.85 else { return club }
    club.woodProbability = weights[2] / (weights[1] + weights[2])

    // Outputs for signals without a demonstrated dev improvement have both
    // weights and biases zeroed at export. Never fill a missing measurement.
    func adjust(_ value: Double, _ index: Int, _ maxChange: Double, _ range: ClosedRange<Double>)
      -> Double
    {
      let delta = Double(output[index])
      let result = value + delta
      return abs(delta) <= maxChange && range.contains(result) ? result : value
    }
    return StrikeClub(
      speedMPS: adjust(club.speedMPS, 3, 3, 5...70),
      pathDeg: adjust(club.pathDeg, 4, 6, -30...30),
      faceDeg: club.faceDeg.map { adjust($0, 5, 3, -30...30) },
      lateralMM: club.lateralMM.map { adjust($0, 6, 12, -55...55) },
      points: club.points, woodProbability: club.woodProbability, imageConfidence: support,
      edgeFit: club.edgeFit)
  }
}
