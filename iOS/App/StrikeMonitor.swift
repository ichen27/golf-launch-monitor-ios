import SwiftUI
import simd

private extension LeadOptics {
  var previewIntrinsics: (fx: Double, fy: Double, cx: Double, cy: Double) { (fx, fy, cx, cy) }
}

/// The impact camera uses the unrotated 960 × 540 sensor. Work in the same
/// right, up, optical-forward basis as Calibration. A tapped aim is a line
/// on the mat, not an image-space slope through the center of the box.
struct StrikeGround {
  let calibration: Calibration
  let forward: V3
  let guide: GroundGuide
  let optics: LeadOptics?
  private let half: Double
  private let run: Double
  private let searchBox: Bool

  init?(aim: StrikeProcessor.Aim, fov: Double, tilt: Double, roll: Double, close: Bool,
    stereo: StereoCalibration? = nil, leadOptics: LeadOptics? = nil) {
    let wide = !close && leadOptics?.validForUltraWide == true
    guard let placement = aim.placement, (30...(wide ? 120.0 : 110.0)).contains(fov), (10...85).contains(tilt),
      roll.isFinite, (50...250).contains(placement.lensCM), Calibration.teeRangeMM.contains(placement.teeMM)
    else { return nil }
    if let id = aim.stereoID {
      guard let stereo, stereo.trial.id == id, stereo.heightMeters != nil,
        stereo.position == (close ? .closeTrail : .lead) else { return nil }
    } else if stereo?.heightMeters != nil { return nil }
    let k = wide ? (stereo?.heightMeters != nil ? stereo?.trial.ballSetup?.leadOptics : leadOptics) : nil
    if stereo?.heightMeters != nil {
      guard wide == (stereo?.trial.ballSetup?.leadOptics != nil) else { return nil }
      if let k, let leadOptics, !k.sameMount(as: leadOptics) { return nil }
    }
    self.optics = k
    let pitch = tilt * .pi / 180
    let bank = roll * .pi / 180
    var c = Calibration.initial
    c.up = V3(sin(bank) * cos(pitch), cos(bank) * cos(pitch), -sin(pitch))
    c.focal = k?.fx ?? stereo?.focalPixels.map { $0 / 2 } ?? 480 / tan(fov * .pi / 360)
    c.height = stereo?.heightMeters ?? Double(placement.lensCM) / 100
    c.tee = Double(placement.teeMM) / 1000
    c.ball = Pixel(aim.x, aim.y)
    c.foam = aim.foam
    let right = V3(cos(bank), -sin(bank), 0)
    let yaw = (close ? StrikeCapture.closeYaw : 0) * .pi / 180
    let heading: V3
    if let first = placement.first, let second = placement.second {
      func onMat(_ pixel: Pixel) -> V3? {
        let ray = k?.ray(pixel) ?? c.ray(pixel)
        let down = -simd_dot(ray, c.up)
        guard down > 0.01 else { return nil }
        return ray * (c.height / down)
      }
      guard let a = onMat(first), let b = onMat(second),
        simd_distance(a, b) > 0.05 else { return nil }
      heading = simd_normalize(b - a)
    } else {
      heading = aim.direction * (right * cos(yaw) + simd_cross(right, c.up) * sin(yaw))
    }
    let half = Double(aim.zoneRadius)
    let run = close ? 1.4 : 1.9
    guard let guide = GroundGuide(calibration: c, center: c.ball, half: half, forward: heading,
      ball: nil, length: run, wallHeight: 0.18, intrinsics: k?.previewIntrinsics) else { return nil }
    self.calibration = c
    self.forward = heading
    self.guide = guide
    self.searchBox = aim.searchBox
    self.half = half
    self.run = run
  }

  func contains(_ ball: StrikeSample) -> Bool {
    let point = Pixel(ball.x, ball.y)
    return (!searchBox || LeadMount.insideBox(point)) && guide.contains(point)
  }

  /// The game's prescribed yaw is not a measured target line.
  static func frozenStereo(_ value: StereoCalibration?, burst: StrikeCapture) -> StereoCalibration? {
    guard let value, let placement = burst.placement, value.heightMeters != nil else { return value }
    // StrikeCamera has already verified the live format. Use the pose at
    // lock, rather than the pose when a later callback delivers the burst.
    var captured = value.snapshot(up: burst.sensorUp, fps: value.trial.configuredFPS ?? 0,
      width: value.trial.highSpeed?.width ?? 0, height: value.trial.highSpeed?.height ?? 0)
    let setup = value.trial.ballSetup?.leadOptics
    if burst.isUltraWideLead || setup != nil {
      guard let setup, let actual = burst.leadOptics, actual.validForUltraWide, setup.sameMount(as: actual) else {
        captured.invalidate("Camera changed. Repeat ball setup.")
        return captured
      }
    }
    guard let rest = burst.samples.first else { return captured }
    var forward: V3?
    if placement.first != nil, placement.second != nil {
      let aim = StrikeProcessor.Aim(x: rest.x, y: rest.y, direction: burst.direction,
        foam: burst.foam, placement: placement, stereoID: captured.trial.id)
      forward = StrikeGround(aim: aim, fov: burst.fov, tilt: burst.tilt, roll: burst.roll,
        close: burst.close, stereo: captured, leadOptics: burst.leadOptics)?.forward
    }
    return captured.withBall(pixel: Pixel(rest.x, rest.y), teeMeters: Double(placement.teeMM) / 1000,
      radiusMeters: (burst.foam?.diameterMM ?? 42.67) / 2000, forward: forward)
  }

  func following(_ ball: StrikeSample?) -> GroundGuide {
    guard let ball else { return guide }
    return GroundGuide(calibration: calibration, center: calibration.ball, half: half,
      forward: forward, ball: Pixel(ball.x, ball.y), length: run, wallHeight: 0.18,
      intrinsics: optics?.previewIntrinsics) ?? guide
  }

  /// Cross-check the entered height against the observed ball size, correcting
  /// off-axis enlargement like StrikeClub.Plane. This is advisory only.
  func lensEstimateCM(_ ball: StrikeSample) -> Double? {
    guard contains(ball), ((optics == nil ? 9.0 : 7.0)...84).contains(ball.diameter) else { return nil }
    let c = calibration
    let pixel = Pixel(ball.x, ball.y)
    let ray = optics?.ray(pixel) ?? c.ray(pixel)
    let focal = optics.map { sqrt($0.fx * $0.fy) } ?? c.focal
    let depth = 2 * c.ballRadius * focal * sqrt(simd_length(ray)) / ball.diameter
    let estimate = c.tee + c.ballRadius - depth * simd_dot(ray, c.up)
    return estimate.isFinite && estimate > 0 ? 100 * estimate : nil
  }
}

extension StrikeAttempt {
  func image(at index: Int) -> CGImage? {
    guard burst.frames.indices.contains(index),
      let provider = CGDataProvider(data: burst.frames[index].pixels as CFData)
    else { return nil }
    return CGImage(
      width: burst.width, height: burst.height, bitsPerComponent: 8, bitsPerPixel: 8,
      bytesPerRow: burst.width, space: CGColorSpaceCreateDeviceGray(),
      bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue), provider: provider,
      decode: nil, shouldInterpolate: true, intent: .defaultIntent)
  }
}

final class StrikeConfig {
  private let lock = NSLock()
  private var aim: StrikeProcessor.Aim?
  private var revision = 0
  private var marked = false
  private var checkingBall = false
  private var collecting = false
  private var committed = false

  var clubLocked: Bool { lock.withLock { collecting || committed } }

  // Recheck under the same lock that records departure. Revoke the previous
  // aim before changing the UI and tee, even if preferences take time to save.
  func beginEdit() -> Bool {
    lock.withLock {
      guard !collecting, !committed else { return false }
      revision += 1
      aim = nil
      return true
    }
  }

  func noteFrame(revision: Int, collecting: Bool, committed: Bool) -> Bool {
    lock.withLock {
      guard self.revision == revision, !self.committed else { return false }
      self.collecting = collecting
      self.committed = committed
      return true
    }
  }

  // stop() can invalidate the camera between enqueue and receive. Retain
  // ownership of an already committed burst until processing takes over.
  func received() {
    lock.withLock { committed = false }
  }

  func snapshot() -> (StrikeProcessor.Aim?, Int, Bool, Bool) {
    lock.withLock { (aim, revision, marked, checkingBall) }
  }
  func set(_ value: StrikeProcessor.Aim?, marked: Bool = false, checkingBall: Bool = false) {
    lock.withLock {
      revision += 1
      collecting = false
      aim = value
      self.marked = marked
      self.checkingBall = checkingBall
    }
  }
}

@MainActor final class StrikeMonitor: ObservableObject {
  let close: Bool
  static let closeClubs = ["Driver", "7 iron"]
  private let camera: StrikeCamera
  private let stereoCheck = StereoCheck()
  private var pendingScan: MatScanSnapshot?
  private(set) var checkingAR = false
  @Published private(set) var stereo: StereoCalibration?
  @Published private(set) var checkingStereo = false
  @Published private(set) var wantsStereo: Bool
  @Published private(set) var reportWarning: String?
  private var steadySince: TimeInterval?
  private var steadyPose: SIMD2<Double>?
  var usesStereo: Bool { stereo?.heightMeters != nil }
  var needsStereo: Bool { ballSetupActive || (wantsStereo && !usesStereo) }
  @Published private(set) var ballSetupActive = false
  @Published private(set) var boxSetup: Bool
  var showingBox: Bool { boxSetup && !close && !useFoam && !ultraWide && !reviewing && !marking }
  var cameraRelative: Bool { showingBox && ballCalibrated && target != nil }
  @Published private(set) var ballSetupPoint: Pixel?
  @Published private(set) var ballSetupNote = SideBallWindow.prompt
  @Published private(set) var ballSetupIssue: LeadBallIssue?
  private var probeID = UUID()
  private var waitingForLevel = false
  private var setupWindow = SideBallWindow()
  var ballSetupCount: Int { setupWindow.stableCount }
  var ballCalibrated: Bool { usesStereo && stereo?.trial.isBall == true }
  var guidedLead: Bool { !close && !useFoam && !ultraWide && (ballSetupActive || ballCalibrated) }
  var drawingAim: Bool { guidedLead && ballCalibrated && marking }

  private var boxFramingIssue: LeadBallIssue? {
    guard cameraRelative, extendedLead, let camera = ground?.calibration,
      let ball = watching ? update?.ball : update?.detected else { return nil }
    return LeadMount.projectedIssue(at: Pixel(ball.x, ball.y), camera: camera)
  }

  /// The edit pass publishes a stable detection. The armed pass publishes a
  /// new lock after switching to capture. Only that second lock means Ready.
  var boxCanStart: Bool {
    guard cameraRelative, !watching, rate == 240, !keeping, !captureLocked,
      let ball = update?.detected, canStart, boxFramingIssue == nil, leadBallRange.contains(ball.diameter),
      LeadMount.insideBox(Pixel(ball.x, ball.y)) else { return false }
    return true
  }

  var boxPrompt: String {
    if let status { return status }
    if saveFailed { return "Retry saving the last shot" }
    if processing { return "Measuring shot" }
    if ready { return "Ready" }
    if rate == 0 { return "Starting camera" }
    if rate != 240 { return "240 fps required" }
    if let level = mountLevel, level.correction != .steady { return level.correction.title }
    if let issue = ballSetupIssue { return issue == .outside ? "Place the ball in the box" : issue.shortHint }
    if let issue = boxFramingIssue, issue != .outside { return issue.shortHint }
    if let error = update?.placementError, error != LeadBallIssue.outside.hint { return error }
    if ballSetupActive && ballSetupCount > 0 { return "Hold still" }
    if ballSetupActive && ballSetupPoint != nil { return "Keep the ball still and clearly visible" }
    if boxCanStart { return "Ball found" }
    return "Place the ball in the box"
  }

  func showDetailedSetup(align: Bool = false) {
    guard boxSetup, !watching, !captureLocked else { return }
    boxSetup = false
    clearAim()
    if ballCalibrated, let p = stereo?.trial.ballSetup?.centers.last {
      centerZone(on: p)
      marking = align
    }
    refresh()
  }

  func checkBallSetup() {
    guard canScanMat, !close, !useFoam, config.beginEdit() else { return }
    cancelBallSetup()
    steadySince = nil
    wantsStereo = false
    reportWarning = nil
    pendingScan = nil
    stereo = nil
    camera.setStereo(nil)
    clearAim()
    if boxSetup { centerZone(on: LeadMount.fieldAddress) }
    ballSetupActive = true
    waitingForLevel = false
    ballSetupNote = "Set one white ball on the mat without a tee. Tap it if the ring misses."
    refresh()
  }

  func cancelBallSetup() {
    guard ballSetupActive else { return }
    ballSetupActive = false
    wantsStereo = true
    stopBallProbe()
  }

  private func stopBallProbe() {
    probeID = UUID()
    ballSetupPoint = nil
    ballSetupIssue = nil
    setupWindow = SideBallWindow()
    camera.setBallProbe(at: nil) { _ in }
  }

  func markSetupBall(_ pixel: Pixel) {
    guard ballSetupActive, (20...939).contains(pixel.x), (20...519).contains(pixel.y) else { return }
    centerZone(on: pixel)
    refresh()
    probeSetupBall(pixel)
  }

  private func centerZone(on pixel: Pixel) {
    placedZone = true
    let r = Double(Self.zoneRadius)
    zoneCenter = CGPoint(x: min(959 - r, max(r, pixel.x)), y: min(539 - r, max(r, pixel.y)))
  }

  private func probeSetupBall(_ seed: Pixel) {
    guard ballSetupActive, active, !watching, !close, !useFoam else { return }
    // A new tap can have the same coordinates as the previous lock. Ignore
    // late callbacks even when the phone has returned to its original pose.
    let id = UUID()
    probeID = id
    ballSetupIssue = nil
    ballSetupPoint = seed
    setupWindow = SideBallWindow()
    camera.setBallProbe(at: seed) { [weak self] sample in
      guard let self, self.active, self.ballSetupActive, self.probeID == id,
        !self.useFoam, !self.watching, !self.checkingStereo else { return }
      guard self.mountIssue == nil, self.rate == 240 else {
        self.setupWindow = SideBallWindow()
        self.ballSetupNote = self.mountIssue ?? "Ball height requires 240 fps."
        return
      }
      // The six frames still need a consistent native sphere fit, actual
      // camera timestamps and measured gravity. A visual seed alone cannot lock.
      let extended = self.extendedLead
      if self.showingBox, sample.height != nil, sample.center.distance(seed) <= 6,
        !LeadMount.insideBox(sample.center) {
        self.setupWindow = SideBallWindow()
        self.ballSetupIssue = .outside
        self.ballSetupNote = LeadBallIssue.outside.hint
        return
      }
      // A missing or displaced contour must reach observe so it can count
      // misses and reacquire the ball after the stand moves.
      if extended, sample.height?.isFinite == true, sample.center.distance(seed) <= 6,
        let issue = Self.ballSizeIssue(sample, extendedLead: true) {
        self.setupWindow = SideBallWindow()
        self.ballSetupIssue = issue
        self.ballSetupNote = issue.hint
        return
      }
      guard let trial = self.setupWindow.observe(sample, at: seed, position: .lead, extendedLead: extended) else {
        self.ballSetupIssue = nil
        self.ballSetupNote = self.setupWindow.hint
        return
      }
      if let issue = Self.ballSizeIssue(sample) {
        // Keep sampling the same center. Starting a fresh probe on each
        // borderline trigger estimate would flash between ready and retry.
        self.ballSetupIssue = issue
        self.ballSetupNote = issue.hint
        return
      }
      self.installStereo(trial)
      if let mount = self.stereo, mount.trial.id == trial.id {
        do { try mount.trial.writeReport() }
        catch { self.reportWarning = "Couldn’t save the setup report. " + error.localizedDescription }
      }
    }
  }

  // Project the diameter from the fitted sphere and unteed drop, rather
  // than accepting or rejecting the trigger's thresholded silhouette.
  static func ballSizeIssue(_ sample: BallProbeReading, extendedLead: Bool = false) -> LeadBallIssue? {
    guard let height = sample.height, let diameter = LeadMount.diameter(point: sample.center,
      up: sample.up, height: height, focal: sample.focal, areaEquivalent: extendedLead) else { return .small }
    return extendedLead ? LeadMount.framingIssue(point: sample.center, diameter: diameter) : LeadBallIssue.size(diameter)
  }

  private func guideBall(_ detected: StrikeSample?, crowded: Bool, time: Double) {
    guard ballSetupActive else { return }
    guard mountIssue == nil, rate == 240 else {
      if ballSetupPoint != nil || ballSetupIssue != nil { stopBallProbe() }
      waitingForLevel = true
      ballSetupNote = mountIssue ?? "Waiting for 240 fps video."
      return
    }
    if waitingForLevel {
      waitingForLevel = false
      ballSetupNote = SideBallWindow.prompt
    }
    if crowded {
      if ballSetupPoint != nil { stopBallProbe() }
      ballSetupIssue = .crowded
      ballSetupNote = LeadBallIssue.crowded.hint
      return
    }
    if ballSetupIssue == .crowded {
      ballSetupIssue = nil
      ballSetupNote = SideBallWindow.prompt
    }
    guard let ball = detected, (0...0.025).contains(time - ball.time) else {
      if ballSetupPoint == nil, ballSetupIssue != nil {
        ballSetupIssue = nil
        ballSetupNote = SideBallWindow.prompt
      }
      return
    }
    let point = Pixel(ball.x, ball.y)
    guard setupWindow.shouldProbe(point, current: ballSetupPoint) else { return }
    if showingBox && !LeadMount.insideBox(point) {
      ballSetupIssue = .outside
      return
    }
    if let issue = extendedLead ? LeadMount.framingIssue(point: point, diameter: ball.diameter, preview: true)
      : LeadBallIssue.size(ball.diameter) {
      // A tap can still request the full-resolution fit at a borderline size.
      ballSetupIssue = issue
      ballSetupNote = issue.hint + " Or tap the ball to check."
      return
    }
    probeSetupBall(point)
  }
  var hasHeight: Bool { usesStereo || close || lensHeight != nil }
  var effectiveHeightCM: Double { stereo?.heightMeters.map { $0 * 100 } ?? Double(lensCM) }
  private let config = StrikeConfig()
  private let standaloneID = UUID()
  private var sessionID: UUID?
  private var savedBurstID: UUID?
  // A linked game must durably store the burst before it may consume its watch.
  // If the second save fails, retry only that step with the same attempt ID.
  var onSavedImpact: ((StrikeAttempt) throws -> Void)?

  func setSessionID(_ id: UUID?) {
    guard sessionID != id, !watching, !captureLocked else { return }
    // Assigning the first game ID finishes setup. A later game needs its own scan.
    if sessionID != nil {
      pendingScan = nil
      camera.setScan(nil)
      expireStereo("Session changed. Repeat camera setup.")
    }
    sessionID = id
    onSavedImpact = nil
    attempt = nil
    count = 0
    savedBurstID = nil
    saveStatus = ""
    saveFailed = false
  }
  private static let saveKey = "Dimple.impact.autoSave"
  @Published private(set) var watching = false
  @Published private(set) var keeping = false
  @Published private(set) var historyStatus = ""
  @Published private(set) var historyError: String?
  @Published private(set) var club: String
  @Published private(set) var processing = false
  @Published private(set) var saveFailed = false
  @Published private(set) var preview: CGImage?
  private var previewTime = -Double.infinity
  private var stripSampleTime = -Double.infinity
  @Published private(set) var stripPreview: MatStrip?
  @Published private(set) var stripNote: String?
  @Published private(set) var status: String?
  @Published private(set) var rate = 0
  @Published private(set) var ultraWide = false
  var flexibleLead: Bool {
    !close && !ultraWide && rate == 240 && !useFoam && !opticalEnabled && direction == 1 &&
      LeadPlayTracker.linked && LeadPlayTracker.ready &&
      (ballSetupActive || ballCalibrated || (!wantsStereo && !usesStereo && lensHeight != nil))
  }

  var extendedLead: Bool {
    guard flexibleLead, let pose else { return false }
    return LeadMount.extended(tilt: pose.x, roll: pose.y)
  }

  var leadAngleRange: String { ultraWide ? "33°–75°" : "45°–75°" }

  var leadMountGuide: String {
    let normal = "\(leadAngleRange) down · ±1.5° roll"
    guard flexibleLead else { return normal }
    let range = LeadMount.fieldTilt
    return String(format: "%g°–%g° down · ±%g° roll\n", range.lowerBound, range.upperBound, LeadMount.fieldRoll)
      + normal
  }

  var leadBallRange: ClosedRange<Double> { ultraWide ? 7.0...22.0 : LeadBallIssue.usableDiameter }
  @Published private(set) var update: StrikeProcessor.Update?
  private(set) var ground: StrikeGround?
  private(set) var surface = SurfaceMap()
  @Published private(set) var lensCM: Int
  @Published private(set) var lensHeight: SideLensHeight?

  // Historical Ultra Wide heights are never usable on the Main lens.
  func openedCamera(rate: Int, ultraWide: Bool) {
    let wasFlexible = flexibleLead
    self.rate = rate
    self.ultraWide = ultraWide
    guard !close else { return }
    let measured = SideLensHeight.load(.lead, defaults: defaults, ultraWide: ultraWide)
    let changed = lensHeight != measured
    lensHeight = measured
    lensCM = measured?.centimeters ?? 160
    if changed || wasFlexible != flexibleLead { refresh() }
  }

  func setLensHeight(_ value: SideLensHeight) {
    guard !close, !watching, !captureLocked, !reviewing, !checkingStereo else { return }
    useManualHeight()
    lensHeight = value
    lensCM = value.centimeters
    value.save(.lead, defaults: defaults, ultraWide: ultraWide)
    refresh()
  }

  @Published private(set) var teeMM: Int
  private let defaults: UserDefaults
  static let zoneRadius = 84

  // The next ball can be anywhere in the same box. Only detailed setup
  // follows the tap or the original calibration point.
  var acquisitionZone: (center: Pixel, radius: Int) {
    if showingBox { return (LeadMount.fieldAddress, LeadMount.fieldRadius) }
    return (Pixel(zoneCenter.x, zoneCenter.y), Self.zoneRadius)
  }
  @Published private(set) var zoneCenter: CGPoint
  private var placedZone = false
  private var pose: SIMD2<Double>?

  var mountLevel: MountLevel? {
    MountLevel(pose: pose, close: close, ultraWide: ultraWide, flexibleLead: flexibleLead)
  }
  var showMountGuide: Bool {
    guard !watching, !reviewing, !marking, status == nil else { return false }
    return needsStereo || (pose != nil && mountIssue != nil)
  }
  private var aimPose: SIMD2<Double>?
  private var resetAfterMotion = false
  @Published private(set) var marking = false
  @Published private(set) var firstMark: CGPoint?
  @Published private(set) var target: CGPoint?
  @Published private(set) var markError: String?
  @Published var useFoam: Bool {
    didSet {
      SetupBallPreference.save(useFoam ? SetupBallPreference.foamProfile() : nil)
      camera.setFoamExposure(useFoam)
      if useFoam && (ballSetupActive || ballCalibrated) {
        cancelBallSetup()
        stereo = nil
        camera.setStereo(nil)
        clearAim()
      } else if !useFoam && oldValue { checkBallSetup() }
      refresh()
    }
  }
  @Published private(set) var attempt: StrikeAttempt?
  @Published private(set) var reviewing = false
  @Published private(set) var saveStatus = ""
  @Published var autoSave = UserDefaults.standard.object(forKey: saveKey) as? Bool ?? true {
    didSet { UserDefaults.standard.set(autoSave, forKey: Self.saveKey) }
  }
  @Published var opticalEnabled = false {
    didSet { refresh() }
  }
  @Published private(set) var count = 0
  @Published private(set) var direction = 1.0
  @Published var index = 0
  private var active = false

  let golferID: UUID?

  init(
    close: Bool = false, closeDriver: Bool = false, regulation: Bool = false, leadClub: String? = nil,
    golferID: UUID? = nil, defaults: UserDefaults = .standard, scan: MatScanSnapshot? = nil,
    boxSetup: Bool = false
  ) {
    self.golferID = golferID
    self.defaults = defaults
    self.boxSetup = boxSetup && !close && scan == nil
    // Restoring a regulation session must leave the user's next ball choice intact.
    _useFoam = Published(initialValue: !regulation && Session.liveProfile() != nil)
    let initialClub = close ? (closeDriver ? "Driver" : "7 iron") : (leadClub ?? ClubBag.current(for: golferID, defaults: defaults))
    club = initialClub
    self.close = close
    let selected = scan?.position == (close ? .trail : .lead) ? scan : nil
    pendingScan = selected
    #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
      wantsStereo = (boxSetup && !close && scan == nil) || selected?.hasReference == true
        || CommandLine.arguments.contains("-ballGuideFixture")
    #else
      wantsStereo = selected == nil || selected?.hasReference == true
    #endif
    let measured = close ? nil : SideLensHeight.load(.lead, defaults: defaults)
    lensHeight = measured
    lensCM = close ? 120 : (measured?.centimeters ?? 160)
    teeMM = close ? (initialClub == "Driver" ? 35 : 0)
      : ClubBag.TeeSetup.lead.height(initialClub, defaults: defaults)
    zoneCenter = close ? CGPoint(x: 400, y: 335) : MainCameraOptics.leadAddress
    camera = StrikeCamera(close: close)
    let trigger = close ? nil : RTXPack.temporalDirectory.flatMap { try? RTXTrigger(directory: $0, view: "lead") }
    let processor = StrikeProcessor(close: close, closeDriver: closeDriver,
      leadTrigger: trigger.map { net in
        StrikeProcessor.LeadTrigger(update: { net.update(rgb: $0) }, reset: { net.reset() })
      })
    camera.onFrame = { [weak self, weak camera, config, golferID]
      luma, w, h, stride, time, fov, tilt, roll, exposure, chroma, limited in
      let (aim, revision, marked, checkingBall) = config.snapshot()
      let stereo = camera?.currentStereo
      let optics = camera?.leadOptics
      let ground = aim.flatMap {
        StrikeGround(aim: $0, fov: fov, tilt: tilt, roll: roll, close: close, stereo: stereo,
          leadOptics: optics)
      }
      let update = processor.observe(
        luma: luma, width: w, height: h, stride: stride, time: time, fov: fov,
        tilt: tilt, roll: roll, aim: ground == nil ? nil : aim, revision: revision,
        exposure: exposure, chroma: chroma, leadOptics: optics, iso: camera?.deviceISO ?? 0,
        exposureOffset: camera?.exposureOffset, inZone: ground?.contains)
      guard config.noteFrame(revision: revision, collecting: processor.collectingFlight,
        committed: update?.burst != nil), let update else { return }
      // Reuse the already-running compressed ring. The review-only movie shares
      // the burst UUID and never gets a second analysis, score, or trigger.
      let companion = update.burst?.requestedLeadVideo == true ? update.burst : nil
      let companionID = companion?.id
      if let lastSeen = companion?.samples.first?.time ?? update.reviewTime,
        let aim, let session = aim.sessionID {
        camera?.keepReview(club: aim.club ?? "", golferID: golferID, session: session,
          lastSeen: lastSeen, now: time, placement: aim.placement, ball: companion?.samples.first ?? update.reviewBall,
          forward: aim.placement?.second == nil ? nil : ground?.forward, burstID: companionID) { [weak self] result in
          guard let self, self.watching, !self.keeping,
            (self.sessionID ?? self.standaloneID) == session else { return }
          switch result {
          case .success:
            let message = companionID == nil ? "Possible swing saved in Clips · review only"
              : "Lead video saved in Clips"
            self.historyStatus = message
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
              if self?.historyStatus == message { self?.historyStatus = "" }
            }
          case .failure(let error): self.historyStatus = "Video unavailable. " + error.localizedDescription
          }
        }
      }
      // Copy only sparse intensities before releasing the borrowed sensor plane.
      let samples = SurfaceMap.Samples(luma: luma, width: w, height: h, stride: stride)
      let crowded = checkingBall && update.detected.map { detected in
        guard let aim else { return false }
        return StrikeTracker.hasSecondBall(in: luma, width: w, height: h, stride: stride,
          x: aim.x, y: aim.y, radius: aim.zoneRadius, beside: detected, searchBox: aim.searchBox)
      } == true
      // As soon as the processor commits an attempt the frames are owned.
      // Never run the launch and club networks on the 240 fps capture queue.
      let scanFeatures = update.burst.flatMap { camera?.scanFeatures(up: $0.sensorUp) }
      let shotStereo = update.burst.flatMap { StrikeGround.frozenStereo(stereo, burst: $0) }
      DispatchQueue.main.async {
        guard let self else { return }
        if self.active, config.snapshot().1 == revision, !self.reviewing {
          self.ground = ground
          if let c = ground?.calibration, let samples {
            self.surface = SurfaceMap(samples, center: c.ball, calibration: c)
          } else {
            self.surface = SurfaceMap()
          }
          self.update = update
          self.observePose(tilt: tilt, roll: roll)
          if checkingBall { self.guideBall(update.detected, crowded: crowded, time: time) }
        }
        if var burst = update.burst {
          burst.groundScan = scanFeatures
          burst.stereo = shotStereo
          burst.videoRangeLuma = limited
          self.receive(burst, marked: marked)
          config.received()
        }
      }
    }
    camera.onHistoryError = { [weak self] message in
      self?.historyError = message
    }
    camera.onStereoExpired = { [weak self] value in
      guard let self, self.usesStereo, self.stereo?.trial.id == value.trial.id else { return }
      self.expireStereo(value.invalidationReason ?? "Phone moved. Repeat camera setup.", measured: value)
    }
    camera.onPreview = { [weak self] frame, time in
      self?.previewTime = time
      self?.preview = frame
    }
    camera.onRate = { [weak self] rate in
      self?.openedCamera(rate: rate, ultraWide: false)
    }
    camera.onStatus = { [weak self] error in
      guard let self else { return }
      // Let the failed Main probe finish and save the stereo report first.
      if !self.checkingStereo { self.stop() }
      self.status = error
    }
  }

  func start() {
    guard !active, !reviewing else { return }
    active = true
    // Keep Shot Lab's pause menu in place until resume. A stopped camera
    // needs fresh setup before the live watch can be armed again.
    if needsStereo { watching = false }
    historyError = nil
    status = nil
    if wantsStereo && pendingScan == nil && !close && !useFoam { checkBallSetup() }
    camera.setFoamExposure(useFoam)
    refresh()
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-testImpactSetup") { return }
    #endif
    startMainWhenReleased()
  }

  private func startMainWhenReleased() {
    guard active else { return }
    if stereoCheck.waitForRelease({ [weak self] in self?.startMainWhenReleased() }) { return }
    if let scan = pendingScan {
      camera.setScan(scan)
      if scan.hasReference {
        beginCheck(ar: true)
        camera.start()
        stereoCheck.runAR(scan: scan, probe: camera.checkARHandoff) { [weak self] trial in
          self?.finishCheck(trial)
        }
        return
      }
      pendingScan = nil
    }
    camera.start()
    camera.setHistoryEnabled(watching)
    camera.setStereo(stereo)
  }

  func stop() {
    endCapture()
    camera.stop()
  }

  private func endCapture() {
    cancelStrip()
    previewTime = -Double.infinity
    cancelBallSetup()
    active = false
    stereoCheck.cancel()
    pendingScan = nil
    checkingAR = false
    checkingStereo = false
    steadySince = nil
    if usesStereo || ultraWide {
      stereo = nil
      if ultraWide {
        watching = false
        wantsStereo = true
      }
      clearAim()
    }
    config.set(nil)
    camera.setHistoryEnabled(false)
    preview = nil
    rate = 0
    ultraWide = false
    ground = nil
    update = nil
    pose = nil
  }

  var canScanMat: Bool {
    active && !watching && !reviewing && !marking && !checkingStereo && !captureLocked
      && !keeping && !saveFailed && status == nil
  }

  var canCheckStereo: Bool { canScanMat && mountIssue == nil && !extendedLead }

  // A fresh AR sweep can begin off the stand. Release the capture session
  // before presenting AR and discard any aim from the previous mount.
  func releaseForMatScan(_ ready: @escaping () -> Void) -> Bool {
    guard canScanMat, config.beginEdit() else { return false }
    endCapture()
    clearAim()
    camera.releaseForScan(ready)
    return true
  }

  func acceptMatScan(_ scan: MatScanSnapshot) {
    guard !active, scan.position == (close ? .trail : .lead) else { return }
    pendingScan = scan
    stereo = nil
    wantsStereo = scan.hasReference
    reportWarning = nil
    clearAim()
  }

  var stereoIssue: String? {
    guard let stereo, !usesStereo else { return nil }
    return stereo.setupFailure
  }

  func checkStereo() {
    guard canCheckStereo, config.beginEdit() else { return }
    beginCheck(ar: false)
    stereoCheck.run(horizontal: true, release: camera.releaseForScan, startMain: { [weak self] in
      self?.camera.start()
    }, probe: camera.checkStereoHandoff) { [weak self] trial in
      self?.finishCheck(trial)
    }
  }

  private func beginCheck(ar: Bool) {
    cancelBallSetup()
    steadySince = nil
    wantsStereo = true
    checkingAR = ar
    checkingStereo = true
    stereo = nil
    reportWarning = nil
    clearAim()
    preview = nil
    pose = nil
    rate = 0
    refresh()
  }

  private func finishCheck(_ trial: StereoTrial) {
    guard active, checkingStereo else { return }
    checkingAR = false
    checkingStereo = false
    installStereo(trial)
    if let mount = stereo, mount.trial.id == trial.id {
      do { try mount.trial.writeReport() }
      catch { reportWarning = "Couldn’t save the setup report. " + error.localizedDescription }
    }
    if status != nil { stop() }
  }

  // Keep the entered height and the prescribed Close Trail mount separate.
  // Neither measured height is written to the user's camera preferences.
  func installStereo(_ trial: StereoTrial) {
    let guideAim = !close && !useFoam && !ultraWide && trial.isBall
    cancelBallSetup()
    wantsStereo = true
    var calibration = StereoCalibration(trial: trial, position: close ? .closeTrail : .lead,
      manualHeightMeters: close ? nil : lensHeight.map { $0.feet * PortraitLensHeight.metersPerFoot })
    // Movement while Main is matching must stay expired even after returning
    // to the original angle. Raw scan metadata alone cannot restore a mount.
    if trial.isAR, let h = calibration.heightMeters {
      if let scan = pendingScan, abs(scan.heightMeters - h) < 1e-6 {
        calibration.observe(up: scan.motionUp ?? scan.sensorUp)
      } else {
        calibration.invalidate("AR scan expired. Scan the mat again.")
      }
    }
    pendingScan = nil
    if showingBox && guideAim && calibration.heightMeters == nil {
      checkBallSetup()
      return
    }
    if !close, calibration.heightMeters != nil,
      let ball = trial.ballSetup?.centers.last {
      // A fresh automatic lock can be offset from the initial search box.
      // Prefer the measured ball over unrelated bright circles when arming.
      centerZone(on: ball)
      if showingBox, let setup = trial.ballSetup {
        let up = V3(setup.up.x, -setup.up.y, setup.up.z)
        var c = Calibration.initial
        c.up = up
        guard setup.centers.allSatisfy(LeadMount.insideBox),
          let (a, b) = LeadMount.cameraLine(through: ball, up: up) else {
          checkBallSetup()
          return
        }
        c.matStart = a
        c.target = b
        do { try LiveBall3D.checkAim(c, mount: calibration) }
        catch {
          checkBallSetup()
          return
        }
        firstMark = CGPoint(x: a.x, y: a.y)
        target = CGPoint(x: b.x, y: b.y)
        aimPose = pose
        direction = 1
        marking = false
        markError = nil
      } else if guideAim {
        // The height is measured. Aim still needs the player's target direction.
        firstMark = nil
        target = nil
        markError = nil
        marking = true
      }
    }
    stereo = calibration
    camera.setStereo(calibration)
    refresh()
  }

  func useManualHeight() {
    guard !watching, !reviewing, !captureLocked, !keeping, !marking, !checkingStereo else { return }
    cancelBallSetup()
    wantsStereo = false
    steadySince = nil
    if usesStereo {
      stereo?.invalidate("Using the original camera setup.")
      camera.setStereo(stereo)
    }
    refresh()
  }

  private func expireStereo(_ reason: String, measured: StereoCalibration? = nil) {
    guard usesStereo else { return }
    let relock = guidedLead && ballCalibrated
    if let measured { stereo = measured }
    stereo?.invalidate(reason)
    camera.setStereo(stereo)
    pose = nil
    if watching { setWatching(false) }
    clearAim()
    if relock && canScanMat {
      checkBallSetup()
      if ballSetupActive {
        ballSetupNote = "Setup changed. Put one ball back on the mat without a tee."
        return
      }
    }
    refresh()
  }

  private func clearAim() {
    cancelStrip()
    aimPose = nil
    resetAfterMotion = false
    marking = false
    firstMark = nil
    target = nil
    markError = nil
    direction = 1
    placedZone = false
    zoneCenter = close ? CGPoint(x: 400, y: 335) : MainCameraOptics.leadAddress
  }

  // Aim points are raw sensor pixels. They cannot survive a change of mount.
  func observePose(tilt: Double, roll: Double) {
    pose = SIMD2(tilt, roll)
    if pendingScan != nil || usesStereo {
      let pitch = tilt * .pi / 180, bank = roll * .pi / 180
      let up = V3(sin(bank) * cos(pitch), cos(bank) * cos(pitch), -sin(pitch))
      if let scan = pendingScan, !(simd_dot(scan.motionUp ?? scan.sensorUp, up) >= cos(0.75 * Double.pi / 180)) {
        pendingScan = nil
      }
      if var measured = stereo, measured.heightMeters != nil {
        measured.observe(up: up)
        if measured.heightMeters == nil {
          expireStereo(measured.invalidationReason ?? "Phone moved. Repeat camera setup.", measured: measured)
          return
        }
      }
    }
    // A move during saving or history export can expire the calibration
    // while edits are locked. Resume the ball check on the first idle frame.
    if showingBox && !ballSetupActive && !cameraRelative && canScanMat {
      checkBallSetup()
      return
    }
    if wantsStereo, stereo == nil, canCheckStereo, !ultraWide {
      let now = ProcessInfo.processInfo.systemUptime
      if let anchor = steadyPose, simd_distance(anchor, SIMD2(tilt, roll)) > 0.4 { steadySince = nil }
      if let steadySince, now - steadySince >= 0.5 {
        checkStereo()
        return
      }
      if steadySince == nil { steadySince = now; steadyPose = pose }
    } else { steadySince = nil }
    if watching && flexibleLead && LeadMount.staleAim(from: aimPose, tilt: tilt, roll: roll) {
      setWatching(false)
    }
    guard !watching, let aimPose,
      !tilt.isFinite || !roll.isFinite || abs(roll - aimPose.y) > 2 || abs(tilt - aimPose.x) > 2
    else { return }
    clearAim()
    resetAfterMotion = !close
    if showingBox && canScanMat {
      checkBallSetup()
      return
    }
    refresh()
  }

  // Never round a reading back into the accepted range while setup is blocked.
  static func angleReadout(tilt: Double, roll: Double, ultraWide: Bool = false,
    flexibleLead: Bool = false) -> (tilt: String, roll: String) {
    let limits = ultraWide ? StrikeProcessor.ultraWideTilt : LeadMount.tiltRange(flexible: flexibleLead)
    let limit = LeadMount.rollLimit(tilt: tilt, flexible: flexibleLead && !ultraWide)
    var down = String(format: "%.1f°", tilt)
    var bank = String(format: "%+.1f°", roll)
    if !limits.contains(tilt), limits.contains((tilt * 10).rounded() / 10) {
      down = (tilt < limits.lowerBound ? "<" : ">") + down
    }
    if flexibleLead, tilt > LeadMount.fieldTilt.upperBound,
      (tilt * 10).rounded() / 10 <= LeadMount.fieldTilt.upperBound, abs(roll) > limit {
      down = ">" + down
    }
    if abs(roll) > limit, (abs(roll) * 10).rounded() / 10 <= limit {
      bank = (roll < 0 ? "<" : ">") + bank
    }
    return (down, bank)
  }

  var mountIssue: String? {
    guard let pose, pose.x.isFinite, pose.y.isFinite else { return "Waiting for camera and motion data…" }
    guard let adjustment = StrikeProcessor.alignment(tilt: pose.x, roll: pose.y, close: close,
      ultraWide: ultraWide, flexibleLead: flexibleLead)
    else { return nil }
    if close || abs(pose.y) > 90 {
      return adjustment + String(format: " · %.1f° down · %+.1f° roll", pose.x, pose.y)
    }
    // Keep the live readout off the capture queue. The targets are suggestions,
    // and alignment above still accepts the full calibrated range.
    let angles = Self.angleReadout(tilt: pose.x, roll: pose.y, ultraWide: ultraWide, flexibleLead: flexibleLead)
    let tilt: String
    let limits = ultraWide ? StrikeProcessor.ultraWideTilt : LeadMount.tiltRange(flexible: flexibleLead)
    if limits.contains(pose.x) {
      tilt = "Tilt \(angles.tilt) in range"
    } else {
      let action = pose.x < limits.lowerBound ? "Tilt down" : "Reduce tilt"
      tilt = "\(action) to \(ultraWide ? 45 : MainCameraOptics.leadTiltDegrees)° · now \(angles.tilt)"
    }
    // With the phone's top edge left, positive roll puts the left end lower.
    let end = pose.y > 0 ? "left" : "right"
    let roll = abs(pose.y) > LeadMount.rollLimit(tilt: pose.x, flexible: flexibleLead)
      ? "Raise \(end) end · roll to 0° · now \(angles.roll)"
      : "Roll \(angles.roll) in range"
    return tilt + "\n" + roll
  }

  var setupIssue: String? {
    if let status { return status }
    if processing || saveFailed { return "Finish saving the previous impact." }
    if checkingAR { return "Checking the AR scan against Main at 240 fps. Keep the phone still." }
    if checkingStereo { return "Checking both lenses and Main at 240 fps. Keep the phone still." }
    if needsStereo {
      if let mountIssue { return mountIssue }
      if ballSetupActive { return ballSetupNote }
      if stereo?.trial.isBall == true { return "Recheck the ball on the mat or enter the lens height." }
      if stereo != nil { return "Retry stereo, scan the mat with AR or use manual height." }
      return "Hold still with the floor in view for stereo setup."
    }
    if !hasHeight { return "Enter the rear lens height above the mat in feet." }
    if let mountIssue { return mountIssue }
    if drawingAim { return markError ?? (firstMark == nil
      ? "Drag along a straight mat edge toward the target."
      : "Tap farther along that edge toward the target.") }
    if marking { return markError ?? (firstMark == nil
      ? "Tap the near end of a mat edge parallel to play."
      : "Tap farther along the same edge toward the target.") }
    if resetAfterMotion { return "Phone moved. Box and aim reset.\nPlace the box, then tap Align target." }
    if !close && target == nil {
      return ultraWide ? "Keep the ball near the first third of the view. Tap Align target."
        : "Move the box onto the mat, then tap Align target."
    }
    guard let update else { return "Waiting for camera and motion data…" }
    guard ground != nil else { return "Move the box onto the mat and realign the target." }
    return update.placementError
  }

  var canStart: Bool { setupIssue == nil }

  func setWatching(_ value: Bool) {
    guard !value || canStart else { return }
    watching = value
    historyError = nil
    historyStatus = ""
    camera.setHistoryEnabled(value)
    refresh()
  }

  var captureLocked: Bool { processing || config.clubLocked }

  /// Map and review use the same lock as changing club. A swing with a
  /// departure on the capture queue keeps priority over an incoming tap.
  func pauseForInspection() -> Bool {
    guard !processing, !keeping, config.beginEdit() else { return false }
    setWatching(false)
    return true
  }

  var canSelectClub: Bool {
    !reviewing && !marking && !keeping && !checkingStereo && !processing && !saveFailed && !config.clubLocked
  }

  func clubSelectionIssue(_ name: String) -> String? {
    if marking { return "Finish aligning the target first." }
    if reviewing { return "Return to live capture to change clubs." }
    if saveFailed { return "Retry saving the current shot first." }
    guard canSelectClub else { return "Wait for the current capture to finish." }
    if close && !Self.closeClubs.contains(name) { return "Close Trail supports Driver and 7 iron." }
    return ClubBag.valid(name) ? nil : "Choose a club from the list."
  }

  @discardableResult func selectClub(_ name: String) -> Bool {
    guard clubSelectionIssue(name) == nil else { return false }
    if name != club || (name.isEmpty && teeMM != 0) {
      guard config.beginEdit() else { return false }
      club = name
      teeMM = close ? (name == "Driver" ? 35 : 0)
        : ClubBag.TeeSetup.lead.height(name, defaults: defaults)
      refresh()
    }
    // A resumed round may have restored a different club than the golfer's default.
    if !close { defaults.set(name, forKey: ClubBag.key(for: golferID)) }
    return true
  }

  @discardableResult func setTeeHeight(_ height: Int) -> Bool {
    guard canSelectClub, Calibration.teeRangeMM.contains(height), config.beginEdit() else { return false }
    teeMM = height
    if !close { ClubBag.TeeSetup.lead.remember(height, for: club, defaults: defaults) }
    // A fresh lock must use the new ball plane. Keep the ground line unchanged.
    refresh()
    return true
  }

  var ready: Bool {
    guard watching, canStart, !reviewing, !config.clubLocked,
      let update, let ball = update.ball else { return false }
    if useFoam { return true }
    if showingBox && (!cameraRelative || rate != 240 || boxFramingIssue != nil
      || !LeadMount.insideBox(Pixel(ball.x, ball.y))) {
      return false
    }
    return close ? TrailImpact.usableExposure(update.exposure) : leadBallRange.contains(ball.diameter)
  }

  func keepHistory() {
    guard active, watching, !keeping, historyError == nil else { return }
    keeping = true
    historyStatus = "Saving video…"
    camera.keepHistory(club: club, foam: useFoam ? SetupBallPreference.foamProfile() : nil,
      golferID: golferID, placement: config.snapshot().0?.placement) {
      [weak self] result in
      guard let self else { return }
      self.keeping = false
      switch result {
      case .success(let seconds): self.historyStatus = String(format: "Saved %.1f s in Clips", seconds)
      case .failure(let error): self.historyStatus = error.localizedDescription
      }
    }
  }

  private func receive(_ burst: StrikeCapture, marked: Bool) {
    let keep = autoSave || sessionID != nil
    let manual = !wantsStereo && !usesStereo && lensHeight != nil
    processing = true
    attempt = nil
    count += 1
    saveStatus = ""
    refresh()
    Task {
      let result = await Task.detached(priority: .userInitiated) {
        StrikeAttempt.fromCamera(burst, manual: manual, opticalEnabled: marked)
      }.value
      attempt = result
      processing = false
      if keep { save() } else { refresh() }
    }
  }

  private func refresh() {
    cancelStrip()
    ground = nil
    update = nil
    guard !processing, !saveFailed, !checkingStereo else {
      config.set(nil)
      return
    }
    let search = acquisitionZone
    let aim = StrikeProcessor.Aim(
      x: search.center.x, y: search.center.y, direction: direction, zoneRadius: search.radius,
      foam: useFoam ? SetupBallPreference.foamProfile() : nil,
      editing: !watching || marking, club: club, sessionID: sessionID ?? standaloneID,
      placement: .init(lensCM: lensCM, teeMM: teeMM,
        first: firstMark.map { Pixel($0.x, $0.y) }, second: target.map { Pixel($0.x, $0.y) },
        cameraRelative: cameraRelative),
      stereoID: usesStereo ? stereo?.trial.id : nil, nativeFlight: !close && !useFoam,
      archiveVideo: autoSave || sessionID != nil, flexibleLead: flexibleLead, markedPose: aimPose,
      searchBox: showingBox)
    config.set(aim, marked: !close && !useFoam && !ultraWide && opticalEnabled,
      checkingBall: ballSetupActive)
    #if targetEnvironment(simulator)
      // Exercise the standard geometry and readiness gates without injecting a ball or a shot.
      if active, CommandLine.arguments.contains("-testImpactSetup") {
        let tilt = close ? StrikeCapture.closeTilt : 58
        observePose(tilt: tilt, roll: 0)
        preview = UIImage(contentsOfFile: Assets.file("Preview.jpg").path)?.cgImage
        ground = StrikeGround(aim: aim, fov: 62, tilt: tilt, roll: 0, close: close)
        rate = 240
        update = .init(tilt: tilt, roll: 0, ball: nil, detected: nil, clubEdge: nil,
          placementError: nil, burst: nil, exposure: 1 / 6000)
      }
    #endif
  }

  var canCheckStrip: Bool {
    canScanMat && !close && !useFoam && !needsStereo && hasHeight && mountIssue == nil
      && !ballSetupActive && firstMark != nil && target != nil && ground != nil && preview != nil
  }

  private func findStrip() -> MatStrip? {
    guard canCheckStrip, let firstMark, let target, let ground, let preview,
      (0...0.5).contains(ProcessInfo.processInfo.systemUptime - previewTime) else { return nil }
    var c = ground.calibration
    c.matStart = Pixel(firstMark.x, firstMark.y)
    c.target = Pixel(target.x, target.y)
    c.ball = Pixel(zoneCenter.x, zoneCenter.y)
    return MatStrip.fitLead(preview, calibration: c, forward: ground.forward)
  }

  func checkStrip() {
    stripSampleTime = previewTime
    stripPreview = findStrip()
    stripNote = stripPreview == nil
      ? "Keep both edges of the darker mat strip visible. Aim unchanged." : nil
  }

  func cancelStrip() {
    stripPreview = nil
    stripNote = nil
    stripSampleTime = -Double.infinity
  }

  func useStrip() {
    guard let strip = stripPreview else { return }
    let original = strip.original
    let near = strip.center.near, far = strip.center.far
    var proposed = original
    proposed.matStart = near
    proposed.target = far
    // Only accept the exact preview confirmed by the player. Refitting a
    // newer frame also catches translations not detected by the level.
    guard previewTime > stripSampleTime, let fresh = findStrip(),
      original.matStart == fresh.original.matStart, original.target == fresh.original.target,
      original.height == fresh.original.height, original.tee == fresh.original.tee,
      original.foam == fresh.original.foam, original.ball == fresh.original.ball,
      abs(original.focal - fresh.original.focal) < 1,
      simd_distance(original.up, fresh.original.up) < 0.016, strip.agrees(with: fresh),
      (far.x - near.x) * direction >= 90, abs(far.y - near.y) <= abs(far.x - near.x) * 0.6,
      (try? LiveBall3D.checkAim(proposed, mount: stereo, leadOptics: ground?.optics)) != nil, config.beginEdit()
    else {
      cancelStrip()
      stripNote = "Check both mat edges again. Aim unchanged."
      return
    }
    firstMark = CGPoint(x: near.x, y: near.y)
    target = CGPoint(x: far.x, y: far.y)
    refresh()
  }

  func undoAim() {
    guard marking, !watching else { return }
    firstMark = nil
    markError = nil
    refresh()
  }

  func toggleAim() {
    guard !watching, !active || !needsStereo else { return }
    resetAfterMotion = false
    marking = !marking && target == nil
    firstMark = nil
    target = nil
    markError = nil
    refresh()
  }

  // A single drag and two individual taps both pass through the existing
  // separation, perspective and target-direction checks. A short drag
  // counts as a first tap so normal finger jitter is harmless.
  func drawAim(from start: CGPoint, to end: CGPoint) {
    guard drawingAim, !watching, mountIssue == nil else { return }
    if firstMark == nil {
      mark(start)
      guard hypot(end.x - start.x, end.y - start.y) >= 30 else { return }
    }
    mark(end)
  }

  func mark(_ point: CGPoint) {
    guard !watching, mountIssue == nil, !active || !needsStereo else { return }
    resetAfterMotion = false
    if aimPose == nil { aimPose = pose }
    if marking {
      guard let firstMark else {
        self.firstMark = point
        return
      }
      // Direction selects the tracking side. The acquisition box still
      // needs lateral travel even though 3D launch uses the measured line.
      let dx = point.x - firstMark.x
      guard abs(dx) >= 90 else {
        markError = "Tap farther along the mat, across the screen."
        return
      }
      guard abs(point.y - firstMark.y) <= abs(dx) * 0.6 else {
        markError = "Line too steep. Tap along a mat edge\nthat runs across the screen."
        return
      }
      guard !close || dx > 0 else {
        markError = "This mount needs the target to the right."
        return
      }
      guard !extendedLead || dx > 0 else {
        markError = "For leftward shots, level the phone and aim 45°–75° down."
        return
      }
      var cameraGeometry = ground?.calibration
      if drawingAim, cameraGeometry == nil, let setup = stereo?.trial.ballSetup {
        // A swipe can finish before the next preview after a lock or undo.
        // Use measured gravity now. checkAim reads the lens and height from the mount.
        var c = Calibration.initial
        c.up = V3(setup.up.x, -setup.up.y, setup.up.z)
        cameraGeometry = c
      }
      if !close, !useFoam, var c = cameraGeometry {
        c.matStart = Pixel(firstMark.x, firstMark.y)
        c.target = Pixel(point.x, point.y)
        do { try LiveBall3D.checkAim(c, mount: stereo, leadOptics: ground?.optics) }
        catch { markError = error.localizedDescription; return }
      }
      let newDirection = dx > 0 ? 1.0 : -1.0
      // Leave room for early flight unless the player has placed the box.
      if newDirection != direction && !placedZone { zoneCenter.x = 959 - zoneCenter.x }
      direction = newDirection
      target = point
      marking = false
      markError = nil
    } else {
      placedZone = true
      let r = CGFloat(Self.zoneRadius)
      zoneCenter = CGPoint(x: min(959 - r, max(r, point.x.rounded())),
                           y: min(539 - r, max(r, point.y.rounded())))
    }
    refresh()
  }

  func suspendForConfirmation() -> Bool {
    guard !processing, !keeping, config.beginEdit() else { return false }
    stop()
    return true
  }

  func review() {
    guard let attempt, suspendForConfirmation() else { return }
    reviewing = true
    index = attempt.burst.departure
  }

  func resume() {
    reviewing = false
    start()
  }

  var unsaved: Bool {
    attempt != nil && !processing && (saveStatus.isEmpty || saveFailed)
  }

  func save() {
    guard let attempt, !processing, saveStatus.isEmpty || saveFailed, config.beginEdit() else { return }
    processing = true
    saveFailed = false
    refresh()
    let folder = close ? "Horizontal Close" : "Strike"
    saveStatus = "Saving…"
    let library = Store.library(for: golferID)
    let alreadySaved = savedBurstID == attempt.burst.id
    Task {
      let error = await Task.detached(priority: .utility) { () -> String? in
        if alreadySaved { return nil }
        do {
          let directory = library
          if let free = try URL.documentsDirectory.resourceValues(forKeys: [.volumeAvailableCapacityKey])
            .volumeAvailableCapacity,
            Int64(free) < CaptureReadiness.minimumBytes
          {
            return "Low storage. Burst not saved."
          }
          try attempt.burst.save(
            in: directory.appendingPathComponent(folder), readings: attempt.readings)
          return nil as String?
        } catch { return error.localizedDescription }
      }.value
      do {
        if let error { throw Issue(error) }
        savedBurstID = attempt.burst.id
        if !alreadySaved, attempt.burst.live3D?.space != nil || attempt.burst.stereo?.address != nil {
          let dir = library.appendingPathComponent(folder).appendingPathComponent(attempt.burst.id.uuidString)
          if let saved = try? SavedImpact.load(dir, name: folder) {
            SwingArchive.shared.enqueue(.burst(saved))
          }
        }
        if let id = sessionID {
          guard attempt.burst.sessionID == id, let onSavedImpact else {
            throw Issue("Check the current impact session.")
          }
          try onSavedImpact(attempt)
        }
        saveStatus = "Saved in Sessions → Saved impacts"
        if self.attempt?.burst.id == attempt.burst.id, attempt.burst.hasNativeLead {
          self.attempt?.releaseSavedSensorPlanes()
        }
      } catch {
        saveFailed = true
        let saved = savedBurstID == attempt.burst.id
        saveStatus = (saved ? "Impact saved. Shot save failed. " : "") + error.localizedDescription
      }
      processing = false
      refresh()
    }
  }

  var guidance: String {
    if showingBox { return boxPrompt }
    if let status { return status }
    if processing { return "Saving and analyzing · Wait for Ready" }
    if saveFailed { return "Save failed · Retry before the next swing" }
    if let setupIssue { return setupIssue }
    guard let update else { return "Starting camera…" }
    let found = update.detected == nil ? "" : "Ball found · "
    if !watching {
      return update.detected == nil ? "Target aligned. You can start with an empty box."
        : "Ball found · Start to arm the camera"
    }
    if let ball = update.ball {
      if useFoam { return "Ball locked · Ready for foam review" }
      if close {
        guard TrailImpact.usableExposure(update.exposure) else {
          return found + (update.exposure > 0 ? "Add light for impact detail" : "Waiting for shutter speed")
        }
        return "Ball locked · Ready"
      }
      if ball.diameter > leadBallRange.upperBound { return "Ball locked · Move back for more flight" }
      if ball.diameter < leadBallRange.lowerBound { return "Ball locked · Move closer for detail" }
      if extendedLead { return "Ready to record · Ball scale checked after capture" }
      if !close, !useFoam, (update.exposureOffset ?? 0) < -0.7 { return "Ready · Add light for clearer motion" }
      return "Ball locked · Ready"
    }
    if extendedLead { return "Place one ball on the mat guide inside the dashed box." }
    return useFoam ? "Place the foam ball in the box · Keep the club clear"
      : ultraWide ? "Place a bright ball in the box · Keep the club clear"
      : "Place a white ball in the box · Keep the club clear"
  }
}

#if DEBUG && targetEnvironment(simulator) && DIMPLE_LEAD_MOVIE
extension StrikeMonitor {
  // Only in the private simulation build. The production monitor owns all
  // calibration, receipt, measurement, session and saving decisions.
  var boxReplayCamera: StrikeCamera { camera }
}
#endif
