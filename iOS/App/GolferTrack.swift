import CoreMedia
import CoreVideo
import Foundation
import Vision
import simd

/// A replay estimate in camera metres. Confidence is the corresponding 2D
/// detector score, not an estimate of the accuracy of the inferred depth.
struct GolferFrame: Codable {
  let time: Double
  let joints: [String: SwingPoint]

  static let edges: [(String, String)] = [
    ("head", "neck"), ("neck", "leftShoulder"), ("neck", "rightShoulder"),
    ("leftShoulder", "rightShoulder"), ("leftHip", "rightHip"),
    ("leftShoulder", "leftHip"), ("rightShoulder", "rightHip"),
    ("leftShoulder", "leftElbow"), ("rightShoulder", "rightElbow"),
    ("leftElbow", "leftWrist"), ("rightElbow", "rightWrist"),
    ("leftHip", "leftKnee"), ("rightHip", "rightKnee"),
    ("leftKnee", "leftAnkle"), ("rightKnee", "rightAnkle"),
  ]

  /// The two wrists can seed a grip search. They do not establish club contact.
  var grip: V3? {
    guard let left = joints["leftWrist"], let right = joints["rightWrist"],
      simd_distance(left.position, right.position) <= 0.25 else { return nil }
    return (left.position + right.position) / 2
  }
}

/// One serial replay reader per swing. Never run these requests on the live
/// capture queue. No image buffers or observations are part of the saved track.
final class GolferTracker {
  struct Joint {
    let pixel: Pixel
    let depth: Double
    let confidence: Double
  }

  private static let names: [(VNHumanBodyPose3DObservation.JointName,
    VNHumanBodyPoseObservation.JointName, String)] = [
    (.centerHead, .nose, "head"), (.centerShoulder, .neck, "neck"),
    (.leftShoulder, .leftShoulder, "leftShoulder"), (.rightShoulder, .rightShoulder, "rightShoulder"),
    (.leftElbow, .leftElbow, "leftElbow"), (.rightElbow, .rightElbow, "rightElbow"),
    (.leftWrist, .leftWrist, "leftWrist"), (.rightWrist, .rightWrist, "rightWrist"),
    (.leftHip, .leftHip, "leftHip"), (.rightHip, .rightHip, "rightHip"),
    (.leftKnee, .leftKnee, "leftKnee"), (.rightKnee, .rightKnee, "rightKnee"),
    (.leftAnkle, .leftAnkle, "leftAnkle"), (.rightAnkle, .rightAnkle, "rightAnkle"),
  ]
  private static let sides = ["left", "right"]
  private lazy var pose: VNDetectHumanBodyPose3DRequest? = {
    let request = VNDetectHumanBodyPose3DRequest()
    guard let names = try? request.supportedJointNames,
      names.contains(.leftAnkle), names.contains(.rightAnkle) else { return nil }
    return request
  }()
  private lazy var visible = VNDetectHumanBodyPoseRequest()
  private var start: Double?
  private var lastTime: Double?
  private var candidates: [GolferFrame] = []
  private var planted: [GolferFrame] = []

  /// Undo Vision's bottom-left normalized coordinates and the upright .right
  /// display transform. Intrinsics always refer to the 960 × 540 sensor raster.
  static func sensor(_ point: CGPoint, portrait: Bool) -> Pixel? {
    let u = Double(point.x), v = Double(point.y)
    let p = portrait ? Pixel((1 - v) * 960 - 0.5, (1 - u) * 540 - 0.5)
      : Pixel(u * 960 - 0.5, (1 - v) * 540 - 0.5)
    guard (0...959).contains(p.x), (0...539).contains(p.y) else { return nil }
    return p
  }

  func observe(_ pixel: CVPixelBuffer, time: Double, portrait: Bool, space: SwingSpace) {
    let width = CVPixelBufferGetWidth(pixel), height = CVPixelBufferGetHeight(pixel)
    guard (width == 1920 && height == 1080) || (width == 960 && height == 540),
      time.isFinite, lastTime.map({ time > $0 }) ?? true,
      Self.valid(space), let pose else { return }
    // The stateful 3D request requires presentation timestamps, even for a
    // subsampled movie. Preserve the actual intervals around impact.
    let first = start ?? time
    start = first
    lastTime = time
    var format: CMVideoFormatDescription?
    guard CMVideoFormatDescriptionCreateForImageBuffer(allocator: kCFAllocatorDefault,
      imageBuffer: pixel, formatDescriptionOut: &format) == noErr, let format else { return }
    var timing = CMSampleTimingInfo(duration: .invalid,
      presentationTimeStamp: CMTime(seconds: time - first, preferredTimescale: 60000),
      decodeTimeStamp: .invalid)
    var sample: CMSampleBuffer?
    guard CMSampleBufferCreateReadyWithImageBuffer(allocator: kCFAllocatorDefault,
      imageBuffer: pixel, formatDescription: format, sampleTiming: &timing,
      sampleBufferOut: &sample) == noErr, let sample else { return }
    let factor = Double(width) / 960
    var k = simd_float3x3(columns: (
      SIMD3(Float(space.fx * factor), 0, 0), SIMD3(0, Float(space.fy * factor), 0),
      SIMD3(Float((space.cx + 0.5) * factor - 0.5), Float((space.cy + 0.5) * factor - 0.5), 1)))
    let intrinsics = withUnsafeBytes(of: &k) { Data($0) }
    let handler = VNImageRequestHandler(cmSampleBuffer: sample,
      orientation: portrait ? .right : .up, options: [.cameraIntrinsics: intrinsics])
    do {
      try handler.perform([pose, visible])
      guard let poses = pose.results, poses.count == 1,
        let people = visible.results, people.count == 1 else { return }
      let points = try people[0].recognizedPoints(.all)
      var joints = [String: Joint]()
      for (key, flat, name) in Self.names {
        // The 3D model can fill occluded joints and has no per-joint visibility
        // score. Require independent 2D support at a compatible image location.
        guard let joint = points[flat], joint.confidence >= 0.5,
          let p = Self.sensor(joint.location, portrait: portrait),
          let image = try? poses[0].pointInImage(key),
          let projected = Self.sensor(image.location, portrait: portrait),
          p.distance(projected) <= 36,
          let matrix = try? poses[0].cameraRelativePosition(key) else { continue }
        let depth = abs(Double(matrix.columns.3.z))
        joints[name] = Joint(pixel: name == "head" ? projected : p,
          depth: depth, confidence: Double(joint.confidence))
      }
      observe(joints, time: time, space: space)
    } catch {
      // An unavailable model or unreadable frame is a gap, never a repeated pose.
      return
    }
  }

  private static func valid(_ space: SwingSpace) -> Bool {
    (0.16...2.5).contains(space.height) && abs(simd_length(space.up) - 1) < 0.02
      && (100...3000).contains(space.fx) && (100...3000).contains(space.fy)
      && (0..<960).contains(space.cx) && (0..<540).contains(space.cy)
  }

  /// Vision can assume a reference body height. Recover a common scale along
  /// calibrated rays from the lower ankle. An ankle centre 8 cm above the mat
  /// is an anatomical assumption. A heel may lift during the follow-through.
  func observe(_ joints: [String: Joint], time: Double, space: SwingSpace) {
    guard Self.valid(space), time.isFinite, candidates.last.map({ time > $0.time }) ?? true else { return }
    var rays = [String: V3]()
    for (name, joint) in joints {
      guard (0.5...1).contains(joint.confidence), (0.25...12).contains(joint.depth),
        (0...959).contains(joint.pixel.x), (0...539).contains(joint.pixel.y) else { continue }
      rays[name] = space.ray(joint.pixel) * joint.depth
    }
    let up = space.up
    let ankles = Self.sides.compactMap { rays[$0 + "Ankle"] }
    guard let drop = ankles.map({ -simd_dot($0, up) }).max(), drop > 0.05 else { return }
    let scale = (space.height - 0.08) / drop
    guard (0.55...1.40).contains(scale) else { return }
    var points = [String: SwingPoint]()
    for (name, ray) in rays {
      guard let joint = joints[name] else { continue }
      let v = ray * scale
      guard simd_distance(v, space.origin) <= 3.5,
        (0.03...2.7).contains(space.height + simd_dot(v, up)) else { continue }
      points[name] = SwingPoint(time: time, position: v, pixel: joint.pixel, confidence: joint.confidence)
    }
    // Require a coherent trunk and at least one connected supporting leg.
    guard Self.sides.contains(where: { side in
      guard let hip = points[side + "Hip"], let shoulder = points[side + "Shoulder"] else { return false }
      return simd_dot(shoulder.position - hip.position, up) > 0.12
    }), Self.sides.contains(where: { side in
      guard let hip = points[side + "Hip"], let knee = points[side + "Knee"],
        let ankle = points[side + "Ankle"] else { return false }
      return simd_dot(hip.position - knee.position, up) > 0.04
        && simd_dot(knee.position - ankle.position, up) > 0.07
        && simd_distance(ankle.position, space.origin) < 1.9
        && space.height + simd_dot(ankle.position, up) < 0.16
    }) else { return }
    for (a, b) in GolferFrame.edges {
      guard let p = points[a]?.position, let q = points[b]?.position else { continue }
      let length = simd_distance(p, q)
      if b.hasSuffix("Wrist") || b.hasSuffix("Elbow") {
        if !(0.11...0.52).contains(length) {
          points[b] = nil
          points[b.hasPrefix("left") ? "leftWrist" : "rightWrist"] = nil
        }
      } else if b.hasSuffix("Ankle") || b.hasSuffix("Knee") {
        guard (0.18...0.74).contains(length) else { return }
      } else if length > 0.85 { return }
    }
    // An occluded elbow cannot vouch for a detached wrist. Keep a wrist
    // without its elbow only if the observed shoulder is within reach.
    for side in Self.sides where points[side + "Elbow"] == nil {
      guard let wrist = points[side + "Wrist"] else { continue }
      guard let shoulder = points[side + "Shoulder"],
        simd_distance(wrist.position, shoulder.position) <= 0.88 else {
        points[side + "Wrist"] = nil
        continue
      }
    }
    let frame = GolferFrame(time: time, joints: points)
    candidates.append(frame)
    if let left = points["leftAnkle"]?.position, let right = points["rightAnkle"]?.position,
      (0.12...1.20).contains(simd_distance(left, right)),
      space.height + max(simd_dot(left, up), simd_dot(right, up)) <= 0.18,
      (0.22...1.75).contains(simd_distance((left + right) / 2, space.origin)) {
      planted.append(frame)
    }
  }

  private static func median(_ values: [Double]) -> Double {
    let sorted = values.sorted()
    return sorted[sorted.count / 2]
  }

  func finish() -> [GolferFrame] {
    // Check support against the whole swing. Never assign scale from a lone
    // visible ankle unless it agrees with a repeated two-foot stance.
    guard planted.count >= 2 else { return [] }
    var feet = [String: V3]()
    for side in Self.sides {
      let key = side + "Ankle"
      let positions = planted.compactMap { $0.joints[key]?.position }
      feet[key] = V3(Self.median(positions.map(\.x)), Self.median(positions.map(\.y)),
        Self.median(positions.map(\.z)))
    }
    func supports(_ frame: GolferFrame, both: Bool) -> Bool {
      let matches = feet.filter { key, reference in
        guard let point = frame.joints[key] else { return false }
        return simd_distance(point.position, reference) <= 0.18
      }
      return matches.count >= (both ? 2 : 1)
    }
    guard planted.filter({ supports($0, both: true) }).count >= 2 else { return [] }
    let stable = candidates.filter { supports($0, both: false) }
    // Use the same limb lengths across the swing. Never smooth a missing
    // observation into a measured wrist or manufacture intermediate frames.
    var lengths = [String: Double]()
    for (a, b) in GolferFrame.edges where b.hasSuffix("Elbow") || b.hasSuffix("Wrist")
      || b.hasSuffix("Knee") || b.hasSuffix("Ankle") {
      let values = stable.compactMap { frame -> Double? in
        guard let p = frame.joints[a], let q = frame.joints[b] else { return nil }
        return simd_distance(p.position, q.position)
      }
      if values.count >= 3 { lengths[b] = Self.median(values) }
    }
    var result = [GolferFrame]()
    frames: for frame in stable {
      var joints = frame.joints
      for (a, b) in GolferFrame.edges {
        guard let length = lengths[b], let p = joints[a], let q = joints[b] else { continue }
        if abs(simd_distance(p.position, q.position) - length) > max(0.08, 0.32 * length) {
          if b.hasSuffix("Knee") || b.hasSuffix("Ankle") { continue frames }
          joints[b] = nil
          joints[b.hasPrefix("left") ? "leftWrist" : "rightWrist"] = nil
        }
      }
      if let last = result.last, frame.time - last.time <= 0.20 {
        let dt = frame.time - last.time
        for (key, joint) in frame.joints {
          guard let prior = last.joints[key] else { continue }
          let arm = key.hasSuffix("Wrist") || key.hasSuffix("Elbow")
          let limit = arm ? 20.0 : 6.0
          guard simd_distance(prior.position, joint.position) > 0.10 + limit * dt else { continue }
          if !arm { continue frames }
          joints[key] = nil
          joints[key.hasPrefix("left") ? "leftWrist" : "rightWrist"] = nil
        }
      }
      result.append(GolferFrame(time: frame.time, joints: joints))
    }
    return result.count >= 2 ? result : []
  }
}
