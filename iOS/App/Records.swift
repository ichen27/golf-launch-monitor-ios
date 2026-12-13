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
