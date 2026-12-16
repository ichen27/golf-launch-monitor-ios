import Foundation

/// Fitted to outputs of the image models on a disjoint training block.
/// With no matching export the original geometric and ridge results stand.
enum StrikeDeliveryML {
  private static let approachNet = StrikeNetwork.load("approach")
  private static let spinNet = StrikeNetwork.load("spin")
  private static let launchNet = StrikeNetwork.load("launch")

  private static func supports(_ burst: StrikeCapture) -> Bool {
    (55...61).contains(burst.tilt) && abs(burst.roll) <= 1.5
      && burst.direction == 1 && burst.assumedReadoutSeconds > 0
      && burst.frames.allSatisfy { (0...1.0 / 3500).contains($0.exposure) }
  }

  static func speed(_ launch: StrikeLaunch, ratio: Double, burst: StrikeCapture) -> Double {
    let base = launch.speedMPS * ratio
    guard supports(burst), StrikeFit.current != nil, let model = launchNet, model.side == 0,
      model.outputs == 1,
      (15...82).contains(base), (3...45).contains(launch.elevationDeg),
      abs(launch.azimuthDeg) <= 16,
      let cues = StrikeAttempt.scaleFeatures(burst, launch)
    else { return base }
    var x = [base / 50, launch.elevationDeg / 25, launch.azimuthDeg / 10]
    x.append(contentsOf: cues[1...4])
    x.append(Double(min(16, burst.samples.count - 1)) / 8)
    guard let correction = model.predict(x.map(Float.init))?.first,
      abs(correction) <= 1.5
    else { return base }
    return base + Double(correction)
  }

  // Missing face and contact each have a separate availability bit. The launch
  // direction serves only as a neutral input to the missing-face branch.
  static func inputs(_ launch: Launch, _ head: StrikeClub) -> [Float] {
    let v = launch.mph * 0.44704
    let e = launch.elevation
    let a = launch.direction
    let s = head.speedMPS
    let path = head.pathDeg
    let face = head.faceDeg ?? a
    let contact = head.lateralMM ?? 0
    let values: [Double] = [
      v / 50, e / 25, a / 10, s / 40, path / 10, face / 10,
      (face - path) / 5, (a - path) / 5, (a - face) / 3,
      contact / 25, abs(contact) / 25, v / max(s, 5),
      head.faceDeg == nil ? 0 : 1, head.lateralMM == nil ? 0 : 1,
      Double(head.points.count) / 5, e * s / 1000, (a - path) * s / 200,
      head.woodProbability ?? 0.5, head.imageConfidence ?? 0,
    ]
    return values.map(Float.init)
  }

  static func decode(_ prediction: [Float], encoding: String?) -> (Double, Double)? {
    guard prediction.count == 2 else { return nil }
    let first = Double(prediction[0]) * 4000
    let second = Double(prediction[1])
    let rpm: Double
    let axis: Double
    switch encoding {
    case "vector":
      rpm = hypot(first, second * 600)
      axis = atan2(second * 600, first) * 180 / .pi
    case "direct":
      rpm = first
      axis = second * 15
    default: return nil
    }
    guard (500...13000).contains(rpm), abs(axis) <= 50 else { return nil }
    return (rpm, axis)
  }

  // Components are predicted per metre/second of measured ball speed. Extra
  // training targets supervise the representation only and are never reported.
  static func components(_ values: [Float], speedMPS: Double, policy: String?) -> (Double, Double)?
  {
    guard values.count == 2 || values.count == 6, speedMPS > 0 else { return nil }
    let low: Double
    let cap: Double
    switch policy {
    case "standard": (low, cap) = (500, 50)
    case "extended": (low, cap) = (250, 75)
    default: return nil
    }
    let back = Double(values[0]) * 80 * speedMPS
    let side = Double(values[1]) * 12 * speedMPS
    let rpm = hypot(back, side)
    let axis = atan2(side, back) * 180 / .pi
    guard (low...13000).contains(rpm), abs(axis) <= cap else { return nil }
    return (rpm, axis)
  }

  static func approachInputs(_ launch: Launch, _ head: StrikeClub?, rest: StrikeSample) -> [Float] {
    if let head {
      return inputs(launch, head) + [1] + StrikeApproach.features(head, rest: rest)
    }
    let ball = [launch.mph * 0.44704 / 50, launch.elevation / 25, launch.direction / 10]
    return ball.map(Float.init) + [Float](repeating: 0, count: 25)
  }

  // Keep existing abstentions. A plausible vector alone is insufficient
  // evidence for a flight on the margins of the supported launch domain.
  static func refineSpin(
    _ prior: SpinReading, launch: Launch, head: StrikeClub?, burst: StrikeCapture,
    model: StrikeNetwork? = approachNet
  ) -> SpinReading {
    guard prior.source == .estimated, prior.rpm != nil, prior.axisDegrees != nil,
      supports(burst), StrikeFit.current != nil,
      (25...185).contains(launch.mph), (3...45).contains(launch.elevation),
      abs(launch.direction) <= 16
    else { return prior }
    if let model, model.side == 0, [20, 28].contains(model.inputs),
      burst.width == 960, burst.height == 540, let rest = burst.samples.first,
      burst.frames.allSatisfy({ $0.exposure > 0 }),
      let output = model.predict(
        Array(approachInputs(launch, head, rest: rest).prefix(model.inputs))),
      let (rpm, axis) = components(output, speedMPS: launch.mph * 0.44704, policy: model.encoding)
    {
      let evidence =
        head == nil ? "launch only" : (model.inputs == 28 ? "club approach" : "delivery")
      return SpinReading(
        source: .estimated, rpm: rpm, axisDegrees: axis, reason: "Neural estimate · \(evidence)")
    }
    return prior
  }

  static func spin(_ launch: Launch, head: StrikeClub?, burst: StrikeCapture) -> SpinReading? {
    guard supports(burst), StrikeFit.current != nil,
      (25...185).contains(launch.mph), (3...45).contains(launch.elevation),
      abs(launch.direction) <= 16
    else { return nil }
    guard let head, head.woodProbability != nil, let model = spinNet, model.side == 0,
      let output = model.predict(inputs(launch, head)),
      let (rpm, axis) = decode(output, encoding: model.encoding)
    else { return nil }
    let source =
      head.lateralMM != nil
      ? "path, face and offset"
      : (head.faceDeg != nil ? "path and face" : "speed and path")
    return SpinReading(
      source: .estimated, rpm: rpm, axisDegrees: axis,
      reason: "Neural estimate · \(source)")
  }
}
