import CoreVideo
import Foundation
import Vision

/// Observed landmarks in the upright 540 × 960 working image. Missing joints
/// stay missing, including when one arm obscures the other down the line.
struct SwingBody: Codable {
  let joints: [String: Pixel]

  private func center(_ joint: String) -> Pixel? {
    let a = joints["left" + joint]
    let b = joints["right" + joint]
    guard let a, let b else { return a ?? b }
    return Pixel((a.x + b.x) / 2, (a.y + b.y) / 2)
  }

  /// A wrist anchor for the shaft search. Widely separated hands cannot
  /// establish a common handle. A single observed wrist can still seed it.
  var grip: Pixel? {
    if let a = joints["leftWrist"], let b = joints["rightWrist"], a.distance(b) > 64 {
      return nil
    }
    return center("Wrist")
  }

  /// Frame-to-frame speed on the image plane in working pixels per second.
  /// Use only the same visible wrist(s) at both ends, never bridge a long gap.
  func handSpeed(since previous: SwingBody, seconds: Double) -> Double? {
    guard (0.003...0.08).contains(seconds), grip != nil, previous.grip != nil else { return nil }
    var delta = Pixel(0, 0)
    var count = 0.0
    for key in ["leftWrist", "rightWrist"] {
      guard let a = previous.joints[key], let b = joints[key] else { continue }
      delta.x += b.x - a.x
      delta.y += b.y - a.y
      count += 1
    }
    guard count > 0 else { return nil }
    let speed = hypot(delta.x, delta.y) / count / seconds
    // Reject abrupt skeleton swaps. This image-space check is deliberately
    // generous and does not convert wrist speed to clubhead speed.
    return speed <= 5000 ? speed : nil
  }

  /// Projected line angle in degrees, positive clockwise. Close or nearly
  /// superimposed landmarks provide no useful baseline for estimating tilt.
  private func tilt(_ joint: String) -> Double? {
    guard let a = joints["left" + joint], let b = joints["right" + joint],
      a.distance(b) >= 20, abs(b.x - a.x) >= 8
    else { return nil }
    return atan((b.y - a.y) / (b.x - a.x)) * 180 / .pi
  }

  var shoulders: Double? { tilt("Shoulder") }
  var hips: Double? { tilt("Hip") }

  // Undirected lines repeat every 180°. This is not 3D torso rotation.
  private func change(_ current: Double?, _ prior: Double?) -> Double? {
    guard let current, let prior else { return nil }
    return (current - prior).remainder(dividingBy: 180)
  }

  func shoulderChange(since previous: SwingBody) -> Double? {
    change(shoulders, previous.shoulders)
  }

  func hipChange(since previous: SwingBody) -> Double? {
    change(hips, previous.hips)
  }

  /// Require a standing torso with lower-body support near the ball's row.
  /// Decline ambiguous frames rather than switching between adjacent bays.
  static func golfer(in candidates: [SwingBody], address: Pixel?) -> SwingBody? {
    if let address {
      guard (0..<540).contains(address.x), (0..<960).contains(address.y) else { return nil }
    }
    let plausible = candidates.filter { body in
      guard let shoulder = body.center("Shoulder"), let hip = body.center("Hip"),
        hip.y - shoulder.y >= 40, (55...375).contains(shoulder.distance(hip))
      else { return false }
      // Manual keeps may have no measured ball. Require a single person with
      // clear lower-body support in the foreground. Never use the zone as a ball.
      guard let address else {
        guard candidates.count == 1, let ankle = body.center("Ankle") else { return false }
        return ankle.y > hip.y && ankle.y >= 480 && ankle.y - shoulder.y >= 220
      }
      guard hip.y < address.y, abs(hip.x - address.x) < 410 else { return false }
      if let ankle = body.center("Ankle") {
        return ankle.y > hip.y && abs(ankle.y - address.y) < 150
      }
      guard let knee = body.center("Knee") else { return false }
      return knee.y > hip.y && (-40...240).contains(address.y - knee.y)
    }
    return plausible.count == 1 ? plausible[0] : nil
  }
}

/// Use one request per serial replay reader, off the capture and UI threads.
final class SwingBodyReader {
  private let request = VNDetectHumanBodyPoseRequest()
  private static let names: [(VNHumanBodyPoseObservation.JointName, String)] = [
    (.nose, "nose"),
    (.leftShoulder, "leftShoulder"), (.rightShoulder, "rightShoulder"),
    (.leftElbow, "leftElbow"), (.rightElbow, "rightElbow"),
    (.leftWrist, "leftWrist"), (.rightWrist, "rightWrist"),
    (.leftHip, "leftHip"), (.rightHip, "rightHip"),
    (.leftKnee, "leftKnee"), (.rightKnee, "rightKnee"),
    (.leftAnkle, "leftAnkle"), (.rightAnkle, "rightAnkle"),
  ]

  init() {
    #if os(macOS) || targetEnvironment(simulator)
      // Some replay hosts cannot initialize the accelerated pose model.
      if #available(macOS 14, iOS 17, *),
        let devices = try? request.supportedComputeStageDevices[.main]
      {
        for case .cpu(let cpu) in devices {
          request.setComputeDevice(.cpu(cpu), for: .main)
        }
      }
    #endif
  }

  static func pixel(_ location: CGPoint, confidence: Float) -> Pixel? {
    guard (0.35...1).contains(confidence) else { return nil }
    let point = Pixel(Double(location.x) * 540 - 0.5, (1 - Double(location.y)) * 960 - 0.5)
    guard (0...539).contains(point.x), (0...959).contains(point.y) else { return nil }
    return point
  }

  func detect(_ buffer: CVPixelBuffer, address: Pixel?) throws -> SwingBody? {
    guard CVPixelBufferGetWidth(buffer) == 1920, CVPixelBufferGetHeight(buffer) == 1080
    else { return nil }
    // The encoded camera raster is landscape. Vision returns normalized
    // bottom-left coordinates after applying the same rotation as PortraitMovie.
    let handler = VNImageRequestHandler(cvPixelBuffer: buffer, orientation: .right, options: [:])
    try handler.perform([request])
    let bodies = try (request.results ?? []).map { observation in
      let points = try observation.recognizedPoints(.all)
      var joints = [String: Pixel]()
      for (key, name) in Self.names {
        guard let point = points[key] else { continue }
        joints[name] = Self.pixel(point.location, confidence: point.confidence)
      }
      return SwingBody(joints: joints)
    }
    return SwingBody.golfer(in: bodies, address: address)
  }
}
