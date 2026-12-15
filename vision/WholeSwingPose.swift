// Blind macOS body landmark extraction. Only the video reaches Vision.
import AVFoundation
import Foundation
import Vision

private struct Failure: Error, CustomStringConvertible {
  let description: String
  init(_ text: String) { description = text }
}

private let hz = 60
private let landmarks: [(String, VNHumanBodyPoseObservation.JointName)] = [
  ("nose", .nose), ("neck", .neck), ("root", .root),
  ("leftShoulder", .leftShoulder), ("rightShoulder", .rightShoulder),
  ("leftElbow", .leftElbow), ("rightElbow", .rightElbow),
  ("leftWrist", .leftWrist), ("rightWrist", .rightWrist),
  ("leftHip", .leftHip), ("rightHip", .rightHip),
  ("leftKnee", .leftKnee), ("rightKnee", .rightKnee),
  ("leftAnkle", .leftAnkle), ("rightAnkle", .rightAnkle),
]

// Translation moves the rotated frame back to the origin. Vision only needs
// the orthogonal part. Reject scaled or skewed movies instead of mislabeling.
private func display(_ t: CGAffineTransform) throws -> (CGImagePropertyOrientation, String) {
  let choices: [(CGImagePropertyOrientation, String, [CGFloat])] = [
    (.up, "up", [1, 0, 0, 1]), (.down, "down", [-1, 0, 0, -1]),
    (.right, "right", [0, 1, -1, 0]), (.left, "left", [0, -1, 1, 0]),
    (.upMirrored, "upMirrored", [-1, 0, 0, 1]),
    (.downMirrored, "downMirrored", [1, 0, 0, -1]),
    (.leftMirrored, "leftMirrored", [0, 1, 1, 0]),
    (.rightMirrored, "rightMirrored", [0, -1, -1, 0]),
  ]
  let actual = [t.a, t.b, t.c, t.d]
  for (orientation, name, matrix) in choices {
    if zip(matrix, actual).allSatisfy({ abs($0.0 - $0.1) < 0.0001 }) {
      return (orientation, name)
    }
  }
  throw Failure("Unsupported video display transform.")
}

private struct Frame: Encodable {
  let frame: Int
  let t: Double
  let pts: Double
  let people: Int
  let joints: [String: [Double]]
}

private struct Result: Encodable {
  let width: Int
  let height: Int
  let orientation: String
  let hz: Int
  let decoded: Int
  let revision: Int
  let frames: [Frame]
}

private struct Sample {
  let frame: Int
  let t: Double
  let pts: Double
  let pixels: CVPixelBuffer

  func pose(_ orientation: CGImagePropertyOrientation) throws -> Frame {
    let request = VNDetectHumanBodyPoseRequest()
    request.revision = VNDetectHumanBodyPoseRequestRevision1
    let handler = VNImageRequestHandler(cvPixelBuffer: pixels, orientation: orientation)
    try handler.perform([request])
    let people = request.results ?? []
    var joints = [String: [Double]]()
    // Never select the first bystander or fill a missing frame with a prior pose.
    if people.count == 1 {
      let points = try people[0].recognizedPoints(.all)
      for (name, key) in landmarks {
        guard let p = points[key], p.confidence > 0 else { continue }
        let x = Double(p.location.x)
        let y = 1 - Double(p.location.y)
        if (0...1).contains(x), (0...1).contains(y) {
          joints[name] = [x, y, Double(p.confidence)]
        }
      }
    }
    return Frame(frame: frame, t: t, pts: pts, people: people.count, joints: joints)
  }
}

private func readMovie(_ url: URL) async throws -> Result {
  let asset = AVURLAsset(url: url)
  guard let track = try await asset.loadTracks(withMediaType: .video).first else {
    throw Failure("Expected one video track.")
  }
  let transform = try await track.load(.preferredTransform)
  let (orientation, name) = try display(transform)
  let reader = try AVAssetReader(asset: asset)
  let output = AVAssetReaderTrackOutput(
    track: track,
    outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
  output.alwaysCopiesSampleData = false
  guard reader.canAdd(output) else { throw Failure("Cannot decode video.") }
  reader.add(output)
  guard reader.startReading() else { throw reader.error ?? Failure("Cannot start decoding.") }
  var frames = [Frame]()
  var previous: Sample?
  var start: Double?
  var decoded = 0
  var nextTick = 0.0
  var size: (Int, Int)?
  while let sample = output.copyNextSampleBuffer() {
    try autoreleasepool {
      let pts = sample.presentationTimeStamp.seconds
      guard pts.isFinite, let pixels = CMSampleBufferGetImageBuffer(sample) else {
        throw Failure("Frame has no pixels or timestamp.")
      }
      let dimensions = (CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels))
      if let size, size != dimensions { throw Failure("Video dimensions changed.") }
      size = dimensions
      let first = start ?? pts
      start = first
      let current = Sample(frame: decoded, t: pts - first, pts: pts, pixels: pixels)
      if let prev = previous {
        guard current.t > prev.t else { throw Failure("Non-increasing video timestamps.") }
        // A decoded frame owns the ticks closest to it. Use actual PTS rather
        // than nominal FPS. Keep a frame at most once even across long gaps.
        let midpoint = (prev.t + current.t) * 0.5 * Double(hz)
        if nextTick <= midpoint {
          frames.append(try prev.pose(orientation))
          nextTick = floor(midpoint) + 1
        }
      }
      decoded += 1
      previous = current
    }
  }
  guard reader.status == .completed, let last = previous, let size else {
    throw reader.error ?? Failure("Incomplete or empty input movie.")
  }
  if nextTick <= last.t * Double(hz) + 1e-7 {
    frames.append(try last.pose(orientation))
  }
  let swap = abs(transform.b) > 0.5
  return Result(
    width: swap ? size.1 : size.0, height: swap ? size.0 : size.1, orientation: name,
    hz: hz, decoded: decoded, revision: VNDetectHumanBodyPoseRequestRevision1, frames: frames)
}

@main
private struct WholeSwingPose {
  static func main() async {
    do {
      guard CommandLine.arguments.count == 2 else { throw Failure("Usage: whole-pose MOVIE") }
      let result = try await readMovie(URL(fileURLWithPath: CommandLine.arguments[1]))
      let encoder = JSONEncoder()
      encoder.outputFormatting = [.sortedKeys]
      FileHandle.standardOutput.write(try encoder.encode(result))
      print()
    } catch {
      FileHandle.standardError.write(Data("whole-pose: \(error)\n".utf8))
      exit(1)
    }
  }
}
