import AVFoundation
import QuickLook
import SwiftUI
import simd

/// Preserve the entered precision for tee clearance. Existing projection and
/// clip formats use the nearest whole centimeter.
struct PortraitLensHeight: Equatable {
  static let key = "Dimple.behindLensFeet"
  static let metersPerFoot = 0.3048
  let feet: Double
  var meters: Double { feet * Self.metersPerFoot }
  var centimeters: Int { Int((meters * 100).rounded()) }
  var display: String { feet.formatted(.number.precision(.fractionLength(0...3))) }

  init?(feet: Double) {
    // Endpoints round to the existing 30–160 cm calibration bounds.
    guard (0.98...5.25).contains(feet) else { return nil }
    self.feet = feet
  }

  init?(_ input: String) {
    let value = input.trimmingCharacters(in: .whitespacesAndNewlines)
      .replacingOccurrences(of: ",", with: ".")
    guard value.range(of: #"^[0-9]+([.][0-9]{1,3})?$"#, options: .regularExpression) != nil,
      let feet = Double(value) else { return nil }
    self.init(feet: feet)
  }
}

/// Keep legacy portrait setup and club presets readable. A resumed round
/// always uses the ball with which it started.
struct PortraitSetup: Codable {
  let club: String
  let useFoam: Bool
  let profile: PracticeBall

  static let setupKey = "Dimple.portraitEquipment.v1"
  static func equipmentKey(for golferID: UUID?) -> String {
    golferID.map { setupKey + "." + $0.uuidString } ?? setupKey
  }

  // Record-only labels never select a scoring model. Guest Behind retains
  // its own last club, independent of the older horizontal preference.
  static func clubKey(for golferID: UUID?, recordOnly: Bool) -> String {
    let key = ClubBag.key(for: golferID)
    if recordOnly { return key + ".video" }
    return golferID == nil ? key + ".behind" : key
  }

  struct Equipment: Codable {
    var club: String?
    var lens: Int
    var heights: [String: Int]
    var foam: PracticeBall?
    var low: Bool
  }

  static func equipment(in defaults: UserDefaults, golferID: UUID? = nil) -> Equipment? {
    guard let data = defaults.data(forKey: equipmentKey(for: golferID)) else { return nil }
    return try? JSONDecoder().decode(Equipment.self, from: data)
  }

  static func confirmedFoam(in defaults: UserDefaults) -> PracticeBall? {
    if let newer = equipment(in: defaults) {
      return newer.foam?.isValid == true ? newer.foam : nil
    }
    guard let data = defaults.data(forKey: key),
      let saved = try? JSONDecoder().decode(Self.self, from: data), saved.valid, saved.useFoam
    else { return nil }
    return saved.profile
  }

  static let preset = URL.applicationSupportDirectory.appending(path: "PortraitSetup.json")
  private static let key = "SwingScope.portraitSetup"
  private var valid: Bool { ClubBag.valid(club) && profile.isValid }

  static func load(defaults: UserDefaults, preset: URL) -> Self? {
    guard let data = defaults.data(forKey: key) ?? (try? Data(contentsOf: preset)),
      let saved = try? JSONDecoder().decode(Self.self, from: data), saved.valid
    else { return nil }
    return saved
  }

  func save(to defaults: UserDefaults) {
    guard valid, let data = try? JSONEncoder().encode(self) else { return }
    defaults.set(data, forKey: Self.key)
  }
}

extension FullSwingViewpoint {
  init(position: PhonePosition) {
    switch position {
    case .behind: self = .trailArm
    case .trail: self = .rear
    case .lead: self = .lead
    }
  }

  var position: PhonePosition {
    switch self {
    case .trailArm: .behind
    case .rear: .trail
    case .lead: .lead
    }
  }

  // Record only accepts a wider range of poses than live scoring. Offer
  // the corresponding live setup guidance without disabling the camera.
  func scoringAngleHint(up: V3) -> String? {
    guard up != .zero else { return nil }
    switch self {
    case .lead:
      let tilt = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
      let roll = atan2(up.x, up.y) * 180 / .pi
      return StrikeProcessor.alignment(tilt: tilt, roll: roll)
    case .rear:
      return Session.trailMountIssue(up: up)
    case .trailArm:
      return nil
    }
  }

  func suggestedZone() -> PortraitZone {
    if self == .trailArm { return .suggested(low: true) }
    let center = self == .lead ? MainCameraOptics.leadAddress : CGPoint(x: 480, y: 385)
    let half = self == .lead ? 84 : 100
    return PortraitZone(minX: Int(center.x) - half, maxX: Int(center.x) + half - 1,
      minY: Int(center.y) - half, maxY: Int(center.y) + half - 1)
  }

  /// Reuse the portrait editor's resize handles, edge limits and hit targets.
  /// Only the gesture is rotated. All saved points stay in sensor coordinates.
  func adjusting(_ zone: PortraitZone, from start: CGPoint, to end: CGPoint, in size: CGSize) -> PortraitZone {
    if mount == .portrait { return zone.adjusted(from: start, to: end, in: size) }
    func rotated(_ p: CGPoint) -> CGPoint { CGPoint(x: size.height - p.y, y: p.x) }
    return zone.adjusted(from: rotated(start), to: rotated(end),
      in: CGSize(width: size.height, height: size.width))
  }

  /// For video, keep the actual line on the mat even if it crosses the frame
  /// sideways. Never pass these annotations to a game's launch solver.
  func videoHeading(_ line: PortraitTargetLine?, camera: Calibration) throws -> V3 {
    guard mount == .landscape, mount.orientedForVideo(camera.up),
      (100...4000).contains(camera.focal), (0.1...2.5).contains(camera.height)
    else { throw Issue("Check the camera position and height.") }
    guard let line else { return self == .lead ? V3(1, 0, 0) : V3(0, 0, 1) }
    func floor(_ p: Pixel) throws -> V3 {
      guard (0..<960).contains(p.x), (0..<540).contains(p.y) else {
        throw Issue("Keep both marks inside the preview.")
      }
      let ray = camera.ray(p)
      let down = -simd_dot(camera.up, ray)
      guard down > 0.01 else { throw Issue("Tap the floor below the horizon.") }
      return ray * (camera.height / down)
    }
    let delta = try floor(line.farRaw) - floor(line.nearRaw)
    guard line.nearRaw.distance(line.farRaw) >= 20, simd_length(delta) > 0.05 else {
      throw Issue("Spread the two marks farther apart.")
    }
    return simd_normalize(delta)
  }
}

/// A suggestion is tied to the measured setup. A second image at confirmation
/// also catches yaw or a sideways shift that gravity alone cannot detect.
struct PortraitStripPreview {
  let strip: MatStrip
  let sampleTime: TimeInterval
  let zone: PortraitZone
  let height: PortraitLensHeight
  let club: String

  func matches(_ area: PortraitZone?, calibration c: Calibration, up: V3,
    height: PortraitLensHeight?, club: String) -> Bool
  {
    let original = strip.original
    return area == zone && height == self.height && club == self.club
      && original.height == c.height && original.tee == c.tee && original.foam == c.foam
      && abs(original.focal - c.focal) < 1 && simd_distance(original.up, up) < 0.016
      && simd_distance(original.up, c.up) < 0.016
  }

  func confirmedLine(_ fresh: MatStrip, at time: TimeInterval) -> PortraitTargetLine? {
    guard time > sampleTime, strip.agrees(with: fresh) else { return nil }
    // Apply exactly the line shown to the player.
    return PortraitTargetLine(nearRaw: strip.center.near, farRaw: strip.center.far)
  }
}

/// Only measurements from one detector lock and uninterrupted Main stream
/// can contribute to a session. The shot detector acquires its own lock.
struct BallHeightWindow {
  private var readings: [BallProbeReading] = []
  private(set) var trial: StereoTrial?
  private(set) var hint: String?
  var progress: Int { trial == nil ? min(5, readings.count) : 6 }

  mutating func observe(_ sample: BallProbeReading, seed: Pixel, zone: PortraitZone, now: Double) {
    guard let height = sample.height, (0.30...1.60).contains(height),
      zone.contains(sample.center), seed.distance(sample.center) <= 5,
      (0...0.5).contains(now - sample.time), abs(simd_length(sample.up) - 1) < 0.02,
      sample.up.x < -0.7, abs(sample.up.y) < 0.25,
      PortraitGeometry.trainedFocal.contains(sample.focal / 2),
      sample.cadence.last == sample.time, !sample.cadence.invalid
    else {
      self = BallHeightWindow()
      hint = "Keep the whole ball visible. Check the light."
      return
    }
    // Keep the longest stable suffix. Don't combine readings from two
    // different placements or reuse a good result after movement.
    if let last = readings.last, !(0.03...0.5).contains(sample.time - last.time) {
      readings.removeAll()
    }
    if readings.count == 6 { readings.removeFirst() }
    while !readings.allSatisfy({ previous in
      guard let drop = previous.height else { return false }
      return previous.cadence.first == sample.cadence.first && previous.focalSource == sample.focalSource
        && abs(height - drop) <= 0.010
        && sample.center.distance(previous.center) <= 3 && abs(sample.focal - previous.focal) < 0.5
        && simd_distance(previous.up, sample.up) <= 0.006
    }) { readings.removeFirst() }
    readings.append(sample)
    trial = StereoTrial.ballCalibration(heights: readings.compactMap(\.height),
      centers: readings.map(\.center), times: readings.map(\.time),
      up: sample.up, focal: sample.focal, cadence: sample.cadence, focalSource: sample.focalSource)
    hint = !sample.cadence.sustained240 && sample.cadence.duration >= 0.5
      ? "Waiting for steady 240 fps video." : nil
  }

  func current(at time: Double, up: V3, focal: Double, zone: PortraitZone) -> StereoTrial? {
    guard let trial, let last = readings.last, (0...0.5).contains(time - last.time),
      abs(last.focal - focal) < 0.5, simd_distance(last.up, up) <= 0.006,
      readings.allSatisfy({ zone.contains($0.center) }) else { return nil }
    return trial
  }
}

/// Both the manual take and the automatic portrait monitor share this camera.
@MainActor final class FullSwingRecorder: ObservableObject {
  private let camera = Camera()
  private let stereoCheck = StereoCheck()
  @Published private(set) var stereoProgress: String?
  @Published var stereoMessage: String?
  private(set) var stereo: StereoCalibration?
  private var settled: (up: V3, time: Double)?
  @Published private var autoStereo = true
  // A foam-only default can be replaced when switching back to regulation.
  // Keep an explicit choice of manual, AR or stereo calibration.
  private var automaticFoamSetup = false
  var waitingForStereo: Bool {
    !recordOnly && requested && autoStereo && (viewpoint != .trailArm || useFoam || !PortraitAnalysis.nativeAvailable)
      && groundScan == nil && stereo == nil && info?.demo == false
  }

  func selectManualSetup() {
    guard waitingForStereo, !busy else { return }
    var skipped = StereoTrial()
    skipped.captureFailure = "Manual height selected before stereo setup."
    applyStereo(skipped)
  }

  // Start only after a stable mounted preview. Do not scan while a player
  // is rotating the phone or interrupt an alignment, take or game.
  private func beginStereoIfReady(at time: Double) {
    guard waitingForStereo, !monitoring, !busy, mounted, !markingLine, marks.isEmpty,
      zone?.targetLine == nil, info?.demo == false else {
      settled = nil
      return
    }
    guard let settled, simd_distance(settled.up, up) < 0.008, time >= settled.time else {
      self.settled = (up, time)
      return
    }
    if time - settled.time >= 0.6 { checkStereo(automatic: true) }
  }

  func checkStereo(automatic: Bool = false) {
    guard !busy, !monitoring, !markingLine, requested else { return }
    stop()
    autoStereo = false
    stereoProgress = "Checking Main and Ultra Wide…"
    stereoCheck.run(camera: camera, horizontal: viewpoint != .trailArm) { [weak self] in
      self?.stereoProgress = "Switching to Main and measuring frame rate…"
      self?.start()
    } finish: { [weak self] result in
      self?.finishCalibration(result, automatic: automatic)
    }
  }

  private func finishCalibration(_ result: StereoTrial, automatic: Bool = false) {
    guard stereoProgress != nil else { return }
    stereoProgress = nil
    applyStereo(result, automatic: automatic)
    guard let mount = stereo, mount.trial.id == result.id else { return }
    if recordOnly || mount.heightMeters == nil {
      stereoMessage = mount.trial.setupMessage(calibration: mount)
    }
    do { try mount.trial.writeReport() } catch {
      stereoMessage = "The separate setup report could not be saved. Captures still include the measurements."
    }
  }

  func applyStereo(_ trial: StereoTrial, automatic: Bool = false) {
    let position: StereoCalibration.Position = viewpoint == .trailArm ? .behind :
      (viewpoint == .rear ? .trail : .lead)
    let manual = manualLens?.meters ?? manualSide.map { $0.feet * PortraitLensHeight.metersPerFoot }
    var calibration = StereoCalibration(trial: trial, position: position,
      manualHeightMeters: manual, recordOnly: recordOnly)
    if let info {
      calibration = calibration.snapshot(up: up, fps: info.fps, width: info.width, height: info.height)
    }
    if trial.isAR, let h = calibration.heightMeters {
      // The stand can move while the final view is being checked asynchronously.
      if info == nil || groundScan?.features(up: up) == nil
        || abs((groundScan?.heightMeters ?? 0) - h) > 1e-6 {
        calibration.invalidate("AR setup expired. Scan the mat again.")
      }
    }
    stereo = calibration
    automaticFoamSetup = automatic && useFoam && !recordOnly && viewpoint == .trailArm
    autoStereo = false
    if !trial.isAR { groundScan = nil }
    surface = SurfaceMap()
    resetMatCheck()
    clearLine()
    if mounted { planeUp = up }
    status = ""
  }

  private func useManualHeight() {
    automaticFoamSetup = false
    autoStereo = false
    if stereo?.heightMeters != nil {
      stereo?.invalidate("Manual height selected.")
      clearLine()
    }
  }

  // A mount can no longer use its original height once the optical frame changes.
  private func observeStereo(_ up: V3, format: CaptureInfo) {
    let wasActive = stereo?.heightMeters != nil
    stereo?.observe(up: up)
    active?.capture.stereo?.observe(up: up)
    active?.continuous?.stereoTrial?.checkGravity(V3(up.x, -up.y, up.z))
    if let info, info.timingKey != format.timingKey {
      stereo?.invalidate("Camera format changed.")
      active?.capture.stereo?.invalidate("Camera format changed.")
      active?.continuous?.stereoTrial?.invalidated = true
    }
    if wasActive && stereo?.heightMeters == nil {
      active?.markMountChange(recording: remaining > 0 || continuous != nil, up: up)
      clearLine()
      surface = SurfaceMap()
      status = "Camera setup expired. Check the stand and calibrate again."
    }
  }
  // Preserve the independent scan metadata even if Main verification fails.
  // Only the verified mount above supplies a scale to the live camera.
  private(set) var groundScan: MatScanSnapshot?

  func acceptScan(_ scan: MatScanSnapshot?) {
    automaticFoamSetup = false
    groundScan = scan?.position == viewpoint.position.scanPosition ? scan : nil
    stereo = nil
    // Skipping a rescan returns to manual setup instead of looping back to stereo.
    autoStereo = false
  }
  let recordOnly: Bool
  @Published private(set) var continuous: RecordingTiming?
  private var preserveResult = false
  private var previousIdleSetting = false
  private var finalizing = UIBackgroundTaskIdentifier.invalid
  private var requested = false
  private var startID = 0
  private var probe: PortraitTrigger?
  @Published private(set) var detection = PortraitTrigger.Preview.searching
  @Published private(set) var matCheckHeight: PortraitLensHeight?
  @Published private(set) var guidingBall = false
  @Published private var ballWindow = BallHeightWindow()
  private var ballSeed: Pixel?
  private var ballGeneration = 0

  var ballProgress: Int { ballWindow.progress }
  var ballRoll: Double { atan2(up.y, -up.x) * 180 / .pi }
  var ballCalibrated: Bool { stereo?.trial.isBall == true && stereo?.heightMeters != nil }
  var ballEstimate: PortraitLensHeight? {
    guard let h = ballWindow.trial?.candidateMeters else { return nil }
    return PortraitLensHeight(feet: h / PortraitLensHeight.metersPerFoot)
  }

  var canCalibrateBall: Bool {
    guard !recordOnly, viewpoint == .trailArm, !useFoam, !busy, !monitoring,
      !markingLine, preview != nil, supportsAuto, stripPreview == nil else { return false }
    #if targetEnvironment(simulator)
      if zoneFixtureID != nil { return info?.camera == "Ball guide fixture" || info?.demo == false }
    #endif
    return info?.demo == false && PortraitAnalysis.nativeAvailable
  }

  var ballHint: String {
    if up == .zero { return "Waiting for the motion sensor." }
    if !mounted && abs(ballRoll) <= 45 && abs(pitch) >= 45 {
      return pitch > 0 ? "Tilt the lens up a little." : "Tilt the lens down toward the mat."
    }
    if !mounted { return "Stand the phone upright, charging port down." }
    if lean >= 12 { return "Level the phone using the guide." }
    if !PortraitGeometry.trainedFocal.contains(nominalFocal / 2) { return "Use the 1× Main camera." }
    if ballEstimate != nil { return "Height ready. Keep the phone still." }
    if detection == .lowContrast { return "Add light so the ball stands out." }
    if ballSeed == nil { return "Place one white ball in the box, off the tee." }
    return ballWindow.hint ?? "Ball found. Hold still while the ring fills."
  }

  private func startDefaultSetup(at time: Double) {
    // A user-chosen calibration or a dismissed guide takes precedence
    // over subsequent frames and pre-existing manual preferences.
    if autoStereo, canCalibrateBall, groundScan == nil, stereo == nil,
      stereoProgress == nil, marks.isEmpty, zone?.targetLine == nil {
      beginBallCalibration()
    } else {
      beginStereoIfReady(at: time)
    }
  }

  func beginBallCalibration() {
    guard canCalibrateBall, !guidingBall else { return }
    autoStereo = false
    guidingBall = true
    status = ""
    if zone == nil { setZone(viewpoint.suggestedZone()) }
    checkPlacement(search)
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-ballGuideFixture") { showBallFixture() }
    #endif
  }

  private func resetBallProbe() {
    ballGeneration += 1
    if ballSeed != nil { camera.setBallProbe(at: nil) { _ in } }
    ballSeed = nil
    ballWindow = BallHeightWindow()
  }

  func cancelBallCalibration() {
    guard guidingBall else { return }
    guidingBall = false
    resetBallProbe()
  }

  private func trackCalibrationBall(_ point: Pixel?) {
    guard guidingBall, ballSeed != point else { return }
    resetBallProbe()
    guard let point, let area = zone, area.contains(point) else { return }
    ballSeed = point
    let token = ballGeneration
    camera.setBallProbe(at: point) { [weak self] sample in
      guard let self, self.ballGeneration == token, self.guidingBall,
        self.ballSeed == point, self.zone == area, self.detection.center == point else { return }
      self.acceptBallReading(sample)
    }
  }

  private func acceptBallReading(_ sample: BallProbeReading) {
    guard guidingBall, canCalibrateBall, let seed = ballSeed, let area = zone,
      mounted, lean < 12 else {
      ballWindow = BallHeightWindow()
      return
    }
    ballWindow.observe(sample, seed: seed, zone: area, now: ProcessInfo.processInfo.systemUptime)
  }

  func confirmBallCalibration() {
    guard guidingBall, canCalibrateBall, mounted, lean < 12,
      let seed = ballSeed, detection.center == seed, let zone, zone.contains(seed),
      let trial = ballWindow.current(at: ProcessInfo.processInfo.systemUptime,
        up: up, focal: nominalFocal, zone: zone)
    else {
      ballWindow = BallHeightWindow()
      return
    }
    cancelBallCalibration()
    applyStereo(trial)
    guard ballCalibrated, let mount = stereo else {
      status = "Height expired. Check the stand and try again."
      return
    }
    toggleLine()
    #if !targetEnvironment(simulator)
      do { try mount.trial.writeReport() }
      catch { stereoMessage = "Couldn't save the separate check. Shots still include the measurement." }
    #endif
  }

  private var matCheck = PortraitMatCheck()
  private var fittingMat = false
  private(set) var matLock = 0

  private func resetMatCheck() {
    matLock += 1
    matCheck = PortraitMatCheck()
    if matCheckHeight != nil { matCheckHeight = nil }
  }

  // Use only the throttled setup preview, with at most one fit in flight.
  // A delayed fit cannot supply evidence for a different ball or zone.
  private func checkMat(_ frame: CGImage, up: V3, focal: Double) {
    guard !guidingBall, !fittingMat, !monitoring, !busy, !useFoam, !recordOnly,
      probe != nil, let point = detection.center,
      PortraitGeometry.trainedFocal.contains(focal) else { return }
    let lock = matLock
    let time = previewTime
    guard (0...0.5).contains(ProcessInfo.processInfo.systemUptime - time) else { return }
    fittingMat = true
    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      let drop = BallSilhouette.portraitDrop(frame, at: point, up: up, focal: focal, foam: nil)
      DispatchQueue.main.async { [weak self] in
        guard let self else { return }
        self.fittingMat = false
        guard lock == self.matLock, !self.monitoring, !self.useFoam else { return }
        self.matCheck.observe(drop, at: time)
        let estimate = self.matCheck.meters.flatMap {
          PortraitLensHeight(feet: $0 / PortraitLensHeight.metersPerFoot)
        }
        if self.matCheckHeight != estimate { self.matCheckHeight = estimate }
      }
    }
  }

  // The player confirmed the ball was directly on the mat. Do not treat
  // the calibration ball as the tee setting for the next shot.
  func confirmMatHeight(_ displayed: PortraitLensHeight, lock: Int) -> Bool {
    guard lock == matLock, !monitoring, !busy, !recordOnly, !useFoam, !markingLine,
      viewpoint == .trailArm, mounted, supportsAuto, probe != nil,
      let point = detection.center, projectedZone?.contains(point) == true,
      matCheck.current(displayed.meters, at: ProcessInfo.processInfo.systemUptime)
    else { return false }
    setLensHeight(displayed)
    return true
  }

  var checkLensHeight: Bool { conflictsWithMatCheck(lensHeight) }

  func conflictsWithMatCheck(_ height: PortraitLensHeight?) -> Bool {
    guard !useFoam, let height, let estimate = matCheckHeight else { return false }
    return PortraitHeightSamples.incompatible(lens: height.meters, drop: estimate.meters)
  }

  enum Search: Equatable {
    case zone(PortraitZone, foam: Bool)
    case mark(Pixel, foam: Bool)
  }

  private var supportsAuto: Bool {
    info?.fps == 240 && info?.width == 1920 && info?.height == 1080
  }

  // The comparison reads the same format and coordinates as the monitor.
  // Comparison taps never supply a height or target direction.
  func matScanFrame(for scan: MatScanSnapshot) -> MatScanFrame? {
    guard viewpoint == .trailArm, !monitoring, !busy, supportsAuto,
      mounted, let preview, (0...0.5).contains(ProcessInfo.processInfo.systemUptime - previewTime)
    else { return nil }
    return MatScanFrame(image: preview, projection: scan.projection(focal: focal / 2, up: up))
  }

  var search: Search? {
    guard !recordOnly, viewpoint == .trailArm, mounted, !busy, !markingLine, preview != nil,
      supportsAuto, zoneMode
    else { return nil }
    if guidingBall { return zone.map { .zone($0, foam: false) } }
    if zoneMode { return projectedZone.map { .zone($0, foam: useFoam) } }
    return marks.first.map { .mark(viewpoint.rawPoint($0), foam: useFoam) }
  }

  var displayedBall: Pixel? {
    detection.center.map { Pixel((539.5 - $0.y) / 540, ($0.x + 0.5) / 960) }
  }

  func checkPlacement(_ search: Search?) {
    resetMatCheck()
    if guidingBall { resetBallProbe() }
    if detection != .searching { detection = .searching }
    switch search {
    case .zone(let area, let foam): probe = try? PortraitTrigger(zone: area, foam: foam)
    case .mark(let point, let foam): probe = try? PortraitTrigger(ballRaw: point, foam: foam)
    case nil: probe = nil
    }
    camera.setPortraitPreview(probe) { [weak self, weak probe] result in
      // A queued callback for the previous square or material is obsolete.
      guard let self, let probe, self.probe === probe else { return }
      if self.detection.center != result.center { self.resetMatCheck() }
      self.detection = result
      self.trackCalibrationBall(result.center)
    }
  }

  private var timer: Task<Void, Never>?
  private var up = V3.zero
  // Suppress sensor jitter without rearming the trigger on every preview frame.
  private var planeUp = V3.zero
  private var monitoring = false
  private(set) var surface = SurfaceMap()
  private var matCalibration: Calibration {
    var c = Calibration.initial
    c.up = planeUp
    c.focal = focal * 960 / Double(info?.width ?? 1920)
    c.height = stereo?.heightMeters ?? Double(lensCM) / 100
    c.tee = Double(teeMM) / 1000
    c.foam = useFoam && profile.isValid ? profile : nil
    return c
  }

  func ground(_ area: PortraitZone, ball: Pixel?) -> GroundGuide? {
    let c = matCalibration
    let direction: V3
    if mount == .landscape {
      guard heightFeet != nil, let heading = try? viewpoint.videoHeading(area.targetLine, camera: c)
      else { return nil }
      direction = heading
    } else {
      guard let heading = try? PortraitGeometry.zoneForward(area.targetLine,
        up: c.up, focal: c.focal, lensCM: lensCM) else { return nil }
      direction = heading
    }
    let half = Double(min(area.maxX - area.minX, area.maxY - area.minY)) / 2
    return GroundGuide(calibration: c, center: area.center, half: half, forward: direction,
      ball: ball, length: mount == .landscape ? 2 : 6, wallHeight: 0.48)
  }

  @Published private(set) var stripPreview: PortraitStripPreview?
  private var previewTime = -Double.infinity

  func keepFloorMarks() {
    if stripPreview != nil { stripPreview = nil }
  }

  private func findStrip() -> MatStrip? {
    guard !recordOnly, !monitoring, !markingLine, viewpoint == .trailArm, ready, supportsAuto,
      (0...0.5).contains(ProcessInfo.processInfo.systemUptime - previewTime),
      info?.demo == false, let preview, let zone, let line = zone.targetLine,
      let forward = try? PortraitGeometry.zoneForward(
        line, up: planeUp, focal: matCalibration.focal, lensCM: lensCM)
    else { return nil }
    var marked = matCalibration
    marked.ball = zone.center
    marked.matStart = line.nearRaw
    marked.target = line.farRaw
    return MatStrip.fitPortrait(preview, calibration: marked, forward: forward)
  }

  func checkStrip() {
    guard let zone, let lensHeight, let strip = findStrip() else {
      keepFloorMarks()
      status = "Couldn’t verify both edges. Keep the box inside the strip with both sides visible. Aim unchanged."
      return
    }
    status = ""
    stripPreview = PortraitStripPreview(
      strip: strip, sampleTime: previewTime, zone: zone, height: lensHeight, club: club)
  }

  func useStripAim() {
    guard let shown = stripPreview else { return }
    keepFloorMarks()
    guard var area = zone, shown.matches(area, calibration: matCalibration, up: up, height: lensHeight, club: club),
      let fresh = findStrip(), let line = shown.confirmedLine(fresh, at: previewTime),
      (try? PortraitGeometry.zoneForward(line, up: up, focal: matCalibration.focal, lensCM: lensCM)) != nil
    else { status = "Setup changed. Check both mat edges again."; return }
    area.targetLine = line
    guard ground(area, ball: nil) != nil else {
      status = "Strip aim would move the box out of view. Aim unchanged."
      return
    }
    // Preserve the original motion baseline and reacquire the ball.
    zone = area
    surface = SurfaceMap()
    checkPlacement(search)
    status = ""
  }

  var projectedZone: PortraitZone? {
    guard var zone, let guide = ground(zone, ball: nil) else { return nil }
    zone.footprint = guide.footprint
    return zone
  }

  private var nominalFocal = 0.0
  private var focal: Double { stereo?.focalPixels ?? nominalFocal }
  private var active: FullSwingClip?
  @Published private(set) var preview: CGImage?
  @Published private(set) var info: CaptureInfo?
  @Published private(set) var remaining = 0
  @Published private(set) var savedPortrait: FullSwingClip?
  @Published private(set) var saving = false
  @Published private(set) var status = "Starting camera…"
  @Published var club: String

  let viewpoint: FullSwingViewpoint
  @Published private var manualLensCM: Int
  var lensCM: Int { lensHeight?.centimeters ?? sideHeight?.centimeters ?? manualLensCM }
  @Published var teeMM = 0
  @Published var marks: [Pixel] = []
  @Published var zone: PortraitZone?
  @Published private(set) var markingLine = false
  @Published private(set) var firstFloorMark: Pixel?
  private var lineUp: V3?
  // Ignore retired framing preferences on upgrade.
  let lowFraming = true
  @Published private var manualLens: PortraitLensHeight?
  var lensHeight: PortraitLensHeight? {
    guard mount == .portrait, let meters = stereo?.heightMeters else { return manualLens }
    return PortraitLensHeight(feet: meters / PortraitLensHeight.metersPerFoot)
  }
  var lensReference: Double? { lensHeight?.meters }
  @Published private var manualSide: SideLensHeight?
  var sideHeight: SideLensHeight? {
    guard mount == .landscape, let meters = stereo?.heightMeters else { return manualSide }
    return SideLensHeight(stereoMeters: meters, position: viewpoint.position)
  }
  var heightFeet: Double? { lensHeight?.feet ?? sideHeight?.feet }
  var heightDisplay: String? { lensHeight?.display ?? sideHeight?.display }

  func validHeight(_ text: String) -> Bool {
    mount == .portrait ? PortraitLensHeight(text) != nil : SideLensHeight(text, position: viewpoint.position) != nil
  }

  func enterHeight(_ text: String) {
    guard !busy else { return }
    if stereo?.heightMeters != nil && heightDisplay == text { return }
    if mount == .portrait {
      if let value = PortraitLensHeight(text) { setLensHeight(value) }
    } else if let value = SideLensHeight(text, position: viewpoint.position) {
      useManualHeight()
      manualSide = value
      manualLensCM = value.centimeters
      value.save(viewpoint.position, defaults: defaults)
    }
  }

  func setLensHeight(_ height: PortraitLensHeight) {
    guard viewpoint == .trailArm, !busy, !monitoring, lensHeight != height else { return }
    cancelBallCalibration()
    keepFloorMarks()
    useManualHeight()
    manualLens = height
    manualLensCM = height.centimeters
    defaults.set(height.feet, forKey: PortraitLensHeight.key)
    guard !recordOnly else { return }
    // Floor marks may now be too close in metres. A valid line still
    // defines the same direction, so only ask for new marks when needed.
    if zone?.targetLine != nil && projectedZone == nil { clearLine() }
    surface = SurfaceMap()
    if probe != nil { checkPlacement(search) }
  }

  @Published var useFoam = false {
    didSet {
      guard useFoam != oldValue else { return }
      let leavingBallSetup = useFoam && (guidingBall || ballCalibrated)
      cancelBallCalibration()
      if ballCalibrated { useManualHeight() }
      if leavingBallSetup { automaticFoamSetup = true }
      keepFloorMarks()
      if !useFoam && automaticFoamSetup {
        automaticFoamSetup = false
        stereo = nil
        stereoMessage = nil
        autoStereo = true
        clearLine()
        surface = SurfaceMap()
        resetMatCheck()
        startDefaultSetup(at: ProcessInfo.processInfo.systemUptime)
      }
    }
  }
  @Published private(set) var soundTiming = false

  func setSoundTiming(_ enabled: Bool) {
    soundTiming = enabled
    guard enabled else { return }
    AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
      DispatchQueue.main.async {
        if !granted { self?.soundUnavailable() }
      }
    }
  }

  private func soundUnavailable() {
    guard soundTiming else { return }
    soundTiming = false
    status = "Microphone unavailable · Camera timing only"
  }
  @Published var profile = PracticeBall()
  var selection: PortraitClubSelection { PortraitClubSelection(club, teeMM: teeMM) }
  private var teeByClub: [String: Int] = [:]
  private let resumingPortrait: Bool
  private let defaults: UserDefaults
  // Remember approved equipment only. A previous square or floor line must
  // never be treated as a measured reference after the device has moved.
  func rememberSetup() {
    guard !resumingPortrait, profile.isValid, recordOnly || viewpoint == .trailArm else { return }
    SetupBallPreference.save(useFoam ? profile : nil, remembering: profile, defaults: defaults)
    guard !recordOnly, selection.problem(foam: useFoam) == nil else { return }
    if golferID == nil {
      PortraitSetup(club: club, useFoam: useFoam, profile: profile).save(to: defaults)
    }
    teeByClub[club] = teeMM
    let equipment = PortraitSetup.Equipment(
      club: club, lens: manualLensCM, heights: teeByClub, foam: useFoam ? profile : nil, low: lowFraming)
    if let data = try? JSONEncoder().encode(equipment) {
      defaults.set(data, forKey: PortraitSetup.equipmentKey(for: golferID))
    }
  }

  func resetZone() {
    setZone(nil)
    if zoneMode && mounted { setZone(viewpoint.suggestedZone()) }
  }

  func selection(for name: String) -> PortraitClubSelection {
    if name == club { return selection }
    return PortraitClubSelection(name, teeMM: teeByClub[name])
  }

  func setTeeHeight(_ height: Int) {
    guard !busy, viewpoint == .trailArm, PortraitGeometry.teeRange.contains(height) else { return }
    if teeMM != height { marks = [] }
    teeMM = height
    teeByClub[club] = height
    if info != nil { status = "" }
  }

  @discardableResult
  func selectClub(_ name: String) -> Bool {
    // A command queued in setup must not bypass the live swing lock.
    guard !monitoring else { return false }
    return selectClub(name, practice: recordOnly)
  }

  @discardableResult
  func selectClub(_ name: String, practice: Bool) -> Bool {
    guard !busy, !markingLine, ClubBag.valid(name), recordOnly || !name.isEmpty else { return false }
    let next = selection(for: name)
    // An unscored practice label must not become an approved foam preset.
    if recordOnly || next.problem(foam: useFoam) == nil {
      defaults.set(name, forKey: PortraitSetup.clubKey(for: golferID, recordOnly: recordOnly))
    } else if !practice {
      return false
    }
    if next == selection { return true }
    if viewpoint == .trailArm || (club == "Driver") != (name == "Driver") {
      if teeMM != next.teeMM { marks = [] }
      teeMM = next.teeMM
    }
    club = next.name
    if info != nil { status = "" }
    return true
  }
  var zoneMode: Bool {
    #if targetEnvironment(simulator)
      if info?.camera == "Ball guide fixture" { return true }
    #endif
    return recordOnly || (viewpoint == .trailArm && PortraitAnalysis.liveAvailable(foam: useFoam))
  }
  func setZone(_ box: PortraitZone?) {
    guard !busy else { return }
    if guidingBall && box != zone { resetBallProbe() }
    keepFloorMarks()
    status = ""
    let line = box?.targetLine ?? zone?.targetLine
    zone = box
    surface = SurfaceMap()
    if box == nil { clearLine() } else { zone?.targetLine = line }
    marks = []
  }
  func toggleLine() {
    guard zone != nil, !busy else { return }
    status = ""
    let begin = !markingLine
    clearLine()
    markingLine = begin
  }
  func undoNearPoint() {
    guard markingLine else { return }
    firstFloorMark = nil
    lineUp = nil
  }
  private func clearLine() {
    keepFloorMarks()
    markingLine = false
    firstFloorMark = nil
    lineUp = nil
    zone?.targetLine = nil
  }
  func markFloor(_ raw: Pixel) {
    guard markingLine, mounted, !busy else { return }
    status = ""
    guard let start = firstFloorMark else {
      firstFloorMark = raw
      lineUp = up
      return
    }
    let line = PortraitTargetLine(nearRaw: start, farRaw: raw)
    do {
      if mount == .landscape {
        _ = try viewpoint.videoHeading(line, camera: matCalibration)
      } else {
        _ = try PortraitGeometry.zoneForward(line, up: up, focal: matCalibration.focal, lensCM: lensCM)
      }
      if !recordOnly, !useFoam, viewpoint == .trailArm {
        var aligned = matCalibration
        aligned.matStart = start
        aligned.target = raw
        try LiveBall3D.checkAim(aligned, mount: stereo)
      }
      zone?.targetLine = line
      markingLine = false
      firstFloorMark = nil
    } catch {
      firstFloorMark = nil
      lineUp = nil
      status = error.localizedDescription + " Tap the near point again."
    }
  }
  var aimStatus: String {
    if zoneMode { return zone?.targetLine == nil ? "Camera aim" : "Floor aim" }
    return marks.count == 2 ? "Two marks" : "Aim unmarked"
  }

  var floorAimSummary: String? {
    guard mount == .portrait, zoneMode, let line = zone?.targetLine else { return nil }
    guard
      let angle = try? PortraitGeometry.floorAimDegrees(
        line, up: up, focal: focal / 2, lensCM: lensCM)
    else { return "Check floor marks" }
    if abs(angle) < 0.05 { return "Floor aim matches camera" }
    return String(format: "Aim %.1f° %@ of camera", abs(angle), angle > 0 ? "right" : "left")
  }

  func canStart(_ mode: PortraitMode) -> Bool {
    guard !recordOnly, !guidingBall, !waitingForStereo, ready, supportsAuto, stripPreview == nil else { return false }
    if zoneMode {
      return lensHeight != nil && !markingLine && zone?.targetLine != nil
        && (mode == .practice || PortraitGeometry.trainedFocal.contains(focal / 2))
        && projectedZone?.valid == true
    }
    return !marks.isEmpty && (mode == .practice || gameProblem == nil)
  }
  @Published private(set) var sweeping = false
  @Published private(set) var readout: Double?
  private var sweepID = 0

  // Legacy full-swing preferences do not identify the mount. Keep them for
  // landscape, but never label them as a measured upright sweep.
  func timingKey(for info: CaptureInfo) -> String {
    (viewpoint == .trailArm ? "fullSwing.portrait." : "fullSwing.") + info.timingKey
  }

  func acceptsTiming(_ value: Double, for info: CaptureInfo) -> Bool {
    value.isFinite && abs(value) <= info.readoutLimit && (viewpoint != .trailArm || value >= 0)
  }

  var timingStatus: String {
    if sweeping { return "Measuring timing…" }
    if let readout { return String(format: "Timing %.2f ms", readout * 1000) }
    return "Timing unmeasured"
  }

  #if targetEnvironment(simulator)
    private var zoneFixtureID: UUID?

    func prepareBallGuideFixture() {
      guard !recordOnly, viewpoint == .trailArm else { return }
      useFoam = false
      prepareCameraFixture(info: CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 200, camera: "Ball guide fixture", demo: true), up: V3(-1, 0, 0))
      setZone(viewpoint.suggestedZone())
      startDefaultSetup(at: ProcessInfo.processInfo.systemUptime)
    }

    func feedBallFixture(_ point: Pixel, time: Double) {
      guard guidingBall else { return }
      ballSeed = point
      detection = .found(point)
      let start = time - 1.25
      for i in 0..<6 {
        let end = 180 + i * 24
        var cadence = StereoCadence()
        for frame in 0...end { cadence.append(start + Double(frame) / 240) }
        let sample = BallProbeReading(height: 0.9144, center: point, time: start + Double(end) / 240,
          up: up, focal: nominalFocal, cadence: cadence)
        ballWindow.observe(sample, seed: point, zone: zone ?? viewpoint.suggestedZone(), now: sample.time)
      }
    }

    private var ballFixtureRun = 0
    private func showBallFixture() {
      ballFixtureRun += 1
      let run = ballFixtureRun
      Task { [weak self] in
        try? await Task.sleep(for: .seconds(3))
        while let self, self.ballFixtureRun == run, self.guidingBall, let point = self.zone?.center {
          self.feedBallFixture(point, time: ProcessInfo.processInfo.systemUptime)
          try? await Task.sleep(for: .milliseconds(200))
        }
      }
    }

    // No movie, detector or camera session. Exercise the real recording
    // controls on an empty mat and the writer's camera-unavailable callback.
    func prepareRecordingFixture() {
      guard recordOnly else { return }
      let down = (viewpoint == .lead ? 58.0 : 18.0) * .pi / 180
      let pose = mount == .portrait ? V3(-1, 0, 0) : V3(0, cos(down), -sin(down))
      prepareCameraFixture(info: CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 200, camera: "Synthetic preview", demo: true), up: pose)
    }

    func prepareCameraFixture(info: CaptureInfo, up: V3) {
      let size = CGSize(width: 960, height: 540)
      let format = UIGraphicsImageRendererFormat()
      format.scale = 1
      preview = UIGraphicsImageRenderer(size: size, format: format).image { context in
        UIColor(red: 0.12, green: 0.29, blue: 0.20, alpha: 1).setFill()
        context.fill(CGRect(origin: .zero, size: size))
      }.cgImage
      self.info = info
      self.up = up
      planeUp = up
      nominalFocal = 1360
      status = ""
      zoneFixtureID = UUID()
    }
    func prepareZoneFixture(_ take: FullSwingClip) async throws {
      guard take.capture.camera == "Synthetic preview", take.automatic == nil,
        take.viewpoint == .trailArm, take.upRaw.count == 3
      else { return }
      let generator = AVAssetImageGenerator(asset: AVURLAsset(url: take.movie))
      let (image, _) = try await generator.image(at: .zero)
      preview = image
      club = take.club
      useFoam = take.foam != nil
      if let foam = take.foam { profile = foam }
      teeMM = take.teeMM ?? 0
      manualLensCM = lensHeight?.centimeters ?? take.lensCM ?? 90
      info = take.capture
      up = V3(take.upRaw)
      planeUp = up
      nominalFocal = take.focalPixels
      readout = take.configuredReadoutSeconds
      status = ""
      // Retain only the movie reference. Use the live selection at Start Auto.
      zoneFixtureID = take.id
    }
  #endif

  let golferID: UUID?

  init(
    viewpoint: FullSwingViewpoint, golferID: UUID? = nil, resume: RoundRecord? = nil, defaults: UserDefaults = .standard,
    preset: URL = PortraitSetup.preset, recordOnly: Bool = false, scan: MatScanSnapshot? = nil
  ) {
    self.recordOnly = recordOnly
    self.golferID = golferID
    self.viewpoint = viewpoint
    self.defaults = defaults
    resumingPortrait = resume?.camera == .swing
    manualLensCM = viewpoint.lensCM
    let saved = viewpoint == .trailArm ? PortraitSetup.load(defaults: defaults, preset: preset) : nil
    club = saved?.club ?? ClubBag.current(defaults: defaults)
    if viewpoint == .trailArm {
      useFoam = resumingPortrait ? resume?.portraitFoam != nil : saved?.useFoam == true
      profile = resume?.portraitFoam ?? saved?.profile ?? Session.liveProfile(defaults: defaults)
        ?? PracticeBall()
    }
    if viewpoint == .trailArm, let equipment = PortraitSetup.equipment(in: defaults, golferID: golferID) {
      // Strike builds saved the latest club globally. Prefer the new
      // portrait-only choice once the equipment sheet has saved it.
      let name = equipment.club ?? ClubBag.current(defaults: defaults)
      if ClubBag.valid(name) { club = name }
      if (30...160).contains(equipment.lens) { manualLensCM = equipment.lens }
      teeByClub = equipment.heights.filter {
        ClubBag.valid($0.key) && PortraitGeometry.teeRange.contains($0.value)
      }
      if !resumingPortrait {
        useFoam = equipment.foam?.isValid == true
        if let ball = equipment.foam, ball.isValid { profile = ball }
      }
    }
    let clubKey = PortraitSetup.clubKey(for: golferID, recordOnly: recordOnly)
    if recordOnly {
      let label = defaults.string(forKey: clubKey) ?? ""
      club = ClubBag.valid(label) ? label : ""
    } else if let golferID {
      club = ClubBag.current(for: golferID, defaults: defaults)
    } else if let preferred = defaults.string(forKey: clubKey), ClubBag.valid(preferred) {
      club = preferred
    }
    if recordOnly && viewpoint.mount == .landscape {
      manualSide = SideLensHeight.load(viewpoint.position, defaults: defaults)
      if let sideHeight { manualLensCM = sideHeight.centimeters }
      if let ball = Session.liveProfile(defaults: defaults) { useFoam = true; profile = ball }
    }
    if !resumingPortrait, let shared = SetupBallPreference.current(defaults) {
      useFoam = shared.useFoam
      profile = shared.profile
    }
    // Older settings mixed nominal and measured values. Use them for preview
    // only until the player has entered a height in feet.
    if viewpoint == .trailArm, let saved = PortraitLensHeight(feet: defaults.double(forKey: PortraitLensHeight.key)) {
      manualLens = saved
      manualLensCM = saved.centimeters
    }
    teeMM = PortraitClubSelection(club, teeMM: teeByClub[club]).teeMM
    if resume == nil, let scan, scan.position == viewpoint.position.scanPosition { acceptScan(scan) }
  }

  var ballLabel: String {
    useFoam ? String(format: "Foam %.1f g", profile.grams) : "Regulation"
  }

  var mount: FullSwingMount { viewpoint.mount }
  var mounted: Bool {
    recordOnly ? mount.orientedForVideo(up) : FullSwingMount(up: up) == mount
  }
  var busy: Bool { stereoProgress != nil || remaining > 0 || continuous != nil || saving || sweeping }
  var canRecordVideo: Bool {
    // If no motion reading is available, use the player's explicit position.
    recordOnly && info != nil && preview != nil && !busy && (mounted || up == .zero)
  }
  var canCollect: Bool {
    canRecordVideo && mounted && !markingLine && heightFeet != nil && zone?.targetLine != nil
  }
  var ready: Bool { info != nil && mounted && !busy && (recordOnly || viewpoint == .trailArm || !club.isEmpty) }
  var tiltOK: Bool { PortraitGeometry.tiltCorrection(up) == nil }

  var stanceHint: String {
    if let zone, zoneMode {
      return String(format: "Zone center · %.0f%% down", zone.displayed.midY * 100)
    }
    let ideal = PortraitGeometry.stancePitch(
      focal: focal / 2, lensCM: lensCM, teeMM: teeMM,
      row: zoneMode && lowFraming ? PortraitGeometry.zoneStanceRow : PortraitGeometry.stanceRow)
    let target = zoneMode ? ideal : max(-3, min(4, ideal))
    let delta = target - pitch
    if abs(delta) < 1.2 { return "Check both feet and the top of the swing" }
    return String(format: "At 2.5 m · tilt lens %.1f° %@", abs(delta), delta < 0 ? "up" : "down")
  }
  var lean: Double { abs(atan2(up.y, -up.x)) * 180 / .pi }
  var pitch: Double { asin(max(-1, min(1, -up.z))) * 180 / .pi }
  var alignment: FullSwingAlignment? {
    guard let info else { return nil }
    return try? FullSwingAlignment(
      viewpoint: viewpoint, marks: marks, up: up,
      focal: focal * 960 / Double(info.width), lensCM: lensCM, teeMM: teeMM)
  }

  func tap(_ p: Pixel) {
    guard mounted && !busy else { return }
    if marks.count == 2 { marks.removeAll() }
    status = ""
    if viewpoint == .trailArm, !useFoam, marks.isEmpty, let preview,
      let center = PortraitTrigger.snappedBall(in: preview, near: p)
    {
      marks.append(center)
    } else {
      marks.append(p)
    }
  }

  func sweep() {
    guard let info, mounted && !busy && !guidingBall else { return }
    sweeping = true
    // The player moves an edge through the view. Keep an existing floor
    // line unless the mount moves. An incomplete pair must be started over.
    if markingLine { clearLine() }
    status = ""
    marks = []
    sweepID += 1
    let token = sweepID
    camera.setSweep(true)
    DispatchQueue.main.asyncAfter(deadline: .now() + 6) { [weak self] in
      guard let self, self.sweepID == token else { return }
      self.camera.setSweep(false) { [weak self] data in
        guard let self, self.sweepID == token else { return }
        self.sweeping = false
        guard let estimate = data.estimate(limit: info.readoutLimit), self.mounted,
          self.info?.timingKey == info.timingKey, self.acceptsTiming(estimate, for: info)
        else {
          self.status = "Inconsistent sweep. Timing unchanged."
          return
        }
        UserDefaults.standard.set(estimate, forKey: self.timingKey(for: info))
        self.readout = estimate
        self.status = String(format: "Timing saved · %+.2f ms", estimate * 1000)
      }
    }
  }

  func start() {
    guard !requested, !stereoCheck.waitForRelease({ [weak self] in self?.start() }) else { return }
    #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
      #if targetEnvironment(simulator)
        if zoneFixtureID != nil { return }
      #endif
      status = "Use an iPhone to record a full swing."
    #else
      requested = true
      startID += 1
      let id = startID
      Task { [self] in
        let allowed = await AVCaptureDevice.requestAccess(for: .video)
        guard requested, startID == id else { return }
        guard allowed else {
          status = "Allow camera access in Settings, then reopen the camera."
          requested = false
          return
        }
        // Automatic exposure at 240 fps can exceed the portrait model's 2.6 ms ceiling.
        let preferred = ExposureLimit.saved()
        let limit = viewpoint == .trailArm ? preferred.setupLimit : preferred
        let pendingAR = groundScan.flatMap { $0.hasReference ? $0 : nil }
        if pendingAR != nil { stereoProgress = "Checking the AR scan against Main at 240 fps…" }
        camera.start(exposureLimit: limit, scanPreview: false, stereoCheck: stereoProgress != nil,
          leadRecording: viewpoint == .lead) {
          [weak self] frame, up, f, scan, samples, info in
          guard let self, self.requested, self.startID == id else { return }
          self.preview = frame
          self.previewTime = scan.began
          self.checkMat(frame, up: up, focal: self.stereo?.focalPixels.map { $0 / 2 } ?? f)
          self.up = up
          self.observeStereo(up, format: info)
          if !self.monitoring && simd_distance(self.planeUp, up) > 0.006 {
            self.planeUp = up
          }
          let recording = self.remaining > 0 || self.continuous != nil
          if let scan = self.groundScan, up != .zero, scan.features(up: up) == nil {
            // Moving back to the original tilt does not recover a lost registration.
            self.groundScan = nil
            self.active?.capture.groundScan = nil
          }
          if let lineUp = self.lineUp, simd_distance(up, lineUp) >= 0.035 {
            self.active?.markMountChange(recording: recording, up: up)
            self.clearLine()
            self.zone = self.zoneMode && self.mounted ? self.viewpoint.suggestedZone() : nil
            self.status = "Phone moved. Check the zone and mark the line again."
          }
          self.nominalFocal = f * Double(info.width) / 960
          if let samples, let zone = self.zone, self.zoneMode {
            self.surface = SurfaceMap(samples, center: zone.center, calibration: self.matCalibration)
          } else if self.zone == nil {
            self.surface = SurfaceMap()
          }
          if self.info?.timingKey != info.timingKey {
            if self.info == nil {
              if !self.preserveResult { self.status = "" }
              self.preserveResult = false
            } else {
              self.clearLine()
              self.marks = []
              self.zone = self.zoneMode && self.mounted ? self.viewpoint.suggestedZone() : nil
              self.status = "Camera format changed. Check the framing again."
            }
            let saved = UserDefaults.standard.object(forKey: self.timingKey(for: info)) as? Double
            self.readout = saved.flatMap { self.acceptsTiming($0, for: info) ? $0 : nil }
          }
          self.info = info
          if !recording { self.startDefaultSetup(at: scan.began) }
          if let shown = self.stripPreview, self.busy || !shown.matches(self.zone,
            calibration: self.matCalibration, up: up, height: self.lensHeight, club: self.club)
          {
            self.keepFloorMarks()
          }
          if recording {
            if !self.mounted { self.active?.markMountChange(recording: recording, up: up) }
          } else if !self.mounted && !self.marks.isEmpty {
            self.marks = []
          }
        } failed: { [weak self] error in
          guard let self, self.requested, self.startID == id else { return }
          self.status = error
          self.stop()
        }
        if let pendingAR {
          stereoCheck.runAR(scan: pendingAR, probe: camera.checkARHandoff) { [weak self] result in
            guard let self, self.startID == id else { return }
            self.finishCalibration(result)
          }
        }
      }
    #endif
  }

  func releaseForScan(_ ready: @escaping @MainActor @Sendable () -> Void) {
    stop()
    camera.releaseForScan(ready)
  }

  func stop() {
    cancelBallCalibration()
    stereoCheck.cancel()
    stereoProgress = nil
    stereoMessage = nil
    stereo = nil
    settled = nil
    autoStereo = true
    automaticFoamSetup = false
    groundScan = nil
    guard requested else { return }
    requested = false
    checkPlacement(nil)
    clearLine()
    sweepID += 1
    camera.setSweep(false)
    sweeping = false
    marks = []
    if continuous != nil {
      stopCollection(reason: "Recording interrupted")
    } else if remaining > 0 {
      active?.interrupted = true
      end()
    }
    camera.stop()
    preview = nil
    info = nil
    readout = nil
  }

  var placement: (ball: Pixel, line: Pixel)? {
    guard mounted, viewpoint == .trailArm else { return nil }
    return PortraitGeometry.guide(up: up, focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
  }

  func aimLane(from ball: Pixel, line: PortraitTargetLine? = nil)
    -> (left: [Pixel], right: [Pixel], end: Pixel)?
  {
    PortraitGeometry.aimLane(
      ball: ball, line: line, up: up, focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
  }

  private func snapshot(
    _ info: CaptureInfo, id: UUID = UUID(), quick: Bool = false,
    equipment: PortraitClubSelection? = nil
  ) -> FullSwingClip {
    var info = info
    info.groundScan = info.demo ? nil : groundScan?.features(up: up)
    info.stereo = info.demo ? nil : stereo?.snapshot(up: up, fps: info.fps, width: info.width, height: info.height)
    if let point = alignment?.ballRaw, !quick {
      let setup = matCalibration
      let measured = info.stereo?.withBall(pixel: point, teeMeters: setup.tee,
        radiusMeters: setup.ballRadius, forward: nil)
      info.stereo = measured
    }
    return FullSwingClip(
      id: id, requestedAt: Date(), club: equipment?.name ?? club, mount: mount, capture: info,
      viewpoint: viewpoint, lensCM: quick || (recordOnly && heightFeet == nil) ? nil : lensCM,
      teeMM: quick ? nil : (equipment?.teeMM ?? teeMM), alignment: quick ? nil : alignment,
      focalPixels: focal, upRaw: [up.x, up.y, up.z], configuredReadoutSeconds: readout,
      foam: useFoam && profile.isValid ? profile : nil, golferID: golferID)
  }

  var gameProblem: String? {
    guard let info, mounted else { return "Mount the phone upright." }
    if let correction = PortraitGeometry.tiltCorrection(up) { return correction }
    if marks.isEmpty {
      return "Tap the center of the ball in the box."
    }
    if marks.count == 1 {
      return "Tap the floor 1–2 m beyond the ball, straight toward the target."
    }
    do {
      if alignment == nil {
        _ = try FullSwingAlignment(
          viewpoint: viewpoint, marks: marks, up: up,
          focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
      }
      _ = try PortraitGeometry(snapshot(info))
    } catch { return error.localizedDescription }
    return nil
  }

  func message(for mode: PortraitMode) -> String {
    if guidingBall { return ballHint }
    if let continuous {
      if continuous.frames == 0 { return "Starting recording…" }
      let gaps = continuous.gaps == 0 ? "" : " · \(continuous.gaps) gaps"
      return "Recording · \(continuous.elapsed)" + gaps
    }
    if remaining > 0 { return "Recording · \(remaining) s" }
    if saving { return active?.continuous != nil ? "Saving video…" : "Checking saved frames…" }
    if !status.isEmpty { return status }
    if sweeping {
      return viewpoint == .trailArm
        ? "Keep the phone still. Move a horizontal edge up and down across the center for 6 seconds."
        : "Slide a vertical edge left and right…"
    }
    if recordOnly && up == .zero {
      return mount == .portrait ? "No motion data · Record upright without setup."
        : "No motion data · Record with the top edge left."
    }
    if !mounted {
      return viewpoint == .trailArm
        ? "Stand upright, charging port down." : "Turn sideways, top edge left."
    }
    if waitingForStereo { return "Hold the stand still for stereo calibration." }
    if canCalibrateBall && heightFeet == nil { return "Calibrate with a ball or enter the camera height." }
    if zoneMode && heightFeet == nil {
      return "Enter the height from the mat to the center of the camera lens."
    }
    if zoneMode && zone == nil {
      return "Tap the mat to place the box."
    }
    if markingLine {
      if viewpoint == .lead {
        return firstFloorMark == nil ? "Tap the start of a mat edge." : "Tap farther along the edge toward the target."
      }
      return firstFloorMark == nil
        ? "Tap the near end of a long mat edge parallel to the shot."
        : "Tap the far end of that same edge toward the target."
    }
    if recordOnly {
      if zone?.targetLine == nil { return "Move the box onto the mat, then tap Align target." }
      if let hint = viewpoint.scoringAngleHint(up: up) {
        return "Video ready · For " + viewpoint.position.label + " scoring, " + hint.lowercased()
      }
      return "Continuous video · No ball detection needed"
    }
    if viewpoint == .trailArm, PortraitAnalysis.liveAvailable(foam: useFoam), !supportsAuto {
      return "Auto needs 1080p at 240 fps. Use Record 10 s for video."
    }
    if zoneMode && zone?.targetLine == nil {
      return "Move the box onto the mat, then tap Align target."
    }
    if zoneMode {
      if projectedZone == nil { return "Move the box onto the ground and check lens height." }
      if !PortraitGeometry.trainedFocal.contains(focal / 2) {
        return mode == .practice
          ? "Video only · This lens is outside the trained field of view."
          : "Lens unsupported for estimates. Choose Record only for video."
      }
      if useFoam && !profile.isValid { return "Check the foam ball’s weight and diameter." }
      if useFoam && mode != .practice && !ClubLab.available {
        return "Foam scoring unavailable. Use Record only."
      }
      switch detection {
      case .found:
        if checkLensHeight { return "Check camera height and ball size before swinging." }
        return "Ball found. Start before swinging."
      case .lowContrast: return "Low contrast · Try brighter light or a different mat."
      case .searching:
        return surface.visible
          ? "Ground estimated · Place one ball in the box."
          : "Move the box onto the mat. Place one ball inside to check."
      }
    }
    if viewpoint == .trailArm && mode != .practice && !PortraitAnalysis.liveAvailable(foam: useFoam) {
      return "Game tracking unavailable. Record video only."
    }
    if marks.count == 1 { return "Tap a ground mark toward the target." }
    if marks.count == 2 && alignment == nil {
      return "Alignment unavailable. Tap ball center again."
    }
    return "Check the ball and club in the frame."
  }

  func monitor(_ source: PortraitMonitor?) {
    resetMatCheck()
    monitoring = source != nil
    camera.setPortraitMonitor(source, sound: soundTiming && !useFoam) { [weak self] in
      self?.soundUnavailable()
    }
    status = ""
  }

  func markFailure(_ message: String) {
    marks.removeAll()
    stereo?.invalidate(message)
    clearLine()
    status = message
  }

  func sessionSetup(_ info: CaptureInfo, id: UUID, mode: PortraitMode) -> FullSwingClip {
    // Ask for another club in play without deleting the regulation preference.
    if zoneMode, mode != .practice, selection.problem(foam: useFoam) != nil {
      return snapshot(info, id: id, equipment: PortraitClubSelection(""))
    }
    return snapshot(info, id: id)
  }

  func startAuto(_ play: PortraitPlay) {
    guard canStart(play.mode), viewpoint == .trailArm, let info else { return }
    do {
      try CaptureReadiness.live()
      var id = UUID()
      #if targetEnvironment(simulator)
        if let zoneFixtureID, zoneMode { id = zoneFixtureID }
      #endif
      try play.start(
        sessionSetup(info, id: id, mode: play.mode), recorder: self,
        ballOnly: marks.first.map(viewpoint.rawPoint), zone: zoneMode ? projectedZone : nil)
      rememberSetup()
      savedPortrait = nil
    } catch { status = error.localizedDescription }
  }

  func collectionClip(quick: Bool) -> FullSwingClip? {
    guard quick ? canRecordVideo : canCollect, let info else { return nil }
    var clip = snapshot(info, quick: quick)
    clip.continuous = .init(zone: quick ? nil : (projectedZone ?? zone), lensFeet: quick ? nil : heightFeet)
    if let trial = clip.capture.stereo?.trial {
      clip.continuous?.stereoTrial = trial
    }
    return clip
  }

  func startCollection(quick: Bool = false) {
    guard let clip = collectionClip(quick: quick) else { return }
    if quick && markingLine { clearLine() }
    guard prepare(clip) else { return }
    rememberSetup()
    // Keep a stationary mount across takes and validate its pose independently for each one.
    previousIdleSetting = UIApplication.shared.isIdleTimerDisabled
    UIApplication.shared.isIdleTimerDisabled = true
    continuous = RecordingTiming()
    camera.record(to: clip.movie, mount: mount, progress: { timing in
      if self.continuous != nil { self.continuous = timing }
      self.active?.continuous?.timing = timing
    }) { error in
      self.finishCollection(error)
    }
    // A stalled encoder or interrupted camera can stop delivering frames
    // without failing the writer. The on-screen clock follows accepted video.
    timer = Task {
      var count = 0
      var stalled = 0
      while !Task.isCancelled {
        do { try await Task.sleep(for: .seconds(1)) } catch { return }
        guard let continuous = self.continuous else { return }
        stalled = continuous.frames == count ? stalled + 1 : 0
        count = continuous.frames
        if stalled >= 5 {
          stopCollection(reason: "Camera stopped sending video")
          return
        }
        do { try CaptureReadiness.live() }
        catch {
          stopCollection(reason: error.localizedDescription)
          return
        }
      }
    }
  }

  func stopCollection(reason: String? = nil) {
    guard continuous != nil else { return }
    timer?.cancel()
    active?.interrupted = reason != nil
    active?.continuous?.stopReason = reason
    continuous = nil
    saving = true
    finalizing = UIApplication.shared.beginBackgroundTask(withName: "Save recording") { [weak self] in
      self?.endFinalization()
    }
    camera.end()
  }

  private func endFinalization() {
    guard finalizing != .invalid else { return }
    UIApplication.shared.endBackgroundTask(finalizing)
    finalizing = .invalid
  }

  private func finishCollection(_ error: String?) {
    timer?.cancel()
    continuous = nil
    saving = false
    UIApplication.shared.isIdleTimerDisabled = previousIdleSetting
    defer {
      active = nil
      endFinalization()
    }
    guard var clip = active else { return }
    preserveResult = !requested
    if let error {
      clip.interrupted = true
      clip.continuous?.stopReason = error
      clip.continuous?.timing = nil
    }
    do {
      try clip.write()
      if let error {
        status = "Recording failed · " + error
      } else if let reason = clip.continuous?.stopReason {
        status = reason + " · Partial video saved in Clips"
      } else {
        status = "Saved in Clips · " + clip.summary
      }
    } catch {
      status = "Could not update recording details · " + error.localizedDescription
    }
  }

  private func prepare(_ clip: FullSwingClip) -> Bool {
    do {
      try CaptureReadiness.live()
      try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
      try clip.write()
    } catch {
      status = error.localizedDescription
      return false
    }
    preserveResult = false
    active = clip
    savedPortrait = nil
    status = ""
    return true
  }

  func record() {
    guard ready, let info else { return }
    let clip = snapshot(info)
    guard prepare(clip) else { return }
    remaining = 10
    camera.record(to: clip.movie, mount: mount) { error in
      self.finish(error: error)
    }
    timer = Task {
      let deadline = ContinuousClock.now + .seconds(10)
      while !Task.isCancelled && remaining > 0 {
        do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
        if .now >= deadline {
          end()
          return
        }
        remaining = Int(ContinuousClock.now.duration(to: deadline).components.seconds) + 1
      }
    }
  }

  func end() {
    guard remaining > 0 else { return }
    timer?.cancel()
    remaining = 0
    saving = true
    camera.end()
  }

  private func finish(error: String?) {
    timer?.cancel()
    remaining = 0
    guard var clip = active else { return }
    active = nil
    saving = true
    Task {
      defer { saving = false }
      do {
        if let error { throw Issue(error) }
        clip.clock = try await FullSwingClock.read(
          clip.movie, mount: clip.mount, capture: clip.capture)
        try clip.write()
        status = "Saved · \(clip.summary)"
        if clip.viewpoint == .trailArm, PortraitAnalysis.available {
          savedPortrait = clip
          PortraitLibrary.shared.run(clip)
        }
      } catch {
        status = error.localizedDescription
      }
    }
  }
}

struct FullSwingView: View {
  @State private var scanning = false
  @State private var confirmStereo = false
  @State private var comparison: MatScanSnapshot?
  @State private var restartingScan = false
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var scene
  @StateObject private var recorder: FullSwingRecorder
  @StateObject private var play: PortraitPlay
  @StateObject private var assist = HandsFree()
  #if targetEnvironment(simulator)
    @State private var ranFixture = false
  #endif
  @State private var guide = false
  @State private var heightText = ""
  @State private var editedHeight = false
  @State private var matRetry = false
  @State private var foamDetails = true
  @State private var library = false
  @State private var clips: [FullSwingClip] = []
  @State private var movie: URL?
  @State private var replay: FullSwingClip?
  @State private var studyClip: FullSwingClip?
  @State private var review: FullSwingClip?
  @ObservedObject private var analysis = PortraitLibrary.shared
  init(
    map: GameMap?, resume: RoundRecord? = nil, options: GameOptions? = nil, showClips: Bool = false,
    golferID: UUID? = nil, position: PhonePosition = .behind, scan: MatScanSnapshot? = nil
  ) {
    let current = !showClips && resume == nil && scan?.position == position.scanPosition ? scan : nil
    let eligible = position == .behind && !showClips && resume == nil
    _comparison = State(initialValue: eligible && current?.hasPair == true ? current : nil)
    #if targetEnvironment(simulator)
      if eligible && CommandLine.arguments.contains("-matScanComparisonFixture") {
        _comparison = State(initialValue: .example)
      }
    #endif
    _play = StateObject(wrappedValue: PortraitPlay(map: map, resume: resume, options: options, golferID: golferID))
    _recorder = StateObject(
      wrappedValue: FullSwingRecorder(
        viewpoint: map == nil ? FullSwingViewpoint(position: position) : .trailArm,
        golferID: golferID, resume: resume, recordOnly: map == nil, scan: current))
    _library = State(initialValue: showClips)
    if showClips { _clips = State(initialValue: FullSwingClip.recent(for: golferID)) }
  }

  var body: some View {
    if scanning {
      MatScanView(position: recorder.viewpoint.position.scanPosition, onFinish: { result in
        recorder.acceptScan(result)
        comparison = result.hasPair ? result : nil
        scanning = false
      }, onSkip: {
        recorder.acceptScan(nil)
        scanning = false
      })
    } else {
      camera
    }
  }

  private func openMatScan() {
    guard !restartingScan, !recorder.busy, !play.active, !library else { return }
    restartingScan = true
    // Release AV capture before AR requests the same lens. Its guide handles rotation.
    recorder.releaseForScan {
      guard restartingScan else { return }
      restartingScan = false
      comparison = nil
      if recorder.mount == .landscape { DimpleOrientation.apply(nil) }
      scanning = true
    }
  }

  private var camera: some View {
    Group {
      if play.active {
        PortraitPlayView(play: play, recorder: recorder) { dismiss() }
      } else {
        // Keep the high-speed session alive from comparison into normal setup.
        ZStack {
          if let scan = comparison, recorder.stereoProgress == nil {
            MatScanComparison(scan: scan, recorder: recorder, onRescan: openMatScan) { comparison = nil }
          } else {
            controls
          }
        }
        .disabled(restartingScan)
      }
    }
    .onAppear {
      if recorder.mount == .landscape { DimpleOrientation.apply(.horizontal) }
    }
    .onChange(of: scene, initial: true) { _, phase in
      if phase == .active && !restartingScan && !library && review == nil && replay == nil { recorder.start() }
      if phase == .background {
        comparison = nil
        play.pause(recorder)
        recorder.stop()
      }
    }
    .onDisappear {
      guard !play.reviewing, !guide else { return }
      restartingScan = false
      play.pause(recorder)
      recorder.stop()
    }
    .interactiveDismissDisabled(play.active || recorder.busy || restartingScan)
    .alert("Check both cameras", isPresented: $confirmStereo) {
      Button("Start check") { recorder.checkStereo() }
      Button("Cancel", role: .cancel) {}
    } message: {
      Text("Keep the phone mounted with the floor or mat filling most of the lower half. Dimple checks both lenses, then Main at 240 fps. Align the target afterward. Only measurements are saved.")
    }
    .alert(recorder.stereo?.trial.isBall == true ? "Ball calibration"
      : recorder.stereo?.trial.isAR == true ? "AR mat check" : "Stereo check", isPresented: Binding(
      get: { recorder.stereoMessage != nil },
      set: { if !$0 { recorder.stereoMessage = nil } }
    )) {
      if recorder.stereo?.heightMeters == nil {
        Button(recorder.stereo?.trial.isAR == true ? "Scan mat again" : "Try AR mat scan", action: openMatScan)
          .accessibilityIdentifier("portraitTryAR")
      }
      Button("Continue", role: .cancel) {}
    } message: { Text(recorder.stereoMessage ?? "") }
    .statusBarHidden()
  }

  private var controls: some View {
    VStack(spacing: 0) {
      if recorder.guidingBall {
        ballGuideHeader
      } else {
        header
      }
      if let progress = recorder.stereoProgress {
        Spacer()
        ProgressView().tint(.white)
        Text(progress).font(.headline).multilineTextAlignment(.center).padding()
        Text("Keep the stand still until the main camera returns.").foregroundStyle(quiet)
        Spacer()
      } else if library {
        archive.padding(.horizontal, 14)
      } else if recorder.mount == .landscape {
        GeometryReader { geo in
          HStack(spacing: 0) {
            preview
            ScrollView { setupFooter }
              .scrollBounceBehavior(.basedOnSize)
              .frame(width: min(340, max(252, geo.size.width * 0.36)))
          }
        }
      } else {
        preview
        if let saved = recorder.savedPortrait, !recorder.guidingBall {
          resultButton(saved).padding(.horizontal, 20)
        }
        setupFooter
      }
    }
    .background(ink.ignoresSafeArea()).foregroundStyle(linen).tint(accent)
    .statusBarHidden().interactiveDismissDisabled(recorder.busy)
    .handsFree(
      assist, active: !library && !guide && !recorder.guidingBall && review == nil && replay == nil && studyClip == nil
        && movie == nil && !play.active && recorder.continuous == nil,
      canSelect: !recorder.busy && !recorder.markingLine, club: recorder.club
    ) { name in
      guard !play.active else { return false }
      return recorder.selectClub(name)
    }
    .onChange(of: recorder.mounted && recorder.zoneMode && recorder.preview != nil && !recorder.busy, initial: true) {
      _, ready in
      if ready && recorder.zone == nil { recorder.setZone(recorder.viewpoint.suggestedZone()) }
    }
    .onChange(of: recorder.search, initial: true) { _, search in
      recorder.checkPlacement(search)
    }
    .onDisappear { recorder.checkPlacement(nil) }
    .onChange(of: guide) { if guide { recorder.keepFloorMarks() } }
    .sheet(isPresented: $guide, onDismiss: {
      if scene == .active && !library { recorder.start() }
    }) { equipment }
    .quickLookPreview($movie)
    .fullScreenCover(item: $replay) { ShotReplay(clip: $0) }
    .sheet(item: $studyClip) { StudyReview(clip: $0) }
    .sheet(item: $review) { clip in
      PortraitReview(clip: clip)
        .onDisappear { if !library && scene == .active { recorder.start() } }
    }
    #if targetEnvironment(simulator)
      .task {
        // Opening Sessions → Clips during a replay test must stay read-only.
        // Launch arguments still apply when the archive creates a fresh view.
        guard !ranFixture, !library else { return }
        ranFixture = true
        if CommandLine.arguments.contains("-ballGuideFixture") {
          recorder.prepareBallGuideFixture()
        } else if recorder.recordOnly && CommandLine.arguments.contains("-recordOnlyFixture") {
          recorder.prepareRecordingFixture()
        } else if CommandLine.arguments.contains("-portraitZoneFixture"),
          let take = FullSwingClip.recent(for: recorder.golferID).first(where: {
            $0.capture.camera == "Synthetic preview" && $0.automatic == nil && $0.club == "7 iron"
          })
        {
          do {
            try await recorder.prepareZoneFixture(take)
            guide = false
          } catch { recorder.markFailure(error.localizedDescription) }
        } else if let mode = UserDefaults.standard.string(forKey: "portraitAutoReplay"),
          let fixture = FullSwingClip.recent(for: recorder.golferID).first(where: {
            $0.capture.camera == "Synthetic preview" && $0.automatic == nil && $0.club == "7 iron"
          })
        {
          try? await Task.sleep(for: .milliseconds(650))
          guide = false
          recorder.selectClub(fixture.club)
          if mode != "selected" {
            play.mode =
              PortraitMode.allCases.first(where: { $0.map?.mode.rawValue == mode }) ?? .practice
          }
          do {
            try await recorder.prepareZoneFixture(fixture)
            try play.start(fixture, recorder: recorder)
          } catch {
            recorder.markFailure(error.localizedDescription)
          }
        } else if CommandLine.arguments.contains("-reviewPortraitFixture") {
          try? await Task.sleep(for: .milliseconds(650))
          clips = FullSwingClip.recent(for: recorder.golferID).filter { $0.capture.camera == "Synthetic preview" }
          guide = false
          library = true
          for clip in clips { analysis.run(clip) }
          review = clips.first
        }
      }
    #endif
  }

  private var header: some View {
    HStack {
      Button {
        dismiss()
      } label: {
        Image(systemName: "chevron.left").frame(width: 44, height: 44)
      }
      .accessibilityLabel("Done").disabled(recorder.busy)
      if recorder.recordOnly && !library && recorder.continuous == nil && !recorder.markingLine {
        LiveClubButton(id: "recordClub", choices: ClubChoices(
          current: recorder.club, canClear: true, select: recorder.selectClub
        )).disabled(recorder.busy)
      }
      Spacer()
      if recorder.recordOnly && recorder.viewpoint == .trailArm && !library
        && !recorder.markingLine && !recorder.busy {
        Button("Stereo check") { confirmStereo = true }
          .font(.subheadline.weight(.semibold)).foregroundStyle(Color.orange)
          .frame(minHeight: 44).disabled(recorder.info == nil)
          .accessibilityIdentifier("stereoCheck")
      }
      if library {
        Button("Camera") {
          library = false
          recorder.start()
        }.accessibilityIdentifier("cameraClips")
      } else {
        if recorder.continuous == nil { HandsFreeButton(assist: assist) }
        Menu {
          Button {
            guide = true
          } label: {
            Label("Ball and camera settings", systemImage: "slider.horizontal.3")
          }
          if recorder.canCalibrateBall && !showBallEntry {
            Button(action: recorder.beginBallCalibration) {
              Label(recorder.ballCalibrated ? "Recheck ball height" : "Calibrate with ball", systemImage: "scope")
            }.accessibilityIdentifier("calibrateBall")
          }
          Button(action: openMatScan) {
            Label("AR mat scan", systemImage: "viewfinder")
          }
          .accessibilityIdentifier("portraitMatScan")
          Button {
            library = true
            recorder.stop()
            clips = FullSwingClip.recent(for: recorder.golferID)
          } label: {
            Label("Clips", systemImage: "play.rectangle")
          }
          .accessibilityIdentifier("cameraClips")
          Button {
            recorder.record()
          } label: {
            Label("Record 10 s", systemImage: "record.circle")
          }
          .disabled(!recorder.ready).accessibilityIdentifier("recordFullSwing")
        } label: {
          Image(systemName: "ellipsis").frame(width: 44, height: 44)
        }.disabled(recorder.busy).accessibilityLabel("Camera options").accessibilityIdentifier(
          "cameraOptions")
      }
    }
    .overlay {
      if library || !recorder.recordOnly || recorder.markingLine || recorder.mount == .landscape {
        Button(library ? "Clips" : (recorder.markingLine ? "Align target" : setupTitle)) { guide = true }
          .font(.headline).disabled(recorder.busy || library)
          .accessibilityLabel(library ? "Clips" : play.mode.rawValue + " setup")
          .accessibilityIdentifier("cameraGuide")
      }
    }
    .buttonStyle(.plain).padding(.horizontal, 12).padding(.vertical, 4)
  }

  private var setupTitle: String {
    recorder.recordOnly ? "Record · " + recorder.viewpoint.position.label : "Camera setup"
  }

  private var startLabel: String {
    if play.session.round?.mapID == play.gameMap?.id, play.gameMap != nil { return "Resume" }
    switch play.mode {
    case .range: return "Start Range"
    case .course: return "Start round"
    case .closest: return "Start challenge"
    case .shotLab: return "Start Shot Lab"
    case .practice: return "Start recording"
    }
  }

  private var showBallEntry: Bool {
    recorder.canCalibrateBall && recorder.stereo?.heightMeters == nil
      && recorder.zone?.targetLine == nil && !recorder.markingLine && !recorder.guidingBall
  }

  private var ballEntry: some View {
    Button(action: recorder.beginBallCalibration) {
      Label("Calibrate with ball", systemImage: "scope")
    }
    .buttonStyle(GoButton(fill: accent))
    .accessibilityIdentifier("calibrateBall")
    .accessibilityHint("Use a white regulation ball directly on a level mat, without a tee.")
  }

  private var ballGuideHeader: some View {
    HStack {
      Button("Cancel", action: recorder.cancelBallCalibration)
        .frame(minHeight: 44).accessibilityIdentifier("cancelBallCalibration")
      Spacer()
      Text("Ball calibration").font(.headline).accessibilityAddTraits(.isHeader)
      Spacer()
      Button("Manual") {
        recorder.cancelBallCalibration()
        guide = true
      }
      .frame(minHeight: 44).accessibilityLabel("Enter camera height manually")
      .accessibilityIdentifier("ballManualHeight")
    }
    .font(.subheadline.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.78)
    .padding(.horizontal, 18).padding(.vertical, 4)
  }

  private var ballGuideFooter: some View {
    let ready = recorder.ballEstimate != nil
    let count = recorder.ballProgress
    return VStack(alignment: .leading, spacing: 8) {
      HStack {
        if let estimate = recorder.ballEstimate {
          Label("Estimated height", systemImage: "checkmark.circle.fill")
            .foregroundStyle(.mint)
          Spacer()
          Text(estimate.feet.formatted(.number.precision(.fractionLength(2))) + " ft")
            .font(.title3.bold().monospacedDigit())
            .accessibilityIdentifier("ballEstimatedHeight")
        } else {
          Text(recorder.displayedBall == nil ? "Ball on the mat" : "Checking height")
          Spacer()
          Text("\(count) / 6").monospacedDigit().foregroundStyle(quiet)
        }
      }.font(.headline)
      ProgressView(value: Double(count), total: 6).tint(ready ? Color.mint : accent)
        .accessibilityLabel("Stable height samples").accessibilityValue("\(count) of 6")
        .accessibilityIdentifier("ballCalibrationProgress")
      Text(ready
        ? "Confirm the ball is resting directly on the mat without a tee."
        : "Use one white regulation ball without a tee. Tap the mat to move the box.")
        .font(.subheadline).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      Button("Use height and align target", action: recorder.confirmBallCalibration)
        .buttonStyle(GoButton(fill: ready ? .mint : linen)).disabled(!ready)
        .accessibilityIdentifier("confirmBallCalibration")
    }
  }

  private var setupFooter: some View {
    VStack(spacing: 8) {
      if let continuous = recorder.continuous {
        HStack(spacing: 8) {
          Circle().fill(live).frame(width: 10, height: 10)
          Text(continuous.frames == 0 ? "Starting…" : "\(continuous.frames) frames")
            .monospacedDigit()
          Spacer()
          Text("Keep Dimple open").foregroundStyle(quiet)
        }.font(.footnote.weight(.semibold))
        Button("Stop recording") { recorder.stopCollection() }
          .buttonStyle(GoButton(fill: live)).accessibilityIdentifier("stopCollection")
      } else if recorder.remaining > 0 {
        Button("Stop") { recorder.end() }.buttonStyle(GoButton(fill: live))
      } else if recorder.guidingBall {
        ballGuideFooter
      } else if recorder.waitingForStereo {
        if showBallEntry { ballEntry }
        Text("Stereo calibration").font(.headline)
        Text("Mount the phone behind the ball and hold it still. Dimple will check both rear cameras.")
          .font(.subheadline).multilineTextAlignment(.center).foregroundStyle(quiet)
        Button("Use manual height") { recorder.selectManualSetup() }
          .frame(minHeight: 44).accessibilityIdentifier("portraitManualSetup")
      } else if let shown = recorder.stripPreview {
        let angle = shown.strip.center.degrees
        Text(String(format: "Strip points %.1f° %@ of your marks. Use it only if both lines follow the mat toward your target.",
          abs(angle), angle >= 0 ? "right" : "left")).font(.subheadline)
        Button("Keep my marks") { recorder.keepFloorMarks() }.frame(minHeight: 44)
        Button("Use strip aim") { recorder.useStripAim() }
          .buttonStyle(GoButton()).accessibilityIdentifier("portraitUseStrip")
      } else if recorder.markingLine {
        VStack(alignment: .leading, spacing: 5) {
          Text(recorder.firstFloorMark == nil ? "Tap the near point" : "Tap the far point")
            .font(.title2.bold())
          Text(recorder.firstFloorMark == nil
            ? "Choose a long, straight mat edge parallel to the shot."
            : recorder.viewpoint == .lead ? "Follow the same edge toward your target."
            : "Follow the same edge 1–2 m toward your target.")
            .font(.subheadline).foregroundStyle(quiet)
          Divider()
        }
        HStack {
          if recorder.firstFloorMark != nil {
            Label("Near point", systemImage: "checkmark.circle.fill").font(.subheadline.bold())
            Spacer()
            Button("Undo") { recorder.undoNearPoint() }.frame(minHeight: 44)
          }
          Button("Cancel alignment") { recorder.toggleLine() }
            .frame(minHeight: 44).accessibilityIdentifier("markPortraitAim")
        }
        if recorder.recordOnly { quickRecording }
        else { Button(startLabel) {}.buttonStyle(GoButton()).disabled(true) }
      } else {
        if recorder.zoneMode && recorder.heightFeet != nil {
          VStack(alignment: .leading, spacing: 5) {
            if recorder.zone?.targetLine == nil {
              Text("Hitting zone").font(.title2.bold())
              Text("Tap the mat to move the box. Drag a corner to resize it.")
                .font(.subheadline).foregroundStyle(quiet)
            } else {
              HStack {
                Label("Target aligned", systemImage: "checkmark.circle.fill").font(.headline)
                if !recorder.recordOnly && recorder.viewpoint == .trailArm {
                  Spacer()
                  Button("Check mat edges") { recorder.checkStrip() }.font(.subheadline.bold())
                    .frame(minHeight: 44).disabled(recorder.busy)
                    .accessibilityIdentifier("portraitCheckMat")
                }
              }
            }
            Divider()
          }
        }
        HStack(spacing: 12) {
          Button { guide = true } label: {
            HStack(spacing: 10) {
              ballIcon(foam: recorder.useFoam, size: 26)
              VStack(alignment: .leading, spacing: 2) {
                Text(recorder.ballLabel).font(.headline)
                Text(lensSummary).font(.caption).foregroundStyle(recorder.checkLensHeight ? caution : quiet)
              }
              Image(systemName: "slider.horizontal.3").font(.footnote).foregroundStyle(quiet)
            }.frame(minHeight: 48).contentShape(Rectangle())
          }.buttonStyle(.plain).disabled(recorder.busy).accessibilityIdentifier("portraitEquipment")
          Spacer(minLength: 0)
          if (!recorder.recordOnly || recorder.mount == .landscape) && !library {
            let repeatStereo = recorder.stereo?.heightMeters != nil && recorder.stereo?.trial.isAR == false
              && !recorder.ballCalibrated
            Button(repeatStereo ? "Recheck" : "Stereo check") {
              confirmStereo = true
            }.disabled(recorder.busy || recorder.info == nil).frame(minHeight: 44)
              .accessibilityIdentifier("stereoCheck")
          }
          if recorder.zoneMode && recorder.zone?.targetLine != nil {
            Button("Realign") { recorder.toggleLine() }
              .disabled(recorder.busy).accessibilityIdentifier("portraitQuickAim")
          }
        }.font(.subheadline.weight(.semibold))
        if showBallEntry { ballEntry }
        if showBallEntry && recorder.heightFeet == nil {
          Button("Enter camera height") { guide = true }
            .font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity, minHeight: 44)
            .accessibilityIdentifier("portraitEnterHeight")
        } else if recorder.zoneMode && recorder.heightFeet == nil {
          Button("Enter camera height") { guide = true }
            .buttonStyle(GoButton()).disabled(recorder.busy)
            .accessibilityIdentifier("portraitEnterHeight")
          if recorder.recordOnly { quickRecording }
        } else if recorder.zoneMode && recorder.zone?.targetLine == nil {
          Button("Align target") { recorder.toggleLine() }
            .buttonStyle(GoButton()).disabled(recorder.zone == nil || recorder.busy)
            .accessibilityIdentifier("portraitQuickAim")
          if recorder.recordOnly { quickRecording }
        } else if recorder.recordOnly {
          if let info = recorder.info {
            Text("\(info.fps) fps · About \(info.fps * 9 / 4) MB/min · Video only")
              .font(.footnote).foregroundStyle(quiet)
          }
          Button("Start recording") { recorder.startCollection() }
            .buttonStyle(GoButton()).disabled(!recorder.canCollect)
            .accessibilityIdentifier("startCollection")
        } else if PortraitAnalysis.liveAvailable(foam: recorder.useFoam) {
          Button(startLabel) { recorder.startAuto(play) }
            .buttonStyle(GoButton())
            .disabled(!recorder.canStart(play.mode) || (recorder.useFoam
              && (!recorder.profile.isValid || (play.mode != .practice && !ClubLab.available))))
            .accessibilityIdentifier("startPortraitAuto")
        } else {
          Button("Record 10 s") { recorder.record() }.buttonStyle(GoButton())
            .disabled(!recorder.ready).accessibilityIdentifier("recordFullSwing")
        }
      }
    }.padding(.horizontal, 20).padding(.vertical, 12).frame(maxWidth: 620)
  }

  private var quickRecording: some View {
    Button { recorder.startCollection(quick: true) } label: {
      Label("Record without setup", systemImage: "record.circle")
        .font(.subheadline.bold()).frame(maxWidth: .infinity, minHeight: 44)
    }
    .disabled(!recorder.canRecordVideo)
    .accessibilityIdentifier("quickCollection")
    .accessibilityHint("Save continuous video without a marked zone or aim.")
  }

  private var lensSummary: String {
    if recorder.checkLensHeight { return "Check height · Tap to review" }
    if let mount = recorder.stereo, let h = mount.heightMeters {
      return mount.trial.sourceName + String(format: " · %.1f cm", h * 100)
    }
    if recorder.stereo != nil { return recorder.heightDisplay.map { "Manual · \($0) ft" } ?? "Set height" }
    return recorder.heightDisplay.map { "Camera · \($0) ft" } ?? "Camera setup"
  }

  private var heightRange: String {
    switch recorder.viewpoint {
    case .trailArm: "0.98 to 5.25"
    case .rear: "0.33 to 5.25"
    case .lead: "1.64 to 8.2"
    }
  }

  private var cameraHeight: some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack(spacing: 12) {
        Text("Camera height").font(.title3.bold())
        Spacer(minLength: 0)
        HStack(spacing: 6) {
          TextField("3.5", text: Binding(get: { heightText }, set: {
            heightText = $0
            editedHeight = true
          }))
            .multilineTextAlignment(.trailing).keyboardType(.decimalPad)
            .font(.title2.bold().monospacedDigit()).frame(width: 88)
            .accessibilityLabel("Camera height in feet")
            .accessibilityIdentifier("portraitLensFeet")
          Text("ft").foregroundStyle(quiet)
        }.frame(minHeight: 46).overlay(alignment: .bottom) { Divider() }
      }
      if let mount = recorder.stereo, let h = mount.heightMeters {
        let measured = recorder.ballCalibrated
          ? String(format: "Ball estimate %.1f cm.", h * 100)
          : mount.trial.sourceName + String(format: " measured %.1f cm.", h * 100)
        Text("\(measured) Editing the height switches to manual calibration.")
          .font(.footnote).foregroundStyle(quiet)
      }
      if !recorder.ballCalibrated, !recorder.useFoam, let estimate = recorder.matCheckHeight {
        let feet = estimate.feet.formatted(.number.precision(.fractionLength(2)))
        let mismatch = recorder.conflictsWithMatCheck(PortraitLensHeight(heightText))
        let lock = recorder.matLock
        Text("Check this height with a tape measure. Use one white regulation ball directly on the mat, without a tee.")
          .font(.footnote.weight(.medium)).foregroundStyle(mismatch ? caution : quiet)
          .accessibilityIdentifier("portraitMatCheck")
        Button("I verified \(feet) ft · Use this height") {
          guard let value = PortraitLensHeight(feet),
            recorder.confirmMatHeight(value, lock: lock)
          else { matRetry = true; return }
          matRetry = false
          heightText = value.display
          guide = false
        }
        .buttonStyle(ToolButton()).accessibilityIdentifier("portraitUseMatHeight")
      } else if !recorder.ballCalibrated && recorder.viewpoint == .trailArm && !recorder.recordOnly && !recorder.useFoam {
        Text("For a second check, place one regulation ball directly on the mat in the box.")
          .font(.footnote).foregroundStyle(quiet)
      }
      if matRetry && !recorder.useFoam {
        Text("The reading changed. Keep the ball still and confirm the new reading or enter the measured height.")
          .font(.footnote).foregroundStyle(caution)
      }
      if !heightText.isEmpty && !recorder.validHeight(heightText) {
        Text("Enter \(heightRange) ft, with up to three decimal places.")
          .font(.footnote).foregroundStyle(caution)
      } else if !recorder.ballCalibrated || editedHeight {
        Text("Measure from the mat to the center of the rear lens.\n3 ft 6 in = 3.5 ft. Update if you move the phone.")
          .font(.footnote).foregroundStyle(quiet)
      }
    }
  }

  private func ballIcon(foam: Bool, size: CGFloat) -> some View {
    Circle().fill(RadialGradient(
      colors: foam ? [glow, accent, Color(red: 0.68, green: 0.25, blue: 0.06)]
        : [.white, linen, Color(white: 0.54)],
      center: .init(x: 0.33, y: 0.25), startRadius: 0, endRadius: size * 0.8))
      .frame(width: size, height: size).accessibilityHidden(true)
  }

  private func ballOption(_ name: String, foam: Bool) -> some View {
    let selected = recorder.useFoam == foam
    return Button {
      recorder.useFoam = foam
      recorder.rememberSetup()
    } label: {
      HStack(spacing: 8) {
        Image(systemName: selected ? "checkmark.circle.fill" : "circle")
          .font(.title3).foregroundStyle(selected ? accent : quiet)
        ballIcon(foam: foam, size: 30)
        Text(name).font(.subheadline.weight(.semibold)).minimumScaleFactor(0.85)
        Spacer(minLength: 0)
      }.frame(minHeight: 50).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
      .disabled(recorder.busy || play.session.round?.camera == .swing)
      .accessibilityIdentifier(foam ? "portraitFoam" : "portraitRegulation")
  }

  private var equipment: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          HStack(alignment: .firstTextBaseline) {
            Text("Camera setup").font(.largeTitle.bold()).tracking(-1).accessibilityAddTraits(.isHeader)
            Spacer()
            Text(recorder.viewpoint.position.label).font(.subheadline).foregroundStyle(quiet)
          }
          Divider()
          if recorder.zoneMode {
            cameraHeight
            Divider()
            VStack(alignment: .leading, spacing: 12) {
              Text("Ball type").font(.title3.bold())
              HStack(spacing: 10) {
                ballOption("Regulation", foam: false)
                ballOption("Foam", foam: true)
              }
              if recorder.useFoam {
                DisclosureGroup("Foam details", isExpanded: $foamDetails) {
                  PracticeBallControls(profile: $recorder.profile).padding(.top, 12)
                }.disabled(play.session.round?.camera == .swing)
                if !recorder.recordOnly {
                  Text("Use a contrasting mat and keep the club in view. Unclear swings stay unscored.")
                    .font(.footnote).foregroundStyle(quiet)
                }
                if !recorder.recordOnly && !ClubLab.available {
                  Text("Foam scoring unavailable. Choose Record only.").font(.footnote).foregroundStyle(caution)
                }
              }
            }
            Divider()
          }
          if recorder.mount == .portrait && !recorder.useFoam {
            MountDiagram(height: PortraitLensHeight(heightText)?.display)
          }
          Text(recorder.mount == .portrait
            ? "Set the phone upright, 2.5 m back and 48 cm toward your feet from the target line. Keep your shoes and raised club in view."
            : recorder.viewpoint.position.instructions(recordOnly: true))
            .font(.subheadline).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
          Divider()
          DisclosureGroup("Camera details") {
            VStack(alignment: .leading, spacing: 14) {
              if recorder.zoneMode {
                Button("Reset zone and aim") {
                  recorder.resetZone()
                  guide = false
                }.frame(minHeight: 44).accessibilityIdentifier("clearPortraitZone")
              }
              if let aim = recorder.floorAimSummary { Text(aim) }
              if !recorder.recordOnly && !recorder.useFoam && PortraitAnalysis.nativeAvailable {
                Toggle("Impact sound timing", isOn: Binding(
                  get: { recorder.soundTiming }, set: recorder.setSoundTiming))
                  .accessibilityIdentifier("portraitSoundTiming")
                Text("Uses the microphone to check timing. No audio is saved.").font(.footnote).foregroundStyle(quiet)
              }
              if let info = recorder.info {
                Text(info.exposureSummary)
                if recorder.mount == .portrait {
                  Text(recorder.stanceHint)
                  Text(String(format: "Tilt %.1f° · Lean %.1f°", recorder.pitch, recorder.lean))
                } else {
                  Text(String(format: "Tilt %.1f°", recorder.pitch))
                }
                Text(recorder.timingStatus).accessibilityIdentifier("portraitTimingStatus")
                Text(recorder.mount == .portrait
                  ? "Keep the phone still and move a horizontal edge up and down across the center for six seconds."
                  : "Keep the phone still and move a vertical edge left and right across the center for six seconds.")
                  .font(.footnote).foregroundStyle(quiet)
                Button("Timing") { recorder.sweep(); guide = false }
                  .disabled(!recorder.mounted || recorder.busy || recorder.markingLine)
              }
            }.padding(.top, 12)
          }
        }.padding(.horizontal, 22).padding(.vertical, 14).frame(maxWidth: 580)
      }.background(backdrop).foregroundStyle(linen)
        .navigationBarTitleDisplayMode(.inline)
        .scrollDismissesKeyboard(.immediately)
        .safeAreaInset(edge: .bottom) {
          Button {
            guide = false
          } label: {
            HStack {
              Text(recorder.zoneMode ? "Frame hitting zone" : "Done")
              Spacer()
              Image(systemName: "arrow.right")
            }
          }.buttonStyle(GoButton())
            .disabled(recorder.zoneMode && !recorder.validHeight(heightText))
            .accessibilityIdentifier("frameFullSwing")
            .padding(.horizontal, 22).padding(.vertical, 10).background(ink)
        }
    }.tint(accent).preferredColorScheme(.dark)
      .onAppear {
        heightText = recorder.heightDisplay ?? ""
        editedHeight = false
        matRetry = false
      }
      .onChange(of: recorder.heightDisplay) { _, current in
        // A setup check may finish while the equipment sheet is open.
        if !editedHeight { heightText = current ?? "" }
      }
      .onDisappear {
        if editedHeight && recorder.zoneMode { recorder.enterHeight(heightText) }
        recorder.rememberSetup()
      }
  }

  private var preview: some View {
    GeometryReader { geo in
      ZStack {
        Color.black
        if let frame = recorder.preview {
          Image(decorative: frame, scale: 1, orientation: recorder.mount == .portrait ? .right : .up).resizable()
          if !recorder.zoneMode && !recorder.busy && recorder.marks.count < 2,
            let guide = recorder.placement
          {
            Path { path in
              path.move(
                to: CGPoint(x: geo.size.width * guide.ball.x, y: geo.size.height * guide.ball.y))
              path.addLine(
                to: CGPoint(x: geo.size.width * guide.line.x, y: geo.size.height * guide.line.y))
            }
            .stroke(.white.opacity(0.85), style: StrokeStyle(lineWidth: 2, dash: [4, 4]))
            .allowsHitTesting(false)
            if recorder.marks.isEmpty {
              if let walls = recorder.aimLane(from: guide.ball) {
                PortraitAimLane(ball: guide.ball, walls: walls, marked: false)
              }
              PortraitZoneBox(zone: .drawing(from: guide.ball, to: guide.ball))
            }
          }
          if recorder.marks.count == 2 {
            Path { line in
              line.addLines(recorder.marks.map {
                CGPoint(x: $0.x * geo.size.width, y: $0.y * geo.size.height)
              })
            }.stroke(accent, lineWidth: 2).allowsHitTesting(false)
          }
          if !recorder.zoneMode, !recorder.busy, let center = recorder.displayedBall {
            PortraitBallConfirmation(point: center, size: geo.size)
          }
          ForEach(Array(recorder.marks.enumerated()), id: \.offset) { index, mark in
            Circle().stroke(index == 0 ? accent : clubColor, lineWidth: 2)
              .frame(width: 14, height: 14)
              .position(x: geo.size.width * mark.x, y: geo.size.height * mark.y)
          }
        }
        if recorder.preview == nil {
          Image(systemName: "iphone").font(.largeTitle).foregroundStyle(quiet)
        }
        if recorder.zoneMode && !recorder.busy {
          PortraitZonePicker(recorder: recorder)
        }
        if !recorder.zoneMode && !recorder.busy {
          Color.clear.contentShape(Rectangle())
            .onTapGesture { point in
              recorder.tap(Pixel(point.x / geo.size.width, point.y / geo.size.height))
            }
        }
      }
    }
    .aspectRatio(recorder.mount == .portrait ? 9.0 / 16 : 16.0 / 9, contentMode: .fit)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .background(Color.black)
    .overlay(alignment: .topLeading) {
      if recorder.guidingBall {
        BallMountHint(recorder: recorder)
          .frame(maxWidth: .infinity, maxHeight: .infinity,
            alignment: (recorder.zone?.displayed.midY ?? 1) < 0.5 ? .bottom : .top)
          .padding(12).allowsHitTesting(false)
      } else {
        Text(showBallEntry && recorder.heightFeet == nil && recorder.mounted && recorder.status.isEmpty
          ? "Calibrate with a ball or enter the camera height."
          : recorder.message(for: play.mode))
          .font(.footnote.weight(.semibold)).foregroundStyle(.white)
          .padding(.horizontal, 12).padding(.vertical, 9)
          .background(.black.opacity(0.72), in: RoundedRectangle(cornerRadius: 14))
          .padding(14).allowsHitTesting(false).accessibilityIdentifier("portraitStanceHint")
      }
    }
    .overlay {
      if recorder.remaining > 0 || recorder.continuous != nil {
        Rectangle().strokeBorder(live, lineWidth: 4).allowsHitTesting(false)
      }
    }
  }

  private func resultButton(_ clip: FullSwingClip) -> some View {
    Button {
      if !library { recorder.stop() }
      review = clip
    } label: {
      HStack {
        if analysis.running.contains(clip.id) {
          ProgressView().tint(accent)
          Text("Analyzing swing…")
        } else if analysis.errors[clip.id] != nil {
          Label("Check take", systemImage: "exclamationmark.triangle")
        } else if let result = analysis.results[clip.id] {
          if let flight = result.projection {
            Text(
              String(
                format: clip.foam == nil ? "%.1f mph · %.1f yd" : "Simulated · %.1f mph · %.1f yd",
                flight.launch.mph, flight.carryYards))
          } else {
            Text(result.strike?.summary ?? (clip.foam == nil ? "No flight" : "Foam · No score"))
          }
        } else {
          Text("Analyze swing")
        }
        Spacer()
        Text("Review")
        Image(systemName: "chevron.right")
      }.font(.subheadline.bold().monospacedDigit()).foregroundStyle(accent)
        .padding(.vertical, 8).contentShape(Rectangle())
    }.buttonStyle(.plain).disabled(recorder.busy).onAppear { analysis.load(clip) }
  }

  private var archive: some View {
    ScrollView {
      if clips.isEmpty {
        Text("No full swings saved yet. Record a take to review it here.")
          .foregroundStyle(quiet).padding()
      }
      LazyVStack(spacing: 10) {
        ForEach(clips, id: \.id) { clip in
          VStack {
            HStack {
              VStack(alignment: .leading, spacing: 3) {
                Text(clip.archiveTitle).font(.headline)
                Text(clip.requestedAt.formatted()).font(.caption)
                Text(clip.summary).font(.caption.monospacedDigit()).foregroundStyle(quiet)
              }
              Spacer()
              if StudyReview.supported(clip) {
                Button {
                  studyClip = clip
                } label: {
                  Image(systemName: "scope").frame(width: 42, height: 44)
                }.accessibilityLabel("Inspect experimental ball detections")
              }
              Button {
                if clip.continuous == nil && clip.viewpoint == .trailArm && clip.mount == .portrait {
                  replay = clip
                } else {
                  movie = clip.movie
                }
              } label: {
                Image(systemName: "play.fill").frame(width: 42, height: 44)
              }.accessibilityLabel("Play swing")
              ShareLink(items: [clip.movie, clip.sidecar]) {
                Image(systemName: "square.and.arrow.up").frame(width: 42, height: 44)
              }.accessibilityLabel("Share movie and camera data")
            }
            if clip.viewpoint == .trailArm, !clip.manuallyKept, PortraitAnalysis.available {
              resultButton(clip)
            }
          }.padding(12).surface()
        }
      }
    }
  }
}

/// A preview aid only. The walls and chevrons are drawn above the image,
/// never into the buffer seen by the trigger, detector or movie writer.
struct PortraitAimLane: View {
  let ball: Pixel
  let walls: (left: [Pixel], right: [Pixel], end: Pixel)
  let marked: Bool

  var body: some View {
    Canvas { context, size in
      func point(_ p: Pixel) -> CGPoint { CGPoint(x: p.x * size.width, y: p.y * size.height) }
      func wall(_ corners: [Pixel], color: Color) {
        let p = corners.map(point)
        var panel = Path()
        panel.addLines(p)
        panel.closeSubpath()
        context.fill(
          panel,
          with: .linearGradient(
            Gradient(colors: [color.opacity(0.28), color.opacity(0.10)]), startPoint: p[0],
            endPoint: p[2]))
        context.stroke(panel, with: .color(color.opacity(0.55)), lineWidth: 0.8)
        var base = Path()
        base.addLines([p[0], p[1]])
        context.stroke(base, with: .color(color.opacity(0.88)), lineWidth: 1.45)
      }
      wall(walls.left, color: setupBlue)
      wall(walls.right, color: setupRed)

      let start = point(ball)
      let end = point(walls.end)
      let distance = hypot(end.x - start.x, end.y - start.y)
      guard distance > 30 else { return }
      var axis = Path()
      axis.move(to: start)
      axis.addLine(to: end)
      context.stroke(
        axis, with: .color(.white.opacity(0.75)), style: StrokeStyle(lineWidth: 1.5, dash: [5, 6]))
      context.translateBy(x: start.x, y: start.y)
      context.rotate(by: .radians(atan2(end.y - start.y, end.x - start.x)))
      for fraction in [0.34, 0.53, 0.71] {
        let d = distance * fraction
        let span = min(distance * 0.10, size.width * 0.045) * (1 - fraction * 0.66)
        var chevron = Path()
        chevron.addLines([
          CGPoint(x: d - span * 0.7, y: -span), CGPoint(x: d, y: 0),
          CGPoint(x: d - span * 0.7, y: span),
        ])
        context.stroke(
          chevron, with: .color(.black.opacity(0.28)),
          style: StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
        context.stroke(
          chevron, with: .color(.white.opacity(0.86)),
          style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
      }
    }
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("Aim between the blue left wall and red right wall.")
    .accessibilityValue(marked ? "Floor aim" : "Camera aim")
    .accessibilityIdentifier("portraitAimLane")
  }
}

struct PortraitZoneBox: View {
  let zone: PortraitZone
  var locked = false
  var mount: FullSwingMount = .portrait
  var body: some View {
    GeometryReader { geo in
      let bounds = mount == .portrait ? zone.displayed : CGRect(
        x: Double(zone.minX) / 960, y: Double(zone.minY) / 540,
        width: Double(zone.maxX - zone.minX + 1) / 960, height: Double(zone.maxY - zone.minY + 1) / 540)
      let rect = bounds.applying(
        CGAffineTransform(scaleX: geo.size.width, y: geo.size.height))
      SetupBox(rect: rect, locked: locked)
    }
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("Ball placement box")
    .accessibilityIdentifier("portraitStanceGuide")
  }
}

private struct PortraitBallConfirmation: View {
  let point: Pixel
  let size: CGSize

  var body: some View {
    Image(systemName: "checkmark.circle.fill")
      .font(.system(size: 17, weight: .bold)).foregroundStyle(ink, accent)
      .shadow(color: .black.opacity(0.7), radius: 2)
      .position(x: point.x * size.width, y: max(12, point.y * size.height - 20))
      .accessibilityLabel("Ball found").accessibilityIdentifier("portraitBallFound")
      .allowsHitTesting(false)
  }
}

/// The aim lane follows a measured resting ball during setup. If the mat is
/// empty, its origin is only a visual guide at the middle of the box.
struct PortraitZoneGuide: View {
  @ObservedObject var recorder: FullSwingRecorder
  let zone: PortraitZone?
  var locked = false
  var editing = false
  var liveBall: Pixel?

  var body: some View {
    GeometryReader { geo in
      if let zone, recorder.markingLine {
        PortraitZoneBox(zone: zone, mount: recorder.mount)
      } else if let zone {
        let raw = editing && zone == recorder.zone ? recorder.detection.center : liveBall
        if let guide = recorder.ground(zone, ball: raw) {
          GroundOverlay(guide: guide, portrait: recorder.mount == .portrait, locked: locked || guide.ball != nil,
            surface: recorder.surface, handles: editing)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Projected mat and direction walls")
            .accessibilityValue(zone.targetLine == nil ? "Camera aim" : "Floor aim")
            .accessibilityIdentifier("portraitAimLane")
          Color.clear.accessibilityElement().accessibilityLabel("Ball placement box")
            .accessibilityIdentifier("portraitStanceGuide")
          if let found = guide.ball {
            if let frame = recorder.preview {
              AddressShaft(frame: frame, ball: found, diameter: guide.diameter, portrait: true)
            }
            PortraitBallConfirmation(
              point: Pixel((539.5 - found.y) / 540, (found.x + 0.5) / 960), size: geo.size)
          }
        } else {
          PortraitZoneBox(zone: zone, mount: recorder.mount)
        }
      }
    }.allowsHitTesting(false)
  }
}

/// Guidance sits opposite the selected box so it never obscures the ball.
private struct BallMountHint: View {
  @ObservedObject var recorder: FullSwingRecorder

  private var symbol: String {
    // In portrait +roll puts the phone's left edge lower. Clockwise raises it.
    if abs(recorder.ballRoll) > 45 { return "iphone" }
    if !recorder.mounted && abs(recorder.pitch) >= 45 {
      return recorder.pitch > 0 ? "arrow.up" : "arrow.down"
    }
    if abs(recorder.ballRoll) >= 12 {
      return recorder.ballRoll > 0 ? "arrow.clockwise" : "arrow.counterclockwise"
    }
    if !recorder.mounted { return "iphone" }
    return recorder.ballEstimate == nil ? "scope" : "checkmark.circle.fill"
  }

  var body: some View {
    VStack(spacing: 9) {
      HStack(spacing: 9) {
        Image(systemName: symbol).font(.title3.bold())
          .foregroundStyle(recorder.ballEstimate == nil ? accent : Color.mint)
          .accessibilityHidden(true)
        Text(recorder.ballHint).font(.subheadline.weight(.semibold))
          .fixedSize(horizontal: false, vertical: true)
          .accessibilityIdentifier("ballCalibrationHint")
      }
      if abs(recorder.ballRoll) <= 45 && recorder.ballEstimate == nil {
        HStack(spacing: 12) {
          ZStack {
            Capsule().fill(linen.opacity(0.55)).frame(width: 72, height: 2)
            Capsule().fill(abs(recorder.ballRoll) < 3 ? Color.mint : accent)
              .frame(width: 50, height: 4).rotationEffect(.degrees(recorder.ballRoll))
          }
          .frame(height: 22).accessibilityHidden(true)
          Text(String(format: "Lean %.1f°", abs(recorder.ballRoll)))
          Text(String(format: "Tilt %.1f°", recorder.pitch))
        }.font(.caption.weight(.medium)).monospacedDigit()
      }
    }
    .foregroundStyle(linen).padding(.vertical, 10).padding(.horizontal, 14)
    .frost(tint: .black.opacity(0.82))
  }
}

/// The dashed center is a placement suggestion. Only the observed center
/// gets a solid ring. Both use display coordinates in the fitted preview.
private struct BallCalibrationTarget: View {
  let zone: PortraitZone
  let ball: Pixel?
  let count: Int
  let ready: Bool

  var body: some View {
    GeometryReader { geo in
      let rect = zone.displayed.applying(CGAffineTransform(scaleX: geo.size.width, y: geo.size.height))
      SetupBox(rect: rect, locked: ready && ball != nil)
      if let ball {
        ZStack {
          Circle().stroke(.black.opacity(0.75), lineWidth: 6)
          Circle().stroke(linen, lineWidth: 2)
          Circle().trim(from: 0, to: CGFloat(count) / 6)
            .stroke(ready ? Color.mint : accent, style: StrokeStyle(lineWidth: 4, lineCap: .round))
            .rotationEffect(.degrees(-90))
        }
        .frame(width: 38, height: 38)
        .position(x: geo.size.width * ball.x, y: geo.size.height * ball.y)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(ready ? "Ball height ready" : "Ball found")
        .accessibilityIdentifier("ballCalibrationLock")
      } else {
        Circle().stroke(linen, style: StrokeStyle(lineWidth: 2, lineCap: .round, dash: [4, 5]))
          .frame(width: 32, height: 32)
          .shadow(color: .black, radius: 2)
          .position(x: rect.midX, y: rect.midY)
          .accessibilityLabel("Place the ball inside the box")
          .accessibilityIdentifier("ballCalibrationTarget")
      }
    }.allowsHitTesting(false)
  }
}

private struct PortraitZonePicker: View {
  @ObservedObject var recorder: FullSwingRecorder
  @GestureState private var drawing: PortraitZone?
  var body: some View {
    GeometryReader { geo in
      let box: (DragGesture.Value) -> PortraitZone = { drag in
        let projected = recorder.guidingBall ? nil : recorder.projectedZone
        let initial = projected ?? recorder.zone ?? recorder.viewpoint.suggestedZone()
        return recorder.viewpoint.adjusting(initial, from: drag.startLocation, to: drag.location, in: geo.size)
      }
      if recorder.guidingBall {
        if recorder.mounted, let zone = drawing ?? recorder.zone {
          BallCalibrationTarget(zone: zone, ball: drawing == nil ? recorder.displayedBall : nil,
            count: recorder.ballProgress, ready: recorder.ballEstimate != nil)
        }
      } else if let strip = recorder.stripPreview?.strip {
        Path { path in
          for edge in [strip.left, strip.right] {
            path.move(to: display(edge.near, size: geo.size))
            path.addLine(to: display(edge.far, size: geo.size))
          }
        }.stroke(.yellow, lineWidth: 3).shadow(color: .black, radius: 1)
          .allowsHitTesting(false).accessibilityLabel("Detected mat edges")
        Path { path in
          path.move(to: display(strip.center.near, size: geo.size))
          path.addLine(to: display(strip.center.far, size: geo.size))
        }.stroke(.white, style: StrokeStyle(lineWidth: 2, dash: [5, 3])).allowsHitTesting(false)
      } else if recorder.preview != nil && recorder.mounted {
        PortraitZoneGuide(recorder: recorder, zone: drawing ?? recorder.zone, editing: true)
      }
      ZStack {
        Color.clear
        if !recorder.guidingBall, let first = recorder.firstFloorMark ?? recorder.zone?.targetLine?.nearRaw {
          let start = display(first, size: geo.size)

          if let line = recorder.zone?.targetLine {
            let end = display(line.farRaw, size: geo.size)
            Path { path in
              path.move(to: start)
              path.addLine(to: end)
            }.stroke(accent, style: StrokeStyle(lineWidth: 2.5, dash: [6, 4]))
            alignmentPoint(2).position(end)
          }
          alignmentPoint(1).position(start)
        }
      }
      .contentShape(Rectangle())
      .gesture(
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
          .updating($drawing) { value, state, _ in
            if recorder.mounted && !recorder.markingLine { state = box(value) }
          }
          .onEnded { value in
            guard recorder.mounted else { return }
            if recorder.markingLine {
              let tapped = Pixel(
                value.location.x / max(1, geo.size.width),
                value.location.y / max(1, geo.size.height))
              recorder.markFloor(recorder.viewpoint.rawPoint(tapped))
            } else {
              recorder.setZone(box(value))
            }
          }
      )
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(recorder.markingLine ? "Mark floor line" : "Hitting zone")
      .accessibilityValue(recorder.zone == nil ? "Choose area" : "Zone selected")
      .accessibilityIdentifier("portraitZone")
    }
  }

  private func alignmentPoint(_ number: Int) -> some View {
    Text(String(number)).font(.caption.bold()).foregroundStyle(ink)
      .frame(width: 23, height: 23).background(accent, in: Circle())
      .overlay(Circle().strokeBorder(.white, lineWidth: 1)).allowsHitTesting(false)
  }

  private func display(_ p: Pixel, size: CGSize) -> CGPoint {
    if recorder.mount == .landscape {
      return CGPoint(x: (p.x + 0.5) / 960 * size.width, y: (p.y + 0.5) / 540 * size.height)
    }
    return CGPoint(x: (539.5 - p.y) / 540 * size.width, y: (p.x + 0.5) / 960 * size.height)
  }
}

/// Side elevation, separate from the live camera's calibrated projection.
private struct MountDiagram: View {
  let height: String?

  var body: some View {
    Canvas { context, size in
      let x = size.width * 0.32, end = size.width * 0.86
      let base = size.height - 30
      let lens: CGFloat = 22
      func line(_ a: CGPoint, _ b: CGPoint, _ color: Color, _ width: CGFloat = 1.5) {
        var p = Path()
        p.move(to: a)
        p.addLine(to: b)
        context.stroke(p, with: .color(color), lineWidth: width)
      }
      let rail = x - 22
      line(CGPoint(x: rail, y: lens), CGPoint(x: rail, y: base), accent)
      for y in [lens, base] {
        line(CGPoint(x: rail - 5, y: y), CGPoint(x: x, y: y), accent)
      }
      context.draw(Text(height.map { "\($0) ft" } ?? "Height").font(.caption.bold()).foregroundColor(linen),
        at: CGPoint(x: rail - 6, y: (lens + base) / 2), anchor: .trailing)
      context.fill(Path(roundedRect: CGRect(x: x - 4, y: lens - 8, width: 8, height: 43), cornerRadius: 3),
        with: .color(linen))
      context.fill(Path(ellipseIn: CGRect(x: x, y: lens - 3, width: 6, height: 6)), with: .color(accent))
      line(CGPoint(x: x, y: lens + 35), CGPoint(x: x, y: base), quiet, 3)
      for offset: CGFloat in [-24, 24] {
        line(CGPoint(x: x, y: base - 44), CGPoint(x: x + offset, y: base), quiet, 2)
      }
      line(CGPoint(x: x - 50, y: base), CGPoint(x: end + 28, y: base), quiet)
      context.fill(Path(ellipseIn: CGRect(x: end - 6, y: base - 12, width: 12, height: 12)), with: .color(linen))
      for point in [x, end] {
        line(CGPoint(x: point, y: base + 7), CGPoint(x: point, y: base + 21), quiet)
        line(CGPoint(x: point, y: base + 14), CGPoint(x: (x + end)/2 + (point == x ? -26 : 26), y: base + 14), quiet)
      }
      context.draw(Text("2.5 m").font(.caption.bold()).foregroundColor(linen),
        at: CGPoint(x: (x + end) / 2, y: base + 14))
    }.frame(height: 152).background(InstrumentGrid()).accessibilityHidden(true)
  }
}
