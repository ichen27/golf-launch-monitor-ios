import Foundation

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

struct CaptureInfo: Codable {
  let fps: Int
  let width, height: Int
  let exposure, iso: Double
  let camera: String
  let demo: Bool
}

struct Shot: Identifiable, Codable {
  var id = UUID()
  var date = Date()
  let calibration: Calibration
  let capture: CaptureInfo
  var reference: Reference
  var analysis: Analysis?
  var error: String?
  var roundID: UUID?
  var mapID: String?
  var sequence: Int?
  var hole: Int?
  var game: GameStroke?
  var rangeFlight: RegulationProjection?
  var status: String { error ?? analysis?.status ?? "Unprocessed" }
  var folder: URL { Store.root.appendingPathComponent(id.uuidString, isDirectory: true) }
  var movie: URL { folder.appendingPathComponent("swing.mov") }
  var metadata: URL { folder.appendingPathComponent("shot.json") }
  func save() throws {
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
  static let root = URL.documentsDirectory.appendingPathComponent("SwingScope", isDirectory: true)
  static func list() -> [Shot] {
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    let folders =
      (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil))
      ?? []
    return folders.compactMap { folder -> Shot? in
      guard
        let s = try? decoder.decode(
          Shot.self, from: Data(contentsOf: folder.appendingPathComponent("shot.json"))),
        s.id.uuidString == folder.lastPathComponent
      else { return nil }
      return s
    }.sorted { $0.date > $1.date }
  }
}

/// Labels describe the club in hand. The camera still measures launch.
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
    Group(title: "Hybrids", clubs: (2...7).map { "\($0) hybrid" }),
    Group(title: "Woods", clubs: ["Driver", "3 wood", "4 wood", "5 wood", "7 wood", "9 wood"]),
  ]
  static let key = "SwingScope.liveClub"
  static func valid(_ name: String) -> Bool {
    name.isEmpty || groups.contains { $0.clubs.contains(name) }
  }
  static func current(
    defaults: UserDefaults = .standard,
    preset: URL = URL.applicationSupportDirectory.appendingPathComponent("DefaultClub.txt")
  ) -> String {
    let name =
      defaults.string(forKey: key) ?? (try? String(contentsOf: preset, encoding: .utf8))?
      .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    return valid(name) ? name : ""
  }
}
