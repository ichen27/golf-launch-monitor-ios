import AVFoundation
import Foundation

enum CaptureReadiness {
  // Match the burst writer's existing minimum. The final write can still fail.
  static let minimumBytes: Int64 = 256 * 1024 * 1024

  static func check(cameraAllowed: Bool, free: Int64?) throws {
    guard cameraAllowed else { throw Issue("Allow camera access in Settings to record.") }
    if let free, free < minimumBytes {
      throw Issue("Low storage. Free at least 256 MB before starting a recording.")
    }
  }

  static func live() throws {
    #if targetEnvironment(simulator)
      let allowed = true  // Fixture playback has no camera.
    #else
      let allowed = AVCaptureDevice.authorizationStatus(for: .video) == .authorized
    #endif
    let space = try URL.documentsDirectory.resourceValues(forKeys: [.volumeAvailableCapacityKey])
    try check(cameraAllowed: allowed, free: space.volumeAvailableCapacity.map(Int64.init))
  }
}

struct Reference: Codable {
  var player = ""
  var club = ""
  var monitorID = ""
  var environment = "Indoor"
  var outcome = "Strike"
  var normalization = "Unknown"
  var spinSource = "Unknown"
  var ballType = ""
  var speed: String = ""
  var elevation: String = ""
  var direction: String = ""
  var rpm: String = ""
  var axis: String = ""
  var valid: Bool {
    let limits: [(String, ClosedRange<Double>)] = [
      (speed, 0...230), (elevation, -30...90), (direction, -90...90), (rpm, 0...20000),
      (axis, -180...180),
    ]
    return limits.allSatisfy { s, r in s.isEmpty || Double(s).map { r.contains($0) } == true }
  }
}

enum ExposureLimit: String, Codable, CaseIterable {
  case auto, twoMS, oneMS

  static let key = "capture.exposureLimit"
  static func saved(_ defaults: UserDefaults = .standard) -> Self {
    Self(rawValue: defaults.string(forKey: key) ?? "") ?? .auto
  }

  var milliseconds: Int? {
    switch self {
    case .auto: nil
    case .twoMS: 2
    case .oneMS: 1
    }
  }

  var label: String { milliseconds.map { "\($0) ms" } ?? "Auto" }
}

struct CaptureInfo: Codable {
  let fps: Int
  let width, height: Int
  let exposure, iso: Double
  let camera: String
  let demo: Bool
  var exposureLimit: ExposureLimit?
  var exposureOffset: Double?
  // Optional measurements from this mount only. Never used to set the shot calibration.
  var groundScan: [String: Double]?
  var stereo: StereoCalibration?
  var leadOptics: LeadOptics?
  // Present for shots whose zero direction came from the phone's orientation.
  var cameraRelative: Bool?
  // Lens actuator position when the clip metadata was sampled, not distance.
  var focusPosition: Double?
  var frameDuration: Double?
  var lightWarning: Bool { (exposureOffset ?? 0) < -0.7 }
  var exposureSummary: String {
    String(format: "%d fps · %.3f ms · ISO %.0f", fps, exposure * 1000, iso)
  }
  var timingKey: String { "sensor.readout.v1.\(camera).\(width)x\(height).\(fps)" }
  var slowShutter: Bool { !demo && exposure > 0.00135 }
  var readoutLimit: Double { 1 / Double(max(1, fps)) }
  func savedReadout(_ defaults: UserDefaults = .standard) -> Double {
    let t = defaults.double(forKey: timingKey)
    return !demo && abs(t) <= readoutLimit ? t : 0
  }
}

struct Shot: Identifiable, Codable {
  var id = UUID()
  var date = Date()
  let calibration: Calibration
  var capture: CaptureInfo
  var reference: Reference
  var sourceSignal: CaptureSource?
  var analysis: Analysis?
  var error: String?
  var roundID: UUID?
  var mapID: String?
  var sequence: Int?
  var hole: Int?
  var game: GameStroke?
  struct StagedGame: Codable {
    let receipt: UUID
    let stroke: GameStroke
  }
  var stagedGame: StagedGame?

  // A crash can leave either side of the atomic round write on disk.
  // Until the receipt exists, the previous game remains authoritative.
  mutating func resolveGame(in round: RoundRecord?) {
    guard let staged = stagedGame else { return }
    if let round, round.id == roundID, staged.stroke.id == id,
      round.gameReceipts?[id.uuidString] == staged.receipt {
      game = staged.stroke
    }
    stagedGame = nil
  }
  var rangeFlight: RegulationProjection?
  // Portrait captures own their original movie in FullSwings. Keep the immutable
  // launch used by the game in rangeFlight, even if the clip is reanalyzed.
  var portraitClipID: UUID?
  // Burst archives share the shot UUID. A retained analysis need not have raw frames.
  var impactCamera: GameCamera?
  // Equipment used by inference stays independent of editable session notes.
  var impactClub: String?
  // Frozen comparison and optional flight selection. Editing notes or reopening a shot
  // must not rerun a model or change the launch used by the game.
  var sharedImpact: SharedImpact?
  var rtx: RTXReading?
  var golferID: UUID?
  var status: String {
    if let error { return error }
    if portraitClipID != nil {
      if sourceSignal?.reviewOnly == true { return "Portrait · Review only" }
      return game == nil && launchForPlay == nil ? "Portrait · No read" : "Behind · Estimated"
    }
    return analysis?.status
      ?? (sourceSignal?.reviewOnly == true ? "Video saved · review only" : "Unprocessed")
  }
  var folder: URL { Store.root(for: golferID).appendingPathComponent(id.uuidString, isDirectory: true) }
  var movie: URL {
    let directory =
      portraitClipID == id
      ? FullSwingClip.root(for: golferID).appending(path: id.uuidString, directoryHint: .isDirectory) : folder
    return directory.appendingPathComponent("swing.mov")
  }
  func loadPortraitClip() -> FullSwingClip? {
    guard portraitClipID == id, hasMovie else { return nil }
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .millisecondsSince1970
    let sidecar = movie.deletingLastPathComponent().appending(path: "capture.json")
    guard let data = try? Data(contentsOf: sidecar),
      let clip = try? decoder.decode(FullSwingClip.self, from: data),
      clip.id == id, clip.golferID == golferID, clip.viewpoint == .trailArm, clip.mount == .portrait
    else { return nil }
    return clip
  }
  var metadata: URL { folder.appendingPathComponent("shot.json") }
  func save() throws {
    if let portraitClipID, portraitClipID != id {
      throw Issue("Portrait recording does not match this shot.")
    }
    guard reference.valid else {
      throw Issue("Check reference values. Use a decimal point and the displayed units.")
    }
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .iso8601
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    try encoder.encode(self).write(to: metadata, options: .atomic)
  }
}
enum Store {
  // Never move or assign pre-account recordings. Guest uses the original directories.
  static func library(for golferID: UUID?) -> URL {
    guard let golferID else { return .documentsDirectory }
    return URL.applicationSupportDirectory.appending(path: "Golfers/\(golferID.uuidString)", directoryHint: .isDirectory)
  }

  static func root(for golferID: UUID?) -> URL {
    library(for: golferID).appendingPathComponent("SwingScope", isDirectory: true)
  }

  static func list(for golferID: UUID? = nil) -> [Shot] {
    let root = root(for: golferID)
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    let folders =
      (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil))
      ?? []
    return folders.compactMap { folder -> Shot? in
      guard
        var s = try? decoder.decode(
          Shot.self, from: Data(contentsOf: folder.appendingPathComponent("shot.json"))),
        s.golferID == golferID, s.id.uuidString == folder.lastPathComponent
      else { return nil }
      if s.stagedGame != nil, let id = s.roundID {
        let file = RoundRecord.directory(for: golferID).appendingPathComponent(id.uuidString + ".json")
        let room = (try? Data(contentsOf: file)).flatMap { try? decoder.decode(RoundRecord.self, from: $0) }
        s.resolveGame(in: room)
      }
      return s
    }.sorted { $0.date > $1.date }
  }
}

/// Foam impact uses the club selected at capture to choose the effective head mass.
enum ClubBag {
  struct Group {
    let title: String
    let clubs: [String]
  }
  static let groups = [
    Group(title: "Wedges", clubs: ["PW", "GW", "SW", "LW"]),
    Group(
      title: "Wedge loft",
      clubs: stride(from: 44, through: 64, by: 2).map { loft in
        let type = loft <= 48 ? "PW" : loft <= 52 ? "GW" : loft <= 56 ? "SW" : "LW"
        return "\(type) \(loft)°"
      }),
    Group(title: "Irons", clubs: (2...9).map { "\($0) iron" }),
    Group(title: "Hybrids", clubs: (2...9).map { "\($0) hybrid" }),
    Group(title: "Woods", clubs: ["Driver", "3 wood", "4 wood", "5 wood", "6 wood", "7 wood", "8 wood", "9 wood"]),
  ]
  // Only labels with an actual regulation impact profile can score foam.
  // A head mass by itself cannot supply a contact model.
  static func foamPlayable(_ name: String) -> Bool {
    guard !name.isEmpty, valid(name) else { return false }
    let key = name.hasSuffix("°") ? String(name.prefix(2)) : name
    return ["Driver", "3 wood", "5 wood", "4 iron", "5 iron", "6 iron", "7 iron",
      "8 iron", "9 iron", "PW", "GW", "SW", "LW"].contains(key)
  }
  /// Remember a measured setup per view and club. Never infer the height of
  /// an iron from the last driver, even when both use the same hitting zone.
  enum TeeSetup: String {
    case trail, lead

    private func key(_ club: String) -> String { "Dimple.\(rawValue).teeMM.\(club)" }

    func saved(_ club: String, defaults: UserDefaults = .standard) -> Int? {
      guard !club.isEmpty, ClubBag.valid(club) else { return nil }
      let legacy = self == .trail && club == "Driver"
        ? defaults.object(forKey: "Dimple.trailDriverTeeMM") as? Int : nil
      guard let value = defaults.object(forKey: key(club)) as? Int ?? legacy,
        Calibration.teeRangeMM.contains(value) else { return nil }
      return value
    }

    func height(_ club: String, defaults: UserDefaults = .standard) -> Int {
      saved(club, defaults: defaults) ?? (club == "Driver" ? 35 : 0)
    }

    func remember(_ height: Int, for club: String, defaults: UserDefaults = .standard) {
      guard !club.isEmpty, ClubBag.valid(club), Calibration.teeRangeMM.contains(height) else {
        return
      }
      defaults.set(height, forKey: key(club))
    }
  }
  static func groups(with bag: [String]) -> [Group] {
    bag.isEmpty ? groups : [Group(title: "My bag", clubs: bag)] + groups
  }

  static let key = "SwingScope.liveClub"
  static func key(for golferID: UUID?) -> String {
    golferID.map { key + "." + $0.uuidString } ?? key
  }
  static func valid(_ name: String) -> Bool {
    name.isEmpty || groups.contains { $0.clubs.contains(name) }
  }
  static func current(
    for golferID: UUID? = nil,
    defaults: UserDefaults = .standard,
    preset: URL = URL.applicationSupportDirectory.appendingPathComponent("DefaultClub.txt")
  ) -> String {
    let name =
      defaults.string(forKey: key(for: golferID)) ?? (try? String(contentsOf: preset, encoding: .utf8))?
      .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    return valid(name) ? name : ""
  }
}
