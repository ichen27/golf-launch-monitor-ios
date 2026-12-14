import CoreML
import simd

/// Optional replay experiment. Never writes to Analysis, Shot or the scoring pipeline.
enum ClubLab {
  struct Reading {
    let speed, path, attack, speedError: Double
    let count: Int
    let projection: RegulationProjection?
    let refit: FoamRefit?
  }

  struct FoamRefit {
    let launch: Launch
    let optical: Bool
    let projection: RegulationProjection?
  }

  // A timing shift larger than one frame invalidates the club window.
  // Keep the original analysis intact if this experiment cannot be run.
  static func refit(
    _ points: [Detection], setup: Calibration, original: Launch,
    spin: SpinReading?, delivery: [Double], model: Fusion?
  ) -> FoamRefit? {
    guard let ball = setup.foam, delivery.count == 6, delivery.allSatisfy({ $0.isFinite }),
      delivery[0] > 0, delivery[3] > 0, delivery[3] <= 8
    else { return nil }
    let optical = spin?.source == .optical
    let fit: Launch?
    if optical {
      guard let rpm = spin?.rpm, let axis = spin?.axisDegrees,
        (600...10000).contains(rpm), abs(axis) <= 45
      else { return nil }
      fit = Estimator.fitFoam(points, setup, rpm: rpm, tilt: axis)
    } else {
      fit = Estimator.stableFoamFit(points, setup)
    }
    guard let candidate = fit,
      abs(candidate.impactSeconds - original.impactSeconds) <= 1.0 / 240
    else { return nil }
    // Reject implausible pairings even at the upper end of club speed
    // uncertainty. Do not force agreement by rescaling the observed speed.
    let ceiling = 2 * (delivery[0] + 2 * delivery[3])
    let combined =
      candidate.mph <= ceiling
      ? model?.project(ball, launch: candidate, spin: optical ? spin : nil, delivery: delivery)
      : nil
    return FoamRefit(launch: candidate, optical: optical, projection: combined)
  }

  static func resource(_ name: String) -> URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent(
      "Experimental/" + name)
  }
  static var available: Bool {
    FileManager.default.fileExists(atPath: resource("Delivery.bin").path)
  }
  private static let model = try? Assets.loadNetwork(at: resource("Delivery.bin"), units: .cpuOnly)
  private static let fusion = try? JSONDecoder().decode(
    Fusion.self, from: Data(contentsOf: resource("Fusion.json")))

  static func features(_ points: [Pixel], times: [Double], setup: Calibration) throws -> [Double] {
    let pose = try setup.solve()
    guard (5...ClubTrack.steps).contains(points.count), points.count == times.count,
      pose.sensitivity <= 2, (1.4...3.8).contains(pose.range), (0.28...1.25).contains(setup.height)
    else { throw Issue("Club track or camera placement outside the experimental range.") }
    let view = simd_normalize(pose.center)
    let h = simd_normalize(simd_cross(pose.up, view))
    let v = simd_cross(view, h)
    let direction = [
      simd_dot(view, pose.forward), simd_dot(view, pose.right), simd_dot(view, pose.up),
    ]
    guard abs(atan2(direction[1], direction[0])) <= 55 * Double.pi / 180 else {
      throw Issue("Camera angle outside the experimental range.")
    }
    var flat = [Double](repeating: 0, count: (ClubTrack.steps - points.count) * 9)
    var previous: SIMD2<Double>?
    var previousTime = -Double.infinity
    for (point, t) in zip(points, times) {
      let ray = setup.ray(point)
      let depth = simd_dot(ray, view)
      let time = t + setup.readout * ((point.y + 0.5) / 540 - 0.5)
      guard depth > 0.2, time < 0, time > previousTime, time > -0.06 else {
        throw Issue("Unreliable club timing.")
      }
      let xy = SIMD2(simd_dot(ray, h), simd_dot(ray, v)) * (simd_length(pose.center) / depth)
      let delta = (xy - (previous ?? xy)) * 10
      flat += [xy.x, xy.y, delta.x, delta.y, time * 20] + direction + [1]
      previous = xy
      previousTime = time
    }
    guard flat.allSatisfy({ $0.isFinite }) else { throw Issue("Invalid club track.") }
    return flat
  }

  static func estimate(
    _ samples: [ClubTrack.Sample], setup: Calibration, launch: Launch, spin: SpinReading?,
    track: [Detection]
  )
    async throws -> Reading
  {
    let points = samples.map(\.point)
    let times = samples.map { $0.time - launch.impactSeconds }
    let input = try features(points, times: times, setup: setup)
    guard let model else { throw Issue("Experimental club model unavailable.") }
    let data = try MLMultiArray(shape: [1, 12, 9], dataType: .float32)
    for (i, x) in input.enumerated() { data[i] = NSNumber(value: x) }
    let output = try await model.prediction(
      from: MLDictionaryFeatureProvider(dictionary: ["track": data]))
    guard let values = output.featureValue(for: "delivery")?.multiArrayValue, values.count == 6
    else { throw Issue("Invalid club prediction.") }
    let scale = [25.0, 9, 5, 25, 9, 5]
    let center = [70.0, 0, -3, 0, 0, 0]
    let delivery = (0..<6).map { values[$0].doubleValue * scale[$0] + center[$0] }
    guard delivery.allSatisfy({ $0.isFinite }), (18...117).contains(delivery[0]),
      abs(delivery[1]) <= 19,
      (-10...7).contains(delivery[2]), delivery[3...].allSatisfy({ $0 > 0 }),
      delivery[3] <= 15
    else { throw Issue("Club estimate too uncertain. Keep the original reading.") }
    var projection: RegulationProjection?
    if let ball = setup.foam, let fusion, delivery[3] <= 8 {
      projection = fusion.project(ball, launch: launch, spin: spin, delivery: delivery)
    }
    return Reading(
      speed: delivery[0], path: delivery[1], attack: delivery[2], speedError: delivery[3],
      count: points.count, projection: projection,
      refit: refit(
        track, setup: setup, original: launch, spin: spin, delivery: delivery, model: fusion))
  }
}

struct Fusion: Decodable {
  let version: Int
  let materials: [String]
  let mean, scale, outputScale, lower, upper: [Double]
  let layers: [SpinModels.Layer]

  func project(_ ball: PracticeBall, launch: Launch, spin: SpinReading?, delivery: [Double])
    -> RegulationProjection?
  {
    guard ball.isValid, materials == PracticeBall.Material.allCases.map(\.rawValue) else {
      return nil
    }
    var input = [launch.mph, launch.elevation, launch.direction, ball.grams, ball.diameterMM]
    input += materials.map { $0 == ball.material.rawValue ? 1 : 0 }
    let optical = spin?.source == .optical
    input += optical ? [1, spin?.rpm ?? 0, spin?.axisDegrees ?? 0] : [0, 0, 0]
    guard let shot = predict(input + delivery) else { return nil }
    return FoamModel.flight(shot, optical: optical)
  }

  func predict(_ input: [Double]) -> RegulationProjection.LaunchState? {
    guard version == 1, input.count == 18,
      [mean, scale, lower, upper].allSatisfy({ $0.count == 18 }),
      outputScale.count == 5, layers.count == 3,
      input.indices.allSatisfy({ scale[$0] > 0 && input[$0] >= lower[$0] && input[$0] <= upper[$0] }
      )
    else { return nil }
    var z = input.indices.map { (input[$0] - mean[$0]) / scale[$0] }
    for (i, layer) in layers.enumerated() {
      z = layer.run(z, activate: i < 2)
      if z.isEmpty { return nil }
    }
    guard z.count == 5 else { return nil }
    let angle = (input[1] - input[14]) * Double.pi / 180
    let speed = input[12] * cos(angle) * 1.755 / (1 + 0.04593 / 0.26)
    let base = [speed, input[1], input[2], 5000, 0]
    let y = z.indices.map { base[$0] + z[$0] * outputScale[$0] }
    guard (10...210).contains(y[0]), (0.1...65).contains(y[1]), abs(y[2]) <= 45,
      (100...16000).contains(y[3]), abs(y[4]) <= 65
    else { return nil }
    return .init(mph: y[0], elevation: y[1], direction: y[2], rpm: y[3], axis: y[4])
  }
}
