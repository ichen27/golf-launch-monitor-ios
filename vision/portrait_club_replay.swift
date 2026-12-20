import CoreML
import Foundation

/// The inference process sees only the camera mark, scale, height and five frames.
@main struct ClubReplayRunner {
  struct Output: Encodable {
    let learned, legacy: PortraitClubTrace.Approach?
  }

  static func read(_ count: Int) throws -> Data {
    var data = Data()
    while data.count < count {
      let chunk = FileHandle.standardInput.readData(ofLength: count - data.count)
      guard !chunk.isEmpty else { throw Issue("Truncated pre-impact burst.") }
      data.append(chunk)
    }
    return data
  }

  static func main() throws {
    let source = URL(fileURLWithPath: CommandLine.arguments[1])
    let temp = FileManager.default.temporaryDirectory.appending(
      path: UUID().uuidString + ".mlmodel")
    try FileManager.default.copyItem(at: source, to: temp)
    defer { try? FileManager.default.removeItem(at: temp) }
    let compiled = try MLModel.compileModel(at: temp)
    defer { try? FileManager.default.removeItem(at: compiled) }
    let config = MLModelConfiguration()
    config.computeUnits = .cpuOnly
    let net = try PortraitClubHead(network: MLModel(contentsOf: compiled, configuration: config))
    let encoder = JSONEncoder()
    while true {
      let header = try read(32)
      let values = header.withUnsafeBytes { bytes in
        [0, 8, 16, 24].map { bytes.loadUnaligned(fromByteOffset: $0, as: Double.self) }
      }
      if values == [0, 0, 0, 0] { break }
      guard (192...256).contains(values[3]) else { throw Issue("Invalid patch height.") }
      let size = 464 * Int(values[3])
      let pixels = try read(5 * size)
      try autoreleasepool {
        var full = [[UInt8]]()
        var short = [[UInt8]](repeating: [], count: 16)
        for i in 0..<5 {
          full.append(Array(pixels[(i * size)..<((i + 1) * size)]))
          short[i] = Array(full[i].prefix(464 * 192))
        }
        let address = Pixel(values[0], values[1])
        let learned = try net.approach(frames: full, address: address, diameter: values[2])
        let legacy = PortraitClubTrace.approach(
          frames: short, address: address, diameter: values[2])
        var result = try encoder.encode(Output(learned: learned, legacy: legacy))
        result.append(10)
        FileHandle.standardOutput.write(result)
      }
    }
  }
}
