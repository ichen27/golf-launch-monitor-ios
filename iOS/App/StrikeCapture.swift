import Foundation

/// One short, unmirrored luma sequence. Keep the original sample timestamps, including gaps.
struct StrikeCapture {
  struct Frame {
    let time: Double
    let pixels: Data
    var exposure = 0.0
  }

  let id = UUID()
  let frames: [Frame]
  var samples: [StrikeSample]
  let width, height: Int
  let fov, tilt, roll, direction: Double
  var close = false
  var closeDriver = false

  // Horizontal Close uses one fixed, right-moving setup. Gravity measures
  // tilt and roll only. Yaw depends on following the placement instructions.
  static let closeYaw = 19.12
  static let closeTilt = 52.38

  var closeGeometryIsValid: Bool {
    guard close, direction == 1, width == 960, height == 540,
      assumedReadoutSeconds > 0, let rest = samples.first,
      StrikeProcessor.alignment(tilt: tilt, roll: roll, close: true) == nil
    else { return false }
    return StrikeTracker.closePlacement(rest, fov: fov) == nil
  }

  // Pilot prior, not a measured sensor calibration. Do not extrapolate it
  // to a different camera mode or a stream with substantial frame loss.
  var assumedReadoutSeconds: Double {
    guard frames.count >= 5, let first = frames.first, let last = frames.last else { return 0 }
    let seconds = (last.time - first.time) / Double(frames.count - 1)
    return (0.0039...0.0046).contains(seconds) ? 0.003 : 0
  }

  var launch: StrikeLaunch? {
    guard !close || closeGeometryIsValid else { return nil }
    // Keep original PTS and pixel coordinates for optical matching and replay.
    // Only the fit uses row time and a level camera basis.
    let midX = Double(width - 1) / 2
    let midY = Double(height - 1) / 2
    let angle = roll * .pi / 180
    let secondsPerRow = assumedReadoutSeconds / Double(height)
    let corrected = samples.map { p in
      let x = p.x - midX
      let y = p.y - midY
      return StrikeSample(
        x: midX + x * cos(angle) + y * sin(angle), y: midY + y * cos(angle) - x * sin(angle),
        diameter: p.diameter, time: p.time + y * secondsPerRow)
    }
    return StrikeLaunch.solve(
      samples: corrected, width: width, height: height, horizontalFOVDegrees: fov,
      downTiltDegrees: tilt, direction: direction, yaw: close ? Self.closeYaw : 0)
  }

  var departure: Int {
    guard let rest = samples.first else { return 0 }
    return frames.firstIndex { $0.time > rest.time } ?? max(0, frames.count - 1)
  }

  // Explicit export only. A failed write cannot leave a partial shot in the user's collection.
  func save(in root: URL, readings: [String: Any] = [:]) throws {
    let files = FileManager.default
    try files.createDirectory(at: root, withIntermediateDirectories: true)
    let staging = root.appendingPathComponent(".\(id.uuidString)", isDirectory: true)
    try files.createDirectory(at: staging, withIntermediateDirectories: false)
    defer { try? files.removeItem(at: staging) }
    var metadata: [String: Any] = [
      "version": 1, "width": width, "height": height, "horizontalFOVDegrees": fov,
      "downTiltDegrees": tilt, "rollDegrees": roll, "direction": direction,
      "assumedReadoutSeconds": assumedReadoutSeconds,
      "timesSeconds": frames.map(\.time),
      "recordedAt": ISO8601DateFormatter().string(from: recordedAt),
      "deviceExposureSeconds": frames.map(\.exposure),
      "estimates": readings,
      "detections": samples.map {
        ["x": $0.x, "y": $0.y, "diameter": $0.diameter, "time": $0.time]
      },
    ]
    if close {
      metadata["cameraModel"] = "horizontalClose"
      metadata["assumedYawDegrees"] = Self.closeYaw
      metadata["close"] = true
      metadata["closeDriver"] = closeDriver
      metadata["club"] = closeDriver ? "Driver" : "7 iron"
    }
    let json = try JSONSerialization.data(
      withJSONObject: metadata, options: [.prettyPrinted, .sortedKeys])
    try json.write(to: staging.appendingPathComponent("capture.json"))
    let stream = staging.appendingPathComponent("frames.gray")
    try Data().write(to: stream)
    let file = try FileHandle(forWritingTo: stream)
    do {
      for frame in frames { try file.write(contentsOf: frame.pixels) }
      try file.close()
    } catch {
      try? file.close()
      throw error
    }
    try files.moveItem(
      at: staging, to: root.appendingPathComponent(id.uuidString, isDirectory: true))
  }
  private let recordedAt = Date()
}

/// Confined to the camera's serial output queue. Delay committing the short pre-impact
/// buffer to disk until a golfer chooses to keep it, including a missed read.
final class StrikeProcessor {
  struct Aim {
    let x, y, direction: Double
  }
  struct Update {
    let tilt, roll: Double
    let ball: StrikeSample?
    let placementError: String?
    let burst: StrikeCapture?
    let exposure: Double
  }
  let close, closeDriver: Bool
  private var tracker: StrikeTracker?
  private var frames: [StrikeCapture.Frame] = []
  private var lastUpdate = -Double.infinity
  private var pose: (tilt: Double, roll: Double, fov: Double)?
  private var cooldown = -Double.infinity
  private var revision: Int?
  private var lastTime = -Double.infinity

  init(close: Bool = false, closeDriver: Bool = false) {
    self.close = close
    self.closeDriver = close && closeDriver
  }

  static func alignment(tilt: Double, roll: Double, close: Bool = false) -> String? {
    guard tilt.isFinite, roll.isFinite else { return "Waiting for motion sensors" }
    if abs(roll) > 90 { return "Turn the phone so the top edge points left" }
    if close, abs(tilt - StrikeCapture.closeTilt) > 3 { return "Tilt the camera down to 52°" }
    if !(45...75).contains(tilt) { return "Tilt the camera down 45°–75°" }
    if abs(roll) > 1.5 { return "Level the long edge of the phone" }
    return nil
  }

  private func clear() {
    tracker = nil
    frames.removeAll(keepingCapacity: true)
    pose = nil
  }

  func observe(
    luma: UnsafePointer<UInt8>, width: Int, height: Int, stride: Int, time: Double,
    fov: Double, tilt: Double, roll: Double, aim: Aim?, revision: Int, exposure: Double = 0
  ) -> Update? {
    guard width == 960, height == 540, stride >= width, time.isFinite else { return nil }
    if self.revision != revision || time <= lastTime || time - lastTime > 0.025 {
      clear()
      cooldown = -Double.infinity
      lastUpdate = -Double.infinity
      self.revision = revision
    }
    lastTime = time
    if let pose, abs(tilt - pose.tilt) > 1 || abs(roll - pose.roll) > 1 || abs(fov - pose.fov) > 0.2
    {
      clear()
    }
    var burst: StrikeCapture?
    if let aim, time >= cooldown, !close || aim.direction == 1,
      Self.alignment(tilt: tilt, roll: roll, close: close) == nil,
      (30...110).contains(fov)
    {
      if tracker == nil {
        tracker = StrikeTracker(seedX: aim.x, seedY: aim.y, direction: aim.direction)
      }
      let samples = tracker?.process(
        luma: luma, width: width, height: height, stride: stride, time: time,
        closeFOV: close ? fov : nil)
      if tracker?.locked != nil || samples != nil || pose != nil {
        if pose == nil { pose = (tilt, roll, fov) }
        var pixels = Data(capacity: width * height)
        if stride == width {
          pixels.append(luma, count: width * height)
        } else {
          for row in 0..<height { pixels.append(luma.advanced(by: row * stride), count: width) }
        }
        frames.append(.init(time: time, pixels: pixels, exposure: exposure.isFinite ? exposure : 0))
        while frames.count > 52 || time - frames[0].time > 0.21 { frames.removeFirst() }
      }
      if let samples, let pose {
        burst = StrikeCapture(
          frames: frames, samples: samples, width: width, height: height, fov: pose.fov,
          tilt: pose.tilt, roll: pose.roll, direction: aim.direction, close: close,
          closeDriver: closeDriver)
        clear()
        cooldown = time + 0.65
      }
    } else {
      clear()
    }
    guard burst != nil || time - lastUpdate >= 0.08 else { return nil }
    lastUpdate = time
    return Update(
      tilt: tilt, roll: roll, ball: tracker?.locked, placementError: tracker?.placementError,
      burst: burst, exposure: exposure)
  }
}
