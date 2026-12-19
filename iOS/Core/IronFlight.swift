import Foundation

extension SharedImpact {
  /// Original launch and prior spin are matched again at save time. A weak
  /// measurement cannot create a flight that the camera declined to score.
  func selectIron(
    original: RegulationProjection.LaunchState, cues: [Field: Double] = [:],
    model: Model? = Model.bundled, calibration: IronCalibration? = IronCalibration.bundled
  ) -> Selection? {
    guard club == "7 iron", view != .close, selected == nil,
      let model, model.version == 2, modelID == model.modelID, let calibration,
      spin?.source == .estimated, original.rpm == spin?.rpm, original.axis == spin?.axisDegrees,
      readings[.mph]?.value == original.mph, readings[.elevation]?.value == original.elevation,
      readings[.direction]?.value == original.direction,
      (250...16000).contains(original.rpm), abs(original.axis) <= 90
    else { return nil }

    func independent(_ field: Field) -> Bool {
      guard let value = readings[field], value.source != .inferred, value.source != .projected,
        value.confidence != 0, Model.supports(field, value.value)
      else { return false }
      return true
    }
    let motion = view == .behind && readings[.speed]?.source == .inferred ? approachDelivery : nil
    let tracked = independent(.speed) && independent(.path)
    guard tracked || motion != nil else { return nil }
    if view == .lead {
      // The edge is not the face center. Keep the v2 projection flags and
      // never apply a Trail/Behind physical-face prior to this view.
      guard cues.isEmpty, let candidate else { return nil }
      return Selection(method: "shared-v2", calibrationID: nil, prediction: candidate)
    }
    guard motion != nil || independent(.attack), view == .trail || cues.isEmpty else { return nil }
    var inputs = readings
    for (field, value) in cues {
      guard [.speed, .lateralMM, .heightMM].contains(field),
        Model.supports(field, value) else { return nil }
      // The edge estimate already uses the original motion. Substitute it
      // once, rather than counting two correlated estimates as two tracks.
      let prior = readings[field]
      inputs[field] = Reading(value, field == .speed ? .estimated : .tracked,
        errorScale: prior?.errorScale, confidence: prior?.confidence)
    }
    // Do not allow a prior to pull an observed off-face strike back into play.
    func supported(_ values: [Field: Reading]) -> Bool {
      func offset(_ key: Field) -> Double? {
        guard let r = values[key], r.source != .inferred, r.source != .projected else { return nil }
        return r.value
      }
      let side = offset(.lateralMM), high = offset(.heightMM)
      if let side, abs(side) > 32 { return false }
      if let high, abs(high) > 17 { return false }
      if let side, let high { return hypot(side / 32, high / 17) <= 1.04 }
      return true
    }
    guard supported(readings), supported(inputs),
      let estimate = model.predict(view: view, club: club, readings: inputs, refine: {
        var head = $0
        if let motion {
          guard let adjusted = Self.combineApproach(head, motion: motion) else { return nil }
          head = adjusted
        }
        return calibration.refine(head, mph: original.mph, elevation: original.elevation,
          behind: view == .behind)
      }), let result = Self.correctContact(estimate)
    else { return nil }
    return Selection(method: "shared-v2-iron-v1", calibrationID: calibration.modelID,
      prediction: result)
  }

  /// The observed five-frame approach has weak depth. Match the robust
  /// two-observation fit from iron_reconstruction without rescaling angles.
  /// Motion is in SwingDelivery order. Preserve the shared path, attack and face.
  static func combineApproach(_ head: [Double], motion: [Double]) -> [Double]? {
    guard motion.count == 7, head.count == 7, motion.allSatisfy(\.isFinite),
      (15...135).contains(motion[0]), (4...67).contains(motion[1]),
      abs(motion[5]) <= 32, abs(motion[6]) <= 17,
      hypot(motion[5] / 32, motion[6] / 17) <= 1.04 else { return nil }
    var result = head
    let scales: [(Int, Int, Double, Double)] = [(0,0,3,12), (4,1,1.7,5), (5,5,10,13), (6,6,7,12)]
    for (i, j, base, trace) in scales {
      let a = head[i], b = motion[j]
      var lo = min(a, b), hi = max(a, b)
      for _ in 0..<36 {
        let mid = (lo + hi) / 2
        let slope = (mid - a) / (base * hypot(base, mid - a))
          + (mid - b) / (trace * hypot(trace, mid - b))
        if slope > 0 { hi = mid } else { lo = mid }
      }
      result[i] = (lo + hi) / 2
    }
    return result
  }

  /// Keep the trained correction in its original dry-contact coordinates.
  /// Replace only the dry offset response with the finite-contact response.
  /// At the center the change is zero. Never add two full spin estimates.
  static func correctContact(_ estimate: Prediction) -> Prediction? {
    let d = estimate.delivery
    guard let speed = d[.speed], let path = d[.path], let attack = d[.attack],
      let face = d[.face], let loft = d[.loft], let side = d[.lateralMM], let high = d[.heightMM]
    else { return nil }
    func vector(_ rpm: Double, _ axis: Double) -> SIMD2<Double> {
      let angle = axis * .pi / 180
      return SIMD2(cos(angle), sin(angle)) * rpm
    }
    func dry(_ x: Double, _ y: Double) -> SIMD2<Double>? {
      guard let hit = HorizontalDelivery.forward(club: "7 iron", speed: speed, path: path,
        attack: attack, face: face, loft: loft, lateralMM: x, heightMM: y) else { return nil }
      return vector(hit.rpm, hit.axis)
    }
    guard let offset = dry(side, high), let center = dry(0, 0),
      let delta = RegulationFlight.ironSpinDelta(speed: speed, path: path, attack: attack,
        face: face, loft: loft, lateralMM: side, heightMM: high)
    else { return nil }
    let final = vector(estimate.rpm, estimate.axis) + (delta - (offset - center))
    let rpm = hypot(final.x, final.y), axis = atan2(final.y, final.x) * 180 / .pi
    guard (250...16000).contains(rpm), abs(axis) <= 65 else { return nil }
    return Prediction(delivery: d, rpm: rpm, axis: axis)
  }
}
