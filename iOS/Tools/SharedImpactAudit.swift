import Foundation

enum Assets {
  static func file(_ name: String) -> URL { URL(fileURLWithPath: "/dev/null") }
}

/// Receives measurements only. The Rust caller keeps labels, scores and scene metadata.
@main enum SharedImpactAudit {
  struct Input: Decodable {
    let view: SharedImpact.View
    let club: String
    let readings: [SharedImpact.Field: SharedImpact.Reading]
    // Omit this key for direct Reading parity. Even an empty map requests
    // native confidence calculation, with no detector quality available.
    let quality: [SharedImpact.Field: Double]?

    var measurements: [SharedImpact.Field: SharedImpact.Reading] {
      guard let quality else { return readings }
      return SharedImpact.weighted(readings, view: view, quality: quality)
    }
  }

  static func main() throws {
    let data = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
    guard let model = SharedImpact.Model.load(data) else { throw Issue("Invalid shared model.") }
    let decoder = JSONDecoder()
    let encoder = JSONEncoder()
    while let line = readLine() {
      let input = try decoder.decode(Input.self, from: Data(line.utf8))
      let saved = SharedImpact.analyze(
        view: input.view, club: input.club, readings: input.measurements, spin: nil, model: model)
      let encoded = try encoder.encode(saved)
      guard try decoder.decode(SharedImpact?.self, from: encoded) == saved else {
        throw Issue("Shared comparison changed after saving.")
      }
      print(String(decoding: encoded, as: UTF8.self))
    }
  }
}
