import SwiftUI

/// Both close mounts use the same unrotated sensor and impact recorder.
enum ImpactPilot: String, Identifiable {
  case strike, closeDriver, closeIron
  var id: String { rawValue }
}

/// Setup and Shot Lab rotate within the portrait cover. Only Unity gameplay
/// requests landscape from UIKit, so the game and touch targets stay aligned.
struct StrikeView: View {
  @ObservedObject private var state: Session
  let map: GameMap
  let options: GameOptions?
  let resume: RoundRecord?
  let back: () -> Void
  let done: () -> Void
  @StateObject private var monitor: StrikeMonitor
  @StateObject private var assist = HandsFree()
  @Environment(\.scenePhase) private var scene
  @State private var equipment = false
  @State private var cameraOptions = false
  @State private var autoStart = true
  @State private var enteringHeight = false
  @State private var awaitingScan = false
  @State private var scanVisible = false
  @State private var scanResult: MatScanSnapshot?
  @State private var lensFeet = ""
  @State private var leaving = false
  @State private var exiting = false
  @State private var returningToSetup = false
  @State private var playing = false
  @State private var paused = false
  @State private var labMenu = false
  @State private var failure: String?
  @State private var latest: Shot?

  init(
    pilot: ImpactPilot, state: Session, map: GameMap, options: GameOptions? = nil,
    resume: RoundRecord? = nil, scan: MatScanSnapshot? = nil,
    back: @escaping () -> Void, done: @escaping () -> Void
  ) {
    self.state = state
    self.map = map
    self.options = options
    self.resume = resume
    self.back = back
    self.done = done
    _monitor = StateObject(wrappedValue: StrikeMonitor(
      close: pilot != .strike, closeDriver: pilot == .closeDriver, regulation: resume != nil,
      leadClub: Self.restoredLeadClub(resume, in: state), golferID: state.golferID,
      scan: resume == nil ? scan : nil, boxSetup: pilot == .strike && !PlayCamera.legacyFixture))
  }

  private static func restoredLeadClub(_ round: RoundRecord?, in state: Session) -> String? {
    guard let round, round.camera == .lead else { return nil }
    let last = state.shots(in: round.id).first
    // The verified club label in Review is editable, even after a game is scored.
    return [last?.impactClub, last?.game?.club, round.impactClub]
      .compactMap { $0 }.first(where: ClubBag.valid)
  }

  private var cameraActive: Bool {
    scene == .active && !awaitingScan && !paused && !labMenu && !leaving && !exiting && !monitor.reviewing
  }
  private var busy: Bool { monitor.captureLocked || monitor.keeping }
  private var linked: Bool { state.round != nil || resume != nil }
  private var inLab: Bool {
    map.mode == .shotLab && state.round != nil && Self.showsLabDashboard(
      watching: monitor.watching, paused: paused, menu: labMenu, reviewing: monitor.reviewing)
  }

  static func showsLabDashboard(watching: Bool, paused: Bool, menu: Bool, reviewing: Bool) -> Bool {
    // Keep pause controls reachable while the live camera is stopped.
    !reviewing && (watching || paused || menu)
  }

  private var title: String {
    switch map.mode {
    case .range: "Range"
    case .shotLab: "Shot Lab"
    case .course: "Course"
    case .closest: "Closest to the Pin"
    }
  }

  // Shot Lab still supports frame review and partial launch data without
  // a spin export. Don't open a new game with no possible scoring path.
  private var missingSpinModel: Bool {
    guard !monitor.useFoam else { return false }
    if monitor.close { return TrailFit.current == nil }
    return !monitor.opticalEnabled && SpinModels.current == nil
  }

  private var missingMainDetector: Bool {
    #if targetEnvironment(simulator)
      if CommandLine.arguments.contains("-testImpactSetup") { return false }
    #endif
    return !monitor.close && !monitor.useFoam && (FlightDetector.installed == nil || !LeadPlayTracker.ready)
  }

  static func scoringIssue(missingSpinModel: Bool, shotLab: Bool, close: Bool,
    missingMainDetector: Bool = false) -> String? {
    guard !shotLab else { return nil }
    if !close && missingMainDetector { return "Main ball detector missing. Use Shot Lab to record." }
    guard missingSpinModel else { return nil }
    return close ? "Close Trail calibration missing. Use Shot Lab."
      : "Spin model missing. Choose Shot Lab\nor use Asymmetric dots with a marked ball."
  }

  private var scoringIssue: String? {
    Self.scoringIssue(missingSpinModel: missingSpinModel, shotLab: map.mode == .shotLab,
      close: monitor.close, missingMainDetector: missingMainDetector)
  }

  private var startIssue: String? {
    if let issue = monitor.setupIssue { return issue }
    if busy { return "Wait for the current capture to finish." }
    if monitor.unsaved { return "Save the previous burst before starting." }
    return scoringIssue
  }

  private var startTitle: String {
    if monitor.useFoam { return "Start foam review" }
    if linked { return "Resume " + title }
    switch map.mode {
    case .course: return "Start round"
    case .closest: return "Start challenge"
    default: return "Start " + title
    }
  }

  var body: some View {
    Group {
      if playing {
        StrikeGame(state: state, monitor: monitor, assist: assist) {
          DimpleOrientation.apply(nil)
          playing = false
        } done: {
          DimpleOrientation.apply(nil)
          done()
        }
      } else {
        camera
      }
    }
    .background(backdrop).foregroundStyle(linen).tint(accent)
    .onDisappear {
      // The gameplay surface owns capture while presenting game sheets.
      guard !playing else { return }
      UIApplication.shared.isIdleTimerDisabled = false
      monitor.stop()
    }
  }

  private var camera: some View {
    GeometryReader { geometry in
      Group {
        if inLab {
          lab.accessibilityHidden(labMenu).overlay {
            if labMenu {
              LandscapePause(title: "Shot Lab", presented: $labMenu) {
                Button("Camera setup", systemImage: "slider.horizontal.3") {
                  labMenu = false
                  if monitor.pauseForInspection() { paused = false }
                }.disabled(monitor.saveFailed)
                Button("Save & exit") { labMenu = false; leave(returning: false) }
                Button("Finish session") { labMenu = false; leave(returning: false, finish: true) }
                  .disabled(monitor.saveFailed)
              }
            }
          }
        } else {
          capture(width: geometry.size.height)
        }
      }
      .padding(12).frame(width: geometry.size.height, height: geometry.size.width)
      .handsFree(assist, active: cameraActive && failure == nil && monitor.status == nil,
        canSelect: monitor.canSelectClub, club: monitor.club, ready: monitor.ready) { name in
          monitor.selectClub(name)
        }
      .rotationEffect(.degrees(90))
      .position(x: geometry.size.width / 2, y: geometry.size.height / 2)
    }
    .sideHeightEntry(.lead, presented: $enteringHeight, input: $lensFeet) {
      monitor.setLensHeight($0)
    }
    .fullScreenCover(isPresented: $scanVisible, onDismiss: {
      // Wait until AR releases the lens before starting the 240 fps check.
      if let scanResult { monitor.acceptMatScan(scanResult) }
      scanResult = nil
      awaitingScan = false
    }) {
      MatScanView(position: monitor.close ? .trail : .lead, closeTrail: monitor.close, onFinish: {
        scanResult = $0
        scanVisible = false
      }, onSkip: { scanVisible = false })
    }
    .alert("Session unavailable", isPresented: Binding(
      get: { failure != nil }, set: { if !$0 { failure = nil } })
    ) {
      Button("OK") {}
    } message: { Text(failure ?? "") }
    .confirmationDialog("Leave without saving the last burst?", isPresented: $leaving,
      titleVisibility: .visible) {
        Button("Save burst") { monitor.save() }
        Button("Discard and leave", role: .destructive) { exitCamera() }
        Button("Cancel", role: .cancel) {}
      }
    .onChange(of: cameraActive, initial: true) { _, active in
      guard !awaitingScan else { return }
      if active { monitor.start() } else { monitor.stop() }
    }
    .onChange(of: canOpenFromBox, initial: true) { _, locked in
      // A deliberate return to Camera setup or a failed save must stay on screen.
      guard locked, canOpenFromBox else { return }
      autoStart = false
      start()
    }
    .onChange(of: cameraActive && monitor.status == nil, initial: true) { _, active in
      UIApplication.shared.isIdleTimerDisabled = active
    }
    .onChange(of: latest?.id) { _, id in
      // A restored result may be displayed, but only announce a newly saved capture.
      guard let id, let latest, id == monitor.attempt?.burst.id, inLab,
        scene == .active, !paused, !leaving, monitor.status == nil else { return }
      if let round = state.round, SessionSummary.standalone(latest, in: round) {
        assist.shot(latest)
      } else if latest.labReading(in: state.round) != nil {
        assist.launchOnly(id, latest.analysis?.launch)
      } else {
        assist.noRead(id)
      }
    }
  }

  private var canOpenFromBox: Bool {
    autoStart && cameraActive && !playing && !cameraOptions && failure == nil
      && monitor.boxCanStart && startIssue == nil
  }

  @ViewBuilder private func capture(width: CGFloat) -> some View {
    if monitor.showingBox && !monitor.watching && !monitor.unsaved && !monitor.saveFailed {
      StrikePreview(monitor: monitor).overlay {
        VStack {
          HStack {
            Button { leave(returning: true) } label: {
              Label(title, systemImage: "chevron.left")
                .padding(.horizontal, 16).frame(minHeight: 44).background(.black.opacity(0.62), in: Capsule())
            }
            .accessibilityIdentifier("returnToSwing")
            Spacer()
            Button { cameraOptions = true } label: {
              Image(systemName: "gearshape").font(.title3)
                .frame(width: 46, height: 46).background(.black.opacity(0.62), in: Circle())
            }
            .accessibilityLabel("Camera options").accessibilityIdentifier("impactHeightOptions")
          }
          .font(.subheadline.bold()).buttonStyle(.plain).disabled(busy)
          Spacer()
          if monitor.status != nil {
            Text(monitor.boxPrompt).multilineTextAlignment(.center).accessibilityIdentifier("strikeGuidance")
            Button("Retry camera") { monitor.start() }.buttonStyle(GoButton()).frame(maxWidth: 250)
          } else if monitor.boxCanStart && !autoStart && startIssue == nil {
            Button(startTitle, action: start).buttonStyle(GoButton()).frame(maxWidth: 250)
              .accessibilityIdentifier("startImpact")
          } else {
            Text(monitor.boxCanStart ? (startIssue ?? monitor.boxPrompt) : monitor.boxPrompt)
              .font(.headline).multilineTextAlignment(.center)
              .padding(.horizontal, 20).padding(.vertical, 10)
              .background(.black.opacity(0.72), in: Capsule()).accessibilityIdentifier("strikeGuidance")
          }
        }
        .foregroundStyle(.white).padding(.horizontal, 12).padding(.vertical, 8)
      }
      .accessibilityHidden(cameraOptions)
      .overlay {
        if cameraOptions {
          LandscapePause(title: "Camera options", presented: $cameraOptions) {
            Button("Align target manually") {
              cameraOptions = false
              monitor.showDetailedSetup(align: true)
            }
            Button("Ball and club settings") {
              cameraOptions = false
              monitor.showDetailedSetup()
              equipment = true
            }
            Button(manualTitle) {
              cameraOptions = false
              monitor.showDetailedSetup()
              useManualHeight()
            }.disabled(monitor.rate == 0)
            Button("Use stereo") {
              cameraOptions = false
              monitor.showDetailedSetup()
              monitor.checkStereo()
            }.disabled(!monitor.canCheckStereo)
            Button("Scan mat with AR") {
              cameraOptions = false
              monitor.showDetailedSetup()
              scanMat()
            }.disabled(!monitor.canScanMat)
          }
        }
      }
    } else {
      detailedCapture(width: width)
    }
  }

  private func detailedCapture(width: CGFloat) -> some View {
    HStack(spacing: 14) {
      VStack(spacing: 8) {
        HStack {
          Button { leave(returning: true) } label: {
            Label(title, systemImage: "chevron.left").lineLimit(1).minimumScaleFactor(0.7)
          }.accessibilityIdentifier(monitor.close ? "returnToHorizontal" : "returnToSwing")
            .disabled(busy)
          Spacer()
          Text(monitor.watching ? (monitor.close ? "Trail impact" : "Lead side") : "Camera setup")
            .font(.headline).lineLimit(1).minimumScaleFactor(0.75)
          HandsFreeButton(assist: assist)
          Spacer()
          Button("Done") { leave(returning: false) }.disabled(busy)
        }.font(.subheadline.bold()).buttonStyle(.plain)
        StrikePreview(monitor: monitor)
        if monitor.reviewing, let burst = monitor.attempt?.burst {
          scrubber(burst)
        } else if monitor.showMountGuide, !monitor.checkingStereo, let level = monitor.mountLevel,
          level.correction != .rotate, level.correction != .steady
        {
          Text("Match the orange bar to the dashed line.")
            .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75)
            .accessibilityIdentifier("strikeGuidance")
        } else if monitor.ballSetupActive {
          Text(monitor.ballSetupNote)
            .font(.subheadline.bold()).multilineTextAlignment(.center)
            .foregroundStyle(monitor.ballSetupIssue == nil ? linen : caution)
            .lineLimit(2).minimumScaleFactor(0.8).accessibilityIdentifier("strikeGuidance")
        } else {
          Text(monitor.watching ? monitor.guidance : (startIssue ?? monitor.guidance))
            .font(.subheadline.bold()).monospacedDigit()
            .foregroundStyle(monitor.markError != nil ? caution : (monitor.ready ? accent : linen))
            .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.8)
            .accessibilityIdentifier("strikeGuidance")
        }
      }.frame(maxWidth: .infinity)
      VStack(spacing: 8) {
        ScrollView {
          VStack(alignment: .leading, spacing: 8) {
            if !monitor.reviewing {
              if monitor.watching { liveTools } else { setup }
            }
            if monitor.reviewing || monitor.watching, let attempt = monitor.attempt {
              result(attempt)
            }
          }.frame(maxWidth: .infinity, alignment: .leading)
            .font(.footnote).foregroundStyle(quiet)
        }.scrollBounceBehavior(.basedOnSize)
        if monitor.reviewing {
          Button("Back to live") { if scene == .active { monitor.resume() } }
            .buttonStyle(GoButton()).disabled(monitor.processing)
        } else {
          if missingMainDetector, map.mode == .shotLab {
            Text("Main ball detector missing. Recording and review only.").font(.caption).foregroundStyle(caution)
          } else if missingSpinModel, map.mode == .shotLab {
            Text("Spin model missing. Launch and replay only.").font(.caption).foregroundStyle(caution)
          } else if let scoringIssue, monitor.setupIssue != nil {
            Text(scoringIssue).font(.caption).foregroundStyle(caution)
          }
          if monitor.status != nil {
            Button("Retry camera") { monitor.start() }.buttonStyle(GoButton())
          } else if monitor.saveFailed {
            Button("Retry save") { monitor.save() }.buttonStyle(GoButton())
          } else if monitor.unsaved && !monitor.watching {
            Button("Save burst") { monitor.save() }.buttonStyle(GoButton())
          } else if monitor.watching {
            Button("Camera setup") { _ = monitor.pauseForInspection() }
              .frame(minHeight: 44).disabled(busy || monitor.unsaved)
          } else {
            setupAction
          }
        }
      }.padding(14).frame(width: min(278, width * 0.37)).surface()
    }
  }

  private func editHeight() {
    lensFeet = monitor.lensHeight?.display ?? ""
    enteringHeight = true
  }

  private var manualTitle: String {
    if monitor.close { return "Use fixed 3.94 ft" }
    if let height = monitor.lensHeight { return "Use manual height (\(height.display) ft)" }
    return "Enter height manually"
  }

  private func useManualHeight() {
    guard !monitor.checkingStereo else { return }
    monitor.useManualHeight()
    if !monitor.hasHeight { editHeight() }
  }

  private func scanMat() {
    guard cameraActive else { return }
    awaitingScan = monitor.releaseForMatScan { scanVisible = true }
  }

  private var lensDisplay: String {
    if let mount = monitor.stereo, let meters = mount.heightMeters {
      return mount.trial.sourceName + String(format: " %.2f ft", meters / PortraitLensHeight.metersPerFoot)
    }
    return "Lens \(monitor.lensHeight?.display ?? "3.94") ft"
  }

  @ViewBuilder private var setupAction: some View {
    if monitor.needsStereo {
      if monitor.checkingStereo {
        HStack {
          ProgressView()
          Text(monitor.checkingAR ? "Checking AR scan…" : "Measuring stereo…")
        }.font(.subheadline.bold()).frame(minHeight: 44)
          .accessibilityIdentifier("impactStereoProgress")
      } else if monitor.mountIssue != nil {
        VStack(spacing: 4) {
          Label("Align camera", systemImage: "level").font(.subheadline.bold())
          Text(monitor.close ? "52° down · ±1.5° roll" : monitor.leadMountGuide).font(.caption)
        }
        .foregroundStyle(caution).frame(minHeight: 44)
        .accessibilityElement(children: .combine).accessibilityIdentifier("impactSetupIssue")
      } else if monitor.ballSetupActive {
        Label(monitor.ballSetupIssue != nil ? "Adjust setup" :
          (monitor.ballSetupPoint == nil ? "Finding the ball" : "Checking ball height"),
          systemImage: monitor.ballSetupIssue != nil ? "exclamationmark.circle" : "scope")
          .font(.headline).foregroundStyle(monitor.ballSetupIssue == nil ? accent : caution)
          .frame(minHeight: 44)
          .accessibilityIdentifier("impactBallWaiting")
      } else if monitor.stereo?.trial.isBall == true {
        Button("Recheck ball", action: monitor.checkBallSetup)
          .buttonStyle(GoButton()).disabled(!monitor.canScanMat)
          .accessibilityIdentifier("impactBallSetup")
      } else if monitor.stereo != nil {
        Button("Retry stereo") { monitor.checkStereo() }
          .buttonStyle(GoButton()).disabled(!monitor.canCheckStereo)
          .accessibilityIdentifier("impactStereo")
      } else {
        Label("Hold still for stereo", systemImage: "camera.metering.center.weighted")
          .font(.subheadline.bold()).frame(minHeight: 44)
          .accessibilityIdentifier("impactStereoWaiting")
      }
    } else if !monitor.hasHeight {
      Button("Enter camera height", action: editHeight)
        .buttonStyle(GoButton()).accessibilityIdentifier("impactLensHeight")
    } else if let issue = monitor.mountIssue, !monitor.marking {
      if monitor.close {
        Button("Check setup") { failure = issue }
          .buttonStyle(GoButton()).accessibilityIdentifier("impactSetupIssue")
      } else {
        VStack(spacing: 4) {
          Label("Adjust camera", systemImage: "level").font(.subheadline.bold())
          Text(monitor.leadMountGuide).font(.caption)
        }
        .foregroundStyle(caution).frame(minHeight: 44)
        .accessibilityElement(children: .combine).accessibilityIdentifier("impactSetupIssue")
      }
    } else if monitor.stripPreview != nil {
      Button("Use mat edges", action: monitor.useStrip)
        .buttonStyle(GoButton()).accessibilityIdentifier("impactUseStrip")
    } else if monitor.marking || (!monitor.close && monitor.target == nil) {
      Button(monitor.marking ? "Cancel alignment" : "Align target") { monitor.toggleAim() }
        .buttonStyle(GoButton()).accessibilityIdentifier("strikeAim")
    } else if let issue = startIssue, monitor.close {
      Button("Check setup") { failure = issue }
        .buttonStyle(GoButton()).accessibilityIdentifier("impactSetupIssue")
    } else {
      Button(startTitle, action: start).buttonStyle(GoButton()).disabled(startIssue != nil)
        .accessibilityIdentifier("startImpact")
    }
  }

  private func start() {
    guard cameraActive, startIssue == nil else { return }
    do { try CaptureReadiness.live() }
    catch { failure = error.localizedDescription; return }
    equipment = false
    if monitor.useFoam {
      // Foam never creates a scorecard or changes a regulation session.
      guard !linked else { return }
      monitor.setWatching(true)
      return
    }
    let pilot: ImpactPilot = monitor.close ? (monitor.club == "Driver" ? .closeDriver : .closeIron) : .strike
    do {
      let round = try state.startImpact(pilot, map: map, options: options, resume: state.round ?? resume)
      monitor.setSessionID(round.id)
      if map.mode == .shotLab {
        latest = state.currentShots.first
        let result = $latest
        monitor.onSavedImpact = { [weak state] attempt in
          guard let state else { throw Issue("Reopen the session to save this impact.") }
          result.wrappedValue = try state.saveImpact(attempt, in: round)
        }
        monitor.setWatching(true)
      } else {
        DimpleOrientation.apply(.horizontal)
        playing = true
      }
    } catch {
      failure = error.localizedDescription
    }
  }

  private func leave(returning: Bool, finish: Bool = false) {
    guard !busy, !exiting else { return }
    returningToSetup = returning
    if monitor.unsaved {
      // Preserve the current live or frame-review surface if the user cancels.
      guard monitor.suspendForConfirmation() else { return }
      leaving = true
    } else {
      guard !monitor.watching || monitor.pauseForInspection() else { return }
      exitCamera(finish: finish)
    }
  }

  private func exitCamera(finish: Bool = false) {
    do {
      if state.round != nil { try state.exitImpact(finish: finish) }
      exiting = true
      monitor.onSavedImpact = nil
      monitor.stop()
      if returningToSetup { back() } else { done() }
    } catch {
      failure = error.localizedDescription
    }
  }

  /// Present launch-only reads, too. The shared dashboard leaves unsupported
  /// values blank and draws the same delivery diagram as the saved shot.
  private var lab: some View {
    VStack(spacing: 4) {
      labHeader
      let current = monitor.processing || monitor.saveFailed ? nil : latest
      let result = current?.labReading(in: state.round)
      LabDashboard(shot: result, noRead: result == nil ? current?.status : nil) {
        if paused {
          Label("Capture paused", systemImage: "pause.circle").font(.headline).foregroundStyle(quiet)
        } else {
          StrikePreview(monitor: monitor)
        }
      }
      HStack {
        if monitor.saveFailed {
          Text(monitor.saveStatus).foregroundStyle(caution)
        } else if let error = monitor.historyError {
          Text(error).foregroundStyle(caution)
        } else if !monitor.historyStatus.isEmpty {
          Text(monitor.historyStatus)
        } else {
          Text(monitor.saveStatus).foregroundStyle(quiet)
        }
        Spacer()
        cameraReadout
      }.font(.caption).lineLimit(1).minimumScaleFactor(0.75)
    }
  }

  private var labHeader: some View {
    HStack(spacing: 8) {
      Button {
        guard paused || monitor.suspendForConfirmation() else { return }
        labMenu = true
      } label: {
        Image(systemName: "ellipsis").frame(width: 44, height: 44)
      }.disabled(busy).accessibilityLabel("Session menu").accessibilityIdentifier("roundMenu")
      Text("Shot Lab").font(.headline)
      Text(paused ? "Paused" : monitor.guidance)
        .foregroundStyle(monitor.ready ? accent : quiet)
        .frame(maxWidth: .infinity, alignment: .leading)
        .lineLimit(2).minimumScaleFactor(0.75)
        .accessibilityIdentifier("strikeGuidance")
      if monitor.status != nil {
        Button("Retry camera") { monitor.start() }
      } else if monitor.saveFailed {
        Button("Retry save") { monitor.save() }
      } else {
        HandsFreeButton(assist: assist)
        StrikeClubPicker(monitor: monitor).disabled(paused)
        Button { monitor.keepHistory() } label: {
          Image(systemName: "gobackward").frame(width: 44, height: 44)
        }.disabled(busy || paused || monitor.historyError != nil)
          .accessibilityLabel("Keep last six seconds").accessibilityIdentifier("impactKeepRecent")
        Button {
          guard !busy, paused || monitor.suspendForConfirmation() else { return }
          paused.toggle()
        } label: {
          Image(systemName: paused ? "play.fill" : "pause.fill").frame(width: 44, height: 44)
        }.disabled(busy).accessibilityLabel(paused ? "Resume capture" : "Pause capture")
          .accessibilityIdentifier("pauseLab")
      }
      if monitor.attempt != nil {
        Button { monitor.review() } label: {
          Image(systemName: "play.circle").font(.title2).frame(width: 44, height: 44)
        }.disabled(busy || paused).accessibilityLabel("Review frames").accessibilityIdentifier("replayLast")
      }
    }.font(.subheadline.bold()).buttonStyle(.plain)
  }

  private var setup: some View {
    VStack(alignment: .leading, spacing: 6) {
      if monitor.guidedLead {
        leadSteps
      } else if !monitor.close && !monitor.marking {
        Label("1× Main · 1080p · 240 fps", systemImage: "camera")
          .font(.caption.bold()).foregroundStyle(accent).accessibilityIdentifier("leadLens")
      }
      #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
        if monitor.ballSetupActive { stereoControls }
      #else
        if !monitor.marking { stereoControls }
      #endif
      if !monitor.drawingAim {
        SetupBallPicker(useFoam: $monitor.useFoam)
          .disabled(linked || monitor.checkingStereo).accessibilityIdentifier("strikeBall")
      }
      if !monitor.ballSetupActive { setupDetails }
    }
  }

  private var leadSteps: some View {
    HStack(spacing: 6) {
      Label("Ball", systemImage: monitor.ballCalibrated ? "checkmark.circle.fill" : "1.circle.fill")
        .foregroundStyle(monitor.ballCalibrated ? .mint : accent)
      Image(systemName: "chevron.right").font(.caption2)
      Label("Aim", systemImage: monitor.target == nil ? "2.circle.fill" : "checkmark.circle.fill")
        .foregroundStyle(monitor.target != nil ? .mint : (monitor.ballCalibrated ? accent : quiet))
      Image(systemName: "chevron.right").font(.caption2)
      Text("Start").foregroundStyle(startIssue == nil ? accent : quiet)
    }
    .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75)
    .accessibilityElement(children: .combine).accessibilityIdentifier("leadSetupProgress")
  }

  private var setupDetails: some View {
    VStack(alignment: .leading, spacing: 6) {
      if let strip = monitor.stripPreview {
        Text(String(format: "Mat edges point %.1f° %@ of your line.",
          abs(strip.center.degrees), strip.center.degrees >= 0 ? "right" : "left"))
          .font(.headline)
        Text("Check both yellow lines follow the long edges toward the target.")
        Button("Keep my marks", action: monitor.cancelStrip)
          .frame(minHeight: 44).accessibilityIdentifier("impactKeepMarks")
      } else if monitor.marking {
        if monitor.drawingAim {
          Label(lensDisplay, systemImage: "checkmark.circle.fill").foregroundStyle(.mint)
          Text("Aim along the mat")
            .font(.headline).foregroundStyle(linen).accessibilityIdentifier("leadAimInstruction")
          Text(monitor.firstMark == nil
            ? "Choose an edge parallel to your shot. Swipe toward the target, or tap both ends in order."
            : "Tap near the other end of the same edge, toward the target.")
            .fixedSize(horizontal: false, vertical: true)
        } else {
          Text(monitor.firstMark == nil
            ? "Choose a long, straight mat edge parallel to the shot."
            : "Follow the same edge all the way toward the target.")
        }
        if monitor.firstMark != nil {
          Button("Undo") { monitor.undoAim() }.frame(minHeight: 44)
        }
      } else {
        HStack {
          if monitor.close {
            StrikeClubPicker(monitor: monitor)
          } else if !monitor.needsStereo, !monitor.usesStereo, let height = monitor.lensHeight {
            Button(action: editHeight) {
              Label(height.display + " ft", systemImage: "ruler")
            }.frame(minHeight: 44).accessibilityIdentifier("impactLensHeight")
          }
          Spacer()
          if !monitor.needsStereo && (monitor.target != nil || monitor.close) && monitor.mountIssue == nil {
            Button(monitor.target == nil ? "Align target" : "Realign") {
              if monitor.target != nil { monitor.toggleAim() }
              monitor.toggleAim()
            }.frame(minHeight: 44).accessibilityIdentifier("strikeAim")
          }
        }.font(.subheadline.bold()).foregroundStyle(accent)
        if monitor.canCheckStrip {
          Button("Check mat edges", action: monitor.checkStrip)
            .frame(minHeight: 44).accessibilityIdentifier("impactCheckStrip")
        }
        if let note = monitor.stripNote { Text(note).font(.caption).foregroundStyle(quiet) }
        HStack {
          if !monitor.close { StrikeClubPicker(monitor: monitor) }
          Spacer()
          Button { equipment.toggle() } label: {
            Label("Setup", systemImage: "slider.horizontal.3")
          }.accessibilityLabel("Equipment and help").accessibilityIdentifier("impactEquipment")
        }.font(.subheadline.bold()).frame(minHeight: 36)
      }
      if equipment && !monitor.marking {
        if monitor.close {
          Text("Required mount · Lens 3.94 ft").foregroundStyle(linen)
        } else if !monitor.useFoam {
          if missingMainDetector {
            Text("Recording only · Detector unavailable").foregroundStyle(caution)
          } else if LeadPlayTracker.linked && monitor.direction == 1 {
            Label("1× native tracker · Field test", systemImage: "viewfinder")
              .font(.caption.bold()).foregroundStyle(accent)
          } else {
            Text("1× Main detector").font(.caption).foregroundStyle(quiet)
          }
        }
        Stepper("Tee \(monitor.teeMM) mm",
          value: Binding(get: { monitor.teeMM }, set: { _ = monitor.setTeeHeight($0) }),
          in: Calibration.teeRangeMM)
          .disabled(!monitor.canSelectClub)
          .accessibilityIdentifier("impactTeeHeight")
        Text("Enter the gap under the ball, or 0 mm on the mat.")
        if !monitor.close && !monitor.useFoam && !monitor.needsStereo && !monitor.usesStereo {
          Text(monitor.extendedLead
            ? "Measure straight up from the mat to the lens. Ball size must agree within 5%."
            : "A clear view of the resting ball can refine manual height for each shot.")
            .font(.caption).foregroundStyle(quiet)
        }
      }
      if !monitor.drawingAim { captureDetails }
    }
  }

  private var captureDetails: some View {
    VStack(alignment: .leading, spacing: 6) {
      cameraReadout
      Toggle("Save every burst", isOn: monitor.useFoam ? $monitor.autoSave : .constant(true))
        .disabled(!monitor.useFoam).font(.caption.bold())
        .foregroundStyle(linen).accessibilityIdentifier("impactAutosave")
      Text(!monitor.close && !monitor.useFoam ? "Includes no-reads and full-resolution impact frames. Allow extra space for Clips."
        : !monitor.useFoam || monitor.autoSave ? "Includes no-reads · Up to 27 MB each"
        : "Only the latest burst stays in memory. Save before the next swing.")
        .font(.caption2).foregroundStyle(!monitor.useFoam || monitor.autoSave ? quiet : caution)
      if monitor.useFoam {
        Text("Foam · Detection and replay only").foregroundStyle(accent).fontWeight(.semibold)
      }
      if equipment {
        Divider()
        Text("Place the box between the mat edges. Mark the ends of one long edge, starting at the end away from the target.")
        if monitor.close {
          Text("Target right. Lens 10 cm back, 75 cm right and 1.20 m high. Turn the top edge left.")
          Text("Aim 16 cm past the ball and 17 cm up. Set 19.12° forward from square and 52.38° down.")
        } else {
          Text("Mount across from the golfer, clear of the swing and shot. Turn the top edge left and tilt down about \(MainCameraOptics.leadTiltDegrees)° in bright light.")
          Text("Keep the long edge parallel to the target. Move back until the club approach and early ball flight fit in view.")
          if !monitor.useFoam {
            Toggle("Asymmetric dots", isOn: $monitor.opticalEnabled).font(.caption.bold())
            if monitor.opticalEnabled {
              Text("Use irregular dots only. Lines and repeating marks can give false spin.")
                .foregroundStyle(caution)
            }
          }
        }
      }
    }
  }

  private var stereoControls: some View {
    VStack(alignment: .leading, spacing: 4) {
      if monitor.checkingStereo {
        Text("Keep the stand still and the floor clear.")
      } else if monitor.ballSetupActive {
        Text("1× Main · 240 fps").font(.caption.bold()).foregroundStyle(quiet)
        Text("Automatic ball setup").font(.headline).foregroundStyle(linen)
        if monitor.ballSetupIssue == nil {
          Text("Keep the ball flat on the mat. Add a tee after setup.")
            .fixedSize(horizontal: false, vertical: true)
        } else {
          Text("Tap the center of a single ball to recheck.").foregroundStyle(caution)
            .fixedSize(horizontal: false, vertical: true)
        }
        Menu("Other ways to set height") {
          Button("Use stereo",
            action: monitor.checkStereo).disabled(!monitor.canCheckStereo)
          Button("Scan mat with AR",
            action: scanMat).disabled(!monitor.canScanMat)
          Button(manualTitle, action: useManualHeight).disabled(monitor.rate == 0)
        }.font(.subheadline.bold()).foregroundStyle(accent).frame(minHeight: 44)
          .accessibilityIdentifier("impactHeightOptions")
      } else if monitor.needsStereo {
        if !monitor.close && !monitor.useFoam && monitor.stereo?.trial.isBall != true {
          Button("Calibrate with ball", action: monitor.checkBallSetup).frame(minHeight: 44)
        }
        if let issue = monitor.stereoIssue {
          Text(issue).foregroundStyle(caution)
          Button(action: scanMat) {
            Label(monitor.stereo?.trial.isAR == true ? "Rescan mat with AR" : "Try AR mat scan",
              systemImage: "viewfinder")
          }.font(.subheadline.bold()).frame(minHeight: 44)
            .disabled(!monitor.canScanMat).accessibilityIdentifier("impactScanMat")
        } else {
          Text("Stereo starts automatically when aligned. Keep the floor clear.")
        }
        Button(manualTitle, action: useManualHeight)
          .font(.subheadline.bold()).frame(minHeight: 44)
          .accessibilityIdentifier("impactManualHeight")
      } else {
        if monitor.usesStereo {
          Label(lensDisplay, systemImage: "checkmark.circle").foregroundStyle(accent)
          if let k = monitor.stereo?.trial.ballSetup?.leadOptics {
            Text(k.focalSource == .frame ? "Lens data from frame" : "Lens estimated from camera format")
          }
          if monitor.close {
            Text("The impact model still requires the 3.94 ft mount.")
          }
        }
        HStack {
          if !monitor.close && !monitor.useFoam {
            Button(monitor.ballCalibrated ? "Recheck ball" : "Calibrate with ball",
              action: monitor.checkBallSetup).frame(minHeight: 44).disabled(!monitor.canScanMat)
              .accessibilityIdentifier("impactBallSetup")
          } else {
            Button(monitor.stereo == nil ? "Measure with stereo" : "Retry stereo") {
              monitor.checkStereo()
            }.frame(minHeight: 44).disabled(!monitor.canCheckStereo)
              .accessibilityIdentifier("impactStereo")
          }
          if monitor.usesStereo {
            Spacer()
            Button("Manual", action: useManualHeight).frame(minHeight: 44)
              .accessibilityLabel(manualTitle).accessibilityIdentifier("impactManualHeight")
          }
        }.font(.subheadline.bold())
      }
      if let warning = monitor.reportWarning { Text(warning).foregroundStyle(caution) }
    }.font(.caption)
  }

  @ViewBuilder private var cameraReadout: some View {
    if let state = monitor.update {
      if !equipment || monitor.watching {
        if monitor.hasHeight && !monitor.needsStereo {
          Text("\(lensDisplay) · Tee \(monitor.teeMM) mm").font(.caption)
        }
      }
      if monitor.hasHeight, !monitor.needsStereo, !monitor.extendedLead, let ball = state.detected,
        let estimate = monitor.ground?.lensEstimateCM(ball),
        abs(estimate - monitor.effectiveHeightCM) > monitor.effectiveHeightCM * 0.18 {
        Text("Ball size suggests a different height. Check the lens and tee.")
          .foregroundStyle(caution).font(.caption)
      }
      let angles = StrikeMonitor.angleReadout(tilt: state.tilt, roll: state.roll, ultraWide: monitor.ultraWide,
        flexibleLead: monitor.flexibleLead)
      Text("\(monitor.close ? "" : "1× · ")\(monitor.rate) fps · \(angles.tilt) down · \(angles.roll) roll")
        .font(.caption.monospacedDigit()).minimumScaleFactor(0.75).lineLimit(1)
      if state.exposure > 0 {
        Text(String(format: "Shutter 1/%.0f s", 1 / state.exposure))
          .font(.caption.monospacedDigit())
          .foregroundStyle(!monitor.useFoam && state.exposure > 0.00025
            && monitor.watching ? caution : quiet)
      }
      if !monitor.close && !monitor.useFoam && monitor.watching && (state.exposureOffset ?? 0) < -0.7 {
        Text("Add light around the ball and club.").font(.caption.bold()).foregroundStyle(caution)
      }
    }
  }

  @ViewBuilder private var liveTools: some View {
    HStack {
      StrikeClubPicker(monitor: monitor)
      Spacer()
      Text(monitor.useFoam ? "Foam" : "Regulation").font(.caption)
    }.font(.subheadline.bold()).foregroundStyle(linen)
    Button { monitor.keepHistory() } label: {
      Label("Keep last 6s", systemImage: "gobackward").frame(minHeight: 40)
    }.disabled(monitor.keeping || monitor.historyError != nil)
      .accessibilityIdentifier("impactKeepRecent")
    if let error = monitor.historyError {
      Text(error).foregroundStyle(caution)
    } else if !monitor.historyStatus.isEmpty {
      Text(monitor.historyStatus).foregroundStyle(linen)
    }
    if !monitor.saveStatus.isEmpty {
      Text(monitor.saveStatus).foregroundStyle(monitor.saveFailed ? caution : accent)
    } else if monitor.useFoam, !monitor.autoSave, monitor.attempt != nil {
      Button("Save burst before next swing") { monitor.save() }
        .disabled(monitor.processing).foregroundStyle(caution)
    } else {
      Text(!monitor.useFoam || monitor.autoSave ? "Saving every burst" : "Automatic saving off")
    }
    cameraReadout
  }

  private func scrubber(_ burst: StrikeCapture) -> some View {
    HStack {
      Button {
        monitor.index -= 1
      } label: {
        Image(systemName: "backward.frame.fill")
      }
      .disabled(monitor.index == 0).accessibilityLabel("Previous frame")
      Slider(
        value: Binding(get: { Double(monitor.index) }, set: { monitor.index = Int($0) }),
        in: 0...Double(max(1, burst.frames.count - 1)), step: 1
      ).disabled(burst.frames.count < 2).accessibilityLabel(monitor.close ? "Close frame" : "Strike frame")
      Button {
        monitor.index += 1
      } label: {
        Image(systemName: "forward.frame.fill")
      }
      .disabled(monitor.index >= burst.frames.count - 1).accessibilityLabel("Next frame")
      Text("\(monitor.index + 1) / \(burst.frames.count)").font(.caption.monospacedDigit())
    }.foregroundStyle(accent)
  }

  @ViewBuilder private func result(_ shot: StrikeAttempt) -> some View {
    Divider()
    Text(monitor.reviewing ? "Impact review" : "Attempt \(monitor.count)")
      .font(.headline).foregroundStyle(linen)
    if let club = shot.burst.club, !club.isEmpty, club != monitor.club {
      Text("Captured with \(club)")
    }
    if !monitor.reviewing { ImpactThumbnail(attempt: shot) }
    if monitor.reviewing, shot.burst.leadOptics?.isUltraWide == false, !shot.burst.close {
      LeadMeasurements(reading: LeadReadout(ImpactTrace(shot), index: monitor.index, summary: false))
    }
    let count = shot.burst.live3D?.observations.count ?? max(0, shot.burst.samples.count - 1)
    if let scale = shot.burst.live3D?.restScale, shot.burst.placement?.cameraRelative == true {
      Text(String(format: "Ball setup · %.2f ft", scale.manualMeters / PortraitLensHeight.metersPerFoot))
        .font(.caption).foregroundStyle(quiet)
    } else if let scale = shot.burst.live3D?.restScale {
      let verified = shot.burst.live3D?.extendedLead == true
      Text(String(format: verified ? "Entered height · %.2f ft (ball check %.2f ft)"
        : "Lens from resting ball · %.2f ft (entered %.2f ft)",
        (verified ? scale.manualMeters : scale.heightMeters) / PortraitLensHeight.metersPerFoot,
        (verified ? scale.heightMeters : scale.manualMeters) / PortraitLensHeight.metersPerFoot))
        .font(.caption).foregroundStyle(quiet)
    }
    if shot.burst.foam != nil {
      Text(count == 0 ? "Ball lost · No flight read" : "Foam · \(count) flight detections")
        .monospacedDigit()
      Text("Review only · No launch or carry estimate")
    } else {
      Text("\(count) airborne detections").monospacedDigit()
    }
    if !monitor.close && (shot.ballRefinements > 0 || (shot.club?.imageConfidence ?? 0) >= 0.85) {
      let ball = shot.ballRefinements > 0
      let head = (shot.club?.imageConfidence ?? 0) >= 0.85
      Text(ball && head ? "CNN · Ball and club" : (head ? "CNN · Club" : "CNN · Ball"))
        .font(.caption2.bold()).foregroundStyle(accent)
    }
    if let launch = shot.launch {
      Text(String(format: "%.1f mph", launch.mph)).font(.title.bold()).foregroundStyle(linen)
      Text(String(format: shot.burst.placement?.cameraRelative == true
        ? "%.1f° launch   %+.1f° from camera zero" : "%.1f° launch   %+.1f° direction",
        launch.elevation, launch.direction))
        .monospacedDigit()
      if let flight = shot.flight {
        Text(String(format: "%.0f yd estimated carry", flight.carryYards))
          .font(.subheadline.bold()).foregroundStyle(accent)
        TraceView(projection: flight, progress: 1, overhead: false, compact: true).frame(height: 58)
        Text(
          String(
            format: "%.0f yd %@", abs(flight.sideYards), flight.sideYards < 0 ? "left" : "right"))
      } else {
        Text(shot.spin.rpm == nil ? "Spin unavailable · No carry" : "Carry unavailable")
      }
      if let rpm = shot.spin.rpm, let axis = shot.spin.axisDegrees {
        Text(shot.spin.source == .optical ? "Optical spin" : "Estimated spin").font(.caption.bold())
        Text(String(format: "%.0f rpm   %+.1f° axis", rpm, axis)).monospacedDigit()
      }
      if shot.horizontalDelivery == nil {
        Text(shot.spin.reason).font(.caption2).foregroundStyle(caution)
      }
    } else if shot.burst.foam == nil {
      Text("No read").font(.title2.bold()).foregroundStyle(caution)
      if monitor.close {
        Text("Check the mount, add light and keep early flight visible to the right.")
      } else if let reason = shot.burst.live3D?.issue {
        Text(reason)
      } else {
        Text(
          count < 4
            ? "Need four clear positions after departure. Widen the view or add light."
            : "Flight was ambiguous. Check alignment, lighting and the mount.")
      }
    }
    if let data = ImpactReading.strike(shot), let speed = data.speed, let path = data.path {
      Text("Club estimates").font(.caption.bold()).foregroundStyle(clubColor)
      Text(String(format: "%.1f mph   %+.1f° path", speed, path))
      if let face = data.face {
        Text(String(format: data.projectedFace ? "%+.1f° projected face" : "%+.1f° face angle", face))
      }
      if let relative = data.relative { Text(String(format: "%+.1f° face to path", relative)) }
      if let attack = data.attack { Text(String(format: "%+.1f° attack", attack)) }
      if let loft = data.loft { Text(String(format: "%.1f° dynamic loft", loft)) }
      if let edge = data.edgeOffset {
        Text(String(format: "%+.1f mm from edge center", edge))
      } else if let offset = data.strikeAcross {
        Text(offsetLabel(offset, positive: "toe", negative: "heel"))
      }
      if let height = data.strikeHeight {
        Text(offsetLabel(height, positive: "above center", negative: "below center"))
      }
      Text(data.note).font(.caption)
      if let confidence = shot.club?.imageConfidence, (0...1).contains(confidence) {
        Text(String(format: "Club image confidence %.0f%%", confidence * 100)).font(.caption)
      }
    } else if let head = shot.club {
      Text("Club estimates").font(.caption.bold()).foregroundStyle(clubColor)
      Text(String(format: "%.1f mph   %+.1f° path", head.speedMPS / 0.44704, head.pathDeg))
      if let face = head.faceDeg {
        Text(String(format: monitor.close ? "%+.1f° face angle" : "%+.1f° projected face", face))
        Text(String(format: "%+.1f° face to path", face - head.pathDeg))
      }
      if monitor.close {
        if let loft = head.loftDeg { Text(String(format: "%.1f° dynamic loft", loft)) }
        if let offset = head.lateralMM {
          Text(offsetLabel(offset, positive: "toe", negative: "heel"))
        } else {
          Text("Horizontal contact · No read")
        }
        if let height = head.heightMM {
          Text(offsetLabel(height, positive: "above center", negative: "below center"))
        }
        if let confidence = head.imageConfidence, (0...1).contains(confidence) {
          Text(String(format: "Club image confidence %.0f%%", confidence * 100)).font(.caption)
        }
      } else if let offset = head.lateralMM {
        Text(String(format: "%+.0f mm from edge center", offset))
      }
    } else if shot.burst.foam == nil {
      Text("Clubhead not resolved")
    }
    if monitor.reviewing {
      if monitor.saveStatus.isEmpty || monitor.saveFailed {
        Button("Save burst") { monitor.save() }.foregroundStyle(accent)
      }
      Text("Orange tracks the ball. Blue marks the clubhead. White shows the shaft when visible.")
    } else {
      Button("Review frames") { monitor.review() }.font(.headline).foregroundStyle(accent)
        .disabled(monitor.processing)
    }
    if monitor.reviewing && !monitor.saveStatus.isEmpty { Text(monitor.saveStatus).font(.caption) }
  }

  private func offsetLabel(_ value: Double, positive: String, negative: String) -> String {
    String(format: "%.1f mm %@", abs(value), value > 0 ? positive : (value < 0 ? negative : "center"))
  }
}

struct StrikeClubPicker: View {
  @ObservedObject var monitor: StrikeMonitor

  var body: some View {
    let current = monitor.club
    let changeHeight: (Int) -> Bool = { [monitor] height in
      monitor.club == current && monitor.setTeeHeight(height)
    }
    LiveClubButton(id: "impactClub", choices: ClubChoices(
      current: current, close: monitor.close, canClear: !monitor.close,
      tee: monitor.close ? nil : monitor.teeMM,
      applyTee: monitor.close ? nil : changeHeight,
      issue: monitor.clubSelectionIssue, select: monitor.selectClub
    )).disabled(!monitor.canSelectClub)
  }
}

/// The long edge is shown from the golfer's point of view, top of the phone at left.
/// Ask the capture gates themselves whether the pose works, before rounding for display.
struct MountLevel {
  enum Correction: Equatable {
    case rotate, down, up, left, right, steady

    var title: String {
      switch self {
      case .rotate: "Turn the top edge left"
      case .down: "Tilt camera down"
      case .up: "Tilt camera up"
      case .left: "Raise left end"
      case .right: "Raise right end"
      case .steady: "Hold still"
      }
    }
  }

  let tilt: Double
  let roll: Double
  let correction: Correction
  let tiltOffset: Double
  let tiltText: String
  let rollText: String

  @MainActor init?(pose: SIMD2<Double>?, close: Bool, ultraWide: Bool = false, flexibleLead: Bool = false) {
    guard let pose, pose.x.isFinite, pose.y.isFinite else { return nil }
    tilt = pose.x
    roll = pose.y
    let reading = StrikeMonitor.angleReadout(tilt: tilt, roll: roll, ultraWide: ultraWide, flexibleLead: flexibleLead)
    tiltText = close ? String(format: "%.1f°", tilt) : reading.tilt
    rollText = reading.roll
    let target = close ? StrikeCapture.closeTilt : (ultraWide ? 45 : Double(MainCameraOptics.leadTiltDegrees))
    if abs(roll) > 90 { correction = .rotate }
    else if StrikeProcessor.alignment(tilt: tilt, roll: 0, close: close, ultraWide: ultraWide,
      flexibleLead: flexibleLead) != nil {
      correction = tilt < target ? .down : .up
    } else if StrikeProcessor.alignment(tilt: tilt, roll: roll, close: close, ultraWide: ultraWide,
      flexibleLead: flexibleLead) != nil {
      correction = roll > 0 ? .left : .right
    } else { correction = .steady }
    tiltOffset = Self.offset(correction, error: tilt - target)
  }

  init?(trailUp up: V3) {
    guard up != .zero, up.x.isFinite, up.y.isFinite, up.z.isFinite else { return nil }
    tilt = atan2(-up.z, hypot(up.x, up.y)) * 180 / .pi
    roll = atan2(up.x, up.y) * 180 / .pi
    tiltText = String(format: "%.1f°", tilt)
    rollText = String(format: "%+.1f°", roll)
    if up.y <= 0 { correction = .rotate }
    else if Session.trailMountIssue(up: up, stereo: true) == nil { correction = .steady }
    else if abs(tilt) >= 45 { correction = tilt > 0 ? .up : .down }
    else { correction = roll > 0 ? .left : .right }
    tiltOffset = Self.offset(correction, error: tilt)
  }

  private static func offset(_ action: Correction, error: Double) -> Double {
    guard action == .down || action == .up else { return 0 }
    return max(-1, min(1, error / 20))
  }
}

/// Both side cameras report the center of a pixel in a 960 × 540 view.
/// The dashed outline shows where to place the ball. The smaller solid
/// ring marks the search point while the camera measures its actual size.
struct SideBallGuide: View {
  let level: MountLevel?
  let zone: Pixel
  let ball: Pixel?
  let stableCount: Int
  var warning: LeadBallIssue? = nil
  var fieldTarget = false
  let mark: (Pixel) -> Void

  var body: some View {
    GeometryReader { box in
      if level?.correction != .steady {
        StereoMountGuide(level: level, checking: false, retry: false)
      } else {
        let point = ball ?? zone
        let w = box.size.width, h = box.size.height
        let x = (point.x + 0.5) * w / 960, y = (point.y + 0.5) * h / 540
        let search = fieldTarget ? h * 0.04 : min(58, h * 0.16)
        let radius = ball == nil ? search : max(18, h * 0.068)
        ZStack {
          Circle().stroke(.black.opacity(0.55), lineWidth: 4)
          Circle().stroke(warning != nil ? caution : (ball == nil ? Color.white : accent),
            style: StrokeStyle(lineWidth: 2, dash: ball == nil ? [6, 5] : []))
          if warning == nil && ball != nil && stableCount > 0 {
            Circle().trim(from: 0, to: CGFloat(stableCount) / 6)
              .stroke(.mint, style: StrokeStyle(lineWidth: 4, lineCap: .round))
              .rotationEffect(.degrees(-90))
          }
        }.frame(width: radius * 2, height: radius * 2).position(x: x, y: y)
        let prompt = fieldTarget ? "Tap the ball in the box · No tee" : "Ball on mat · No tee"
        Label(warning?.shortHint ?? (ball == nil ? prompt : "Hold still · Tap ball to adjust"),
          systemImage: warning == nil ? "scope" : "exclamationmark.circle")
          .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7)
          .foregroundStyle(.white).padding(.horizontal, 12).padding(.vertical, 8)
          .background(.black.opacity(0.76), in: Capsule())
          .position(x: w / 2, y: y > h / 2 ? 26 : h - 26)
        Color.clear.contentShape(Rectangle()).onTapGesture { location in
          guard w > 0, h > 0 else { return }
          mark(Pixel(location.x * 960 / w - 0.5, location.y * 540 / h - 0.5))
        }.accessibilityElement().accessibilityLabel("Tap the center of the ball")
          .accessibilityIdentifier("sideBallTarget")
      }
    }
  }
}

struct StereoMountGuide: View {
  let level: MountLevel?
  let checking: Bool
  let retry: Bool
  var ar = false
  var retryBall = false

  private var instruction: String {
    if checking { return ar ? "Checking AR scan…" : "Measuring stereo…" }
    guard let level else { return "Waiting for motion…" }
    if level.correction == .steady {
      if retryBall { return "Tap Recheck ball" }
      if retry { return ar ? "Check setup options" : "Tap Retry stereo" }
    }
    return level.correction.title
  }

  var body: some View {
    GeometryReader { box in
      let width = min(324, box.size.width * 0.84)
      let height = min(148, box.size.height * 0.84)
      VStack(spacing: 0) {
        if checking || level == nil {
          ProgressView().tint(accent).padding(.bottom, 12)
        }
        Text(instruction).font(.title3.bold()).lineLimit(1).minimumScaleFactor(0.65)
        if let level, !checking {
          if level.correction == .rotate {
            Image(systemName: "iphone.landscape").font(.largeTitle).foregroundStyle(accent)
              .padding(.top, 8)
          } else {
            gauge(level)
            HStack(spacing: 18) {
              Text("Tilt " + level.tiltText)
              Text("Roll " + level.rollText)
            }.font(.subheadline.weight(.medium)).monospacedDigit().lineLimit(1).minimumScaleFactor(0.65)
          }
        }
      }
      .foregroundStyle(linen).padding(.vertical, 10).padding(.horizontal, 14)
      .frame(width: width, height: height)
      .background(.black.opacity(0.78), in: RoundedRectangle(cornerRadius: 20))
      .overlay { RoundedRectangle(cornerRadius: 20).strokeBorder(.white.opacity(0.22)) }
      .position(x: box.size.width / 2, y: box.size.height / 2)
      .accessibilityElement(children: .combine).accessibilityIdentifier("stereoMountGuide")
    }.allowsHitTesting(false)
  }

  private func gauge(_ level: MountLevel) -> some View {
    GeometryReader { box in
      let w = box.size.width, h = box.size.height
      let ready = level.correction == .steady
      let tint = ready ? Color.mint : accent
      let dy = h * 0.22 * level.tiltOffset
      // Magnify small roll errors and cap the travel so both ends stay visible.
      let bank = min(1, max(-1, level.roll / 12)) * h * 0.18
      let left = CGPoint(x: w * 0.14, y: h / 2 + dy + bank)
      let right = CGPoint(x: w * 0.86, y: h / 2 + dy - bank)
      Path { path in
        path.move(to: CGPoint(x: w * 0.05, y: h / 2))
        path.addLine(to: CGPoint(x: w * 0.95, y: h / 2))
      }.stroke(.white.opacity(0.85), style: StrokeStyle(lineWidth: 2, dash: [5, 5]))
      Circle().stroke(.white, lineWidth: 2).frame(width: 24, height: 24)
        .position(x: w / 2, y: h / 2)
      Path { path in
        path.move(to: left)
        path.addLine(to: right)
      }.stroke(tint, style: StrokeStyle(lineWidth: 5, lineCap: .round))
      Circle().fill(tint).frame(width: 17, height: 17)
        .overlay {
          if ready { Image(systemName: "checkmark").font(.caption2.bold()).foregroundStyle(ink) }
        }.position(x: w / 2, y: h / 2 + dy)
      if !ready {
        let lowerLeft = level.correction == .left
        let pitch = level.correction == .up || level.correction == .down
        Image(systemName: level.correction == .down ? "arrow.down" : "arrow.up")
          .font(.title3.bold()).foregroundStyle(accent)
          .position(x: w * (lowerLeft ? 0.06 : 0.94), y: h / 2)
        if pitch {
          Image(systemName: level.correction == .down ? "arrow.down" : "arrow.up")
            .font(.title3.bold()).foregroundStyle(accent).position(x: w * 0.06, y: h / 2)
        }
      }
    }
  }
}

private struct LeadBallBox: View {
  let size: CGSize
  let ready: Bool
  let checking: Bool

  var body: some View {
    let x = LeadMount.fieldX, y = LeadMount.fieldY
    let color: Color = ready ? .green : (checking ? .yellow : .white)
    RoundedRectangle(cornerRadius: 8, style: .continuous)
      .stroke(color, lineWidth: 3)
      .shadow(color: .black.opacity(0.85), radius: 2)
      .frame(width: size.width * (x.upperBound - x.lowerBound),
        height: size.height * (y.upperBound - y.lowerBound))
      .overlay(alignment: .topTrailing) {
        if ready {
          Image(systemName: "checkmark.circle.fill").font(.title3.bold())
            .foregroundStyle(.black, color).offset(x: 8, y: -8)
        }
      }
      .position(x: size.width * (x.lowerBound + x.upperBound) / 2,
        y: size.height * (y.lowerBound + y.upperBound) / 2)
      .accessibilityElement(children: .ignore).accessibilityLabel("Ball placement box")
      .accessibilityValue(ready ? "Ready" : (checking ? "Checking ball" : "Waiting for ball"))
      .accessibilityIdentifier("sideBallTarget").allowsHitTesting(false)
  }
}

struct StrikePreview: View {
  @ObservedObject var monitor: StrikeMonitor
  @GestureState private var aimingDrag: DragGesture.Value?

  var body: some View {
    Color.black.aspectRatio(16.0 / 9, contentMode: .fit).overlay {
      GeometryReader { box in
        let w = box.size.width
        let h = box.size.height
        if monitor.reviewing, let attempt = monitor.attempt {
          if let image = attempt.image(at: monitor.index) {
            Image(decorative: image, scale: 1).resizable()
            ImpactTracer(attempt: attempt, index: monitor.index)
          }
        } else {
          if let image = monitor.preview {
            Image(decorative: image, scale: 1).resizable()
          } else if monitor.status == nil && !monitor.needsStereo {
            ProgressView().frame(width: w, height: h)
          }
          if !monitor.showingBox && monitor.extendedLead && !monitor.marking && !monitor.ready {
            let x = LeadMount.fieldX, y = LeadMount.fieldY
            RoundedRectangle(cornerRadius: 6)
              .stroke(.white, style: StrokeStyle(lineWidth: 2, dash: [6, 5]))
              .shadow(color: .black, radius: 1)
              .frame(width: w * (x.upperBound - x.lowerBound), height: h * (y.upperBound - y.lowerBound))
              .position(x: w * (x.lowerBound + x.upperBound) / 2, y: h * (y.lowerBound + y.upperBound) / 2)
              .allowsHitTesting(false)
          }
          if monitor.showingBox {
            LeadBallBox(size: box.size, ready: monitor.ready,
              checking: monitor.ballSetupCount > 0 || monitor.boxCanStart)
          } else if monitor.ballSetupActive {
            SideBallGuide(level: monitor.mountLevel,
              zone: monitor.acquisitionZone.center,
              ball: monitor.ballSetupPoint,
              stableCount: monitor.ballSetupCount, warning: monitor.ballSetupIssue, fieldTarget: monitor.extendedLead,
              mark: monitor.markSetupBall)
          } else if monitor.showMountGuide {
            StereoMountGuide(
              level: monitor.mountLevel,
              checking: monitor.checkingStereo, retry: monitor.stereo != nil,
              ar: monitor.checkingAR || monitor.stereo?.trial.isAR == true,
              retryBall: false)
          } else {
            guides(in: box.size).allowsHitTesting(false)
            Color.clear.contentShape(Rectangle()).gesture(
              DragGesture(minimumDistance: 0).updating($aimingDrag) { drag, state, _ in
                if monitor.drawingAim { state = drag }
              }.onEnded { drag in
                guard !monitor.watching, monitor.preview != nil, w > 0, h > 0 else { return }
                func raw(_ p: CGPoint) -> CGPoint {
                  CGPoint(x: min(959, max(0, p.x * 960 / w - 0.5)),
                    y: min(539, max(0, p.y * 540 / h - 0.5)))
                }
                if monitor.drawingAim {
                  monitor.drawAim(from: raw(drag.startLocation), to: raw(drag.location))
                } else { monitor.mark(raw(drag.location)) }
              }
            ).accessibilityElement().accessibilityLabel(monitor.drawingAim
              ? "Swipe along a mat edge toward the target" : "Hitting zone")
              .accessibilityIdentifier("strikeZone")
          }
        }
      }
    }.clipShape(RoundedRectangle(cornerRadius: 12))
  }

  private func guides(in size: CGSize) -> some View {
    let scale = size.width / 960
    func project(_ p: CGPoint) -> CGPoint {
      CGPoint(x: (p.x + 0.5) * scale, y: (p.y + 0.5) * scale)
    }
    let start = monitor.firstMark.map(project)
    let end = monitor.target.map(project)
    let detected = monitor.update?.detected
    return ZStack {
      if monitor.drawingAim {
        aimGuide(in: size, start: start)
      } else if let ground = monitor.ground {
        GroundOverlay(guide: ground.following(detected), portrait: false,
          locked: detected != nil && monitor.update?.placementError == nil,
          surface: monitor.surface)
        if !monitor.marking {
          SurfaceLabel(found: monitor.surface.visible).padding(10)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
      }
      if let start {
        if let end {
          Path { line in line.move(to: start); line.addLine(to: end) }
            .stroke(accent, lineWidth: 2)
          if monitor.guidedLead { aimArrow(start, end) }
          Text("2").font(.caption.bold()).foregroundStyle(ink)
            .frame(width: 22, height: 22).background(accent, in: Circle()).position(end)
        }
        Text("1").font(.caption.bold()).foregroundStyle(ink)
          .frame(width: 22, height: 22).background(accent, in: Circle()).position(start)
      }
      if let strip = monitor.stripPreview {
        Path { path in
          for edge in [strip.left, strip.right] {
            path.move(to: project(CGPoint(x: edge.near.x, y: edge.near.y)))
            path.addLine(to: project(CGPoint(x: edge.far.x, y: edge.far.y)))
          }
        }.stroke(.yellow, style: StrokeStyle(lineWidth: 3, dash: [8, 4]))
      }
      if let ball = detected { ring(ball, in: size) }
      if let head = monitor.update?.clubEdge {
        Circle().stroke(clubColor, lineWidth: 2).frame(width: 14, height: 14)
          .position(project(CGPoint(x: head.x, y: head.y)))
      }
    }.frame(width: size.width, height: size.height)
  }

  private func aimGuide(in size: CGSize, start: CGPoint?) -> some View {
    ZStack {
      if let drag = aimingDrag {
        let a = start ?? drag.startLocation
        let b = drag.location
        Path { line in line.move(to: a); line.addLine(to: b) }
          .stroke(accent, style: StrokeStyle(lineWidth: 3, dash: [7, 4]))
        if hypot(b.x - a.x, b.y - a.y) > 28 { aimArrow(a, b) }
      } else {
        Label(start == nil ? "Swipe along a mat edge toward the target" : "Tap the far end toward the target",
          systemImage: start == nil ? "hand.draw" : "hand.tap")
          .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7).foregroundStyle(.white)
          .padding(.horizontal, 12).padding(.vertical, 8).background(.black.opacity(0.76), in: Capsule())
          .position(x: size.width / 2, y: (start?.y ?? size.height) > size.height / 2 ? 26 : size.height - 26)
      }
    }
  }

  private func aimArrow(_ a: CGPoint, _ b: CGPoint) -> some View {
    Image(systemName: "arrow.right").font(.body.bold()).foregroundStyle(ink)
      .padding(5).background(accent, in: Circle())
      .rotationEffect(.radians(atan2(b.y - a.y, b.x - a.x)))
      .position(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2)
  }

  private func ring(_ ball: StrikeSample, in size: CGSize) -> some View {
    let diameter = max(20, ball.diameter * size.width / 960 + 9)
    return Circle().stroke(accent, lineWidth: 1.5).frame(width: diameter, height: diameter)
      .position(x: (ball.x + 0.5) * size.width / 960, y: (ball.y + 0.5) * size.height / 540)
  }
}
