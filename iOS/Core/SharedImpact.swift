import Foundation

/// Original evidence and model comparison. A flight selection is frozen separately
/// only after the replacement projection succeeds during capture.
/// Degrees are signed target-right/up, speeds mph and offsets mm toward toe/high.
struct SharedImpact: Codable, Equatable {
  enum View: String, Codable, CaseIterable { case behind, trail, lead, close }
  enum Field: String, Codable, CaseIterable, CodingKeyRepresentable {
    case mph, elevation, direction, speed, path, attack, face, loft, lateralMM, heightMM
  }
  enum Source: String, Codable, CaseIterable { case tracked, estimated, projected, inferred }

  struct Reading: Codable, Equatable {
    let value: Double
    let source: Source
    /// Optional expected absolute error from a detector, not a calibrated interval.
    let errorScale: Double?
    /// Support for this camera input. Unknown differs from an explicit zero.
    let confidence: Double?

    init(_ value: Double, _ source: Source, errorScale: Double? = nil, confidence: Double? = nil) {
      self.value = value
      self.source = source
      self.errorScale = errorScale.flatMap { $0.isFinite && $0 > 0 ? $0 : nil }
      self.confidence = confidence.flatMap {
        source != .inferred && (0...1).contains($0) ? $0 : nil
      }
    }

    init(from decoder: Decoder) throws {
      let fields = try decoder.container(keyedBy: CodingKeys.self)
      self.init(
        try fields.decode(Double.self, forKey: .value),
        try fields.decode(Source.self, forKey: .source),
        errorScale: try fields.decodeIfPresent(Double.self, forKey: .errorScale),
        confidence: try fields.decodeIfPresent(Double.self, forKey: .confidence))
    }
  }

  struct Prediction: Codable, Equatable {
    let delivery: [Field: Double]
    let rpm, axis: Double
  }

  let view: View
  let club: String
  let readings: [Field: Reading]
  let spin: SpinReading?
  let optical: SpinReading?
  let modelID: String?
  let candidate: Prediction?
  let reason: String

  struct Selection: Codable, Equatable {
    let method: String
    let calibrationID: String?
    let prediction: Prediction
  }
  // Older comparison-only shots never acquire a selection on replay.
  var selected: Selection?
  // Optional five-frame, pre-impact estimate in SwingDelivery output order.
  // Keep it separate from the portrait launch-only network and its masks.
  var approachDelivery: [Double]?
  var motionReview: Selection?

  static func analyze(
    view: View, club: String, readings: [Field: Reading], spin: SpinReading?,
    optical: SpinReading? = nil, opticalOnly: Bool = false,
    model: Model? = Model.bundled
  ) -> Self? {
    let snapshot = readings.filter { $0.value.value.isFinite }
    guard Field.allCases.prefix(3).allSatisfy({ snapshot[$0] != nil }) else { return nil }
    func usable(_ reading: SpinReading?) -> SpinReading? {
      guard let reading, reading.source != .unavailable, let rpm = reading.rpm, rpm.isFinite,
        rpm >= 0, reading.axisDegrees?.isFinite == true
      else { return nil }
      return reading
    }
    func record(_ candidate: Prediction?, _ reason: String) -> Self {
      Self(
        view: view, club: club, readings: snapshot, spin: usable(spin),
        optical: usable(optical ?? (spin?.source == .optical ? spin : nil)),
        modelID: model?.modelID, candidate: candidate, reason: reason)
    }
    guard !opticalOnly else { return record(nil, "Optical only. Calculated spin is disabled.") }
    guard let model else { return record(nil, "Shared impact model unavailable in this build.") }
    guard Model.clubs.contains(club), view != .close || Model.clubs.prefix(2).contains(club)
    else { return record(nil, "This club and camera combination is outside the training set.") }
    let hasClub = Field.allCases.dropFirst(3).contains { key in
      guard let item = snapshot[key] else { return false }
      return item.source != .inferred && Model.supports(key, item.value)
    }
    if !hasClub && view == .close { return record(nil, "Closer Trail requires club motion.") }
    guard let candidate = model.predict(view: view, club: club, readings: snapshot) else {
      return record(nil, "Insufficient support for a consistent impact estimate.")
    }
    return record(candidate, hasClub ? "" : "Estimated from ball launch and selected club alone.")
  }

  /// Same two small networks and dry contact function used for training.
  /// The input contract excludes spin, replay corrections, optical constraints
  /// and any club field reconstructed from launch alone.
  struct Model: Decodable {
    let version: Int
    let modelID: String
    let delivery, correction: [SpinModels.Layer]

    static let bundled: Self? = {
      let url = Assets.file("../Experimental/SharedImpact.json")
      guard let data = try? Data(contentsOf: url) else { return nil }
      return load(data)
    }()

    static func load(_ data: Data) -> Self? {
      guard data.count <= 1_000_000 else { return nil }
      return try? JSONDecoder().decode(Self.self, from: data)
    }

    private enum CodingKeys: String, CodingKey { case version, modelID, delivery, correction }

    init(from decoder: Decoder) throws {
      let fields = try decoder.container(keyedBy: CodingKeys.self)
      version = try fields.decode(Int.self, forKey: .version)
      modelID = try fields.decode(String.self, forKey: .modelID)
      delivery = try fields.decode([SpinModels.Layer].self, forKey: .delivery)
      correction = try fields.decode([SpinModels.Layer].self, forKey: .correction)
      func valid(_ layers: [SpinModels.Layer], _ widths: [Int]) -> Bool {
        func vector(_ x: [Double], _ count: Int) -> Bool {
          x.count == count && x.allSatisfy { $0.isFinite && abs($0) <= 100 }
        }
        return layers.count + 1 == widths.count
          && layers.enumerated().allSatisfy { i, layer in
            vector(layer.bias, widths[i + 1]) && layer.weights.count == widths[i + 1]
              && layer.weights.allSatisfy { vector($0, widths[i]) }
          }
      }
      // The archived fixture parser recomputes the fingerprint of both networks.
      let inputs = version == 2 ? 67 : 57
      guard version == 1 || version == 2,
        modelID.utf8.count == 64, modelID.allSatisfy({ $0.isHexDigit }),
        valid(delivery, [inputs, 64, 48, 7]), valid(correction, [inputs + 12, 64, 48, 2])
      else {
        throw DecodingError.dataCorrupted(
          .init(codingPath: decoder.codingPath, debugDescription: "Invalid shared impact model"))
      }
    }

    // Both versions share the first 57 inputs. The Rust check-shared command verifies parity.
    static let clubs = [
      "7 iron", "Driver", "3 wood", "5 wood", "4 iron", "5 iron", "6 iron", "8 iron",
      "9 iron", "PW", "GW", "SW", "LW",
    ]
    private static let limits: [ClosedRange<Double>] = [
      25...200, 1...52, -30...30, 25...145, -20...20, -15...12, -30...30, 3...70, -55...55,
      -20...20,
    ]
    static func supports(_ key: Field, _ value: Double) -> Bool {
      guard let i = Field.allCases.firstIndex(of: key) else { return false }
      return limits[i].contains(value)
    }
    private static func run(_ layers: [SpinModels.Layer], _ inputs: [Double]) -> [Double] {
      var x = inputs
      for (index, layer) in layers.enumerated() {
        x = layer.run(x, activate: false)
        if index < layers.count - 1 { x = x.map { max(0, $0) } }
      }
      return x
    }

    func predict(
      view: View, club: String, readings: [Field: Reading],
      refine: (([Double]) -> [Double]?)? = nil
    ) -> Prediction? {
      let center: [Double] = [110, 20, 0, 82, 0, 0, 0, 25, 0, 0]
      let scale: [Double] = [40, 12, 8, 25, 6, 5, 8, 12, 14, 8]
      let errorUnits: [Double] = [3, 2, 2, 5, 3, 3, 3, 4, 8, 5]
      let delta: [Double] = [8, 4, 3, 3, 5, 10, 6]
      var x = [Double](repeating: 0, count: 40)
      var observed = [Double?](repeating: nil, count: 10)
      var confidence = [Double](repeating: -1, count: 10)
      for (i, field) in Field.allCases.enumerated() {
        x[20 + i] = -1
        guard let reading = readings[field], reading.source != .inferred,
          Self.supports(field, reading.value)
        else { continue }
        observed[i] = reading.value
        x[i] = (reading.value - center[i]) / scale[i]
        x[10 + i] = 1
        if let error = reading.errorScale { x[20 + i] = min(3, error / errorUnits[i]) }
        if reading.source == .projected { x[30 + i] = 1 }
        if version == 2, let support = reading.confidence { confidence[i] = support }
      }
      guard let mph = observed[0], let up = observed[1], let right = observed[2] else { return nil }
      x += View.allCases.map { $0 == view ? 1.0 : 0.0 }
      x += Self.clubs.map { $0 == club ? 1.0 : 0.0 }
      if version == 2 { x += confidence }

      // An absent value has an explicit mask. These are residual origins only.
      var head = [mph / 1.4, right, 0, right, 1.22 * up, 0, 0]
      let adjustment = Self.run(delivery, x)
      guard adjustment.count == 7 else { return nil }
      for i in head.indices {
        // A known, fully supported observation stays fixed. Missing inputs
        // and v1 retain the full residual, even when a prior exists.
        let gain = 1 - max(0, confidence[i + 3])
        head[i] = (observed[i + 3] ?? head[i]) + adjustment[i] * delta[i] * gain
      }
      // The spin correction and the collision must see the very same delivery.
      if let refine {
        guard let result = refine(head), result.count == 7, result.allSatisfy(\.isFinite)
        else { return nil }
        head = result
      }
      for i in head.indices { x.append((head[i] - center[i + 3]) / scale[i + 3]) }
      guard
        let hit = HorizontalDelivery.forward(
          club: club, speed: head[0], path: head[1], attack: head[2], face: head[3],
          loft: head[4], lateralMM: head[5], heightMM: head[6]),
        abs(hit.mph - mph) <= 18, abs(hit.elevation - up) <= 8, abs(hit.direction - right) <= 8
      else { return nil }
      let angle = hit.axis * Double.pi / 180
      let back = hit.rpm * cos(angle)
      let side = hit.rpm * sin(angle)
      x += [(hit.mph - mph) / 6, (hit.elevation - up) / 3, (hit.direction - right) / 3]
      x += [back / 5000, side / 1500]
      let change = Self.run(correction, x)
      guard change.count == 2 else { return nil }
      let b = back + 1000 * change[0]
      let s = side + 1000 * change[1]
      let rpm = hypot(b, s)
      let axis = atan2(s, b) * 180 / .pi
      guard (250...16000).contains(rpm), abs(axis) <= 65 else { return nil }
      let values = Dictionary(uniqueKeysWithValues: zip(Field.allCases.dropFirst(3), head))
      return Prediction(delivery: values, rpm: rpm, axis: axis)
    }
  }
}

extension SharedImpact {
  /// Provisional measurement weights in Field order. They express how much
  /// to preserve a reading, not probabilities of being correct. See
  /// rust/ios-tools/src/shared/study.rs for replay and rust/vision/src/shared.rs for fitting.
  private static let nominal: [View: [Double]] = [
    .behind: [0.88, 0.82, 0.88, 0.84, 0.68, 0.52, 0.50, 0.58, 0.44, 0.42],
    .trail: [0.90, 0.87, 0.82, 0.76, 0.71, 0.65, 0, 0, 0.50, 0.43],
    .lead: [0.88, 0.85, 0.82, 0.69, 0.78, 0, 0.74, 0, 0.50, 0],
    .close: [0.93, 0.91, 0.89, 0.78, 0.79, 0, 0.91, 0.94, 0.81, 0.79],
  ]
  private static let halfWeight: [Double] = [3, 1.5, 1.5, 4, 3, 3, 2, 2, 5, 5]

  static func weighted(
    _ readings: [Field: Reading], view: View, quality: [Field: Double]
  ) -> [Field: Reading] {
    var result = readings
    for (field, reading) in readings {
      let confidence = SharedImpact.confidence(view: view, field: field, source: reading.source,
        errorScale: reading.errorScale, quality: quality[field])
      result[field] = Reading(reading.value, reading.source, errorScale: reading.errorScale,
        confidence: confidence)
    }
    return result
  }

  static func confidence(
    view: View, field: Field, source: Source, errorScale: Double? = nil, quality: Double? = nil
  ) -> Double? {
    guard source != .inferred, let i = Field.allCases.firstIndex(of: field),
      var weight = nominal[view]?[i], weight > 0
    else { return nil }
    // Predicted absolute errors are measured in the field's own units.
    if let errorScale, errorScale.isFinite, errorScale > 0 {
      let relative = errorScale / halfWeight[i]
      weight = 1 / (1 + relative * relative)
    }
    if let quality, (0...1).contains(quality) { weight *= quality }
    return source == .projected ? weight * 0.65 : weight
  }
}
