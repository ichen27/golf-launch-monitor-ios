import CoreML
import simd

/// Pre-impact measurements shared by Trail, club review and foam scoring.
enum ClubLab {
  static func projectFoam(
    _ analysis: Analysis, url: URL, setup: Calibration, club: String, fps: Int
  ) async -> Analysis {
    guard setup.foam != nil, let launch = analysis.launch else { return analysis }
    var result = analysis
    result.regulationProjection = nil
    result.projectionClub = nil
    result.clubDelivery = nil
    guard ClubImpact.headMass(club) != nil else {
      result.status = "Unscored · select a club before hitting"
      return result
    }
    guard fps == 240, available else {
      result.status = "Unscored · 240 fps club tracking required"
      return result
    }
    do {
      let (_, reading) = try await measure(url, setup: setup, launch: launch, club: club)
      return project(result, club: club, delivery: reading.delivery)
    } catch {
      result.status = "Unscored · club track unavailable"
      return result
    }
  }

  static func project(_ analysis: Analysis, club: String, delivery: ClubImpact.Delivery) -> Analysis {
    var result = analysis
    result.clubDelivery = delivery
    result.regulationProjection = nil
    result.projectionClub = nil
    guard let launch = analysis.launch,
      let shot = ClubImpact.launch(
        club: club, delivery: delivery, elevation: launch.elevation, direction: launch.direction),
      let projection = RegulationFlight.flight(shot, optical: false, version: ClubImpact.version)
    else {
      result.status = "Unscored · uncertain club impact"
      return result
    }
    result.regulationProjection = projection
    result.projectionClub = club
    result.status = "Experimental club simulation"
    return result
  }

  struct Reading {
    let speed, path, attack, speedError, pathError, attackError: Double
    let count: Int
    let refit: FoamRefit?

    // The angle errors are the remaining two outputs of the delivery model.
    // Keep the original review/foam limits independent of the spin decision.
    var hasSupportedAngles: Bool {
      pathError > 0 && pathError <= 5
        && attackError > 0 && attackError <= 3
    }

    var delivery: ClubImpact.Delivery {
      .init(speed: speed, path: path, attack: attack, speedError: speedError, count: count)
    }
  }

  // A driver or a foreshortened upright approach can leave few visible samples.
  // Retry only a failed read, with the same impact time and strictly earlier
  // samples. features() also checks the exposure time of each sensor row.
  static func measure(
    _ url: URL, setup: Calibration, launch: Launch, club: String,
    spin: SpinReading? = nil, track: [Detection] = []
  ) async throws -> (ClubTrack.Window, Reading) {
    func read(includeLastFrame: Bool) async throws -> (ClubTrack.Window, Reading) {
      let window = try await ClubTrack.decode(
        url, ball: setup.ball, impact: launch.impactSeconds,
        includeLastFrame: includeLastFrame, portrait: setup.portraitFoam == true)
      let reading = try await estimate(
        window.delivery, setup: setup, launch: launch, spin: spin, track: track)
      return (window, reading)
    }
    do {
      return try await read(includeLastFrame: false)
    } catch {
      try Task.checkCancellation()
      guard club == "Driver" || setup.portraitFoam == true, available else { throw error }
      let (window, reading) = try await read(includeLastFrame: true)
      guard let last = window.delivery.last, last.time > launch.impactSeconds - 0.5 / 240,
        reading.count >= 6, reading.speedError <= 8
      else { throw error }
      return (window, reading)
    }
  }

  struct FoamRefit {
    let launch: Launch
    let optical: Bool
  }

  // A timing shift larger than one frame invalidates the club window.
  // Keep the original analysis intact if this experiment cannot be run.
  static func refit(
    _ points: [Detection], setup: Calibration, original: Launch,
    spin: SpinReading?, delivery: [Double]
  ) -> FoamRefit? {
    guard setup.foam != nil, delivery.count == 6, delivery.allSatisfy({ $0.isFinite }),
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
    return FoamRefit(launch: candidate, optical: optical)
  }

  static func resource(_ name: String) -> URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appendingPathComponent(
      "Experimental/" + name)
  }
  static var available: Bool {
    FileManager.default.fileExists(atPath: resource("Delivery.bin").path)
  }
  private static let model = try? Assets.loadNetwork(at: resource("Delivery.bin"), units: .cpuOnly)

  static func features(_ points: [Pixel], times: [Double], setup: Calibration) throws -> [Double] {
    let pose = try setup.solve()
    guard (5...ClubTrack.steps).contains(points.count), points.count == times.count,
      pose.sensitivity <= 2, (1.4...3.8).contains(pose.range), (0.28...1.25).contains(setup.height)
    else { throw Issue("Club track or camera placement outside the supported range.") }
    let view = simd_normalize(pose.center)
    let h = simd_normalize(simd_cross(pose.up, view))
    let v = simd_cross(view, h)
    let direction = [
      simd_dot(view, pose.forward), simd_dot(view, pose.right), simd_dot(view, pose.up),
    ]
    guard abs(atan2(direction[1], direction[0])) <= 55 * Double.pi / 180 else {
      throw Issue("Camera angle outside the supported range.")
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
    guard let model else { throw Issue("Club model unavailable.") }
    let data = try MLMultiArray(shape: [1, 12, 9], dataType: .float32)
    for (i, x) in input.enumerated() { data[i] = NSNumber(value: x) }
    let output = try await model.prediction(
      from: MLDictionaryFeatureProvider(dictionary: ["track": data]))
    guard let values = output.featureValue(for: "delivery")?.multiArrayValue, values.count == 6
    else { throw Issue("Invalid club prediction.") }
    let scale = [25.0, 9, 5, 25, 9, 5]
    let center = [70.0, 0, -3, 0, 0, 0]
    let delivery = (0..<6).map { values[$0].doubleValue * scale[$0] + center[$0] }
    guard delivery.allSatisfy({ $0.isFinite }), (3...117).contains(delivery[0]),
      abs(delivery[1]) <= 19,
      (-10...7).contains(delivery[2]), delivery[3...].allSatisfy({ $0 > 0 }),
      delivery[3] <= 15
    else { throw Issue("Club estimate too uncertain. Keep the original reading.") }
    return Reading(
      speed: delivery[0], path: delivery[1], attack: delivery[2], speedError: delivery[3],
      pathError: delivery[4], attackError: delivery[5], count: points.count,
      refit: track.isEmpty ? nil : refit(
        track, setup: setup, original: launch, spin: spin, delivery: delivery))
  }
}
