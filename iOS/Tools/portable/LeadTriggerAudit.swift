import Foundation

/// Isolate the actual regulation Lead acquisition and trigger. Supply camera
/// focal length, a search-box center and 37 packed full-range YUV420 frames.
/// No motion labels, launch or model scores enter the processor.
enum LeadTriggerAudit {
  static func run(_ args: [String]) throws {
    guard args.count == 3, let f = Double(args[0]), let x = Double(args[1]), let y = Double(args[2]),
      (0...959).contains(x), (0...539).contains(y) else { throw Issue("Invalid Lead trigger seed.") }
    let lens = LeadOptics(isUltraWide: true, width: 1920, height: 1080, fps: 240,
      fx: f, fy: f, cx: 479.5, cy: 269.5, focalSource: .format, formatFOV: 360 / .pi * atan(480 / f),
      distortionCorrection: false)
    let n = 960 * 540, size = n * 3 / 2
    let bytes = FileHandle.standardInput.readDataToEndOfFile()
    guard lens.validForUltraWide, bytes.count == 37 * size else {
      throw Issue("Expected a valid Lead lens and 37 full-range YUV420 frames.")
    }
    let aim = StrikeProcessor.Aim(x: x, y: y, direction: 1, zoneRadius: 84,
      sessionID: UUID(), nativeFlight: true, archiveVideo: true)
    var legacyCalls = 0
    let processor = StrikeProcessor(leadTrigger: .init(update: { _ in legacyCalls += 1; return true }, reset: {}))
    var row = [String: Any]()
    var bursts = 0
    var uv = [UInt8](repeating: 0, count: n * 2)
    var previous = -1
    try bytes.withUnsafeBytes { source in
      guard let base = source.bindMemory(to: UInt8.self).baseAddress else { throw Issue("Empty burst.") }
      // First-frame repeats let the live tracker lock. Final-frame repeats
      // let the cover timeout run. The original 37 frames stay in sequence.
      for tick in -45...42 {
        let index = min(36, max(0, tick + 12))
        let frame = base + index * size
        if previous != index {
          for y in 0..<540 {
            for x in 0..<960 {
              let offset = (y / 2) * 480 + x / 2
              let dest = (960 * y + x) * 2
              uv[dest] = frame[n + offset]
              uv[dest + 1] = frame[n + n / 4 + offset]
            }
          }
          previous = index
        }
        let update = uv.withUnsafeBufferPointer { color in
          processor.observe(luma: frame, width: 960, height: 540, stride: 960,
            time: 1 + Double(tick) / 240, fov: lens.fieldOfView, tilt: 45, roll: 0, aim: aim, revision: 1,
            chroma: .init(bytes: color.baseAddress!, width: 960, height: 540, pitch: 1920),
            leadOptics: lens, inZone: { abs($0.x - x) < 84 && abs($0.y - y) < 84 })
        }
        if let ball = update?.ball, row["lock"] == nil {
          row["lock"] = [ball.x, ball.y, ball.diameter]
          row["lock_tick"] = tick
        }
        if let b = update?.burst {
          bursts += 1
          let event = b.departure
          guard b.isUltraWideLead, b.requestedLeadVideo, b.launch == nil,
            b.frames.indices.contains(event), let rest = b.samples.first else {
            throw Issue("Lead trigger lost the wide archive or supplied a legacy estimate.")
          }
          row["departure_tick"] = Int(((b.frames[event].time - 1) * 240).rounded())
          row["before"] = event
          row["after"] = b.frames.count - event - 1
          row["rest"] = [rest.x, rest.y, rest.diameter]
        }
      }
    }
    guard legacyCalls == 0 else { throw Issue("Legacy trigger ran on Ultra Wide.") }
    row["bursts"] = bursts
    let data = try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
    FileHandle.standardOutput.write(data + Data([10]))
  }
}
