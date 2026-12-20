import Foundation

/// Raw little-endian crop x, y and projected diameter followed by five luma planes.
/// No flight frames, fitted launch, selected club or reference labels are transferred.
@main struct ClubApproachRunner {
  static func read(_ count: Int) throws -> Data {
    var data = Data()
    while data.count < count {
      let block = FileHandle.standardInput.readData(ofLength: count - data.count)
      guard !block.isEmpty else { throw Issue("Incomplete club window.") }
      data.append(block)
    }
    return data
  }

  static func main() throws {
    let area = PortraitClubTrace.width * PortraitClubTrace.height
    let encoder = JSONEncoder()
    while true {
      let header = try read(24)
      let values = header.withUnsafeBytes { bytes in
        [0, 8, 16].map { bytes.loadUnaligned(fromByteOffset: $0, as: Double.self) }
      }
      if values == [0, 0, 0] { break }
      let data = try read(5 * area)
      var frames = [[UInt8]](repeating: [], count: 16)
      for i in 0..<5 { frames[i] = Array(data[(i * area)..<((i + 1) * area)]) }
      let trace = PortraitClubTrace.approach(
        frames: frames, address: Pixel(values[0], values[1]), diameter: values[2])
      var output = try encoder.encode(trace)
      output.append(10)
      FileHandle.standardOutput.write(output)
    }
  }
}
