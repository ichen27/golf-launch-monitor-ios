import AVFoundation
import SwiftUI
import simd

final class Session: ObservableObject {
  enum Phase { case setup, ready, recording, processing }
  @Published var phase: Phase = .setup
  @Published var calibration = Calibration.initial
  @Published var preview: CGImage?
  func receivePreview(_ frame: CGImage, at time: TimeInterval) {
    previewTime = time
    preview = frame
  }
  private var previewTime = -Double.infinity
  private var stripSampleTime = -Double.infinity
  @Published var format: CaptureInfo?
  @Published var demo = true
  @Published var exposureLimit = ExposureLimit.saved() {
    didSet {
      UserDefaults.standard.set(exposureLimit.rawValue, forKey: ExposureLimit.key)
      camera.setExposureLimit(exposureLimit)
    }
  }
  @Published var reference: Reference
  var trailScoringIssue: String? {
    guard !demo, let round, round.mode != .shotLab, round.camera == .horizontal else { return nil }
    if calibration.foam != nil {
      guard ClubBag.foamPlayable(reference.club) else {
        return "For foam scoring choose Driver, 3 or 5 wood, 4–9 iron or a wedge. Other clubs are review-only in Shot Lab."
      }
      if format?.fps != 240 || !ClubLab.available {
        return "Foam scoring requires 240 fps and the club model. Use Shot Lab for review."
      }
    } else if SpinModels.current == nil {
      return "Spin model missing. Use Shot Lab to review launch without scoring."
    }
    return nil
  }

  var canSelectClub: Bool {
    !demo && !busy && !savingHistory && clubEdits?.locked != true
      && (phase == .setup || locatingBall || readyToSwing)
  }

  func clubSelectionIssue(_ name: String) -> String? {
    guard canSelectClub else { return "Wait for the current capture to finish." }
    guard ClubBag.valid(name) else { return "Choose a club from the list." }
    if phase != .setup, let round, round.camera == .horizontal, round.mode != .shotLab,
      calibration.foam != nil, !ClubBag.foamPlayable(name) {
      return name.isEmpty ? "Foam scoring needs a club."
        : "This club is review-only for foam. Use Shot Lab."
    }
    return nil
  }

  @discardableResult func selectClub(_ club: String, defaults: UserDefaults = .standard) -> Bool {
    let keepTee = !club.isEmpty && club == reference.club && (0...Calibration.maximumTee).contains(calibration.tee)
    let height = keepTee ? Int((calibration.tee * 1000).rounded())
      : ClubBag.TeeSetup.trail.height(club, defaults: defaults)
    return setEquipment(height, club: club, remember: false, defaults: defaults)
  }

  /// A spoken selection and a tap restore exactly the same measured clearance.
  func selectDetectedClub(_ name: String, defaults: UserDefaults = .standard) -> Bool {
    !name.isEmpty && selectClub(name, defaults: defaults)
  }

  @discardableResult func applyTee(
    _ millimeters: Int, club: String, defaults: UserDefaults = .standard
  ) -> Bool {
    setEquipment(millimeters, club: club, remember: true, defaults: defaults)
  }

  private func setEquipment(
    _ millimeters: Int, club: String, remember: Bool, defaults: UserDefaults
  ) -> Bool {
    let height = Double(millimeters) / 1000
    let driverChanged = (reference.club == "Driver") != (club == "Driver")
    let reacquire = height != calibration.tee || (driverChanged && calibration.foam == nil)
    guard Calibration.teeRangeMM.contains(millimeters), clubSelectionIssue(club) == nil,
      clubEdits?.request(club, tee: height, reacquire: reacquire) != false else { return false }
    if remember { ClubBag.TeeSetup.trail.remember(millimeters, for: club, defaults: defaults) }
    if reacquire && phase == .ready { updateTrigger(.waiting) }
    calibration.tee = height
    reference.club = club
    defaults.set(club, forKey: ClubBag.key(for: golferID))
    return true
  }
  let golferID: UUID?
  @Published var rounds: [RoundRecord]
  @Published var saved: [Shot]

  init(golferID: UUID? = nil) {
    self.golferID = golferID
    reference = Reference(club: ClubBag.current(for: golferID))
    rounds = RoundRecord.list(for: golferID)
    saved = Store.list(for: golferID)
  }

  func reloadLibrary() {
    rounds = RoundRecord.list(for: golferID)
    saved = Store.list(for: golferID)
  }
  @Published var round: RoundRecord? {
    didSet {
      if oldValue?.id != round?.id && !publishingTrailSetup {
        discardTrailStereo()
        pendingTrailScan = nil
        trailScan = nil
      }
    }
  }
  // A new session may briefly show the example preview before requesting the
  // live camera. Consume its scan once, only when starting that live camera.
  var pendingTrailScan: MatScanSnapshot?
  private var trailScan: MatScanSnapshot?
  private var publishingTrailSetup = false

  /// Switching a saved preview to a fresh live round keeps this same running
  /// camera. All other session changes must forget the previous mount.
  func publishTrailSetup(_ item: RoundRecord) {
    publishingTrailSetup = !demo && phase == .ready && round?.previewSession == true
      && item.previewSession == false && round?.mapID == item.mapID
    defer { publishingTrailSetup = false }
    round = item
  }

  enum TrailStereoState {
    case inactive, waiting, checking, unavailable, verified, manual
  }
  @Published private(set) var trailStereoState = TrailStereoState.inactive
  @Published private(set) var trailStereoNote = ""
  @Published private(set) var showingTrailScan = false
  var trailCheckingAR: Bool {
    trailStereoState == .checking ? trailScan != nil : trailStereo?.trial.isAR == true
  }
  var trailSourceName: String { trailStereo?.trial.sourceName ?? "Stereo" }
  private(set) var trailStereo: StereoCalibration?
  private var trailCheck: StereoCheck?
  private var steadyPose: (up: V3, began: Double)?
  private var nominalFocal: Double?
  private var manualHeight: Double?
  @Published private(set) var ballSetupActive = false
  @Published private(set) var ballSetupPoint: Pixel?
  @Published private(set) var ballSetupNote = SideBallWindow.prompt
  private var setupWindow = SideBallWindow()
  var ballSetupCount: Int { setupWindow.stableCount }
  var ballCalibrated: Bool { trailStereo?.trial.isBall == true && trailStereo?.heightMeters != nil }

  func checkBallSetup() {
    guard !demo, phase == .setup, round?.camera == .horizontal, calibration.foam == nil,
      !sweeping, trailStereoState != .checking else { return }
    retryTrailStereo()
    ballSetupActive = true
    ballSetupNote = SideBallWindow.prompt
  }

  func cancelBallSetup() {
    guard ballSetupActive else { return }
    ballSetupActive = false
    ballSetupPoint = nil
    setupWindow = SideBallWindow()
    camera.setBallProbe(at: nil) { _ in }
    if trailStereoState == .waiting {
      trailStereoState = .unavailable
      trailStereoNote = "Choose a camera height method."
    }
  }

  // Tapping supplies a search center only. All six heights and centers
  // must be measured independently in the native high-speed image.
  func markSetupBall(_ pixel: Pixel) {
    guard ballSetupActive, (20...939).contains(pixel.x), (20...519).contains(pixel.y) else { return }
    setZone(pixel)
    probeSetupBall(pixel)
  }

  private func probeSetupBall(_ seed: Pixel) {
    guard ballSetupActive, phase == .setup, calibration.foam == nil else { return }
    ballSetupPoint = seed
    setupWindow = SideBallWindow()
    let token = request
    camera.setBallProbe(at: seed) { [weak self] sample in
      guard let self, self.request == token, self.ballSetupActive, self.ballSetupPoint == seed,
        self.phase == .setup, self.trailStereoState == .waiting, self.calibration.foam == nil
      else { return }
      guard self.trailMountIssue == nil, simd_distance(self.calibration.up, sample.up) < 0.01 else {
        self.setupWindow = SideBallWindow()
        self.ballSetupNote = self.trailMountIssue ?? "Hold the camera steady."
        return
      }
      guard let trial = self.setupWindow.observe(sample, at: seed, position: .trail) else {
        self.ballSetupNote = self.setupWindow.hint
        return
      }
      self.cancelBallSetup()
      self.applyTrailStereo(trial)
      if let mount = self.trailStereo, mount.trial.id == trial.id {
        do { try mount.trial.writeReport() }
        catch { self.notice = "Couldn’t save the separate setup report." }
      }
    }
  }

  var trailStereoBlocking: Bool {
    trailStereoState == .waiting || trailStereoState == .checking || trailStereoState == .unavailable
  }
  private func discardTrailStereo() {
    cancelBallSetup()
    if let check = trailCheck, trailStereoState == .checking {
      DispatchQueue.main.async { check.cancel() }
    }
    if trailStereoState == .verified {
      calibration.height = manualHeight ?? Calibration.initial.height
      if let nominalFocal { calibration.focal = nominalFocal }
    }
    showingTrailScan = false
    steadyPose = nil
    nominalFocal = nil
    trailStereo = nil
    trailStereoNote = ""
    trailStereoState = .inactive
  }

  func pauseTrailStereo() {
    guard trailStereoState == .waiting else { return }
    cancelBallSetup()
    var skipped = StereoTrial()
    skipped.captureFailure = "Manual height selected before stereo setup."
    trailStereo = StereoCalibration(trial: skipped, position: .trail, manualHeightMeters: manualHeight)
    trailStereoState = .unavailable
    trailStereoNote = "Stereo paused. Retry or enter the camera height."
  }

  func useTrailManualHeight(_ meters: Double) {
    guard !demo, phase == .setup, trailStereoState != .checking,
      (0.1...1.6).contains(meters) else { return }
    pauseTrailStereo()
    if trailStereoState == .verified {
      trailStereo?.invalidate("Manual height selected.")
    }
    if trailStereo != nil || trailStereoState == .unavailable {
      trailStereoState = .manual
      trailStereoNote = ""
      if let nominalFocal { calibration.focal = nominalFocal }
    }
    manualHeight = meters
    calibration.height = meters
    stripPreview = nil
    clearDetection()
  }

  func retryTrailStereo() {
    guard phase == .setup, !demo, round?.camera == .horizontal,
      trailStereoState != .checking, !sweeping else { return }
    cancelBallSetup()
    trailScan = nil
    beginTrailAim(nil)
    clearDetection()
    steadyPose = nil
    trailStereo = nil
    trailStereoNote = ""
    trailStereoState = .waiting
    calibration.height = manualHeight ?? Calibration.initial.height
    if let nominalFocal { calibration.focal = nominalFocal }
  }

  // Keep the current round and equipment. A scan involves moving the phone,
  // so neither the aim marks nor the old lens calibration can be reused.
  @MainActor func rescanTrail() {
    guard phase == .setup, !demo, round?.camera == .horizontal, round?.ended == nil,
      !sweeping, trailStereoState != .checking else { return }
    request += 1
    let token = request
    discardTrailStereo()
    trailScan = nil
    beginTrailAim(nil)
    findBall()
    format = nil
    preview = nil
    trailStereoState = .checking
    trailStereoNote = "Opening AR mat scan…"
    releaseTrailCameraForScan { [weak self] in
      guard let self, self.request == token, self.trailStereoState == .checking else { return }
      self.showingTrailScan = true
    }
  }

  @MainActor func finishTrailScan(_ scan: MatScanSnapshot?) {
    guard showingTrailScan, phase == .setup, !demo, round?.camera == .horizontal else { return }
    showingTrailScan = false
    trailScan = scan?.position == .trail ? scan : nil
    if trailScan == nil {
      trailStereoState = .unavailable
      trailStereoNote = "Scan skipped. Retry stereo or use manual height."
    }
    startTrailPreview(request)
  }

  // Wait until the phone can actually be used for Trail. A rejected attempt
  // waits for the golfer's choice, never a repeated camera restart loop.
  private func checkTrailPose(_ up: V3, at time: Double) {
    guard !ballSetupActive, trailStereoState == .waiting, phase == .setup, !sweeping else { return }
    guard Self.trailMountIssue(up: up, stereo: true) == nil else { steadyPose = nil; return }
    guard let pose = steadyPose, simd_distance(pose.up, up) < 0.006 else {
      steadyPose = (up, time)
      return
    }
    guard time - pose.began >= 0.55 else { return }
    steadyPose = nil
    let token = request
    DispatchQueue.main.async { [weak self] in
      guard let self, self.request == token, !self.ballSetupActive, self.trailStereoState == .waiting,
        !self.demo, self.phase == .setup, self.trailMountIssue == nil else { return }
      self.runTrailStereo()
    }
  }

  @MainActor private func runTrailStereo() {
    let check = trailCheck ?? StereoCheck()
    trailCheck = check
    request += 1
    let token = request
    trailStereoState = .checking
    trailStereoNote = "Keep the mat clear and the phone still."
    camera.stop()
    format = nil
    check.run(camera: camera, horizontal: true, startMain: { [weak self] in
      guard let self, self.request == token, self.trailStereoState == .checking else { return }
      self.trailStereoNote = "Checking the high-speed camera view…"
      self.openTrailCamera(token, probing: true)
    }, finish: { [weak self] trial in
      self?.finishTrailCheck(trial, token: token)
    })
  }

  @MainActor private func startTrailPreview(_ token: Int) {
    guard request == token, !demo else { return }
    guard let scan = trailScan, round?.camera == .horizontal else {
      openTrailCamera(token, probing: false)
      return
    }
    guard scan.hasReference else {
      trailStereoState = .unavailable
      trailStereoNote = "AR view expired. Scan the mat again or use manual height."
      openTrailCamera(token, probing: false)
      return
    }
    let check = trailCheck ?? StereoCheck()
    trailCheck = check
    trailStereoState = .checking
    trailStereoNote = "Checking the AR mat scan against Main at 240 fps. Keep the stand still."
    openTrailCamera(token, probing: true)
    check.runAR(scan: scan, probe: camera.checkARHandoff) { [weak self] trial in
      self?.finishTrailCheck(trial, token: token)
    }
  }

  @MainActor private func finishTrailCheck(_ trial: StereoTrial, token: Int) {
    guard request == token, trailStereoState == .checking else { return }
    applyTrailStereo(trial)
    guard let mount = trailStereo, mount.trial.id == trial.id else { return }
    do { try mount.trial.writeReport() }
    catch { notice = "Couldn’t save the separate setup report." }
  }

  func applyTrailStereo(_ trial: StereoTrial) {
    guard !demo, phase == .setup, round?.camera == .horizontal,
      trial.isAR || trailScan == nil else { return }
    var mount = StereoCalibration(trial: trial, position: .trail, manualHeightMeters: manualHeight)
    if let format {
      mount = mount.snapshot(up: calibration.up, fps: format.fps, width: format.width, height: format.height)
    } else {
      mount.invalidate("Main camera unavailable. Retry setup.")
    }
    // An expired reference stays expired even if the player tilts back
    // before the asynchronous Main comparison finishes.
    if trial.isAR, let h = trial.candidateMeters,
      abs((trailScan?.heightMeters ?? 0) - h) > 1e-6 || trailScan?.features(up: calibration.up) == nil {
      mount.invalidate("AR scan expired. Scan the mat again.")
    }
    trailStereo = mount
    guard let height = mount.heightMeters else {
      trailStereoState = .unavailable
      trailStereoNote = mount.setupFailure
      return
    }
    if nominalFocal == nil { nominalFocal = calibration.focal }
    calibration.height = height
    if let focal = mount.focalPixels { calibration.focal = focal / 2 }
    trailStereoState = .verified
    trailStereoNote = ""
    clearDetection()
    stripPreview = nil
  }

  func observeTrailStereo(up: V3, info: CaptureInfo) {
    guard trailStereoState == .verified, let saved = trailStereo else { return }
    let current = saved.snapshot(up: up, fps: info.fps, width: info.width, height: info.height)
    trailStereo = current
    guard current.heightMeters == nil else { return }
    trailScan = nil
    trailStereoState = .unavailable
    trailStereoNote = "The mount or camera format changed. Check height again."
    calibration.height = manualHeight ?? Calibration.initial.height
    if let nominalFocal { calibration.focal = nominalFocal }
    beginTrailAim(nil)
    clearDetection()
    if phase != .setup {
      movement = true
      if automatic || phase == .ready {
        disarm("stereo mount changed")
        phase = .setup
        alignmentLost = true
      }
    }
  }

  /// The home screen can reuse a stopped Trail camera. AR may change its
  /// shared lens format even if the player skips or chooses another position.
  func releaseTrailCameraForScan(_ ready: @escaping @MainActor @Sendable () -> Void) {
    guard !busy else {
      notice = "Finish the current capture before scanning."
      return
    }
    camera.stop()
    camera.releaseForScan(ready)
  }

  func beginTrailCapture() {
    discardTrailStereo()
    trailScan = pendingTrailScan
    pendingTrailScan = nil
  }

  func trailCaptureInfo(
    _ info: CaptureInfo, up: V3, placement: Calibration? = nil
  ) -> CaptureInfo {
    var result = info
    result.groundScan = nil
    result.stereo = nil
    guard !demo, !info.demo, round?.camera == .horizontal, round?.ended == nil else { return result }
    if var mount = trailStereo?.snapshot(up: up, fps: info.fps, width: info.width, height: info.height) {
      if movement { mount.invalidate("Phone moved during capture.") }
      if let placement, mount.heightMeters != nil {
        mount = mount.withBall(pixel: placement.ball, teeMeters: placement.tee,
          radiusMeters: placement.ballRadius, forward: (try? placement.solve())?.forward)
      }
      result.stereo = mount
    }
    if !movement, trailScan?.position == .trail {
      result.groundScan = trailScan?.features(up: up)
    }
    return result
  }

  @Published var selected: Shot?
  @Published private(set) var newRecordingID: UUID?
  @Published var notice: String?
  @Published var seconds = 0
  @Published var example = Example.iron
  enum Example: String, CaseIterable {
    case iron = "Outdoor iron"
    case halfIron = "50% 6 iron"
    case chip = "PW chip"
    case drive = "Indoor drive"
    case practice = "Practice swing"
    case marked = "Dotted drive"
    case foam = "Foam iron"
    case foamDots = "Dotted foam"
    case orangeFoam = "Orange foam"
    case yellowFoam = "Yellow foam"
    var prefix: String {
      switch self {
      case .iron: return ""
      case .halfIron: return "HalfIron/"
      case .chip: return "Chip/"
      case .drive: return "Drive/"
      case .practice: return "Practice/"
      case .marked: return "Marked/"
      case .foam: return "Foam/"
      case .foamDots: return "FoamDots/"
      case .orangeFoam: return "OrangeFoam/"
      case .yellowFoam: return "YellowFoam/"
      }
    }
    var isFoam: Bool {
      self == .foam || self == .foamDots || self == .orangeFoam || self == .yellowFoam
    }
    var fullHD: Bool { isFoam || self == .marked }
  }
  private static let profileKey = "SwingScope.practiceBall"
  private static let opticalKey = "SwingScope.opticalOnly"
  private static let studyKey = "Dimple.regulationStudy.v1"
  func setStudy(_ options: StudyOptions, defaults: UserDefaults = .standard) {
    guard !demo, phase == .setup else { return }
    let choice = calibration.foam == nil && options.enabled && StudyPipeline.available
      ? options : nil
    calibration.study = choice
    defaults.set(choice.flatMap { try? JSONEncoder().encode($0) }, forKey: Self.studyKey)
  }

  static func liveSetup(defaults: UserDefaults = .standard) -> Calibration {
    var setup = Calibration.initial
    // Camera startup also runs after foregrounding without a demo-to-live transition.
    if let height = SideLensHeight.load(.trail, defaults: defaults) {
      setup.height = Double(height.centimeters) / 100
    }
    setup.foam = liveProfile(defaults: defaults)
    setup.opticalOnly = setup.foam == nil && defaults.bool(forKey: opticalKey)
    if setup.foam == nil, let data = defaults.data(forKey: studyKey), StudyPipeline.available {
      setup.study = try? JSONDecoder().decode(StudyOptions.self, from: data)
    }
    return setup
  }

  func setOpticalOnly(_ value: Bool, defaults: UserDefaults = .standard) {
    guard !demo, phase == .setup else { return }
    defaults.set(value, forKey: Self.opticalKey)
    calibration.opticalOnly = calibration.foam == nil && value
  }
  // An optional per-install preset seeds an unconfigured phone. An explicit
  // selection in the app, including Regulation, always takes precedence.
  static func liveProfile(
    defaults: UserDefaults = .standard,
    preset: URL = URL.applicationSupportDirectory.appendingPathComponent("DefaultPracticeBall.json")
  ) -> PracticeBall? {
    if let shared = SetupBallPreference.current(defaults) {
      return shared.useFoam ? shared.profile : nil
    }
    // Older builds had separate choices. Carry over a confirmed Behind
    // foam setup when the horizontal camera was still set to Regulation.
    if defaults.data(forKey: profileKey) == nil, let ball = PortraitSetup.confirmedFoam(in: defaults) {
      return ball
    }
    if defaults.string(forKey: profileKey) == "Regulation" { return nil }
    guard let data = defaults.data(forKey: profileKey) ?? (try? Data(contentsOf: preset)),
      let profile = try? JSONDecoder().decode(PracticeBall.self, from: data), profile.isValid
    else { return nil }
    return profile
  }

  func selectBall(_ foam: PracticeBall?, defaults: UserDefaults = .standard) {
    guard phase == .setup, foam?.isValid != false else { return }
    if demo {
      if example.isFoam != (foam != nil) {
        example = foam == nil ? .iron : .foam
        loadReplay()
      }
      return
    }
    SetupBallPreference.save(foam, defaults: defaults)
    if calibration.foam != foam {
      let saved = Self.liveSetup(defaults: defaults)
      calibration.opticalOnly = saved.opticalOnly
      calibration.study = saved.study
      calibration.foam = foam
      if foam != nil, ballSetupActive || ballCalibrated { retryTrailStereo() }
      if foam == nil, round?.camera == .horizontal { checkBallSetup() }
      clearDetection()
      reference.ballType = ""
    }
  }
  @Published var hasBall = false
  @Published private(set) var ballConfirmed = false
  @Published private(set) var slowScan = false
  @Published private(set) var zone = PlacementZone()
  @Published private(set) var candidate: Pixel?
  @Published private(set) var surface = SurfaceMap()
  @Published private(set) var outsideBall: Pixel?
  @Published private(set) var locatingBall = false
  @Published var inspectCamera = false
  private var alignment = BallAlignment()
  private var restingViews = [(Pixel, CGImage)]()
  func estimateLensHeight() -> Double? {
    guard canStartTracking, restingViews.count == 3,
      restingViews.allSatisfy({ $0.0.distance(calibration.ball) <= 2 })
    else { return nil }
    return BallSilhouette.estimate(restingViews.map { $0.1 }, setup: calibration)?.height
  }
  private var confirmedAt = -Double.infinity

  private func clearDetection() {
    alignment = BallAlignment()
    restingViews.removeAll()
    candidate = nil
    outsideBall = nil
    hasBall = false
    ballConfirmed = false
    slowScan = false
    confirmedAt = -Double.infinity
  }

  @Published var stripPreview: MatStrip?

  private func findTrailStrip() -> MatStrip? {
    guard phase == .setup, !demo, trailZoneCorrection == nil, let preview,
      (0...0.5).contains(ProcessInfo.processInfo.systemUptime - previewTime) else { return nil }
    var marked = calibration
    marked.ball = zone.center
    return MatStrip.fit(preview, calibration: marked)
  }

  func checkTrailStrip() {
    stripSampleTime = previewTime
    stripPreview = findTrailStrip()
    if stripPreview == nil {
      notice = "Couldn’t verify both edges. Keep the box inside a darker mat strip with both sides visible. Aim unchanged."
    }
  }

  func useTrailStrip() {
    guard let strip = stripPreview else { return }
    stripPreview = nil
    let original = strip.original
    var proposed = calibration
    proposed.matStart = strip.center.near
    proposed.target = strip.center.far
    proposed.ball = zone.center
    guard phase == .setup, !demo, calibration.screenEdge != true,
      calibration.matStart == original.matStart, calibration.target == original.target,
      calibration.height == original.height, zone.center == original.ball,
      calibration.tee == original.tee, calibration.foam == original.foam,
      abs(calibration.focal - original.focal) < 1, simd_distance(calibration.up, original.up) < 0.016,
      let pose = try? proposed.solve(), pose.sensitivity <= 2,
      proposed.foam != nil || (try? LiveBall3D.checkAim(proposed, mount: trailStereo)) != nil,
      zone.correction(in: proposed) == nil, previewTime > stripSampleTime,
      let fresh = findTrailStrip(), strip.agrees(with: fresh)
    else {
      notice = "Setup changed. Check both mat edges again."
      return
    }
    // Keep the original motion baseline. Reacquire inside the new footprint.
    beginTrailAim(strip.center.near)
    calibration.target = strip.center.far
    clearDetection()
  }

  private var trailAimUp: V3?

  @Published private(set) var trailAimReset = false
  @Published private(set) var trailMarkIssue: String?

  var trailZoneCorrection: PlacementZone.Correction? {
    guard !demo, trailMountIssue == nil else { return nil }
    return zone.correction(in: calibration)
  }

  func moveTrailBoxIntoRange() {
    guard phase == .setup, let center = trailZoneCorrection?.suggestedCenter else { return }
    setZone(center)
  }

  // Test the proposed line with the same empty-zone projection used at Start.
  // Until it passes, keep point one and let the next tap replace point two.
  func finishTrailAim(_ point: Pixel) -> Bool {
    guard phase == .setup, !demo, trailMountIssue == nil, calibration.matStart != nil,
      trailZoneCorrection == nil else { return false }
    var proposed = calibration
    proposed.target = point
    guard let anchor = zone.projected(in: proposed).previewPoint(in: proposed) else {
      trailMarkIssue = "Check the box and tap the second point again."
      return false
    }
    proposed.ball = anchor
    do {
      if round?.camera == .horizontal, proposed.foam == nil {
        try LiveBall3D.checkAim(proposed, mount: trailStereo)
      }
      guard try proposed.solve().sensitivity <= 2 else {
        trailMarkIssue = "Tap farther from the first point for a more precise line."
        return false
      }
    } catch {
      trailMarkIssue = error.localizedDescription
      return false
    }
    calibration.target = point
    trailMarkIssue = nil
    return true
  }

  var trailMountIssue: String? {
    demo ? nil : Self.trailMountIssue(up: calibration.up, stereo: trailStereoState == .waiting)
  }

  nonisolated static func trailMountIssue(up: V3, stereo: Bool = false) -> String? {
    guard simd_length(up).isFinite, up != .zero else { return "Waiting for camera and motion data…" }
    if up.y <= 0 { return "Turn the phone sideways with the top edge left." }
    // The stereo floor grid also limits lateral tilt. Keep the independent
    // manual and AR setup rules when there is no automatic check pending.
    if up.y <= 0.7 || (stereo && abs(up.x) >= 0.25) {
      let down = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
      let roll = atan2(up.x, up.y) * 180 / .pi
      if down >= 45 { return String(format: "Tilt up from %.0f° down. Aim below 45° with the phone level.", down) }
      if down <= -45 { return "Tilt down toward the mat. Keep the long edge level." }
      return String(format: "Level the long edge. Roll is %+.1f°. Aim for 0°.", roll)
    }
    return nil
  }

  func beginTrailAim(_ point: Pixel?) {
    stripPreview = nil
    guard point == nil || trailMountIssue == nil else { return }
    trailMarkIssue = nil
    if point != nil { trailAimReset = false }
    // Dragging one mark must not renew the other mark's motion baseline.
    if point == nil || demo { trailAimUp = nil }
    else if trailAimUp == nil { trailAimUp = calibration.up }
    calibration.matStart = point
  }

  func updateTrailPose(_ up: V3) {
    calibration.up = up
    guard !demo, let trailAimUp, calibration.matStart != nil,
      simd_distance(up, trailAimUp) >= 0.035 else { return }
    beginTrailAim(nil)
    findBall()
    trailAimReset = true
  }

  func findBall() {
    stripPreview = nil
    trailAimReset = false
    zone = PlacementZone()
    clearDetection()
    surface = SurfaceMap()
  }

  func setZone(_ p: Pixel) {
    stripPreview = nil
    trailAimReset = false
    zone = PlacementZone(p)
    surface = SurfaceMap()
    clearDetection()
  }

  // Only replays and collection-only recordings accept a manually marked ball.
  func markBall(_ p: Pixel) {
    if !demo { setZone(p) }
    calibration.ball = demo ? p : zone.center
    hasBall = true
  }

  func updateBall(_ points: [Pixel], age: TimeInterval = 0) {
    slowScan = age >= BallAlignment.freshness
    let candidates = slowScan ? [] : points
    let match = alignment.update(candidates, in: zone.projected(in: calibration))
    candidate = alignment.candidate
    outsideBall =
      candidate == nil
      ? candidates.filter { $0.distance(zone.center) < 180 }.min {
        $0.distance(zone.center) < $1.distance(zone.center)
      } : nil
    ballConfirmed = match != nil && candidateUsable
    if let match, ballConfirmed {
      if phase == .setup { calibration.ball = match }
      hasBall = true
      confirmedAt = ProcessInfo.processInfo.systemUptime - age
    }
  }

  var showDetection: Bool {
    !demo && phase == .ready
      && (locatingBall || (readyToSwing && (inspectCamera || round?.mode == .shotLab)))
  }
  var candidateUsable: Bool {
    guard let candidate else { return false }
    guard zone.ground(calibration)?.contains(candidate) == true else { return false }
    if phase == .setup { return calibration.inRange(candidate) }
    return calibration.placed(at: candidate) != nil
  }
  // A preview is only a placement check. SwingTrigger independently verifies
  // the actual resting footprint at sensor cadence before inviting a swing.
  var zoneStatus: String {
    if slowScan { return "Slow scan" }
    guard candidate != nil else { return outsideBall == nil ? "No ball yet" : "Outside box" }
    guard candidateUsable else { return "Out of range" }
    return canStartTracking ? "Ball found" : "Hold still"
  }

  var placementHint: String {
    if slowScan { return "Detection delayed · wait for a fresh scan" }
    guard candidate != nil else {
      return outsideBall == nil ? swingStatus : "Move the ball inside the box"
    }
    if !candidateUsable { return "Move ball off stripes or adjust setup" }
    return canStartTracking ? "Ball found · checking stability" : "Hold the ball still"
  }
  func updateTrigger(_ event: SwingTrigger.Event) {
    readyToSwing = event == .armed
    locatingBall = event == .waiting
    switch event {
    case .waiting:
      inspectCamera = false
      swingStatus = "Place the ball inside the box"
    case .armed: swingStatus = "Ready · swing now"
    case .impact:
      swingStatus = "Checking ball"
    case .complete:
      inspectCamera = false
      swingStatus = "Tracking impact"
    }
  }

  // A live setup has no measured ball origin yet. Ignore transient detections
  // while marking the mat. PlacementTracker supplies the origin for each shot.
  var gameSetup: Calibration? {
    if demo { return calibration }
    guard let point = zone.projected(in: calibration).previewPoint(in: calibration) else { return nil }
    var setup = calibration
    setup.ball = point
    return setup
  }

  var canStartTracking: Bool {
    demo || (ballConfirmed && ProcessInfo.processInfo.systemUptime - confirmedAt < BallAlignment.freshness)
  }
  @Published var movement = false
  private var timer: Timer?
  private var active = false
  private var lockUp: V3?
  private var request = 0
  private let camera = Camera()
  @Published private(set) var timingMessage = ""
  @Published private(set) var sweeping = false
  private var sweepID = 0

  func cancelSweep() {
    sweepID += 1
    sweeping = false
    timingMessage = ""
    camera.setSweep(false)
  }
  func beginSweep() {
    guard phase == .setup, let info = format, !info.demo, !sweeping else { return }
    let id = sweepID
    sweeping = true
    timingMessage = "Slide the edge left and right now…"
    camera.setSweep(true)
    DispatchQueue.main.asyncAfter(deadline: .now() + 6) { [weak self] in
      guard let self, id == self.sweepID else { return }
      self.camera.setSweep(false) { [weak self] sweep in
        guard let self, id == self.sweepID else { return }
        self.sweeping = false
        guard self.phase == .setup, info.timingKey == self.format?.timingKey,
          let t = sweep.estimate(limit: info.readoutLimit)
        else {
          self.timingMessage = "Inconsistent sweep. Timing unchanged."
          return
        }
        self.calibration.readout = t
        self.timingMessage = String(format: "Sweep estimate %+.2f ms", t * 1000)
      }
    }
  }
  @Published var swingStatus = ""
  @Published private(set) var readyToSwing = false
  @Published var alignmentLost = false
  @Published private(set) var soundAssist = false
  @Published private(set) var savingHistory = false
  @Published private(set) var captureMessage = "" {
    didSet {
      guard !captureMessage.isEmpty else { return }
      let text = captureMessage
      DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
        if self?.captureMessage == text { self?.captureMessage = "" }
      }
    }
  }
  private var captureLog: CaptureLog?
  private var reviewWrites = 0
  private var watchID = 0

  func setSoundAssist(_ enabled: Bool) {
    guard enabled else {
      soundAssist = false
      return
    }
    AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
      DispatchQueue.main.async {
        guard let self, self.phase == .setup else { return }
        self.soundAssist = granted
        if !granted { self.notice = "Microphone access unavailable. Visual capture remains on." }
      }
    }
  }

  func saveLastSwing() {
    guard automatic, !demo, !savingHistory, let info = format else { return }
    let token = watchID
    savingHistory = true
    captureMessage = "Saving video…"
    camera.saveHistory { [weak self] result in
      guard let self, token == self.watchID else { return }
      do {
        try self.accept(result.get(), fallback: info)
      } catch {
        self.savingHistory = false
        self.captureMessage = "Video unavailable"
        self.notice = error.localizedDescription
      }
    }
  }

  private func accept(_ swing: Camera.Swing, fallback: CaptureInfo) throws {
    let (frames, placement, capture, source, triggerTime, club) = swing
    let log = captureLog
    let token = watchID
    let review = source.reviewOnly || pendingImpacts >= 3
    if review && reviewWrites >= 2 {
      log?.record("write limit", frame: triggerTime)
      throw Issue("Video writers busy. This clip could not be saved. Wait before swinging.")
    }
    var atImpact = reference
    atImpact.club = club
    let info = trailCaptureInfo(capture ?? format ?? fallback, up: placement.up,
      placement: source.reviewOnly ? nil : placement)
    var shot = Shot(calibration: placement, capture: info, reference: atImpact)
    shot.sourceSignal = review && !source.reviewOnly ? .overflow : source
    try link(&shot)
    shot.error = "Recording incomplete"
    try shot.save()
    reservations[shot.id] = (shot.roundID, shot.sequence ?? 1)
    shot.error = nil
    log?.record(
      review ? "review queued" : "queued", frame: triggerTime, value: Double(reservations.count),
      shot: shot.id, reason: source.rawValue)
    // Start writing before waiting for the previous shot's inference.
    let item = shot
    let writer = Task {
      do {
        try await ImpactBuffer.write(frames, to: item.movie)
      } catch {
        log?.record("video write failed", shot: item.id)
        throw error
      }
      log?.record("video saved", shot: item.id)
    }
    if !review {
      let offset = triggerTime.flatMap { event in
        frames.first.map { event - $0.presentationTimeStamp.seconds }
      }
      finish(shot, error: nil, writer: writer, impactOffset: offset)
      return
    }
    reviewWrites += 1
    Task { @MainActor in
      defer {
        self.reservations[item.id] = nil
        self.reviewWrites -= 1
        if source == .manual && token == self.watchID { self.savingHistory = false }
      }
      var record = item
      do {
        try await writer.value
        try record.save()
        self.replace(record)
        if token == self.watchID {
          self.captureMessage = item.sourceSignal == .overflow
            ? "Busy · video saved only" : "Video saved · review only"
        }
      } catch {
        log?.record("write failed", shot: item.id)
        record.error = error.localizedDescription
        try? record.save()
        self.replace(record)
        if token == self.watchID {
          self.captureMessage = "Video save failed"
          self.notice = error.localizedDescription
        }
      }
    }
  }

  private var reservations = [UUID: (round: UUID?, sequence: Int)]()
  var pendingImpacts: Int { reservations.count - reviewWrites }

  func nextSequence(in id: UUID) -> Int {
    let pending = reservations.values.filter { $0.round == id }.map { $0.sequence }.max() ?? 0
    return max(shots(in: id).first?.sequence ?? 0, pending) + 1
  }
  private var analysisTail: Task<Void, Never>?
  private var automaticResult: ((Shot) -> Void)?
  private var clubEdits: Camera.ClubEdits?
  var automatic: Bool { automaticResult != nil }
  func disarm(_ reason: String) {
    if automatic && phase == .processing { phase = .setup }
    captureLog?.record("disarm", reason: reason)
    captureLog = nil
    savingHistory = false
    captureMessage = ""
    watchID += 1
    automaticResult = nil
    clubEdits = nil
    camera.pauseMonitoring()
    swingStatus = ""
    readyToSwing = false
    locatingBall = false
    inspectCamera = false
  }
  func watchSwing(_ callback: @escaping (Shot) -> Void) {
    guard !busy, phase == .ready, let info = format, let round else { return }
    disarm("watch restarted")
    automaticResult = callback
    let token = watchID
    if demo {
      swingStatus = "Analyzing example"
      capture()
      return
    }
    clearDetection()
    updateTrigger(.waiting)
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-testEmptyZone") { return }
    #endif
    let log = CaptureLog(round: round.id) { [weak self] in
      guard let self, self.watchID == token else { return }
      self.captureMessage = "Diagnostics limited · check storage"
    }
    captureLog = log
    let edits = Camera.ClubEdits()
    clubEdits = edits
    camera.monitor(
      calibration, zone: zone, club: reference.club, edits: edits, sound: soundAssist, log: log,
      soundFailed: { [weak self] in
        guard let self, self.watchID == token else { return }
        self.soundAssist = false
        self.captureMessage = "Microphone unavailable · visual capture on"
      },
      status: { [weak self] event in
        guard let self, self.watchID == token else { return }
        self.updateTrigger(event)
      },
      done: { [weak self] outcome in
        guard let self, self.watchID == token else { return }
        do {
          try self.accept(outcome.get(), fallback: info)
        } catch {
          self.captureLog?.record("capture rejected", reason: error.localizedDescription)
          if case .success(let swing) = outcome, swing.source == .uncertain {
            self.captureMessage = "Review video unavailable"
            self.notice = error.localizedDescription
            return
          }
          self.disarm("capture rejected")
          self.alignmentLost = true
          self.notice = error.localizedDescription
        }
      })
  }
  var busy: Bool { phase == .recording || phase == .processing }

  func loadReplay() {
    guard !busy else { return }
    discardTrailStereo()
    trailScan = nil
    request += 1
    camera.stop()
    demo = true
    phase = .setup
    movement = false

    lockUp = nil
    do {
      calibration = try Assets.replay(example.prefix)
      preview = UIImage(contentsOfFile: Assets.file(example.prefix + "Preview.jpg").path)?.cgImage
      hasBall = true
      format = CaptureInfo(
        fps: 240, width: example.fullHD ? 1920 : 960, height: example.fullHD ? 1080 : 540,
        exposure: example.fullHD ? 0.0002 : 0, iso: 0, camera: example.rawValue, demo: true
      )
    } catch { notice = error.localizedDescription }
  }
  func enter() {
    guard !active else { return }
    active = true
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-ballGuideFixture"), round?.camera == .horizontal {
        loadReplay()
        demo = false
        calibration.foam = nil
        calibration.up = V3(0, 0.96, -0.28)
        findBall()
        beginTrailSetup()
        return
      }
      // Supply camera geometry but no detections for the live setup UI test.
      if CommandLine.arguments.contains("-testEmptyZone") {
        loadReplay()
        demo = false
        calibration.tee = 0
        findBall()
        return
      }
    #endif
    if demo { if preview == nil { loadReplay() } } else { startLive() }
  }
  func leave() {
    discardTrailStereo()
    pendingTrailScan = nil
    trailScan = nil
    disarm("left camera")
    active = false
    request += 1
    if phase == .recording {
      movement = true
      stop()
    }
    if !demo {
      request += 1
      camera.stop()
      if phase == .ready { phase = .setup }
    }
  }
  private func beginTrailSetup() {
    guard trailScan == nil, round?.camera == .horizontal else { return }
    if calibration.foam == nil { checkBallSetup() }
    else { trailStereoState = .waiting }
  }

  func startLive() {
    guard !busy else { return }
    beginTrailCapture()
    request += 1
    let current = request
    AVCaptureDevice.requestAccess(for: .video) { [weak self] ok in
      DispatchQueue.main.async {
        guard let self, self.request == current else { return }
        guard ok else {
          self.notice = "Enable Camera access in Settings to record. Replay is still available."
          return
        }
        self.demo = false
        self.phase = .setup
        self.calibration = Self.liveSetup()
        self.calibration.tee = Double(ClubBag.TeeSetup.trail.height(self.reference.club)) / 1000
        self.preview = nil
        self.findBall()
        self.format = nil
        self.movement = false
        self.manualHeight = SideLensHeight.load(.trail).map { Double($0.centimeters) / 100 }
        #if !targetEnvironment(simulator) && !targetEnvironment(macCatalyst)
          self.beginTrailSetup()
        #endif
        if self.trailCheck?.waitForRelease({ [weak self] in
          self?.startTrailPreview(current)
        }) != true { self.startTrailPreview(current) }
      }
    }
  }

  @MainActor private func openTrailCamera(_ current: Int, probing: Bool) {
    guard request == current, !demo else { return }
    camera.start(
      exposureLimit: exposureLimit, stereoCheck: probing,
      preview: { [weak self] frame, up, f, marks, samples, info in
        guard let self, self.request == current, !self.demo else { return }
        // A move invalidates the scan even if the phone is tilted back later.
        if let scan = self.trailScan, up != .zero, scan.features(up: up) == nil {
          self.trailScan = nil
        }
        if self.format?.timingKey != info.timingKey && self.phase == .setup {
          self.calibration.readout = info.savedReadout()
        }
        let show = self.phase == .setup || self.showDetection
        // Shot Lab keeps the viewfinder live while the ball is locked and during analysis.
        if show || self.automaticResult == nil || self.round?.mode == .shotLab {
          self.receivePreview(frame, at: marks.began)
          self.format = info
        }
        self.nominalFocal = f
        self.observeTrailStereo(up: up, info: info)
        if self.phase == .setup {
          self.updateTrailPose(up)
          self.calibration.focal = self.trailStereo?.focalPixels.map { $0 / 2 } ?? f
          self.checkTrailPose(up, at: marks.began)
        } else if let locked = self.lockUp,
          simd_distance(up, locked) > 0.016 && self.phase != .processing
        {
          self.trailScan = nil
          self.movement = true
          if self.phase == .ready {
            self.disarm("alignment changed")
            self.alignmentLost = true
            self.phase = .setup
            self.findBall()
            self.notice = "Phone tilt changed. Check both markers and lock alignment again."
          }
        }
        if show, let points = marks.points {
          self.updateBall(points, age: ProcessInfo.processInfo.systemUptime - marks.began)
          if self.ballSetupActive {
            if info.fps != 240 || info.width != 1920 || info.height != 1080 {
              self.ballSetupNote = "Ball height needs 1080p at 240 fps. Choose manual height."
            } else if !self.slowScan, self.trailMountIssue == nil,
              let point = points.min(by: { $0.distance(self.zone.center) < $1.distance(self.zone.center) }),
              point.distance(self.zone.center) <= 140,
              self.setupWindow.shouldProbe(point, current: self.ballSetupPoint) {
              self.probeSetupBall(point)
            }
          }
          if self.phase == .setup, info.width == 1920, info.height == 1080,
            self.ballConfirmed, self.calibration.foam == nil
          {
            self.restingViews.append((self.calibration.ball, frame))
            if self.restingViews.count > 3 { self.restingViews.removeFirst() }
          } else {
            self.restingViews.removeAll()
          }
          if let samples {
            self.surface = SurfaceMap(samples, zone: self.zone, calibration: self.calibration)
          }
        }
      },
      failed: { [weak self] message in
        guard let self, self.request == current else { return }
        self.disarm("camera interrupted")
        self.alignmentLost = true
        self.loadReplay()
        self.notice = message
      })
  }
  func lockForPlay() {
    do {
      if !demo {
        try CaptureReadiness.live()
        guard !trailStereoBlocking else { throw Issue("Check camera height before starting.") }
        if let issue = trailMountIssue { throw Issue(issue) }
        if let issue = trailScoringIssue { throw Issue(issue) }
      }
      if let correction = trailZoneCorrection { throw Issue(correction.message) }
      if !demo, let trailMarkIssue { throw Issue(trailMarkIssue) }
      guard let setup = gameSetup, format != nil, demo || setup.matStart != nil else {
        throw Issue("Check the ball zone and mark both aim points.")
      }
      guard try setup.solve().sensitivity <= 2 else {
        throw Issue("Spread the points farther apart for a more precise line.")
      }
      if !demo { clearDetection() }
      calibration = setup
      lockCamera()
    } catch { notice = error.localizedDescription }
  }

  private func lockCamera() {
    movement = false
    alignmentLost = false
    lockUp = calibration.up
    phase = .ready
  }

  func lock() {
    do {
      guard demo || !trailStereoBlocking else { throw Issue("Check camera height before starting.") }
      guard hasBall, format != nil else {
        throw Issue("Place the box over the resting ball.")
      }
      _ = try calibration.solve()
      lockCamera()
    } catch { notice = error.localizedDescription }
  }

  func capture() {
    guard phase == .ready, let info = format else { return }
    var shot = Shot(calibration: calibration,
      capture: trailCaptureInfo(info, up: calibration.up,
        placement: ballConfirmed ? calibration : nil), reference: reference)
    do {
      if !demo { try CaptureReadiness.live() }
      try link(&shot)
      if demo {
        shot.reference = Reference()
        shot.reference.environment = example == .iron || example == .halfIron ? "Outdoor" : "Indoor"
        switch example {
        case .halfIron: shot.reference.club = "6 iron"
        case .chip: shot.reference.club = "PW"
        default: shot.reference.club = example == .iron || example.isFoam ? "Iron" : "Driver"
        }
        shot.reference.ballType = calibration.ballName
        shot.reference.outcome = example == .practice ? "Practice" : "Strike"
      }
      shot.error = "Recording incomplete"
      try shot.save()
      shot.error = nil
      if demo {
        try FileManager.default.copyItem(
          at: Assets.file(example.prefix + "Replay.mov"), to: shot.movie)
        finish(shot, error: nil)
      } else {
        phase = .recording
        seconds = 0
        let current = shot
        camera.record(to: shot.movie) { [weak self] error in self?.finish(current, error: error) }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
          guard let self else { return }
          self.seconds += 1
          if self.seconds >= 8 { self.stop() }
        }
      }
    } catch {
      notice = error.localizedDescription
      saved = Store.list(for: golferID)
      if automatic {
        disarm("recording failed")
        alignmentLost = true
      }
      phase = .setup
    }
  }
  func stop() {
    guard phase == .recording else { return }
    timer?.invalidate()
    phase = .processing
    camera.end()
  }
  private func finish(_ item: Shot, error: String?, writer: Task<Void, Error>? = nil,
    impactOffset: Double? = nil) {
    let manualHeight = trailStereoState == .manual
    timer?.invalidate()
    phase = .processing
    let moved = movement
    let token = watchID
    let auto = automatic
    let log = captureLog
    let prior = analysisTail
    analysisTail = Task { @MainActor in
      // Serial analysis bounds inference load. The capture queue continues independently.
      await prior?.value
      defer {
        self.reservations[item.id] = nil
        if self.pendingImpacts == 0 { self.analysisTail = nil }
      }
      var shot = item
      if moved {
        shot.capture.groundScan = nil
        shot.capture.stereo?.invalidate("Phone moved during capture.")
      }
      do {
        if let error { throw Issue(error) }
        try await writer?.value
        log?.record("analysis started", shot: item.id)
        if !item.capture.demo, item.calibration.foam == nil, writer != nil {
          guard let impactOffset else { throw Issue("Missing the 3D impact marker. Video saved.") }
          let reading = try await LiveBall3D.trail(item, offset: impactOffset,
            manual: manualHeight, moved: moved)
          shot.analysis = reading
          if let native = reading.live3D, let spin = reading.spin {
            shot.rangeFlight = native.projection(spin: spin)
          }
        } else {
          // Legacy study, demo, foam and manual videos have different clocks
          // or ball physics. None can replace a failed live regulation fit.
          let impactWindow = writer != nil
          let study = StudyPipeline.options(
            item.calibration, fps: item.capture.fps, automatic: impactWindow)
          let useRTX = !item.capture.demo && item.capture.width == 1920
            && item.capture.height == 1080 && !study.enabled && RTXPack.directory != nil
            && StudyPipeline.supportsRTX(item.calibration, fps: item.capture.fps)
          var analysis = try await StudyPipeline.detect(
            item.movie, setup: item.calibration, fps: item.capture.fps, automatic: impactWindow,
            driver: item.reference.club == "Driver", rtx: useRTX)
          // Backup windows can include another motion. Only play a fit at the
          // proposed event, never a stray trajectory from the surrounding history.
          if item.sourceSignal == .motion || item.sourceSignal == .assisted,
            let launch = analysis.launch, let end = analysis.times.last,
            abs(end - launch.impactSeconds - 0.23) > 0.055
          {
            analysis.launch = nil
            analysis.contrastCheck = nil
            analysis.spin = .none("Impact timing uncertain.")
            analysis.status = "Uncertain impact · review only"
          }
          if moved {
            analysis.launch = nil
            analysis.contrastCheck = nil
            analysis.regulationProjection = nil
            analysis.spin = .none("Camera moved during the shot.")
            analysis.status = "Phone moved · capture only"
          } else if item.calibration.foam != nil {
            analysis = await ClubLab.projectFoam(
              analysis, url: item.movie, setup: item.calibration, club: item.reference.club,
              fps: item.capture.fps)
          } else if analysis.launch != nil {
            // Use the selection frozen with this recording, even if the player
            // has changed clubs while a previous shot is in the analysis queue.
            if !item.capture.demo && !study.enabled {
              if analysis.spin?.source != .unavailable {
                analysis.status = "Launch from video"
              } else if item.calibration.opticalOnly != true {
                analysis.status = "Launch saved without spin · unscored"
              }
            }
            do {
              analysis = try await StudyPipeline.refine(
                analysis, url: item.movie, setup: item.calibration, club: item.reference.club,
                fps: item.capture.fps, automatic: impactWindow, demo: item.capture.demo,
                slowShutter: item.capture.slowShutter,
                includeDelivery: item.mapID == GameMap.shotLab.id)
              if item.reference.club == "Driver", let delivery = analysis.clubDelivery {
                log?.record("driver club speed", value: delivery.speed, shot: item.id)
              }
            } catch {
              // Losing the club never invalidates a measured ball launch.
              log?.record(item.reference.club == "Driver" ? "driver club unavailable" : "club unavailable",
                shot: item.id, reason: error.localizedDescription)
            }
          }
          if analysis.driverRecovery == true, let launch = analysis.launch {
            log?.record("driver launch recovered", value: launch.mph, shot: item.id,
              reason: analysis.spin?.reason)
          }
          shot.analysis = analysis
          shot.freezeTrailImpact(study: study)
          if useRTX, !moved, let launch = analysis.launch, shot.launchForPlay?.valid == true {
            let evidence = await RTXInference.shared.movie(item.movie, view: "trail",
              anchor: item.calibration.ball, impact: launch.impactSeconds,
              club: item.reference.club, teeMM: item.calibration.tee * 1000)
            shot.applyRTX(evidence)
          }
        }
      } catch { shot.error = error.localizedDescription }
      do {
        try shot.save()
        replace(shot)
        let archived = shot
        Task { @MainActor in SwingArchive.shared.enqueue(.trail(archived)) }
        let outcome: String
        if shot.error != nil { outcome = "analysis error" }
        else if shot.launchForPlay?.valid == true { outcome = "playable" }
        else if shot.analysis?.launch != nil { outcome = "launch unscored" }
        else { outcome = "no read" }
        log?.record(outcome, shot: shot.id, reason: shot.error ?? shot.analysis?.status)
        if auto {
          // A late clip stays in history but cannot advance a second lie or a new round.
          guard token == watchID, item.roundID == round?.id else { return }
          let reply = automaticResult
          // Lab shots have no turn or flight to wait for. Keep the same tracker
          // and rolling video buffer running. Examples still advance one at a time.
          if writer == nil || (round?.mode != .shotLab && shot.launchForPlay?.valid == true) {
            disarm("turn completed")
            phase = .ready
          } else if pendingImpacts == 1 {
            phase = .ready
          }
          reply?(shot)
          return
        }
        selected = shot
        newRecordingID = shot.id
      } catch {
        log?.record("metadata write failed", shot: item.id)
        notice = error.localizedDescription
        if auto {
          guard token == watchID else { return }
          disarm("metadata write failed")
          alignmentLost = true
        }
      }
      phase = .setup
      if !demo { findBall() }
    }
  }
  func replace(_ shot: Shot) {
    guard shot.golferID == golferID else { return }
    if let index = saved.firstIndex(where: { $0.id == shot.id }) {
      saved[index] = shot
    } else {
      saved.insert(shot, at: 0)
    }
  }
  func update(_ shot: Shot) throws {
    guard shot.golferID == golferID else { throw Issue("This shot belongs to another golfer.") }
    try shot.save()
    replace(shot)
    if !shot.capture.demo {
      reference = Reference(club: reference.club)
      reference.player = shot.reference.player
      reference.environment = shot.reference.environment
      reference.ballType = shot.reference.ballType
    }
  }
}
