import Foundation

/// Binary input per request: UInt32 little-endian byte count, JSON header,
/// packed luma planes. Output is one line of JSON. No labels enter the detector.
private struct Request: Decodable {
  let width, height: Int
  let times: [Double]
  let rest: [Double]?
  let readout: Double?
}

private enum Invalid: Error { case request, incomplete, weights }

private func bytes(_ count: Int) throws -> Data {
  var data = Data()
  while data.count < count {
    guard let chunk = try FileHandle.standardInput.read(upToCount: count - data.count),
      !chunk.isEmpty else { throw Invalid.incomplete }
    data.append(chunk)
  }
  return data
}

private func write(_ rows: [[[Double]]]) throws {
  var encoded = try JSONEncoder().encode(rows)
  encoded.append(10)
  try FileHandle.standardOutput.write(contentsOf: encoded)
}

private func process(_ model: LeadTemporal?) throws {
  while true {
    let count = try bytes(4).withUnsafeBytes { Int(UInt32(littleEndian: $0.loadUnaligned(as: UInt32.self))) }
    if count == 0 { return }
    guard count <= 65536 else { throw Invalid.request }
    // Foundation can keep every FileHandle read alive until its pool drains.
    // Release the luma buffers after each burst, including during long replays.
    try autoreleasepool {
      let request = try JSONDecoder().decode(Request.self, from: bytes(count))
      let w = request.width, h = request.height
      guard w == 960, h == 540,
        (2...64).contains(request.times.count) else { throw Invalid.request }
      let frames = try request.times.map { (time: $0, luma: [UInt8](try bytes(w * h))) }
      guard let p = request.rest, p.count == 3, w == 960 else { throw Invalid.request }
      if let model {
        let tracks = model.observe(frames, rest: Pixel(p[0], p[1]), diameter: p[2], readout: request.readout ?? 0)
        try write([tracks.ball, tracks.club].map { track in
          track.map { [$0.time, $0.pixel.x, $0.pixel.y, $0.diameter ?? 0, $0.confidence] }
        })
      } else {
        try write(LeadTemporal.candidates(frames, rest: Pixel(p[0], p[1]), diameter: p[2]))
      }
    }
  }
}

do {
  let path = CommandLine.arguments.dropFirst().first
  let detector = try path.map { name -> LeadTemporal in
    guard let bytes = try CameraSource.checked(URL(fileURLWithPath: name), lead: true),
      let model = LeadTemporal(data: bytes) else {
      throw Invalid.weights
    }
    return model
  }
  try process(detector)
} catch {
  FileHandle.standardError.write(Data("Lead temporal: \(error)\n".utf8))
  exit(2)
}
