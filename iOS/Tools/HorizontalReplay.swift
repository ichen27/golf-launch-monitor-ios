import Foundation

// The replay consumes only archived estimates. Never load optional model files.
enum Assets {
  static func file(_ name: String) -> URL { URL(fileURLWithPath: "/dev/null") }
}

@main enum HorizontalReplay {
  struct Input: Decodable {
    let launch: Launch
    let club: String
    let speed, path: Double
    let attack, face, loft, lateralMM, heightMM: Double?
    let count: Int?
    let speedError: Double?
    let baseline: SpinReading?

    func evaluate() -> [String: SpinReading] {
      if let count {
        guard let speedError, let attack, StudySpin.reliable(.init(
          speed: speed, path: path, attack: attack, speedError: speedError, count: count))
        else { return [:] }
      }
      guard let fit = HorizontalDelivery.fit(
        launch: launch, club: club, speed: speed, path: path, attack: attack, face: face,
        loft: loft, lateralMM: lateralMM, heightMM: heightMM, source: "Synthetic replay")
      else { return [:] }
      var result = [String: SpinReading]()
      result["raw"] = fit.spin(launch: launch, club: club)
      result["adjusted"] = fit.adjustedSpin(launch: launch, club: club, baseline: baseline)
      return result
    }
  }

  static func main() throws {
    let decoder = JSONDecoder(), encoder = JSONEncoder()
    while let line = readLine() {
      let input = try decoder.decode(Input.self, from: Data(line.utf8))
      print(String(decoding: try encoder.encode(input.evaluate()), as: UTF8.self))
    }
  }
}
