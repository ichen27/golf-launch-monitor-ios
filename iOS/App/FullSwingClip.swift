import AVFoundation
import Foundation
import simd

/// A player-marked ground line, ordered toward the target. Both points use
/// the same raw 960 × 540 pixel centers as the ball. Neither point is a ball.
struct PortraitTargetLine: Codable, Equatable {
  let nearRaw: Pixel
  let farRaw: Pixel
}

/// Inclusive limits on the ball center in the unrotated 960 x 540 working image.
/// The crop bounds the search. New recordings retain its mat-plane polygon,
/// while old recordings use the original image rectangle.
struct PortraitZone: Codable, Equatable {
  private static let maximumSide = 320
  let minX, maxX, minY, maxY: Int
  var targetLine: PortraitTargetLine?
  var footprint: GroundFootprint?
  var center: Pixel {
    Pixel((Double(minX) + Double(maxX)) / 2, (Double(minY) + Double(maxY)) / 2)
  }
  var valid: Bool {
    guard minX >= 20, maxX < 940, minY >= 20, maxY < 520, minX <= maxX, minY <= maxY else {
      return false
    }
    let width = maxX - minX + 1
    let height = maxY - minY + 1
    return width == height ? width <= Self.maximumSide : max(width, height) <= 250
  }
  func contains(_ p: Pixel) -> Bool {
    valid && p.x >= Double(minX) && p.x <= Double(maxX)
      && p.y >= Double(minY) && p.y <= Double(maxY)
      && (footprint?.contains(p) ?? true)
  }
  static func drawing(from: Pixel, to: Pixel) -> Self {
    let view = FullSwingViewpoint.trailArm
    func clamped(_ p: Pixel) -> Pixel {
      view.rawPoint(Pixel(min(1, max(0, p.x)), min(1, max(0, p.y))))
    }
    let a = clamped(from)
    let b = clamped(to)
    // Fit the longer drag axis and keep the square centered on the gesture.
    // Shift the whole square at the edge to leave room for the trigger patch.
    let span = max(abs(b.x - a.x), abs(b.y - a.y))
    let size = a.distance(b) < 14 ? 250 : min(maximumSide, max(80, Int(span.rounded())))
    func bounds(_ start: Double, _ finish: Double, limit: Int) -> (Int, Int) {
      let lower = min(
        limit - 20 - size, max(20, Int(((start + finish + 1 - Double(size)) / 2).rounded())))
      return (lower, lower + size - 1)
    }
    let x = bounds(a.x, b.x, limit: 960)
    let y = bounds(a.y, b.y, limit: 540)
    return Self(minX: x.0, maxX: x.1, minY: y.0, maxY: y.1)
  }
  var displayed: CGRect {
    CGRect(
      x: Double(539 - maxY) / 540, y: Double(minX) / 960,
      width: Double(maxY - minY + 1) / 540, height: Double(maxX - minX + 1) / 960)
  }
}

/// The phone writes the native landscape raster at high speed. A track transform
/// presents it upright without rotating or cropping individual pixel buffers.
enum FullSwingMount: String, Codable {
  case portrait, landscape

  init?(up: V3) {
    if up.x < -0.7 && abs(up.y) < 0.35 {
      self = .portrait
    } else if up.y > 0.7 && abs(up.x) < 0.35 {
      self = .landscape
    } else {
      return nil
    }
  }

  /// Video needs only the correct display rotation. A high Lead mount has
  /// very little vertical gravity in the image, even with zero roll.
  func orientedForVideo(_ up: V3) -> Bool {
    guard abs(simd_length(up) - 1) < 0.025 else { return false }
    switch self {
    case .portrait: return -up.x > max(0.08, abs(up.y))
    case .landscape: return up.y > max(0.08, abs(up.x))
    }
  }

  func transform(height: Int) -> CGAffineTransform {
    switch self {
    case .portrait: CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: CGFloat(height), ty: 0)
    case .landscape: .identity
    }
  }
}

enum FullSwingViewpoint: String, Codable {
  // "rear" is the existing landscape Trail position on disk.
  case trailArm, rear, lead

  var mount: FullSwingMount { self == .trailArm ? .portrait : .landscape }
  var lensCM: Int { self == .trailArm ? 90 : self == .lead ? 160 : 89 }
  var angle: Double { self == .trailArm ? atan2(0.48, 2.5) * 180 / .pi : self == .lead ? 90 : 18 }
  var pitch: Double {
    if self == .trailArm { return 0 }
    if self == .lead { return 58 }
    let aim = 0.35
    let distance = self == .trailArm ? 2.5 : 1.86
    return atan2(Double(lensCM) / 100 - aim, distance) * 180 / .pi
  }

  /// Display-normalized coordinates (right and down) to unrotated 960 × 540
  /// centers. Portrait's right edge is the sensor's top edge.
  func rawPoint(_ p: Pixel) -> Pixel {
    let raw = self == .trailArm ? Pixel(p.y, 1 - p.x) : p
    return Pixel(raw.x * 960 - 0.5, raw.y * 540 - 0.5)
  }
}

struct FullSwingAlignment: Codable {
  let ballRaw: Pixel
  let targetRaw: Pixel
  let angleDegrees: Double
  let radiusMeters: Double

  /// The ball is above the ground by tee plus radius. The second marker lies
  /// on the ground in the intended direction of travel. No shot labels enter.
  init(
    viewpoint: FullSwingViewpoint, marks: [Pixel], up: V3, focal: Double,
    lensCM: Int, teeMM: Int
  ) throws {
    guard marks.count == 2, FullSwingMount(up: up) == viewpoint.mount,
      marks.allSatisfy({ (0...1).contains($0.x) && (0...1).contains($0.y) })
    else { throw Issue("Check the mount and tap two points.") }
    try self.init(
      ball: viewpoint.rawPoint(marks[0]), projectedTarget: viewpoint.rawPoint(marks[1]),
      up: up, focal: focal, lensCM: lensCM, teeMM: teeMM)
  }

  // A direction translated from two visible floor taps may leave the image
  // when projected forward from a ball near the edge of the hitting zone.
  init(
    ball center: Pixel, projectedTarget: Pixel, up: V3, focal: Double, lensCM: Int, teeMM: Int
  ) throws {
    guard abs(simd_length(up) - 1) < 0.02, focal > 100, focal < 4000,
      (30...160).contains(lensCM), Calibration.teeRangeMM.contains(teeMM),
      (-0.5...959.5).contains(center.x), (-0.5...539.5).contains(center.y),
      projectedTarget.x.isFinite, projectedTarget.y.isFinite
    else { throw Issue("Check the mount and tap two points.") }
    ballRaw = center
    targetRaw = projectedTarget
    let height = Double(lensCM) / 100
    let normal = simd_normalize(up)
    var sensor = Calibration.initial
    sensor.focal = focal
    func floor(_ p: Pixel, elevation: Double) throws -> V3 {
      let ray = sensor.ray(p)
      let slope = simd_dot(ray, normal)
      guard slope < -0.01 else { throw Issue("Both marks must be below the horizon.") }
      return ray * ((elevation - height) / slope) + normal * (height - elevation)
    }
    let ball = try floor(ballRaw, elevation: radius + Double(teeMM) / 1000)
    let target = try floor(targetRaw, elevation: 0)
    radiusMeters = simd_length(ball)
    guard radiusMeters > 0.3, radiusMeters < 10, simd_length(target - ball) > 0.25 else {
      throw Issue("Check lens height and choose a farther ground mark.")
    }
    let cosine = simd_dot(simd_normalize(ball), simd_normalize(target - ball))
    angleDegrees = acos(max(-1, min(1, cosine))) * 180 / .pi
  }
}

/// No guessed impact or player-specific labels. The timestamps refer to frames
/// that actually made it through the encoder, not the requested capture rate.
struct FullSwingClock: Codable {
  let seconds: [Double]
  let measuredFPS: Double
  let gapCount: Int

  init(times: [Double], requestedFPS: Int) throws {
    guard let first = times.first, let last = times.last, times.count > 1,
      times.allSatisfy(\.isFinite), requestedFPS > 0
    else {
      throw Issue("Insufficient timing data.")
    }
    let intervals = zip(times.dropFirst(), times).map(-)
    guard intervals.allSatisfy({ $0 > 0 }) else { throw Issue("Frame timestamps out of order.") }
    seconds = times.map { $0 - first }
    measuredFPS = Double(times.count - 1) / (last - first)
    gapCount = intervals.filter { $0 > 1.5 / Double(requestedFPS) }.count
  }

  static func read(_ url: URL, mount: FullSwingMount, capture: CaptureInfo) async throws -> Self {
    let asset = AVURLAsset(url: url)
    guard let track = try await asset.loadTracks(withMediaType: .video).first else {
      throw Issue("Missing video track.")
    }
    let transform = try await track.load(.preferredTransform)
    let rawSize = try await track.load(.naturalSize)
    guard rawSize == CGSize(width: capture.width, height: capture.height),
      transform == mount.transform(height: capture.height)
    else {
      throw Issue("Saved image size or orientation differs from the selected camera.")
    }
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Cannot inspect the recorded video.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Cannot read the video.") }
    var times: [Double] = []
    while let sample = output.copyNextSampleBuffer() {
      // A compressed reader can group several video samples in one buffer.
      for index in 0..<CMSampleBufferGetNumSamples(sample) {
        var timing = CMSampleTimingInfo()
        guard CMSampleBufferGetSampleTimingInfo(sample, at: index, timingInfoOut: &timing) == noErr
        else {
          throw Issue("Missing frame timestamp.")
        }
        if timing.presentationTimeStamp.isNumeric {
          times.append(timing.presentationTimeStamp.seconds)
        }
      }
    }
    guard reader.status == .completed else { throw reader.error ?? Issue("Incomplete video.") }
    return try Self(times: times.sorted(), requestedFPS: capture.fps)
  }
}

/// Gravity available when a movie frame was written. This supports tilt
/// and roll checks only. Sensor delivery can lag behind frame capture.
struct RecordingPoses {
  struct Sample: Codable, Equatable {
    let seconds: Double
    let upRaw: V3?
  }

  static let limit = 4096
  private var saved = [Sample]()
  private var latest: Sample?
  private var spacing = 0.5
  private var lastMotion = -Double.infinity
  private var refreshedAt = -Double.infinity

  mutating func observe(at seconds: Double, up: V3, motionTimestamp: Double?) {
    guard seconds.isFinite, seconds >= 0, seconds > (latest?.seconds ?? -.infinity) else { return }
    // Core Motion and the movie need not share an epoch. Use the motion
    // clock only to detect a stale reading from a stalled sensor.
    if let motionTimestamp, motionTimestamp.isFinite, motionTimestamp > lastMotion {
      lastMotion = motionTimestamp
      refreshedAt = seconds
    }
    let valid = motionTimestamp == lastMotion && seconds - refreshedAt <= 0.2
      && abs(simd_length(up) - 1) < 0.025
    let sample = Sample(seconds: seconds, upRaw: valid ? up : nil)
    latest = sample
    guard seconds - (saved.last?.seconds ?? -.infinity) >= spacing else { return }
    // Keep the first and final frames even on long takes. Never retain a
    // per-frame stream in memory or copy it into the periodic UI updates.
    if saved.count == Self.limit - 1 {
      saved = stride(from: 0, to: saved.count, by: 2).map { saved[$0] }
      spacing *= 2
    }
    saved.append(sample)
  }

  var samples: [Sample]? {
    guard let latest else { return nil }
    return saved.last?.seconds == latest.seconds ? saved : saved + [latest]
  }
}

struct RecordingTiming: Codable {
  private(set) var frames = 0
  private(set) var seconds = 0.0
  private(set) var gaps = 0
  // Absent on older takes. Missing upRaw at a sampled time means no usable gravity.
  var poseSamples: [RecordingPoses.Sample]?

  // Called only for accepted samples, so backpressure and camera gaps both count.
  mutating func append(at offset: Double, fps: Int) {
    if frames > 0 && offset - seconds > 1.5 / Double(fps) { gaps += 1 }
    frames += 1
    seconds = offset
  }

  var elapsed: String {
    let t = Int(seconds)
    return String(format: "%02d:%02d:%02d", t / 3600, (t / 60) % 60, t % 60)
  }
}

struct FullSwingClip: Codable, Identifiable {
  let id: UUID
  var requestedAt: Date
  let club: String
  let mount: FullSwingMount
  var capture: CaptureInfo
  let viewpoint: FullSwingViewpoint?
  let lensCM: Int?
  let teeMM: Int?
  let alignment: FullSwingAlignment?
  let focalPixels: Double
  let upRaw: [Double]
  let configuredReadoutSeconds: Double?
  var interrupted = false
  var mountChanged = false
  var clock: FullSwingClock?
  struct Automatic: Codable {
    let session: UUID
    let sequence: Int
    // Manual keeps belong to this recording session but have no detected impact.
    let detectedAt: Date?
    var offsetSeconds: Double?
    // For a sustained cover, the reveal is a search hint. Retain the
    // interval back to the last visible ball, relative to the same clock.
    var coverSeconds: Double?
    // Set only by the live ball tracker after the locked ball has gone
    // and the exposed mat stays clear. Older clips have no such evidence.
    var observedDeparture: Bool?
    // Microphone peak minus the trigger hint on the capture session clock.
    // The clip stores no waveform, host timestamp or inferred contact label.
    var soundDeltaSeconds: Double?
    // Missing on earlier clips. A fallback is never a measured tee.
    var estimatedTee: Bool?
    var lensReferenceMeters: Double?
    var failure: String?
    var reviewOnly: Bool?
    var ballRaw: Pixel?
    var zone: PortraitZone?
  }
  // Long takes keep exact per-frame times in the movie. Never load the whole
  // session into the single-swing clock, analysis or replay pipeline.
  struct Continuous: Codable {
    // Quick video can omit these. Never write nominal calibration as measured.
    let zone: PortraitZone?
    let lensFeet: Double?
    var timing: RecordingTiming?
    var stopReason: String?
    // The writer reports progress roughly once a second. This is a
    // review bookmark, never a frame-accurate change in calibration.
    var lastProgressBeforeMountChange: Double?
    // Also retained here for readers of the original continuous-take schema.
    var stereoTrial: StereoTrial?
  }
  var continuous: Continuous?

  mutating func markMountChange(recording: Bool, up: V3) {
    // Preview can continue while the writer finishes. A quick video
    // can also start without any motion data.
    guard recording, !mountChanged, continuous == nil || up != .zero else { return }
    mountChanged = true
    capture.groundScan = nil
    capture.stereo?.invalidate("Mount changed during capture.")
    if continuous != nil {
      continuous?.stereoTrial?.invalidated = true
      let progress = continuous?.timing?.seconds ?? 0
      continuous?.lastProgressBeforeMountChange = progress
    }
  }

  var automatic: Automatic?
  var foam: PracticeBall?
  enum ImpactPosition: String, Codable {
    case lead = "Lead side"
    case trail = "Trail-side impact"
  }
  var impactPosition: ImpactPosition?

  var golferID: UUID?

  static func root(for golferID: UUID?) -> URL {
    Store.library(for: golferID).appending(path: "FullSwings", directoryHint: .isDirectory)
  }
  var folder: URL { Self.root(for: golferID).appending(path: id.uuidString, directoryHint: .isDirectory) }
  var movie: URL { folder.appending(path: "swing.mov") }
  var sidecar: URL { folder.appending(path: "capture.json") }

  var manuallyKept: Bool {
    continuous != nil || (impactPosition != nil && automatic == nil)
      || (automatic?.reviewOnly == true && automatic?.detectedAt == nil)
  }

  var archiveTitle: String {
    let position = viewpoint?.position.label ?? mount.rawValue.capitalized
    if continuous != nil {
      return ["Record only", club, position, "\(capture.fps) fps"]
        .filter { !$0.isEmpty }.joined(separator: " · ")
    }
    if impactPosition == .lead, let lens = capture.leadOptics {
      return "\(club) · Lead · \(lens.label)"
    }
    return "\(club) · \(impactPosition?.rawValue ?? mount.rawValue.capitalized)"
  }

  var summary: String {
    if let continuous {
      guard let timing = continuous.timing else { return "Continuous · Check unfinished video" }
      let gaps = timing.gaps > 0 ? " · \(timing.gaps) gaps" : ""
      let bookmark = continuous.lastProgressBeforeMountChange.map {
        String(format: " · Check mount near %.0f s", $0)
      }
      let warning = interrupted || (mountChanged && bookmark == nil) ? " · Check video" : ""
      return "Continuous · \(timing.elapsed) · \(timing.frames) frames" + gaps + warning + (bookmark ?? "")
    }
    guard let clock, let duration = clock.seconds.last else { return "Unverified recording" }
    let timing =
      (foam == nil ? "" : "Foam · ")
      + String(format: "%.1f s · %.1f fps", duration, clock.measuredFPS)
    if manuallyKept { return "Kept video · " + timing }
    if impactPosition != nil && automatic?.reviewOnly == true { return "Review only · " + timing }
    if let automatic {
      let state =
        interrupted || mountChanged || automatic.reviewOnly == true || clock.gapCount > 0
        ? " · Check clip" : ""
      return "Auto #\(automatic.sequence) · " + timing + state
    }
    if interrupted || mountChanged || duration < 4 { return timing + " · Check clip" }
    return clock.gapCount > 0 ? timing + " · \(clock.gapCount) gaps" : timing
  }

  func write() throws {
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .millisecondsSince1970
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    try encoder.encode(self).write(to: sidecar, options: .atomic)
  }

  static func recent(for golferID: UUID? = nil) -> [Self] {
    let root = root(for: golferID)
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .millisecondsSince1970
    let folders =
      (try? FileManager.default.contentsOfDirectory(
        at: root, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? []
    return folders.compactMap { dir -> Self? in
      guard let bytes = try? Data(contentsOf: dir.appending(path: "capture.json")),
        let clip = try? decoder.decode(Self.self, from: bytes),
        clip.golferID == golferID, clip.id.uuidString == dir.lastPathComponent,
        FileManager.default.fileExists(atPath: clip.movie.path)
      else { return nil }
      return clip
    }.sorted { $0.requestedAt > $1.requestedAt }
  }
}

extension FullSwingAlignment {
  /// Shift the measured target by the ball's displacement on the mat. Keeping
  /// the old target pixel fixed would rotate the aim for every replacement.
  func translatedBall(
    to ball: Pixel, up: V3, focal: Double, lensCM: Int, teeMM: Int
  ) throws -> FullSwingAlignment {
    func alignment(_ center: Pixel, _ target: Pixel) throws -> FullSwingAlignment {
      func display(_ p: Pixel) -> Pixel {
        Pixel(1 - (p.y + 0.5) / 540, (p.x + 0.5) / 960)
      }
      return try FullSwingAlignment(
        viewpoint: .trailArm, marks: [display(center), display(target)], up: up,
        focal: focal, lensCM: lensCM, teeMM: teeMM)
    }
    // Revalidate the original observations under the current gravity reading.
    _ = try alignment(ballRaw, targetRaw)
    var sensor = Calibration.initial
    sensor.focal = focal
    let normal = simd_normalize(up)
    let height = Double(lensCM) / 100
    let elevation = radius + Double(teeMM) / 1000
    func intersect(_ p: Pixel, at level: Double) throws -> V3 {
      let ray = sensor.ray(p)
      let slope = simd_dot(ray, normal)
      guard slope < -0.01 else { throw Issue("Both marks must be below the horizon.") }
      return ray * ((level - height) / slope)
    }
    // The two centers have equal elevation, so their difference is horizontal.
    let shift = try intersect(ball, at: elevation) - intersect(ballRaw, at: elevation)
    let target = try intersect(targetRaw, at: 0) + shift
    guard target.z > 0 else { throw Issue("Mark the ball and target again.") }
    return try alignment(ball, sensor.project(target))
  }
}
