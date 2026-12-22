import Accelerate
import AVFoundation
import simd

/// Best-effort diagnostics on the primary lens only. No shot, round or score
/// is created. The recorder owns the sample and never waits for a solver.
final class CameraLabReads {
  private let queue = DispatchQueue(label: "dimple.lab.reads", qos: .userInitiated)
  private let slots = DispatchSemaphore(value: 2)
  private let stream: LabStream
  private let emit: (LabReading) -> Void
  private let guide: (String) -> Void
  private var stopped = false  // capture queue
  private var watch: LabBallWatch
  private var previousGuide = ""

  init(stream: LabStream, setup: LabReadSetup, emit: @escaping (LabReading) -> Void,
    guide: @escaping (String) -> Void) {
    self.stream = stream
    self.emit = emit
    self.guide = guide
    watch = LabBallWatch(stream: stream, setup: setup)
  }

  func receive(_ sample: CMSampleBuffer, up: V3?) {
    guard !stopped, slots.wait(timeout: .now()) == .success else { return }
    // Copy only the downsized Y plane while the sample is borrowed. Never
    // keep a camera pixel buffer alive behind queued detector work.
    let time = sample.presentationTimeStamp.seconds
    let image = sample.imageBuffer.flatMap { Self.luma($0, stream: stream) }
    queue.async { [self] in
      defer { slots.signal() }
      guard let image, time.isFinite else {
        update("Live reads need timed 16:9 camera frames.")
        return
      }
      if let attempt = watch.observe(time: time, image: image, up: up) {
        update("Checking launch…")
        emit(attempt.measure())
      }
      update(watch.guide)
    }
  }

  func finish(_ done: @escaping () -> Void) {
    stopped = true
    queue.async { [self] in
      if let pending = watch.interrupt("Recording ended during the launch.") { emit(pending.measure()) }
      done()
    }
  }

  private func update(_ message: String) {
    guard message != previousGuide else { return }
    previousGuide = message
    guide(message)
  }

  static func luma(_ pixel: CVPixelBuffer, stream: LabStream) -> [UInt8]? {
    guard CVPixelBufferGetWidth(pixel) == stream.width, CVPixelBufferGetHeight(pixel) == stream.height
    else { return nil }
    if stream.width == 1920 { return LiveBall3D.luma(pixel) }
    let format = CVPixelBufferGetPixelFormatType(pixel)
    guard stream.width == 1280, stream.height == 720,
      format == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        || format == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
      CVPixelBufferGetPlaneCount(pixel) == 2,
      CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess else { return nil }
    defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddressOfPlane(pixel, 0) else { return nil }
    var source = vImage_Buffer(data: base, height: 720, width: 1280,
      rowBytes: CVPixelBufferGetBytesPerRowOfPlane(pixel, 0))
    var bytes = [UInt8](repeating: 0, count: 960 * 540)
    let code = bytes.withUnsafeMutableBytes { buffer -> vImage_Error in
      var target = vImage_Buffer(data: buffer.baseAddress, height: 540, width: 960, rowBytes: 960)
      return vImageScale_Planar8(&source, &target, nil, vImage_Flags(kvImageNoFlags))
    }
    guard code == kvImageNoError else { return nil }
    if format == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
      !LiveBall3D.expandVideoRange(&bytes) { return nil }
    return bytes
  }
}

/// A stationary disk at the marked address arms a short, timed observation
/// window. Losing the disk is only a trigger. A launch needs an airborne fit.
struct LabBallWatch {
  let stream: LabStream
  let setup: LabReadSetup
  private(set) var guide = "Place a white ball on the mark."
  private var anchor: SwingSpace?
  private var stableSince: Double?
  private var armed = false
  private var event: Double?
  private var frames = [FlightDetector.Frame]()
  private var previous = -Double.infinity
  private var searchAfter = -Double.infinity

  init(stream: LabStream, setup: LabReadSetup) {
    self.stream = stream
    self.setup = setup
  }

  struct Attempt {
    let event: Double
    let space: SwingSpace
    let frames: [FlightDetector.Frame]
    let issue: String?

    private func miss(_ message: String, centers: Int = 0) -> LabReading {
      LabReading(time: event, mph: nil, elevation: nil, direction: nil, issue: message, centers: centers)
    }

    func measure() -> LabReading {
      if let issue { return miss(issue) }
      guard let detector = FlightDetector.installed else { return miss("Ball detector unavailable.") }
      // Preserve true sensor timestamps at every cadence. This diagnostic
      // bypasses Play's 240 fps input requirement only, keeping fit checks.
      return reading(detector.observe(frames, in: space, readout: 0))
    }

    func reading(_ samples: [SwingObservation]) -> LabReading {
      let assessment = AirborneTrack.assess(samples, in: space)
      if let issue = assessment.issue { return miss(issue.message, centers: samples.count) }
      let result = LiveBall3D(model: LiveBall3D.version, position: .trail, calibration: "Camera test",
        trialID: nil, event: event, readout: 0, space: space, observations: samples,
        airborne: assessment.track, issue: nil)
      guard let launch = result.launch else {
        return miss("Check target direction and the impact frame.", centers: samples.count)
      }
      return LabReading(time: event, mph: launch.mph, elevation: launch.elevation,
        direction: launch.direction, issue: nil, centers: samples.count)
    }
  }

  func geometry(up: V3, center: Pixel) throws -> SwingSpace {
    guard stream.fps >= 60 else { throw Issue("Choose 60 fps or higher for live reads.") }
    guard stream.fieldOfView > 0, stream.fieldOfView < 180 else {
      throw Issue("Lens field of view unavailable.")
    }
    var camera = Calibration.initial
    camera.height = setup.height
    camera.ball = center
    camera.target = setup.target
    camera.up = up
    camera.focal = 480 / tan(stream.fieldOfView * .pi / 360)
    // The manual resolver is independent of the position. The two marks
    // and gravity supply the target axes in unrotated sensor coordinates.
    return try LiveBall3D.Setup(position: .trail, measured: nil, manual: true,
      camera: camera, hasAim: true).resolve()
  }

  func initialGeometry(up: V3) throws -> SwingSpace {
    let initial = try geometry(up: up, center: setup.ball)
    let diameter = 2 * initial.radius * initial.fx / initial.rest.z
    guard (5...65).contains(diameter) else {
      throw Issue("Ball size out of range. Check lens height or reposition the camera.")
    }
    return initial
  }

  private func fit(_ image: [UInt8], in space: SwingSpace, searching: Bool) -> Pixel? {
    let d = 2 * space.radius * space.fx / space.rest.z
    guard let p = space.project(space.rest), (5...65).contains(d) else { return nil }
    func disk(_ seed: Pixel) -> Pixel? {
      guard let found = FlightDetector.restFit(image, center: seed, expected: d),
        abs(found.diameter - d) <= max(2, 0.24 * d) else { return nil }
      return found.center
    }
    if let center = disk(p) { return center }
    guard searching else { return nil }
    // Recover small tap errors while acquiring. After lock never chase
    // another bright object through impact.
    let step = min(5, d * 0.29)
    for ring in 1...min(8, Int(ceil(14 / step))) {
      for x in -ring...ring {
        for y in -ring...ring where abs(x) == ring || abs(y) == ring {
          if let center = disk(Pixel(p.x + Double(x) * step, p.y + Double(y) * step)) { return center }
        }
      }
    }
    return nil
  }

  mutating func interrupt(_ reason: String) -> Attempt? {
    defer {
      guide = reason
      anchor = nil
      armed = false
      event = nil
      stableSince = nil
      frames.removeAll(keepingCapacity: true)
    }
    guard let event, let anchor else { return nil }
    return Attempt(event: event, space: anchor, frames: [], issue: reason)
  }

  mutating func observe(time: Double, image: [UInt8], up: V3?) -> Attempt? {
    guard time.isFinite, time > previous, image.count == 960 * 540 else {
      return interrupt("Check the camera timestamps.")
    }
    let gap = time - previous
    previous = time
    guard let up, abs(simd_length(up) - 1) < 0.025 else {
      return interrupt("Keep the phone steady for live reads.")
    }
    if let anchor, simd_distance(anchor.up, up) > 0.025 {
      return interrupt("Phone moved. Check the ball and target marks.")
    }
    if anchor != nil, gap > 0.027 { return interrupt("Missing frames near the ball.") }
    guard time >= searchAfter else { return nil }
    do {
      if anchor == nil {
        let initial = try initialGeometry(up: up)
        guard let center = fit(image, in: initial, searching: true) else {
          searchAfter = time + 0.1
          return interrupt("Place a white ball on the mark.")
        }
        anchor = try geometry(up: up, center: center)
        stableSince = time
      }
    } catch { return interrupt(error.localizedDescription) }
    guard let anchor, let point = anchor.project(anchor.rest) else { return nil }
    let visible = fit(image, in: anchor, searching: false).map { $0.distance(point) <= 2 } ?? false
    if visible {
      event = nil
      if time - (stableSince ?? time) >= 0.12 { armed = true }
      guide = armed ? "Ball locked. Ready to hit." : "Hold the ball still."
      frames.append((time, image))
      frames.removeFirst(max(0, frames.count - 4))
      return nil
    }
    guard armed else { return interrupt("Place a white ball on the mark.") }
    let start = event ?? time
    event = start
    frames.append((time, image))
    guard frames.count <= 36 else { return interrupt("Check the camera frame rate.") }
    guard time - start >= 0.10 else { return nil }
    let burst: [FlightDetector.Frame] = frames.map { ($0.time - start, $0.luma) }
    let result = Attempt(event: start, space: anchor, frames: burst, issue: nil)
    _ = interrupt("Replace the ball on the mark.")
    searchAfter = time + 0.3
    return result
  }
}
