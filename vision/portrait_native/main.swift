import Foundation

struct Burst: Decodable {
  let id, station, mode, club: String
  let address, eye: [Double]
  let offset: [Int]
  let matrix: [[Double]]
  let exposure, focal, scan: Double
  let teeMM: Int?
}

let detector = try PortraitDetector()
let decoder = JSONDecoder()
let area = 464 * 192
let input = FileHandle.standardInput
let output = FileHandle.standardOutput
func read(_ length: Int) throws -> Data {
  var result = Data()
  while result.count < length {
    let block = input.readData(ofLength: length - result.count)
    if block.isEmpty { throw Issue("Truncated input stream") }
    result.append(block)
  }
  return result
}

while true {
  let length = Int(try read(4).withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) })
  if length == 0 { break }
  guard length <= 1_048_576 else { throw Issue("Oversized burst metadata") }
  try autoreleasepool {
    let m = try decoder.decode(Burst.self, from: read(length))
    guard m.mode == "portrait", m.station == "trailArm", m.address.count == 2 else {
      throw Issue("Expected portrait trail-arm metadata")
    }
    let data = try read(area * 16)
    let frames = (0..<16).map { Array(data[$0 * area..<($0 + 1) * area]) }
    let begin = ProcessInfo.processInfo.systemUptime
    let mark = try detector.setup(frames[0], x: m.address[0], y: m.address[1])
    let center = mark.map { Array($0.prefix(2)) } ?? m.address
    let rows = try detector.candidates(frames)
    let result = try PortraitSolver.solve(
      frames: frames, candidates: rows, address: center, eye: m.eye, matrix: m.matrix,
      focal: m.focal, offset: m.offset, scan: m.scan, exposure: m.exposure, club: m.club,
      teeMM: m.teeMM)
    let seconds = ProcessInfo.processInfo.systemUptime - begin
    let item: [String: Any] = [
      "id": m.id, "setupAccepted": mark != nil, "values": result?.values as Any,
      "station": result?.station as Any, "track": result?.track ?? [], "seconds": seconds,
    ]
    var encoded = try JSONSerialization.data(withJSONObject: item)
    encoded.append(10)
    output.write(encoded)
  }
}
