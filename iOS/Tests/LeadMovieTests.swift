#if DEBUG && targetEnvironment(simulator) && DIMPLE_LEAD_MOVIE
import Accelerate
import AVFoundation
import XCTest
import simd

@testable import SwingScope

/// Explicitly enabled by the operator. See docs/LEAD-MOVIE.md.
/// Every decoded frame goes through one StrikeProcessor in original PTS order.
final class LeadMovieTests: XCTestCase {
  private struct Request: Decodable {
    let input, output: String
    let acknowledgeArchivedPose: Bool?
    let saveBurstLimit: Int?
  }

  // Read one registration only. No shot windows, ball positions or reviewed
  // events are accepted as inputs. Frame counts are checked after decoding.
  private struct Recording: Decodable {
    struct Stream: Decodable {
      struct Timing: Codable { let frames, gaps: Int; let seconds: Double }
      let timing: Timing
      let zone: PortraitZone
    }
    let id: UUID
    let club: String
    let mount: FullSwingMount
    let viewpoint: FullSwingViewpoint
    let capture: CaptureInfo
    let continuous: Stream
    let focalPixels: Double
    let upRaw: [Double]
    let lensCM, teeMM: Int
    let foam: PracticeBall?
    let mountChanged: Bool
  }

  private struct Setup {
    let pose: SIMD2<Double>
    let optics: LeadOptics
    let aim: StrikeProcessor.Aim
    let ground: StrikeGround
    let rejection: String?

    init(_ take: Recording, radius: Int) throws {
      let c = take.capture, zone = take.continuous.zone
      guard take.viewpoint == .lead, take.mount == .landscape, !c.demo, take.foam == nil,
        c.width == 1920, c.height == 1080, c.fps == 240, take.upRaw.count == 3,
        zone.valid, let line = zone.targetLine else { throw Issue("Expected a continuous 1× Lead take with a target line.") }
      let raw = V3(take.upRaw[0], take.upRaw[1], take.upRaw[2])
      guard take.mount.orientedForVideo(raw) else { throw Issue("Invalid recorded gravity or mounting direction.") }
      let up = simd_normalize(raw)
      pose = SIMD2(atan2(-up.z, hypot(up.x, up.y)), atan2(up.x, up.y)) * (180 / Double.pi)
      let f = take.focalPixels / 2
      optics = c.leadOptics ?? LeadOptics(isUltraWide: false, width: c.width, height: c.height,
        fps: c.fps, fx: f, fy: f, cx: 479.5, cy: 269.5, focalSource: .format,
        formatFOV: 360 / .pi * atan(480 / f), distortionCorrection: false)
      guard !optics.isUltraWide, optics.width == c.width, optics.height == c.height,
        optics.fps == c.fps, (30..<90).contains(optics.fieldOfView),
        c.leadOptics != nil || c.camera == "Back Camera" else { throw Issue(MainCameraOptics.leadRequirement) }
      let placement = StrikeProcessor.Placement(lensCM: take.lensCM, teeMM: take.teeMM,
        first: line.nearRaw, second: line.farRaw)
      aim = StrikeProcessor.Aim(x: zone.center.x, y: zone.center.y,
        direction: line.farRaw.x > line.nearRaw.x ? 1 : -1, zoneRadius: radius,
        club: take.club.isEmpty ? nil : take.club, sessionID: take.id,
        placement: placement, nativeFlight: true, archiveVideo: true,
        flexibleLead: LeadPlayTracker.linked && LeadPlayTracker.ready)
      guard let projection = StrikeGround(aim: aim, fov: optics.fieldOfView, tilt: pose.x,
        roll: pose.y, close: false, leadOptics: optics) else { throw Issue("Cannot project the recorded setup.") }
      ground = projection
      rejection = StrikeProcessor.alignment(tilt: pose.x, roll: pose.y, flexibleLead: aim.allowsFlexibleLead(optics))
    }
  }

  // Match StrikeCamera.downsample and its borrowed planar camera buffers.
  // AVAssetReader owns the pixel buffer until the end of this callback.
  private final class Sensor {
    private var preview = [UInt8](repeating: 0, count: 960 * 540)
    private var scratch = [UInt8]()

    func observe(_ pixel: CVPixelBuffer, format: OSType, time: Double, setup: Setup,
      capture: CaptureInfo, config: StrikeConfig, processor: StrikeProcessor
    ) throws -> StrikeProcessor.Update? {
      guard CVPixelBufferGetPixelFormatType(pixel) == format, CVPixelBufferGetPlaneCount(pixel) == 2,
        CVPixelBufferGetWidthOfPlane(pixel, 0) == 1920, CVPixelBufferGetHeightOfPlane(pixel, 0) == 1080,
        CVPixelBufferGetWidthOfPlane(pixel, 1) == 960, CVPixelBufferGetHeightOfPlane(pixel, 1) == 540,
        CVPixelBufferLockBaseAddress(pixel, .readOnly) == kCVReturnSuccess
      else { throw Issue("Invalid 1080p camera buffer at \(time).") }
      defer { CVPixelBufferUnlockBaseAddress(pixel, .readOnly) }
      guard let y = CVPixelBufferGetBaseAddressOfPlane(pixel, 0),
        let uv = CVPixelBufferGetBaseAddressOfPlane(pixel, 1) else { throw Issue("Missing camera planes.") }
      let pitch = CVPixelBufferGetBytesPerRowOfPlane(pixel, 0)
      var source = vImage_Buffer(data: y, height: 1080, width: 1920, rowBytes: pitch)
      let chroma = StrikeProcessor.Chroma(bytes: uv.assumingMemoryBound(to: UInt8.self),
        width: 960, height: 540, pitch: CVPixelBufferGetBytesPerRowOfPlane(pixel, 1),
        sensorLuma: UnsafePointer(y.assumingMemoryBound(to: UInt8.self)), sensorPitch: pitch)
      let (aim, revision, _, _) = config.snapshot()
      let update = try preview.withUnsafeMutableBufferPointer { pixels -> StrikeProcessor.Update? in
        var dest = vImage_Buffer(data: pixels.baseAddress!, height: 540, width: 960, rowBytes: 960)
        if scratch.isEmpty {
          let count = vImageScale_Planar8(&source, &dest, nil, vImage_Flags(kvImageGetTempBufferSize))
          guard count >= 0 else { throw Issue("Invalid vImage scratch size.") }
          scratch = [UInt8](repeating: 0, count: max(1, count))
        }
        let status = scratch.withUnsafeMutableBytes {
          vImageScale_Planar8(&source, &dest, $0.baseAddress, vImage_Flags(kvImageNoFlags))
        }
        guard status == kvImageNoError else { throw Issue("Cannot scale trigger image.") }
        return processor.observe(luma: UnsafePointer(pixels.baseAddress!), width: 960, height: 540,
          stride: 960, time: time, fov: setup.optics.fieldOfView, tilt: setup.pose.x, roll: setup.pose.y,
          aim: aim, revision: revision, exposure: capture.exposure, chroma: chroma, leadOptics: setup.optics,
          iso: capture.iso, exposureOffset: capture.exposureOffset, inZone: setup.ground.contains)
      }
      guard config.noteFrame(revision: revision, collecting: processor.collectingFlight,
        committed: update?.burst != nil) else { throw Issue("Unexpected change of aim.") }
      return update
    }
  }

  private final class Report {
    let directory: URL
    let saveLimit: Int
    private let file: FileHandle
    private let start = ProcessInfo.processInfo.systemUptime
    var frames = 0, gaps = 0, nominalIntervals = 0, bursts = 0, reviews = 0, launches = 0
    var saved = 0, saveFailures = 0, missingNative = 0, observations = 0, lockedUpdates = 0
    var decodeSeconds = 0.0, sensorSeconds = 0.0, analysisSeconds = 0.0, saveSeconds = 0.0
    var overBudget = 0, longestSensorSeconds = 0.0
    var first: Double?, last: Double?
    private var state: String?, stateStart = 0.0

    init(_ request: Request) throws {
      saveLimit = request.saveBurstLimit ?? 0
      guard request.output.hasPrefix("/"), (0...48).contains(saveLimit) else {
        throw Issue("Provide a new absolute output directory and a burst limit from 0 to 48.")
      }
      directory = URL(fileURLWithPath: request.output, isDirectory: true)
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false)
      let path = directory.appendingPathComponent("live.jsonl")
      try Data().write(to: path, options: .withoutOverwriting)
      file = try FileHandle(forWritingTo: path)
    }
    deinit { try? file.close() }

    func emit(_ kind: String, _ values: [String: Any]) throws {
      var row = values
      row["kind"] = kind
      row["frame"] = frames
      row["pts"] = last
      var data = try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
      data.append(10)
      try file.write(contentsOf: data)
    }

    func tick(_ time: Double) throws {
      guard time.isFinite, last.map({ time > $0 }) ?? true else { throw Issue("Invalid or unordered movie PTS.") }
      let dt = time - (last ?? time)
      if first == nil { first = time }
      last = time
      frames += 1
      if (0.0039...0.0046).contains(dt) { nominalIntervals += 1 }
      if dt > 1.5 / 240 {
        gaps += 1
        try emit("gap", ["elapsed": dt, "processorReset": dt > 0.025])
      }
    }

    func record(_ update: StrikeProcessor.Update, time: Double) throws {
      if update.ball != nil { lockedUpdates += 1 }
      let next = update.ball != nil ? "locked" : (update.detected == nil ? "search" : "candidate")
      if state != next {
        var row: [String: Any] = ["state": next]
        if let state { row["previous"] = state; row["previousSeconds"] = time - stateStart }
        row["ball"] = (update.ball ?? update.detected).map(LeadMovieTests.sample)
        row["placementError"] = update.placementError
        try emit("state", row)
        state = next
        stateStart = time
      }
      if let review = update.reviewTime {
        reviews += 1
        try emit("review", ["reviewTime": review])
      }
    }

    func progress(done: Bool = false) throws {
      var row: [String: Any] = ["frames": frames, "firstPTS": first ?? 0, "lastPTS": last ?? 0,
        "gapsOver1p5Frames": gaps, "nominalIntervals": nominalIntervals, "lockedUpdates": lockedUpdates,
        "bursts": bursts, "reviews": reviews, "launches": launches, "observations": observations,
        "missingNative": missingNative, "saved": saved, "saveFailures": saveFailures]
      row["wallSeconds"] = ProcessInfo.processInfo.systemUptime - start
      row["decodeSeconds"] = decodeSeconds
      row["sensorSeconds"] = sensorSeconds
      row["sensorFramesOverBudget"] = overBudget
      row["maxSensorSeconds"] = longestSensorSeconds
      row["analysisSeconds"] = analysisSeconds
      row["saveSeconds"] = saveSeconds
      try emit(done ? "summary" : "progress", row)
      try file.synchronize()
      print("Lead movie \(frames) frames, \(bursts) bursts, \(launches) launches, \(overBudget) sensor overruns.")
    }
  }

  private static func sample(_ ball: StrikeSample) -> [String: Double] {
    ["x": ball.x, "y": ball.y, "diameter": ball.diameter, "time": ball.time]
  }

  private func json<T: Encodable>(_ value: T?) throws -> Any {
    guard let value else { return NSNull() }
    return try JSONSerialization.jsonObject(with: JSONEncoder().encode(value), options: .fragmentsAllowed)
  }

  private func measure(_ incoming: StrikeCapture, limited: Bool, report: Report) throws {
    let start = ProcessInfo.processInfo.systemUptime
    var burst = incoming
    burst.videoRangeLuma = limited
    let attempt = StrikeAttempt.fromCamera(burst, manual: true, opticalEnabled: false)
    burst = attempt.burst
    let live = try XCTUnwrap(burst.live3D)
    report.analysisSeconds += ProcessInfo.processInfo.systemUptime - start
    report.bursts += 1
    report.observations += live.observations.count
    if attempt.launch != nil { report.launches += 1 }
    if !burst.hasNativeLead { report.missingNative += 1 }
    var row: [String: Any] = ["index": report.bursts, "id": burst.id.uuidString, "event": live.event,
      "departure": burst.departure, "times": burst.frames.map(\.time), "hasNativeLead": burst.hasNativeLead,
      "samples": burst.samples.map(Self.sample), "saved": false]
    row["rest"] = burst.samples.first.map(Self.sample)
    row["leadTriggerTime"] = try json(burst.leadTriggerTime)
    row["live"] = try json(live)
    row["launch"] = try json(attempt.launch)
    row["replay"] = try json(attempt.leadReplay)
    row["replayHead"] = attempt.replayHead.map(Self.sample)
    row["spin"] = try json(attempt.spin)
    if let flight = attempt.flight {
      row["flight"] = ["carryYards": flight.carryYards, "sideYards": flight.sideYards,
        "peakFeet": flight.peakFeet, "landingAngle": flight.landingAngle]
    }
    if report.bursts <= report.saveLimit {
      let began = ProcessInfo.processInfo.systemUptime
      do {
        try burst.save(in: report.directory.appendingPathComponent("bursts"), readings: attempt.readings)
        report.saved += 1
        row["saved"] = true
      } catch {
        report.saveFailures += 1
        row["saveError"] = error.localizedDescription
      }
      report.saveSeconds += ProcessInfo.processInfo.systemUptime - began
    }
    try report.emit("burst", row)
  }

  func testContinuousLead() async throws {
    let checkout = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent()
    let requestFile = checkout.appendingPathComponent("private/lead-movie/request.json")
    try XCTSkipUnless(FileManager.default.fileExists(atPath: requestFile.path), "No private Lead movie request.")
    let decoder = JSONDecoder()
    let request = try decoder.decode(Request.self, from: Data(contentsOf: requestFile))
    guard request.input.hasPrefix("/") else { throw Issue("Provide an absolute input directory.") }
    let source = URL(fileURLWithPath: request.input, isDirectory: true)
    let take = try decoder.decode(Recording.self, from: Data(contentsOf: source.appendingPathComponent("capture.json")))
    let radius = await MainActor.run { StrikeMonitor.zoneRadius }
    let setup = try Setup(take, radius: radius)
    let acknowledge = setup.rejection != nil && request.acknowledgeArchivedPose == true
    let blocked = setup.rejection != nil && !acknowledge
    let trigger = RTXPack.temporalDirectory.flatMap { try? RTXTrigger(directory: $0, view: "lead") }
      .map { net in StrikeProcessor.LeadTrigger(update: { net.update(rgb: $0) }, reset: { net.reset() }) }
    let processor = acknowledge
      ? StrikeProcessor(archivedLead: take.id, at: setup.pose, leadTrigger: trigger)
      : StrikeProcessor(leadTrigger: trigger)
    let config = StrikeConfig()
    config.set(setup.aim)
    let sensor = Sensor()
    let asset = AVURLAsset(url: source.appendingPathComponent("swing.mov").resolvingSymlinksInPath())
    let tracks = try await asset.loadTracks(withMediaType: .video)
    guard tracks.count == 1, let track = tracks.first else { throw Issue("Expected a single video track.") }
    let formats = try await track.load(.formatDescriptions)
    let description = try XCTUnwrap(formats.first)
    let full = CMFormatDescriptionGetExtension(description,
      extensionKey: kCMFormatDescriptionExtension_FullRangeVideo) as? Bool == true
    let format = full ? kCVPixelFormatType_420YpCbCr8BiPlanarFullRange : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    let reader = try AVAssetReader(asset: asset)
    let output = AVAssetReaderTrackOutput(track: track,
      outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: format])
    output.alwaysCopiesSampleData = false
    guard reader.canAdd(output) else { throw Issue("Cannot decode the recorded sensor planes.") }
    reader.add(output)
    guard reader.startReading() else { throw reader.error ?? Issue("Cannot start decoding.") }
    defer { if reader.status == .reading { reader.cancelReading() } }

    let report = try Report(request)
    let metadata: [String: Any] = ["mountChanged": take.mountChanged, "recording": take.id.uuidString,
      "lensCM": take.lensCM, "teeMM": take.teeMM, "upRaw": take.upRaw,
      "continuous": ["timing": try json(take.continuous.timing), "zone": try json(take.continuous.zone)]]
    try report.emit("setup", ["metadata": metadata, "tilt": setup.pose.x, "roll": setup.pose.y,
      "x": setup.aim.x, "y": setup.aim.y, "zoneRadius": radius, "direction": setup.aim.direction,
      "productionAlignmentFailure": try json(setup.rejection), "productionCouldArmAtFixedPose": setup.rejection == nil,
      "poseAcknowledgedInDiagnosticOnly": acknowledge, "perFrameMotionAvailable": false,
      "manual": true, "optics": try json(setup.optics), "pixelFormat": full ? "420f" : "420v",
      "saveCap": report.saveLimit, "detectorAvailable": FlightDetector.installed != nil,
      "temporalTrigger": trigger != nil, "opticalSpin": false,
      "fieldTracker": LeadPlayTracker.linked && setup.aim.direction == 1,
      "fieldTrackerReady": LeadPlayTracker.linked && LeadPlayTracker.ready])
    let clock = ProcessInfo.processInfo
    while try autoreleasepool(invoking: { () throws -> Bool in
      let readStart = clock.systemUptime
      guard let sample = output.copyNextSampleBuffer() else { return false }
      report.decodeSeconds += clock.systemUptime - readStart
      guard let pixel = CMSampleBufferGetImageBuffer(sample) else { throw Issue("Missing video sample.") }
      let time = CMSampleBufferGetPresentationTimeStamp(sample).seconds
      try report.tick(time)
      let sensorStart = clock.systemUptime
      let update = try sensor.observe(pixel, format: format, time: time, setup: setup,
        capture: take.capture, config: config, processor: processor)
      let elapsed = clock.systemUptime - sensorStart
      report.sensorSeconds += elapsed
      report.longestSensorSeconds = max(report.longestSensorSeconds, elapsed)
      if elapsed > 1.0 / 240 { report.overBudget += 1 }
      if let update {
        try report.record(update, time: time)
        if let burst = update.burst {
          config.set(nil)
          config.received()
          try measure(burst, limited: !full, report: report)
          config.set(setup.aim)
        }
      }
      if report.frames % 10_000 == 0 { try report.progress() }
      return true
    }) {}
    guard reader.status == .completed else { throw reader.error ?? Issue("Movie read interrupted.") }
    try report.progress(done: true)
    XCTAssertEqual(report.frames, take.continuous.timing.frames)
    XCTAssertGreaterThan(report.nominalIntervals, report.frames / 2, "Expected nominal 240 Hz sensor PTS.")
    XCTAssertEqual(report.missingNative, 0)
    XCTAssertEqual(report.saveFailures, 0)
    XCTAssertEqual(report.saved, min(report.bursts, report.saveLimit))
    if blocked {
      XCTAssertEqual(report.lockedUpdates, 0)
      XCTAssertEqual(report.bursts, 0)
      XCTAssertEqual(report.reviews, 0)
    } else {
      XCTAssertNotNil(FlightDetector.installed, "Stage verified Main weights before assessing launch coverage.")
      XCTAssertTrue(LeadPlayTracker.ready, "The field tracker must match its pinned parameters.")
      XCTAssertNotNil(SpinModels.current, "Stage the spin model before assessing flight coverage.")
    }
  }

  func testPoseConsentIsBoundToOneManualRegistration() {
    let id = UUID(), pose = SIMD2(31.0, 9.0)
    let placement = StrikeProcessor.Placement(lensCM: 110, teeMM: 0,
      first: Pixel(200, 250), second: Pixel(530, 250))
    var aim = StrikeProcessor.Aim(x: 300, y: 250, direction: 1,
      sessionID: id, placement: placement, nativeFlight: true)
    XCTAssertNotNil(StrikeProcessor.alignment(tilt: pose.x, roll: pose.y))
    var image = [UInt8](repeating: 55, count: 960 * 540)
    for y in 240...260 {
      for x in 290...310 where hypot(Double(x - 300), Double(y - 250)) < 9 {
        image[960 * y + x] = 222
      }
    }
    // The tracker can see the stationary ball even when arming is refused.
    // Exercise the actual update instead of testing just the alignment text.
    func armed(_ processor: StrikeProcessor, from start: Int, tilt: Double) -> Bool {
      var last: StrikeProcessor.Update?
      for i in start..<(start + 26) {
        let update = image.withUnsafeBufferPointer { pixels in
          processor.observe(luma: pixels.baseAddress!, width: 960, height: 540, stride: 960,
            time: Double(i) / 240, fov: 65, tilt: tilt, roll: pose.y, aim: aim, revision: start)
        }
        if let update { last = update }
      }
      XCTAssertNotNil(last?.detected)
      return last?.ball != nil
    }
    let archive = StrikeProcessor(archivedLead: id, at: pose, leadTrigger: nil)
    XCTAssertFalse(armed(StrikeProcessor(), from: 0, tilt: pose.x))
    XCTAssertTrue(armed(archive, from: 0, tilt: pose.x))
    XCTAssertFalse(armed(archive, from: 26, tilt: pose.x + 1))
    aim.sessionID = UUID()
    XCTAssertFalse(armed(archive, from: 52, tilt: pose.x))
  }
}

extension LeadMovieTests {
  @MainActor func testBoxRTX() async throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("private/lead-rtx", isDirectory: true).resolvingSymlinksInPath()
    let cases = root.appendingPathComponent("cases.json")
    try XCTSkipUnless(FileManager.default.fileExists(atPath: cases.path), "No private Lead RTX cases.")
    let specs = try JSONDecoder().decode([BoxSensorInput.Spec].self, from: Data(contentsOf: cases))
    guard !specs.isEmpty, specs.allSatisfy({ !$0.id.isEmpty }), Set(specs.map(\.id)).count == specs.count
    else { throw Issue("Expected at least one case with unique, nonempty IDs.") }
    guard LeadPlayTracker.linked, LeadPlayTracker.ready, FlightDetector.installed != nil, SpinModels.current != nil
    else { throw Issue("Build with the private Lead tracker, flight and spin models.") }
    let output = root.appendingPathComponent("results-\(UUID().uuidString).jsonl")
    try Data().write(to: output, options: .withoutOverwriting)
    let file = try FileHandle(forWritingTo: output)
    defer { try? file.close() }
    for spec in specs {
      var row: [String: Any] = [
        "id": spec.id, "format": spec.format, "pitch_deg": spec.pitch_deg, "roll_deg": spec.roll_deg,
        "focal": spec.focal, "stationary": spec.stationary == true, "calibrated": false,
        "armed": false, "ready": false, "triggered": false, "saved": false, "reopened": false,
        "launch": NSNull(), "flight": NSNull(), "spin": NSNull(), "issue": NSNull()
      ]
      let wall = ProcessInfo.processInfo.systemUptime
      do {
        let input = try BoxSensorInput(spec, root: root)
        try await playRTX(input, row: &row)
      } catch {
        row["stage"] = "harness_error"
        row["error"] = error.localizedDescription
        XCTFail("\(spec.id): \(error)")
      }
      row["wall_s"] = ProcessInfo.processInfo.systemUptime - wall
      var data = try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys])
      data.append(10)
      try file.write(contentsOf: data)
      print("BOX \(spec.id) \(row["stage"] ?? "?")")
    }
    try file.synchronize()
    try (output.path + "\n").write(to: root.appendingPathComponent("latest.txt"), atomically: true, encoding: .utf8)
    print("Lead RTX \(specs.count) cases, \(output.path)")
  }

  @MainActor private func playRTX(_ input: BoxSensorInput, row: inout [String: Any]) async throws {
    let spec = input.spec, who = UUID()
    let library = Store.library(for: who)
    guard !FileManager.default.fileExists(atPath: library.path) else { throw Issue("Test library already exists.") }
    let key = "box-replay-" + who.uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: key))
    let club = spec.club ?? "7 iron"
    guard ClubBag.valid(club) else { throw Issue("Invalid club label.") }
    let monitor = StrikeMonitor(regulation: true, leadClub: club, golferID: who, defaults: defaults, boxSetup: true)
    let camera = monitor.boxReplayCamera
    let state = Session(golferID: who)
    let previous = UserDefaults.standard.object(forKey: GameCamera.preferenceKey)
    defer {
      monitor.stop()
      UserDefaults.standard.set(previous, forKey: GameCamera.preferenceKey)
      UserDefaults.standard.removePersistentDomain(forName: key)
      // This library is unique to this case in the private simulator.
      if library.lastPathComponent == who.uuidString && library.deletingLastPathComponent().lastPathComponent == "Golfers" {
        try? FileManager.default.removeItem(at: library)
      }
    }
    try camera.prepareBoxSensor(input)
    monitor.start()
    if monitor.teeMM != (spec.tee_mm ?? 0) {
      guard monitor.setTeeHeight(spec.tee_mm ?? 0) else { throw Issue("Unable to set the requested tee height.") }
    }
    row["tee_mm"] = monitor.teeMM
    row["club"] = club
    row["input_frames"] = input.frameCount
    row["address_frame"] = spec.address_frame ?? 0
    let period = 1.0 / 240
    let setupStart = ProcessInfo.processInfo.systemUptime
    let block = 20
    var offset = 0, maxCount = 0
    var history = [[String: Any]]()
    let still = Array(repeating: spec.address_frame ?? 0, count: block)
    var savedID: UUID?
    // Pace the six-frame setup against the real monotonic clock. The
    // monitor rejects stale/future probes using that clock in production.
    for _ in 0..<(spec.warmup_blocks ?? 22) {
      let due = setupStart + Double(offset + block - 1) * period
      let wait = due - ProcessInfo.processInfo.systemUptime
      if wait > 0 { try await Task.sleep(nanoseconds: UInt64(wait * 1e9)) }
      try await camera.replayBoxBlock(input, indices: still, start: setupStart, offset: offset)
      input.pacingLag = max(input.pacingLag, ProcessInfo.processInfo.systemUptime - due)
      offset += block
      maxCount = max(maxCount, monitor.ballSetupCount)
      var point: [String: Any] = ["n": offset, "stable": monitor.ballSetupCount, "prompt": monitor.boxPrompt,
        "calibrated": monitor.ballCalibrated, "watching": monitor.watching, "ready": monitor.ready]
      point["issue"] = monitor.setupIssue
      point["detection"] = monitor.update?.detected.map(Self.sample)
      point["lock"] = monitor.update?.ball.map(Self.sample)
      history.append(point)
      if monitor.boxCanStart && !monitor.watching {
        try CaptureReadiness.live()
        let round = try state.startImpact(.strike, map: .shotLab, options: nil, resume: nil)
        monitor.setSessionID(round.id)
        monitor.onSavedImpact = { attempt in
          let shot = try state.saveImpact(attempt, in: round)
          savedID = shot.id
        }
        monitor.setWatching(true)
        row["armed"] = monitor.watching
        row["arm_s"] = Double(offset) * period
      }
      if monitor.ready || monitor.count > 0 { break }
    }
    row["setup"] = history
    row["seed_reports"] = input.seedReports
    row["native_contours"] = input.validContours
    row["probe_history"] = input.probeHistory
    row["calibrated"] = monitor.ballCalibrated
    row["camera_relative"] = monitor.cameraRelative
    row["extended"] = monitor.extendedLead
    row["max_stable"] = monitor.ballCalibrated ? 6 : maxCount
    row["height_m"] = monitor.stereo?.heightMeters
    row["box_prompt"] = monitor.boxPrompt
    row["setup_note"] = monitor.ballSetupNote
    row["max_pacing_lag_s"] = input.pacingLag
    row["warmup_frames"] = offset
    row["ready"] = monitor.ready
    row["triggered"] = monitor.count > 0
    row["stage"] = monitor.ballCalibrated ? "lock" : (input.seedReports > 0 ? "calibration" : "acquisition")
    row["setup_issue"] = monitor.setupIssue
    if let seed = input.lastSeed { row["seed"] = [seed.x, seed.y] }
    if monitor.count > 0 {
      row["stage"] = "false_start"
      throw Issue("A shot triggered on stationary setup.")
    }
    guard monitor.ready else { return }
    row["ready_s"] = Double(offset) * period
    row["lock"] = monitor.update?.ball.map(Self.sample)
    let clipStart = setupStart + Double(offset) * period
    row["clip_t0"] = clipStart
    var indices = spec.stationary == true ? Array(repeating: spec.address_frame ?? 0, count: input.frameCount)
      : Array(0..<input.frameCount)
    if let n = spec.hold_tail, let last = indices.last { indices += Array(repeating: last, count: n) }
    row["tail_frames"] = spec.hold_tail ?? 0
    // Sensor data is passed in chronological order. Camera and monitor run
    // on their own queues. The shot's PTS are independent of simulator speed.
    var fed = 0
    while fed < indices.count {
      let end = min(fed + 4, indices.count)
      try await camera.replayBoxBlock(input, indices: Array(indices[fed..<end]), start: setupStart, offset: offset + fed)
      fed = end
    }
    row["frames_fed"] = fed
    row["count"] = monitor.count
    row["triggered"] = monitor.count > 0
    row["collecting"] = monitor.captureLocked
    row["final_prompt"] = monitor.boxPrompt
    row["stage"] = spec.stationary == true ? "stationary" : "trigger"
    guard monitor.count > 0 else { return }
    let deadline = ProcessInfo.processInfo.systemUptime + 45
    while monitor.processing && ProcessInfo.processInfo.systemUptime < deadline {
      try await Task.sleep(nanoseconds: 10_000_000)
    }
    guard !monitor.processing, let attempt = monitor.attempt else { throw Issue("Analysis did not complete.") }
    let burst = attempt.burst
    row["burst_frames"] = burst.frames.count
    row["burst_times"] = burst.frames.map(\.time)
    row["samples"] = burst.samples.map(Self.sample)
    guard burst.frames.indices.contains(burst.departure) else { throw Issue("Missing departure frame.") }
    row["departure_frame"] = (burst.frames[burst.departure].time - clipStart) * 240
    row["live"] = try json(burst.live3D)
    row["issue"] = burst.live3D?.issue
    row["observations"] = burst.live3D?.observations.count
    row["launch"] = try json(attempt.launch)
    row["spin"] = try json(attempt.spin)
    row["delivery"] = try json(attempt.horizontalDelivery)
    row["replay"] = try json(attempt.leadReplay)
    row["replay_head"] = attempt.replayHead.map(Self.sample)
    row["lead_head_frames"] = attempt.leadReplay?.frames.filter { $0.head != nil }.count
    row["lead_shaft_frames"] = attempt.leadReplay?.frames.filter { $0.shaftDegrees != nil }.count
    row["club_mph"] = attempt.leadReplay?.clubMPH
    row["attack_deg"] = attempt.leadReplay?.attackDegrees
    row["path_deg"] = attempt.leadReplay?.pathDegrees
    row["face_deg"] = attempt.leadReplay?.faceFit?.yawDegrees
    row["toe_mm"] = attempt.leadReplay?.faceFit?.toeMM
    row["high_mm"] = attempt.leadReplay?.faceFit?.highMM
    if let t = attempt.leadReplay?.impactSeconds { row["impact_frame"] = (t - clipStart) * 240 }
    if let flight = attempt.flight {
      row["flight"] = ["carryYards": flight.carryYards, "sideYards": flight.sideYards, "peakFeet": flight.peakFeet,
        "landingAngle": flight.landingAngle, "seconds": flight.seconds, "usedOpticalSpin": flight.usedOpticalSpin] as [String: Any]
      row["flight_engine"] = flight.engine
      row["total_yards"] = flight.totalYards
    }
    row["save_status"] = monitor.saveStatus
    row["saved"] = !monitor.saveFailed && savedID == burst.id
    guard !monitor.saveFailed, savedID == burst.id else { throw Issue("Save failed: " + monitor.saveStatus) }
    let dir = library.appendingPathComponent("Strike").appendingPathComponent(burst.id.uuidString)
    let saved = try SavedImpact.load(dir, name: "Strike")
    let (frames, trace) = try saved.playback()
    let reopened = try XCTUnwrap(Store.list(for: who).first { $0.id == burst.id })
    let nativeOK = frames.count == burst.frames.count * 1920 * 1080
    row["native_playback"] = nativeOK
    row["reopened"] = true
    row["stored_status"] = saved.reading
    row["stored_camera_relative"] = trace.cameraRelative && reopened.capture.cameraRelative == true
    row["stored_fps"] = reopened.capture.fps
    row["stored_launch"] = try json(reopened.analysis?.launch)
    row["stored_carry"] = reopened.rangeFlight?.carryYards
    row["stage"] = attempt.flight != nil ? "flight" : (attempt.launch != nil ? "launch" : "no_read")
    XCTAssertTrue(nativeOK, spec.id)
    XCTAssertTrue(trace.cameraRelative && reopened.capture.cameraRelative == true, spec.id)
    XCTAssertEqual(reopened.capture.fps, 240, spec.id)
    XCTAssertEqual(reopened.analysis?.launch?.mph, attempt.launch?.mph, spec.id)
    XCTAssertEqual(reopened.rangeFlight?.carryYards, attempt.flight?.carryYards, spec.id)
    // Join the same optional review job as the app before removing this
    // case's library. A missing 3D review is separate from a missing launch.
    do {
      let source = SwingSource.burst(saved)
      let review = try await SwingArchive.shared.review(source)
      XCTAssertEqual(review.shotID, burst.id)
      row["review_3d"] = source.read()?.shotID == burst.id
      row["review_ball_points"] = review.ballObservations.count
      row["review_head_points"] = review.headObservations.count
    } catch {
      row["review_3d"] = false
      row["review_issue"] = error.localizedDescription
    }
    try state.exitImpact(finish: true)
  }
}
#endif
