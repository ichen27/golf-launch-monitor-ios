import Foundation
import simd

// One JSON object per line. The supplied calibration is a condition of this
// offline test. No stereo verification, timing detection or gameplay scoring.
private struct Input: Decodable {
  let id: String
  let up, forward, rest: [Double]  // Camera coordinates, right, up, optical forward.
  let height, focal: Double       // Metres and pixels on the unrotated 960 × 540 frame.
  // Optional 960 x 540 intrinsics [fx, fy, cx, cy] from a measured handoff.
  let intrinsics: [Double]?
  let diagnostics: Bool?
  let observations: [[Double]]    // Seconds from event (row corrected), x, y, diameter, confidence.
}

private struct Output: Encodable {
  let id: String
  var result = "noFit"
  var count = 0
  var mph, elevation, direction, rms, impact: Double?
  var issue: String?
  var sigma: AirborneTrack.LaunchSigma?
  var impactSigma: Double?
  var velocity: V3?
  var points = [[Double]]()
}

private enum Invalid: Error { case mount, observations }

private func estimate(_ input: Input) throws -> Output {
  guard !input.id.isEmpty, input.up.count == 3, input.forward.count == 3,
    input.rest.count == 3, (50...6000).contains(input.focal),
    input.height.isFinite, input.height > radius else { throw Invalid.mount }
  let up = V3(input.up), heading = V3(input.forward), rest = V3(input.rest)
  let offset = input.height + simd_dot(rest, up)
  guard abs(simd_length(up) - 1) < 1e-5, abs(simd_length(heading) - 1) < 1e-5,
    abs(simd_dot(up, heading)) < 1e-5, rest.z > 2 * radius, simd_length(rest) < 15,
    (radius - 1e-4...radius + 0.1021).contains(offset) else { throw Invalid.mount }
  let k = input.intrinsics ?? [input.focal, input.focal, 479.5, 269.5]
  guard k.count == 4, (50...6000).contains(k[0]), (50...6000).contains(k[1]),
    (-0.5...959.5).contains(k[2]), (-0.5...539.5).contains(k[3]) else { throw Invalid.mount }
  let space = SwingSpace(fx: k[0], fy: k[1], cx: k[2], cy: k[3],
    up: up, height: input.height, origin: rest - offset * up, radius: radius,
    forward: heading, rest: rest)
  var observations = [SwingObservation]()
  var previous = -Double.infinity
  for row in input.observations {
    guard row.count == 5, row.allSatisfy({ $0.isFinite }), row[0] > previous,
      (-0.5...959.5).contains(row[1]), (-0.5...539.5).contains(row[2]),
      (0..<540).contains(row[3]), (0...1).contains(row[4]) else { throw Invalid.observations }
    previous = row[0]
    observations.append(SwingObservation(time: row[0], pixel: Pixel(row[1], row[2]),
      confidence: row[4], diameter: row[3] > 0 ? row[3] : nil))
  }
  var result = Output(id: input.id)
  #if LEGACY_122140
    guard let fit = AirborneTrack.fit(observations, in: space) else { return result }
  #else
    let assessment = AirborneTrack.assess(observations, in: space)
    if input.diagnostics == true {
      result.issue = assessment.issue?.rawValue
      result.sigma = assessment.track?.launchSigma
      result.impactSigma = assessment.track?.impactSigmaSeconds
    }
    guard let fit = assessment.track else { return result }
  #endif
  let velocity = space.coordinates(space.origin + fit.velocity, toward: heading)
  result.result = fit.lowConfidence ? "tentative" : "resolved"
  result.mph = simd_length(velocity) / 0.44704
  result.elevation = atan2(velocity.z, hypot(velocity.x, velocity.y)) * 180 / .pi
  result.direction = atan2(velocity.y, velocity.x) * 180 / .pi
  result.velocity = velocity
  result.rms = fit.residualPixels
  result.impact = fit.impactTime
  result.points = fit.points.map {
    let p = space.coordinates($0.position, toward: heading)
    return [$0.time, p.x, p.y, p.z]
  }
  result.count = result.points.count
  return result
}

private let decoder = JSONDecoder()
private let encoder = JSONEncoder()
encoder.outputFormatting = [.sortedKeys]
private var lineNumber = 0
while let line = readLine() {
  lineNumber += 1
  do {
    let item = try decoder.decode(Input.self, from: Data(line.utf8))
    var data = try encoder.encode(estimate(item))
    data.append(10)
    try FileHandle.standardOutput.write(contentsOf: data)
  } catch {
    let reason = (error as? Invalid).map { String(describing: $0) } ?? "invalid JSON or I/O"
    FileHandle.standardError.write(Data("Flight observations line \(lineNumber), \(reason)\n".utf8))
    exit(2)
  }
}
