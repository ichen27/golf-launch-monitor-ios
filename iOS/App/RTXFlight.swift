import Foundation

extension RTXPack {
  static let impact: SharedImpact.Model? = {
    guard let dir = installed,
      let data = try? Data(contentsOf: dir.appendingPathComponent("SharedImpact.json"))
    else { return nil }
    return SharedImpact.Model.load(data)
  }()
}

extension RTXReading {
  static let shared = "rtx-shared-v1"
  static let position = "rtx-position-v1"

  /// The fitted camera launch remains the metric 3D observation. Independent
  /// image estimates are a sanity check, never an alternative for a failed fit.
  func agrees(_ l: RegulationProjection.LaunchState) -> Bool {
    guard let mph = estimates["ball_mph"], let pitch = estimates["elevation_deg"],
      let yaw = estimates["direction_deg"] else { return false }
    return abs(l.mph - mph) <= max(14, l.mph * 0.25) && abs(l.elevation - pitch) <= 10
      && abs(l.direction - yaw) <= 12
  }

  func matches(_ impact: SharedImpact, _ selection: SharedImpact.Selection) -> Bool {
    guard method == selection.method, club == impact.club, view == impact.view.rawValue,
      selection.calibrationID == nil, (0...102).contains(teeMM),
      Self.supported(balls: balls, heads: heads, view: view)
    else { return false }
    if method == Self.shared {
      return impact.modelID != nil && impact.candidate == selection.prediction
    }
    return method == Self.position && !SharedImpact.Model.clubs.contains(club)
      && ClubBag.valid(club) && selection.prediction.rpm == estimates["spin_rpm"]
      && selection.prediction.axis == estimates["axis_deg"]
  }
}

extension Shot {
  /// The original camera readings remain available for comparison. Commit
  /// projection, model identity and selected metrics together, before scoring.
  mutating func applyRTX(_ evidence: RTXReading?, model: SharedImpact.Model? = RTXPack.impact) {
    #if os(iOS)
      guard analysis?.live3D == nil else { return }
    #endif
    guard var evidence, let model, rtx == nil, evidence.method == nil,
      let view = SharedImpact.View(rawValue: evidence.view), view != .close,
      !capture.demo, !capture.slowShutter, calibration.foam == nil,
      calibration.opticalOnly != true, calibration.study?.enabled != true,
      game == nil, stagedGame == nil, error == nil, sourceSignal?.reviewOnly != true,
      let original = sharedImpact, original.club == evidence.club, original.view == view,
      original.spin?.source == .estimated, original.optical == nil,
      let raw = rangeFlight, raw.modelVersion == 0, !raw.usedOpticalSpin,
      launchForPlay?.valid == true
    else { return }
    rtx = evidence
    let launch = raw.launch
    let values = evidence.estimates
    guard evidence.agrees(launch), (0...1).contains(evidence.registration),
      values.values.allSatisfy(\.isFinite), let spin = values["spin_rpm"],
      let axis = values["axis_deg"], (0...16000).contains(spin), abs(axis) <= 90 else { return }
    var observations: [SharedImpact.Field: SharedImpact.Reading] = [
      .mph: .init(launch.mph, .tracked), .elevation: .init(launch.elevation, .tracked),
      .direction: .init(launch.direction, .tracked),
    ]
    let fields: [SharedImpact.Field: String] = [.speed: "club_mph", .attack: "attack_deg",
      .path: "path_deg", .face: "face_deg", .loft: "loft_deg",
      .lateralMM: "lateral_mm", .heightMM: "height_mm"]
    var delivery = [SharedImpact.Field: Double]()
    for (field, key) in fields {
      guard let value = values[key], SharedImpact.Model.supports(field, value) else { return }
      observations[field] = .init(value, .estimated)
      delivery[field] = value
    }
    guard var impact = SharedImpact.analyze(view: view, club: evidence.club, readings: observations,
      spin: original.spin, model: model) else { return }
    let prediction: SharedImpact.Prediction
    let method: String
    if SharedImpact.Model.clubs.contains(evidence.club) {
      // Never rescue a rejected physical fit with its upstream inputs.
      guard let candidate = impact.candidate else { return }
      prediction = candidate
      method = RTXReading.shared
    } else {
      guard ClubBag.valid(evidence.club) else { return }
      prediction = .init(delivery: delivery, rpm: spin, axis: axis)
      method = RTXReading.position
    }
    let coefficients: [Double]
    if view == .behind {
      guard let profile = try? PortraitAnalysis.flightCoefficients() else { return }
      coefficients = profile
    } else {
      coefficients = RegulationFlight.flightProfile
    }
    let state = RegulationProjection.LaunchState(mph: launch.mph, elevation: launch.elevation,
      direction: launch.direction, rpm: prediction.rpm, axis: prediction.axis)
    guard let flight = RegulationFlight.flight(state, optical: false, coefficients: coefficients)
    else { return }
    impact.selected = .init(method: method, calibrationID: nil, prediction: prediction)
    evidence.method = method
    var update = self
    update.rtx = evidence
    update.sharedImpact = impact
    update.rangeFlight = flight
    if update.launchForPlay?.valid == true { self = update }
  }
}
