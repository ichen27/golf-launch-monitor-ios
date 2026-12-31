// The renderer streams pixels and camera settings. No reference labels enter the app estimator.
import Foundation

enum Assets {
  static func file(_ name: String) -> URL {
    if name == "../Experimental/TrailFit.json" {
      return URL(fileURLWithPath: ProcessInfo.processInfo.environment["TRAIL_FIT"] ?? "/dev/null")
    }
    if name.hasPrefix("../Experimental/Strike/") {
      guard let folder = ProcessInfo.processInfo.environment["STRIKE_NETWORK_DIR"] else {
        return URL(fileURLWithPath: "/dev/null")
      }
      return URL(fileURLWithPath: folder).appendingPathComponent(
        (name as NSString).lastPathComponent)
    }
    if name == "../Experimental/StrikeFit.json" {
      return URL(fileURLWithPath: ProcessInfo.processInfo.environment["STRIKE_FIT"] ?? "/dev/null")
    }
    return URL(fileURLWithPath: "iOS/Fixtures/" + name)
  }
}

@main enum StrikeAudit {
  static func main() throws {
    if CommandLine.arguments.dropFirst().first == "--lead-trigger" {
      try LeadTriggerAudit.run(Array(CommandLine.arguments.dropFirst(2)))
      return
    }
    // Binary records. Each fixed-size header is little-endian doubles, followed
    // by 960 × 540 luma frames in sensor order. A fresh monitor per trial
    // prevents carrying a lock, previous club or learned background across clips.
    let optical = ProcessInfo.processInfo.environment["STRIKE_OPTICAL"] != "0"
    let exposure = Double(ProcessInfo.processInfo.environment["STRIKE_EXPOSURE_SECONDS"] ?? "0")
    guard let exposure, (0...1.0 / 120).contains(exposure) else {
      throw Issue("Bad Strike exposure.")
    }
    let close = ProcessInfo.processInfo.environment["HORIZONTAL_CLOSE"] == "1"
    var header = [Double](repeating: 0, count: close ? 7 : 6)
    var pixels = [UInt8](repeating: 0, count: 960 * 540)
    while true {
      let n = fread(&header, MemoryLayout<Double>.size, header.count, stdin)
      if n == 0 && feof(stdin) != 0 { return }
      guard n == header.count, header.allSatisfy(\.isFinite),
        (1...200).contains(header[0]), (120...240).contains(header[1])
      else { throw Issue("Bad Strike input.") }
      let processor = StrikeProcessor(close: close, closeDriver: close && header[6] == 1)
      let aim = StrikeProcessor.Aim(x: header[4], y: header[5], direction: 1)
      var result = [String: Any]()
      var elapsed = 0.0
      for index in 0..<Int(header[0]) {
        guard fread(&pixels, 1, pixels.count, stdin) == pixels.count else {
          throw Issue("Incomplete Strike input.")
        }
        let start = DispatchTime.now().uptimeNanoseconds
        let update = pixels.withUnsafeBufferPointer { image in
          processor.observe(
            luma: image.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(index) / header[1], fov: header[2], tilt: header[3], roll: 0, aim: aim,
            revision: 0, exposure: exposure)
        }
        if let capture = update?.burst {
          // Keep this switch fixed across the entire run, including plain controls.
          if close, let launch = capture.launch {
            result["trail"] = TrailImpact.measure(capture, launch: launch)?.values
            result["launch"] = [launch.speedMPS, launch.elevationDeg, launch.azimuthDeg]
            result["impact"] = launch.impactSeconds
            if let edge = StrikeClub.detect(capture, launch: launch) {
              result["edge_mm"] = edge.lateralMM
              result["edge_face"] = edge.faceDeg.map { $0 + StrikeCapture.closeYaw }
              result["edge_path"] = edge.pathDeg + StrikeCapture.closeYaw
            }
          }
          let shot = StrikeAttempt(capture, opticalEnabled: !close && optical)
          if let p = capture.samples.first {
            result["rest"] = [p.x, p.y, p.diameter]
          }
          result["raw_detections"] = capture.samples.map { [$0.x, $0.y, $0.diameter, $0.time] }
          #if STRIKE_TRAINING
            if let raw = capture.launch, let x = StrikeRotation.features(capture, launch: raw) {
              result["optical_features"] = x
            }
          #endif
          result["ballRefinements"] = shot.ballRefinements
          result["positions"] = capture.samples.count - 1
          result["ballPx"] = capture.samples.first?.diameter
          if let launch = shot.launch {
            // Only the original well-constrained geometric fits supplied
            // scale supervision. A recovered track still counts in system metrics.
            if capture.launch != nil {
              result["scale"] = StrikeAttempt.scaleFeatures(capture, elevation: launch.elevation)
            }
            result["calculated_rpm"] = shot.calculated.rpm
            result["calculated_axis"] = shot.calculated.axisDegrees
            result["calculated_source"] = shot.calculated.reason
            result["speed_mps"] = launch.mph * 0.44704
            result["elevation_deg"] = launch.elevation
            result["azimuth_deg"] = launch.direction
            result["features"] = StrikeFit.features(launch, shot.club)
            result["spin_rpm"] = shot.spin.rpm
            result["axis_deg"] = shot.spin.axisDegrees
            result["source"] = shot.spin.reason
            result["carry_yd"] = shot.flight?.carryYards
            result["side_yd"] = shot.flight?.sideYards
            result["optical_rpm"] = shot.optical?.rpm
            result["optical_axis"] = shot.optical?.axisDeg
          }
          if let club = shot.club {
            result["woodProbability"] = club.woodProbability
            result["imageConfidence"] = club.imageConfidence
            result["club_mps"] = club.speedMPS
            result["path_deg"] = club.pathDeg
            result["face_deg"] = club.faceDeg
            result["lateral_mm"] = club.lateralMM
            result["height_mm"] = club.heightMM
            result["loft_deg"] = club.loftDeg
            result["clubPoints"] = club.points.map { [$0.x, $0.y, $0.time, $0.diameter] }
            result["headCount"] = club.points.count
          }
        }
        elapsed += Double(DispatchTime.now().uptimeNanoseconds - start) * 1e-6
      }
      result["processing_ms"] = elapsed
      let data = try JSONSerialization.data(withJSONObject: result, options: [.sortedKeys])
      FileHandle.standardOutput.write(data + Data([10]))
    }
  }
}
