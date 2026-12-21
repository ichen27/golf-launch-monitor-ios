import Foundation

/// Native extraction from an unlabeled camera manifest or a stream of
/// tightly packed 16-frame, 192 x 192 RGB passes. Preserve missing rows.
@main enum BehindVideoFeatures {
  struct Clip: Decodable {
    let id, movie: String
    let anchor: Pixel
    let marker: Double
  }

  struct Row: Encodable {
    let id: String
    let features: [Double]?
    let verdict: BehindVideoModel.Verdict?
    var position: String?
  }

  static func emit<T: Encodable>(_ row: T) throws {
    var data = try JSONEncoder().encode(row)
    data.append(10)
    try FileHandle.standardOutput.write(contentsOf: data)
  }

  static func main() async throws {
    let args = CommandLine.arguments
    if args.count == 1 {
      let size = 192 * 192 * 3
      while true {
        var data = Data()
        while data.count < 16 * size {
          guard let part = try FileHandle.standardInput.read(upToCount: 16 * size - data.count),
            !part.isEmpty
          else {
            guard data.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
            return
          }
          data.append(part)
        }
        let frames = (0..<16).map { Array(data[($0 * size)..<(($0 + 1) * size)]) }
        try emit(BehindVideoModel.cropFeatures(frames))
      }
    }
    if args.count == 4 && args[1] == "--side" {
      let position = args[2]
      guard ["trail", "lead", "close"].contains(position) else {
        throw CocoaError(.fileReadInvalidFileName)
      }
      let manifest = try Data(contentsOf: URL(fileURLWithPath: args[3]))
      for clip in try JSONDecoder().decode([Clip].self, from: manifest) {
        let movie = URL(fileURLWithPath: clip.movie)
        guard let id = UUID(uuidString: clip.id),
          id == UUID(uuidString: movie.deletingLastPathComponent().lastPathComponent)
        else { throw CocoaError(.fileReadInvalidFileName) }
        // All three side views record landscape movies. Use the same unrotated
        // crop around a sensor-space anchor, with no Behind pose or weights.
        let burst = await RTXInference.shared.burst(
          movie, view: "trail", anchor: clip.anchor, impact: clip.marker)
        let pass = BehindVideoModel.pass(burst ?? [], impact: clip.marker)
        try emit(
          Row(
            id: clip.id, features: BehindVideoModel.cropFeatures(pass), verdict: nil,
            position: position))
      }
      return
    }
    guard args.count == 3 else { throw CocoaError(.fileReadInvalidFileName) }
    let manifest = try Data(contentsOf: URL(fileURLWithPath: args[1]))
    let clips = try JSONDecoder().decode([Clip].self, from: manifest)
    let url = URL(fileURLWithPath: args[2])
    let model = BehindVideoModel.load(url)
    let head =
      try model?.crop
      ?? JSONDecoder().decode(
        BehindVideoModel.Head.self, from: Data(contentsOf: url))
    guard head.valid else { throw CocoaError(.fileReadCorruptFile) }
    for clip in clips {
      let movie = URL(fileURLWithPath: clip.movie)
      let poses = await BehindSwingMotion.samples(movie: movie, impact: clip.marker)
      let burst = await RTXInference.shared.burst(
        movie, view: "behind", anchor: clip.anchor, impact: clip.marker)
      let pass = BehindVideoModel.pass(burst ?? [], impact: clip.marker)
      let features = BehindVideoModel.cropFeatures(pass).flatMap {
        BehindVideoModel.fusionFeatures(poses: poses, features: $0, crop: head)
      }
      try emit(
        Row(id: clip.id, features: features, verdict: model?.predict(poses: poses, frames: pass)))
    }
  }
}
