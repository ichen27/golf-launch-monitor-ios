import Foundation

/// Refine proposals only after capture. A missing model, a clipped patch or
/// an uncertain classification leaves the tracker's measurement untouched.
enum StrikeBallML {
  private static let network = StrikeNetwork.load("ball")
  private static let side = 28

  /// Native-resolution Lead disks from the same registered burst as the
  /// shared encoder. The clock is relative to the original optical impact.
  struct LeadEvidence: Codable, Equatable {
    struct Disk: Codable, Equatable {
      let seconds, x, y, diameter, confidence, jointError: Double
      let sigma: SIMD3<Double>
    }
    let address: SIMD3<Double>
    let confidence: Double
    var airborne: [Disk] = []
  }

  /// The 192 px region often contains just one early moving ball. Refine
  /// only matching measured samples. The full optical track supplies scale,
  /// subsequent observations outside the crop and a separate consistency fit.
  static func refineLead(
    _ burst: StrikeCapture, evidence: LeadEvidence, original: StrikeLaunch
  ) -> StrikeCapture? {
    guard burst.foam == nil, !burst.close, burst.width == 960, burst.height == 540,
      abs(burst.direction) == 1, burst.assumedReadoutSeconds > 0,
      let rest = burst.samples.first, (0.75...1).contains(evidence.confidence),
      (1...8).contains(evidence.airborne.count)
    else { return nil }
    let x0 = rest.x.rounded(.toNearestOrEven)
    let y0 = rest.y.rounded(.toNearestOrEven)
    let focal = 480 / tan(burst.fov * .pi / 360)
    // The rendered diameter is focal * physical size / depth. Convert
    // to the off-axis area-equivalent diameter expected by StrikeLaunch.
    func measurement(_ x: Double, _ y: Double, _ diameter: Double, _ sample: StrikeSample)
      -> StrikeSample? {
      let r = diameter * 0.5
      guard min(x, y) >= r, max(x, y) <= 191 - r else { return nil }
      let u = x0 + burst.direction * (x - 96)
      let v = y0 + y - 96
      let radial = hypot(u - 479.5, v - 269.5) / focal
      let d = diameter * pow(1 + radial * radial, 0.25)
      guard (12...26).contains(d), hypot(u - sample.x, v - sample.y) < 1.25,
        abs(d - sample.diameter) < 1.5 else { return nil }
      return StrikeSample(x: u, y: v, diameter: d, time: sample.time)
    }
    let a = evidence.address
    guard measurement(a.x, a.y, a.z, rest) != nil else { return nil }
    var updated = burst
    var last = 0
    for disk in evidence.airborne {
      guard (0.70...1).contains(disk.confidence), (0...3).contains(disk.jointError),
        (0...1).contains(disk.sigma.x), (0...1).contains(disk.sigma.y),
        (0...1.5).contains(disk.sigma.z), (0...0.040).contains(disk.seconds) else { continue }
      let time = original.impactSeconds + disk.seconds
      guard let index = burst.samples.indices.first(where: { abs(burst.samples[$0].time - time) < 0.0001 }),
        index > last, let frame = burst.frames.first(where: { abs($0.time - time) < 0.0001 }),
        frame.pixels.count == 960 * 540, (0...1.0 / 4000).contains(frame.exposure),
        let sample = measurement(disk.x, disk.y, disk.diameter, burst.samples[index])
      else { continue }
      updated.samples[index] = sample
      last = index
    }
    guard last > 0, let fit = updated.launch, fit.medianPixelError <= original.medianPixelError,
      abs(fit.speedMPS - original.speedMPS) <= 2,
      abs(fit.azimuthDeg - original.azimuthDeg) <= 3,
      abs(fit.elevationDeg - original.elevationDeg) <= 3,
      abs(fit.impactSeconds - original.impactSeconds) < 0.25 / 240
    else { return nil }
    return updated
  }

  static func refine(_ burst: StrikeCapture) -> StrikeCapture {
    // Training used the 45° and 58° positions at 240 Hz, with a 3° setup margin above 58°. Keep the geometric
    // tracker for other angles, frame rates and substantial frame loss.
    guard burst.samples.count >= 5, burst.width == 960, burst.height == 540,
      (45...61).contains(burst.tilt), burst.assumedReadoutSeconds > 0,
      abs(burst.direction) == 1, let network,
      network.side == side, network.inputs == side * side, network.outputs == 4
    else { return burst }

    var updated = burst
    var changed = false
    for (index, sample) in burst.samples.enumerated() {
      // The club may overlap the stationary ball just before impact. Use
      // an earlier locked image there and the original sensor PTS in flight.
      let target = index == 0 ? sample.time - 10.0 / 240 : sample.time
      guard let frame = burst.frames.min(by: { abs($0.time - target) < abs($1.time - target) }),
        abs(frame.time - target) <= (index == 0 ? 0.01 : 0.0001),
        frame.exposure >= 0, frame.exposure <= 1.0 / 4000,
        let patch = crop(sample, frame, burst),
        let output = network.predict(patch),
        let measurement = decode(output, sample: sample, direction: burst.direction)
      else { continue }
      updated.samples[index] = measurement
      changed = true
    }
    // The fit remains the final geometric consistency check. Never lose
    // an otherwise valid launch because of an optional correction.
    return changed && updated.launch != nil ? updated : burst
  }

  static func crop(
    _ sample: StrikeSample, _ frame: StrikeCapture.Frame, _ burst: StrikeCapture
  ) -> [Float]? {
    guard burst.width == 960, burst.height == 540,
      frame.pixels.count == burst.width * burst.height,
      (12...24).contains(sample.diameter),
      (0..<Double(burst.width)).contains(sample.x), (0..<Double(burst.height)).contains(sample.y)
    else { return nil }
    let left = Int(sample.x) - side / 2 + 1
    let top = Int(sample.y) - side / 2 + 1
    guard left >= 0, top >= 0, left + side <= burst.width, top + side <= burst.height
    else { return nil }
    return frame.pixels.withUnsafeBytes { buffer in
      let luma = buffer.bindMemory(to: UInt8.self)
      var patch = [Float]()
      patch.reserveCapacity(side * side)
      for row in top..<(top + side) {
        let start = row * burst.width + left
        for col in 0..<side {
          let x = burst.direction > 0 ? col : side - 1 - col
          patch.append(Float(luma[start + x]) / 128 - 1)
        }
      }
      return patch
    }
  }

  // Keep thresholds and decoding synchronized with rust/vision/src/strike/ball.rs.
  static func decode(_ output: [Float], sample: StrikeSample, direction: Double) -> StrikeSample? {
    guard output.count == 4, output[0] >= 2.2, output.allSatisfy(\.isFinite) else { return nil }
    let x = floor(sample.x) + 0.5 + direction * Double(output[1])
    let y = floor(sample.y) + 0.5 + Double(output[2])
    let diameter = 18 + 3 * Double(output[3])
    guard hypot(x - sample.x, y - sample.y) < 1.25, (13...24).contains(diameter),
      abs(diameter - sample.diameter) < 1.5
    else { return nil }
    return StrikeSample(
      x: sample.x + 0.8 * (x - sample.x), y: sample.y + 0.8 * (y - sample.y),
      diameter: sample.diameter + 0.8 * (diameter - sample.diameter), time: sample.time)
  }
}
