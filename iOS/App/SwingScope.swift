import SwiftUI

// The root recorder is landscape. Menus, Swing, and the self-rotating
// Strike pilot stay upright, including when leaving a saved horizontal game.
@MainActor final class DimpleOrientation: NSObject, UIApplicationDelegate {
  static var supported: UIInterfaceOrientationMask = .portrait

  func application(
    _ application: UIApplication,
    supportedInterfaceOrientationsFor window: UIWindow?
  ) -> UIInterfaceOrientationMask {
    // UIKit queries the app before the player window is attached, then asks
    // again after it is hidden. Only constrain the recorder's own window.
    guard let window, !GolfRuntime.owns(window) else { return .all }
    return Self.supported
  }

  static func apply(_ camera: GameCamera?) {
    #if !targetEnvironment(macCatalyst)
      let mask: UIInterfaceOrientationMask = camera == .horizontal ? .landscapeRight : .portrait
      guard mask != supported else { return }
      supported = mask
      for scene in UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene }) {
        guard let root = scene.keyWindow?.rootViewController else { continue }
        root.setNeedsUpdateOfSupportedInterfaceOrientations()
        root.presentedViewController?.setNeedsUpdateOfSupportedInterfaceOrientations()
        scene.requestGeometryUpdate(.iOS(interfaceOrientations: mask))
      }
    #endif
  }
}

@main struct SwingScope: App {
  @UIApplicationDelegateAdaptor(DimpleOrientation.self) private var orientation
  init() {
    Brand.prepare()
    _ = SwingArchive.shared
  }
  var body: some Scene {
    WindowGroup {
      #if targetEnvironment(simulator)
        if CommandLine.arguments.contains("-testClubSelection") {
          if CommandLine.arguments.contains("-testBehindClubs") {
            BehindClubFixture().preferredColorScheme(.dark)
          } else {
            ClubSelectionFixture().preferredColorScheme(.dark)
          }
        } else {
          GameHost().preferredColorScheme(.dark)
        }
      #else
        GameHost().preferredColorScheme(.dark)
      #endif
    }
  }
}

#if targetEnvironment(simulator)
  // Run the live footer and its selection logic without camera hardware.
  private struct BehindClubFixture: View {
    @StateObject private var play = PortraitPlay(map: nil)
    @StateObject private var recorder = FullSwingRecorder(
      viewpoint: .trailArm, defaults: UserDefaults(suiteName: "test-behind-clubs")!)
    @State private var error: String?

    var body: some View {
      Group {
        if !PortraitAnalysis.available {
          Text("Behind requires the portrait models.").accessibilityIdentifier("behindClubKitMissing")
        } else if play.active {
          PortraitPlayView(play: play, recorder: recorder, leave: {})
        } else {
          Text(error ?? "Starting…")
        }
      }.task {
        let clip = FullSwingClip(
          id: UUID(), requestedAt: Date(), club: "", mount: .portrait,
          capture: CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
            iso: 200, camera: "Picker fixture", demo: true),
          viewpoint: .trailArm, lensCM: 90, teeMM: 0, alignment: nil, focalPixels: 1360,
          upRaw: [-1, 0, 0], configuredReadoutSeconds: nil)
        do {
          try play.start(clip, recorder: recorder, zone: .suggested(low: true))
        } catch { self.error = error.localizedDescription }
      }
    }
  }

  private struct ClubSelectionFixture: View {
    @StateObject var state = Session()
    @State private var picker: ClubChoices?
    var body: some View {
      ClubMenu(state: state).padding(.leading, 12).padding(.bottom, 66)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        .clubPicker($picker)
        .onAppear {
          state.demo = false
          state.phase = .ready
          state.updateTrigger(.armed)
        }
    }
  }
#endif

/// A height entered for one physical mount is never evidence for another.
struct SideLensHeight: Equatable {
  let feet: Double
  var centimeters: Int { Int((feet * PortraitLensHeight.metersPerFoot * 100).rounded()) }
  var display: String { feet.formatted(.number.precision(.fractionLength(0...3))) }

  private init?(feet: Double, position: PhonePosition) {
    guard position != .behind, feet.isFinite,
      (position == .lead ? 1.64...8.2 : 0.33...5.25).contains(feet) else { return nil }
    self.feet = feet
  }

  /// A measured mount is transient. Keep the full measurement for geometry.
  init?(stereoMeters: Double, position: PhonePosition) {
    let bounds = position == .lead ? 0.4998...2.5 : 0.10...1.6003
    guard position != .behind, bounds.contains(stereoMeters) else { return nil }
    feet = stereoMeters / PortraitLensHeight.metersPerFoot
  }

  init?(_ input: String, position: PhonePosition) {
    let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
      .replacingOccurrences(of: ",", with: ".")
    guard text.range(of: #"^[0-9]+([.][0-9]{1,3})?$"#, options: .regularExpression) != nil,
      let feet = Double(text) else { return nil }
    self.init(feet: feet, position: position)
  }

  private static func key(_ position: PhonePosition, ultraWide: Bool) -> String {
    let lens = position == .lead && ultraWide ? "UltraWide" : ""
    return "Dimple.\(position.rawValue)\(lens)LensFeet"
  }

  static func load(_ position: PhonePosition, defaults: UserDefaults = .standard,
    ultraWide: Bool = false) -> Self? {
    Self(feet: defaults.double(forKey: key(position, ultraWide: ultraWide)), position: position)
  }

  func save(_ position: PhonePosition, defaults: UserDefaults = .standard, ultraWide: Bool = false) {
    guard Self(feet: feet, position: position) != nil else { return }
    defaults.set(feet, forKey: Self.key(position, ultraWide: ultraWide))
  }
}

extension View {
  func sideHeightEntry(
    _ position: PhonePosition, presented: Binding<Bool>, input: Binding<String>,
    apply: @escaping (SideLensHeight) -> Void
  ) -> some View {
    let range = position == .lead ? "1.64–8.2 ft" : "0.33–5.25 ft"
    let height = SideLensHeight(input.wrappedValue, position: position)
    return alert("Camera height", isPresented: presented) {
      TextField(range, text: input).keyboardType(.decimalPad)
      Button("Cancel", role: .cancel) {}
      Button("Set height") {
        if let height { apply(height) }
      }.disabled(height == nil)
    } message: {
      Text("Measure from the mat to the center of the rear lens in decimal feet (\(range)). Enter 3.5 for 3 ft 6 in.")
    }
  }
}

enum AimStage {
  case first, second, aligned, example
}

enum SetupStep: String, CaseIterable {
  case camera = "Camera"
  case zone = "Zone"
  case aim = "Aim"
}

struct RecorderView: View {
  @StateObject private var assist = HandsFree()
  @ObservedObject var state: Session
  var courseReturn: ((Shot?) -> Void)? = nil
  var startGame: ((Bool) -> Void)? = nil
  private var lab: Bool { state.round?.mode == .shotLab }
  @State private var step: SetupStep = .zone
  @State private var enteringHeight = false
  @State private var lensFeet = ""
  @State private var trailHeight: SideLensHeight?
  @State private var aimStage: AimStage = .first
  @State private var captured: Shot?
  @State private var leaveMenu = false
  @State var library = false
  @State var height = false
  @State var ballSheet = false
  @State var help = false

  @Environment(\.scenePhase) var scene
  var body: some View {
    GeometryReader { geo in
      VStack(spacing: 6) {
        HStack(spacing: 9) {
          Button {
            if startGame != nil {
              state.closeGame(finish: false)
            } else if let courseReturn {
              state.leave()
              courseReturn(nil)
            } else {
              leaveMenu = true
            }
          } label: {
            Label(
              lab ? "Shot Lab" : state.round?.mode == .course
                ? "Course" : state.round?.mode == .closest ? "Pin" : "Range",
              systemImage: "chevron.left")
          }.disabled(state.busy).accessibilityIdentifier("exitGame")
          Spacer()
          HandsFreeButton(assist: assist)
          if !state.demo && state.phase == .setup { ClubMenu(state: state) }
          if let startGame, state.demo, !lab {
            Button("Preview controls") {
              state.leave()
              state.loadReplay()
              startGame(false)
            }.accessibilityIdentifier("previewMode")
          }
          if state.demo {
            Menu {
              ForEach(Session.Example.allCases, id: \.self) { item in
                Button(item.rawValue) {
                  state.example = item
                  state.loadReplay()
                  resetGuide()
                }
              }
              Button("Reset alignment") {
                state.loadReplay()
                resetGuide()
              }
            } label: {
              Label(state.example.rawValue, systemImage: "chevron.down.circle")
            }
            .disabled(state.busy).accessibilityIdentifier("examples")
          }
          #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
            if state.demo {
              Button {
                state.startLive()
              } label: {
                Label("Use camera", systemImage: "camera")
              }
              .disabled(state.busy)
            } else {
              Menu {
                Button("Try replay") { state.loadReplay() }
                if let startGame, !lab {
                  Button("Preview controls") {
                    state.leave()
                    state.loadReplay()
                    startGame(false)
                  }.accessibilityIdentifier("previewMode")
                }
              } label: {
                Image(systemName: "ellipsis")
              }
              .accessibilityLabel("More options").disabled(state.busy)
            }
          #endif
          Button {
            library = true
          } label: {
            Label("Shots · \(state.currentShots.count)", systemImage: "tray.full")
          }.disabled(state.busy).accessibilityIdentifier("library")
          Button {
            help = true
          } label: {
            Image(systemName: "questionmark.circle").font(.title3)
          }.disabled(state.busy).accessibilityLabel("Setup help")
        }.buttonStyle(ToolButton()).lineLimit(1).minimumScaleFactor(0.72)
        HStack(alignment: .center, spacing: 12) {
          AlignmentView(step: startGame == nil ? nil : step, aimStage: $aimStage, state: state)
            .allowsHitTesting(state.ballSetupActive || !state.trailStereoBlocking)
          Group {
            if !state.demo && state.trailStereoBlocking {
              stereoSetup
            } else if let startGame {
              if state.demo { exampleSetup(startGame) } else { trailSetup(startGame) }
            } else {
              controls
            }
          }.padding(16).frame(width: min(330, max(246, geo.size.width * 0.36)))
            .frost(radius: 26)
        }
      }.padding(.horizontal, 12).padding(.vertical, 8)
    }
    .background(backdrop)
    .statusBarHidden()
    .onAppear {
      state.enter()
      resetGuide()
      #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
        if startGame != nil && state.demo { state.startLive() }
      #endif
    }
    .handsFree(
      assist, active: !state.demo && !library && !height && !ballSheet && !help
        && !enteringHeight && !leaveMenu && !state.showingTrailScan,
      canSelect: state.phase == .setup && state.selected == nil, club: state.reference.club
    ) { state.selectDetectedClub($0) }
    // Keep the recorder and course mounted while AR owns the camera.
    // A full-screen cover would trigger the game's camera teardown.
    .allowsHitTesting(!state.showingTrailScan)
    .accessibilityHidden(state.showingTrailScan)
    .overlay {
      if state.showingTrailScan {
        MatScanView(position: .trail, closeTrail: false, onFinish: { scan in
          state.finishTrailScan(scan)
        }, onSkip: { state.finishTrailScan(nil) })
          .onAppear { DimpleOrientation.apply(nil) }
          .onDisappear { DimpleOrientation.apply(state.round?.camera) }
      }
    }
    .onChange(of: state.newRecordingID) { _, id in
      if startGame == nil, courseReturn == nil, !state.demo, let shot = state.selected, id == shot.id {
        assist.shot(shot)
      }
    }
    .onChange(of: state.demo) { _, _ in resetGuide() }
    .onChange(of: state.example) { _, _ in resetGuide() }
    .onChange(of: state.calibration.matStart) { _, mark in
      if !state.demo && mark == nil && aimStage != .first {
        aimStage = .first
        step = .zone
      }
    }
    .onChange(of: aimStage) { _, stage in
      // Ground marks stay fixed as the box moves to a different hitting spot.
      if !state.demo && stage == .aligned { step = .zone }
    }
    .onDisappear { if startGame == nil { state.leave() } }
    .onChange(of: scene) { _, value in
      guard !state.showingTrailScan else { return }
      if value == .active {
        state.enter()
      } else if value == .background {
        state.leave()
        resetGuide()
      }
    }
    .confirmationDialog("Range session", isPresented: $leaveMenu) {
      Button("Save & exit") { state.closeGame(finish: false) }
      Button("Finish session") { state.closeGame(finish: true) }
    }
    .sheet(
      item: $state.selected,
      onDismiss: {
        if let courseReturn, let shot = captured {
          state.leave()
          captured = nil
          courseReturn(shot)
        }
      }
    ) { s in
      ShotEditor(state: state, shot: s, onSave: courseReturn == nil ? nil : { captured = $0 })
    }
    .sheet(isPresented: $library) {
      NavigationStack { SessionDetail(state: state, round: state.round) }
    }
    .sheet(isPresented: $ballSheet) { BallSettings(state: state) }
    .sheet(isPresented: $height, onDismiss: {
      trailHeight = SideLensHeight.load(.trail)
    }) { Heights(state: state) }
    .sheet(isPresented: $help) { Help() }
    .sideHeightEntry(.trail, presented: $enteringHeight, input: $lensFeet) { entry in
      trailHeight = entry
      entry.save(.trail)
      state.useTrailManualHeight(Double(entry.centimeters) / 100)
    }
    .alert(
      Brand.name,
      isPresented: Binding(get: { state.notice != nil }, set: { if !$0 { state.notice = nil } })
    ) {
      Button("OK") {}
    } message: {
      Text(state.notice ?? "")
    }
  }

  private func nudge(_ label: String, _ x: Double, _ y: Double) -> some View {
    Button {
      let t = state.calibration.target
      state.calibration.target = Pixel(max(0, min(959, t.x + x)), max(0, min(539, t.y + y)))
    } label: {
      Image(systemName: "arrow." + label).font(.footnote.bold()).frame(width: 34, height: 34)
        .background(linen.opacity(0.1), in: Circle())
    }
    .accessibilityLabel("Adjust target " + label)
  }
  private func resetGuide() {
    trailHeight = state.demo ? nil : SideLensHeight.load(.trail)
    step = state.demo ? .aim : .zone
    if state.demo {
      aimStage = state.calibration.matStart == nil ? .example : .aligned
    } else {
      state.calibration.screenEdge = false
      clearAim()
    }
  }

  private func clearAim() {
    aimStage = .first
    state.beginTrailAim(nil)
  }

  private var displayedTrailHeight: SideLensHeight? {
    if let meters = state.trailStereo?.heightMeters {
      return SideLensHeight(stereoMeters: meters, position: .trail)
    }
    return trailHeight
  }

  private var trailARButton: some View {
    Button {
      step = .zone
      aimStage = .first
      state.rescanTrail()
    } label: {
      Label(state.trailCheckingAR ? "Rescan mat with AR" : "Try AR mat scan", systemImage: "viewfinder")
        .frame(minHeight: 44)
    }.accessibilityIdentifier("trailARScan")
  }

  private var stereoSetup: some View {
    let waiting = state.trailStereoState == .waiting
    let checking = state.trailStereoState == .checking
    return ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        if state.ballSetupActive {
          Label("Automatic ball setup", systemImage: "scope").font(.headline)
          Text(state.trailMountIssue ?? state.ballSetupNote).fixedSize(horizontal: false, vertical: true)
          Menu("Other ways to set height") {
            Button("Use stereo") { state.retryTrailStereo() }
            trailARButton
            if let trailHeight {
              Button("Use saved " + trailHeight.display + " ft") {
                state.useTrailManualHeight(Double(trailHeight.centimeters) / 100)
              }
            }
            Button("Enter camera height", action: editTrailHeight)
          }.frame(minHeight: 44).foregroundStyle(accent).accessibilityIdentifier("trailHeightOptions")
        } else {
          Label("Camera height", systemImage: "camera.metering.center.weighted").font(.headline)
        }
        if state.ballSetupActive {
          Text("Keep the phone still. Align the target after height locks.")
            .font(.caption).foregroundStyle(quiet)
        } else if waiting {
          Text(state.trailMountIssue ?? "Leave the mat clear and steady the stand. Height is checked automatically.")
        } else {
          Text(state.trailStereoNote)
        }
        if checking {
          ProgressView().tint(accent)
        } else if !state.ballSetupActive {
          if state.calibration.foam == nil {
            Button("Calibrate with ball", action: state.checkBallSetup).frame(minHeight: 44)
          }
          trailARButton
          if !waiting {
            Button("Retry stereo") {
              clearAim()
              step = .zone
              state.retryTrailStereo()
            }.buttonStyle(GoButton()).accessibilityIdentifier("trailRetryStereo")
          }
          if let trailHeight {
            Button("Use saved " + trailHeight.display + " ft") {
              state.useTrailManualHeight(Double(trailHeight.centimeters) / 100)
            }.frame(minHeight: 44)
          }
          Button("Enter camera height", action: editTrailHeight)
            .frame(minHeight: 44).accessibilityIdentifier("trailLensHeight")
        }
      }.font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
    }.scrollBounceBehavior(.basedOnSize)
  }

  private func editTrailHeight() {
    state.pauseTrailStereo()
    lensFeet = trailHeight?.display ?? ""
    enteringHeight = true
  }

  private var aimIssue: String? {
    if aimStage == .first || (aimStage != .example && state.calibration.matStart == nil) {
      if state.calibration.screenEdge == true {
        return "Tap the left end of the screen’s level bottom edge."
      }
      return "Tap the near end of a long mat edge parallel to the shot."
    }
    if aimStage == .second {
      if let issue = state.trailMarkIssue { return issue }
      return state.calibration.screenEdge == true
        ? "Tap the right end of the same physical edge below the horizon."
        : "Tap the far end of that same edge toward the target."
    }
    guard let setup = state.gameSetup else { return "Move the box over the hitting spot." }
    do {
      let pose = try setup.solve()
      return pose.sensitivity <= 2
        ? nil : "Spread the points farther apart for a more precise line."
    } catch { return error.localizedDescription }
  }

  private var ballPicker: some View {
    SetupBallPicker(useFoam: Binding(
      get: { state.calibration.foam != nil },
      set: { state.selectBall($0 ? SetupBallPreference.foamProfile() : nil) }))
  }

  private var startLabel: String {
    switch state.round?.mode {
    case .course: return "Start round"
    case .closest: return "Start challenge"
    case .shotLab: return "Start Shot Lab"
    default: return "Start Range"
    }
  }

  // The address scan uses contrast and disk geometry. Live regulation
  // scoring depends on the verified Main detector, never the old BallNet pack.
  private var missingTrailModel: Bool {
    state.calibration.foam == nil && FlightDetector.installed == nil
  }

  private func trailIssue(correction: PlacementZone.Correction?) -> String? {
    if missingTrailModel { return "3D ball detector missing. Use Record only for video." }
    if state.preview == nil || state.format == nil { return "Starting camera…" }
    if state.busy { return "Finishing the previous capture…" }
    if let issue = state.trailScoringIssue { return issue }
    if let issue = state.trailMountIssue { return issue }
    return correction?.message ?? aimIssue
  }

  private func trailHint(issue: String?, correction: PlacementZone.Correction?) -> String {
    if missingTrailModel, let issue { return issue }
    if displayedTrailHeight == nil { return "Measure from the mat to the rear lens in feet." }
    if let issue = state.trailMountIssue { return issue }
    if let correction { return correction.message }
    if step == .aim { return aimIssue ?? "Drag either point to adjust." }
    if state.trailAimReset { return "Phone moved. Check the box and mark the aim again." }
    if aimStage != .aligned { return "Tap the hitting spot or drag the box. Leave the mat empty if needed." }
    if let strip = state.stripPreview {
      let degrees = strip.center.degrees
      return String(format: "Strip points %.1f° %@ of your marks. Use it only if both lines follow the mat toward your target.",
        abs(degrees), degrees >= 0 ? "right" : "left")
    }
    if let issue { return issue }
    if state.slowScan || state.outsideBall != nil || (state.candidate != nil && !state.candidateUsable) {
      return state.placementHint
    }
    if state.format?.lightWarning == true { return "Add light around the hitting spot." }
    return state.canStartTracking
      ? "Ball found. Wait for Ready after starting."
      : "Target aligned. Start with an empty mat or test one ball in the box."
  }

  private var trailEquipment: some View {
    let tee = Int((state.calibration.tee * 1000).rounded())
    let club = state.reference.club.isEmpty ? "Club" : state.reference.club
    let aim = aimStage == .aligned
      ? (state.calibration.screenEdge == true ? "Screen edge" : "Mat edge") : "Aim unset"
    return Menu {
      Button("Ball settings") { ballSheet = true }
        .accessibilityIdentifier("ballProfile")
      Button("Lens / tee") { height = true }
      if state.trailStereoState == .verified || state.trailStereoState == .manual {
        if state.calibration.foam == nil {
          Button(state.ballCalibrated ? "Recheck ball" : "Calibrate with ball") {
            clearAim()
            step = .zone
            state.checkBallSetup()
          }
        }
        trailARButton
        Button("Check stereo height again") {
          clearAim()
          step = .zone
          state.retryTrailStereo()
        }
      }
      if aimStage == .aligned {
        Menu("Adjust point 2") {
          nudge("left", -1, 0)
          nudge("right", 1, 0)
          nudge("up", 0, -1)
          nudge("down", 0, 1)
        }
        if state.calibration.screenEdge == true {
          Button("Fit bright screen to dark floor") {
            guard let frame = state.preview, let left = state.calibration.matStart,
              let line = ScreenHem.fit(frame, left: left, right: state.calibration.target)
            else {
              state.notice = "No consistent edge. Points unchanged."
              return
            }
            state.calibration.matStart = line.0
            state.calibration.target = line.1
          }
        }
      }
      Button("Reset ball zone") { state.findBall() }
    } label: {
      HStack {
        VStack(alignment: .leading, spacing: 3) {
          Text(club + " · " + state.calibration.ballName).font(.headline)
          Text((tee == 0 ? "Mat" : "\(tee) mm tee") + " · " + aim)
            .font(.subheadline).foregroundStyle(quiet)
        }
        Spacer()
        Image(systemName: "chevron.down").font(.footnote.bold()).foregroundStyle(quiet)
      }.frame(minHeight: 48).lineLimit(1).minimumScaleFactor(0.8).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier("trailEquipment")
  }

  private func trailSetup(_ startGame: @escaping (Bool) -> Void) -> some View {
    let marking = step == .aim
    let aligned = aimStage == .aligned
    let correction = state.trailZoneCorrection
    let issue = trailIssue(correction: correction)
    let warning = (aligned && issue != nil) || correction != nil
      || state.trailMountIssue != nil || state.trailMarkIssue != nil
    return VStack(alignment: .leading, spacing: 7) {
      Text(trailHint(issue: issue, correction: correction)).font(.subheadline.weight(.medium))
        .foregroundStyle(warning ? caution : linen)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
        .accessibilityIdentifier("trailSetupHint")
      ScrollView {
        VStack(alignment: .leading, spacing: 6) {
          if state.stripPreview != nil {
            Button("Keep my marks") { state.stripPreview = nil }.frame(minHeight: 44)
          } else if marking {
            Picker("Alignment", selection: Binding(
              get: { state.calibration.screenEdge == true },
              set: { value in
                state.calibration.screenEdge = value
                clearAim()
              })
            ) {
              Text("Mat edge").tag(false)
              Text("Screen edge").tag(true)
            }.pickerStyle(.segmented)
            if aimStage == .second {
              Button("Undo") { clearAim() }.frame(minHeight: 44)
            }
          } else {
            ballPicker.accessibilityIdentifier("trailQuickBall")
            if let displayedTrailHeight {
              HStack {
                Button(action: editTrailHeight) {
                  let measured = state.trailStereoState == .verified
                  Label((measured ? state.trailSourceName + " " : "") + displayedTrailHeight.display + " ft",
                    systemImage: measured ? "camera" : "ruler")
                    .lineLimit(1).minimumScaleFactor(0.75)
                }.frame(minHeight: 44).accessibilityIdentifier("trailLensHeight")
                Spacer()
                if aligned {
                  Button("Realign") { clearAim(); step = .aim }
                    .frame(minHeight: 44).accessibilityIdentifier("trailQuickAim")
                }
              }.font(.subheadline.bold()).foregroundStyle(accent)
            }
            if aligned && state.calibration.screenEdge != true {
              Button("Check mat edges") { state.checkTrailStrip() }
                .frame(minHeight: 44).accessibilityIdentifier("trailCheckMat")
            }
            trailEquipment
            if !lab { ShotDelayMenu() }
          }
        }
      }.scrollBounceBehavior(.basedOnSize)
      if state.stripPreview != nil {
        Button("Use strip aim") { state.useTrailStrip() }
          .buttonStyle(GoButton()).accessibilityIdentifier("trailUseStrip")
      } else if displayedTrailHeight == nil {
        Button("Enter camera height", action: editTrailHeight)
          .buttonStyle(GoButton()).accessibilityIdentifier("trailLensHeight")
      } else if let issue = state.trailMountIssue, !marking {
        Button("Check setup") { state.notice = issue }
          .buttonStyle(GoButton()).accessibilityIdentifier("trailSetupIssue")
      } else if let center = correction?.suggestedCenter {
        if marking {
          Button("Cancel alignment") { clearAim(); step = .zone }.frame(minHeight: 44)
        }
        Button(center.y > state.zone.center.y ? "Move box lower" : "Move box higher") {
          state.moveTrailBoxIntoRange()
        }.buttonStyle(GoButton()).accessibilityIdentifier("trailMoveBox")
      } else if !marking, let correction {
        Button("Check setup") { state.notice = correction.message }
          .buttonStyle(GoButton()).accessibilityIdentifier("trailSetupIssue")
      } else if marking || !aligned {
        Button(marking ? "Cancel alignment" : "Align target") {
          clearAim()
          step = marking ? .zone : .aim
        }.buttonStyle(GoButton()).accessibilityIdentifier("trailQuickAim")
      } else if let issue {
        Button("Check setup") { state.notice = issue }
          .buttonStyle(GoButton()).accessibilityIdentifier("trailSetupIssue")
      } else {
        Button(startLabel) {
          state.lockForPlay()
          if state.phase == .ready { startGame(true) }
        }.buttonStyle(GoButton()).accessibilityIdentifier("primary")
      }
    }
  }

  private func exampleSetup(_ startGame: @escaping (Bool) -> Void) -> some View {
    let issue = step == .aim ? aimIssue : nil
    let disabled = state.preview == nil || (step == .aim && (issue != nil || !Assets.hasDetector))
    return VStack(alignment: .leading, spacing: 9) {
      StepBar(step: $step)
      ScrollView {
        VStack(alignment: .leading, spacing: 10) {
          switch step {
          case .camera:
            Text("Position your phone").font(.title2.bold()).lineLimit(1).minimumScaleFactor(0.8)
            Text("This example includes the camera measurements.")
              .font(.subheadline).foregroundStyle(quiet)
          case .zone:
            Text("Check the ball").font(.title2.bold())
            Text("Tap the ball or drag the ring to its center.")
              .font(.subheadline).foregroundStyle(quiet)
            Button {
              ballSheet = true
            } label: {
              HStack {
                Label("Ball type", systemImage: "circle.dotted")
                Spacer()
                Text(state.calibration.ballName).foregroundStyle(linen)
                Image(systemName: "chevron.up.chevron.down").font(.caption2).foregroundStyle(quiet)
              }.font(.footnote.weight(.semibold)).field(height: 40)
            }.buttonStyle(.plain).accessibilityIdentifier("ballProfile")
            if let foam = state.calibration.foam {
              Text(foam.summary).font(.caption).foregroundStyle(quiet)
            }
          case .aim:
            HStack {
              Text("Aim line").font(.title2.bold())
              Spacer()
              if aimStage != .first {
                Button(aimStage == .example ? "Two points" : "Reset", action: clearAim)
                  .font(.subheadline.bold()).foregroundStyle(accent)
                  .accessibilityIdentifier("resetMatAim")
              }
            }
            Text(
              issue
                ?? (aimStage == .example
                  ? "Example aligned. Try marking a mat edge."
                  : "Drag to adjust. Hit along the arrow.")
            )
            .font(.subheadline).foregroundStyle(
              issue != nil && aimStage == .aligned ? caution : quiet)
            if aimStage == .aligned || aimStage == .example {
              HStack {
                Text(aimStage == .aligned ? "Point 2" : "Adjust").font(.caption).foregroundStyle(
                  quiet)
                Spacer(minLength: 0)
                nudge("left", -1, 0)
                nudge("right", 1, 0)
                nudge("up", 0, -1)
                nudge("down", 0, 1)
              }.buttonStyle(.plain)
            }
          }
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
      if !Assets.hasDetector {
        Text("Capture only · Example scoring retired").font(.caption).foregroundStyle(caution)
      }
      if step == .aim && !lab { ShotDelayMenu() }
      Button {
        switch step {
        case .camera: step = .zone
        case .zone: step = .aim
        case .aim:
          guard aimIssue == nil, Assets.hasDetector else { return }
          state.lockForPlay()
          if state.phase == .ready { startGame(true) }
        }
      } label: {
        Group {
          switch step {
          case .camera: Label("Check ball", systemImage: "ruler")
          case .zone: Label("Use this zone", systemImage: "scope")
          case .aim: Label("Play example swing", systemImage: "play.fill")
          }
        }
      }.buttonStyle(GoButton()).accessibilityIdentifier("primary").disabled(disabled)
    }
  }

  @ViewBuilder private var controls: some View {
    let pose = try? state.calibration.solve()
    let locked = state.phase != .setup
    let title =
      state.phase == .recording
      ? "Recording" : state.phase == .processing ? "Analyzing" : locked ? "Ready" : "Align shot"
    VStack(alignment: .leading, spacing: 7) {
      HStack {
        Text(title).font(.title2.bold())
        Spacer(minLength: 4)
        Button {
          ballSheet = true
        } label: {
          HStack(spacing: 4) {
            Image(systemName: "circle.dotted")
            Text(state.calibration.ballName)
            if !locked { Image(systemName: "chevron.down").font(.caption2) }
          }.padding(.horizontal, 11).padding(.vertical, 8)
            .background(linen.opacity(0.09), in: Capsule())
        }.disabled(locked).foregroundStyle(linen).font(.caption.bold()).accessibilityIdentifier(
          "ballProfile")
      }.lineLimit(1).minimumScaleFactor(0.7)
      ScrollView {
        VStack(alignment: .leading, spacing: 9) {
          Text(
            locked
              ? (state.demo
                ? "Run the sample through the shot analyzer."
                : "Record one swing. Capture stops after 8 seconds.")
              : state.demo
                ? "Drag the ring to the ball. Aim the arrow along the ground."
                : "Move the box over the ball. Aim the arrow along the ground."
          ).foregroundStyle(quiet).font(.footnote)
          if !state.demo && !locked, let format = state.format, format.slowShutter {
            Label(
              String(format: "%.2f ms exposure · Add light to reduce blur", format.exposure * 1000),
              systemImage: "sun.max"
            ).font(.caption).foregroundStyle(caution)
          }
          if !state.demo && !locked && state.calibration.foam == nil {
            Button("Using foam? Choose Foam") { ballSheet = true }
              .foregroundStyle(accent).font(.caption.bold())
          }
          if let foam = state.calibration.foam {
            Text("Foam at Home · " + foam.summary).font(.caption.monospacedDigit()).foregroundStyle(
              accent)
          }
          Button {
            height = true
          } label: {
            HStack {
              Text("Lens / tee")
              Spacer()
              Text(
                String(
                  format: "%.0f cm / %.0f mm", state.calibration.height * 100,
                  state.calibration.tee * 1000)
              ).monospacedDigit()
              if !locked && !state.demo { Image(systemName: "chevron.right") }
            }
          }.allowsHitTesting(!locked && !state.demo).font(.caption.weight(.medium))
            .foregroundStyle(linen).field(height: 38)
          if let pose, state.hasBall && (state.demo || state.ballConfirmed || locked) {
            HStack {
              Label(String(format: "%.2f m", pose.range), systemImage: "ruler")
              Spacer()
              Text(String(format: "±%.1f°", pose.sensitivity)).foregroundStyle(
                pose.sensitivity > 2 ? caution : accent)
            }
            .font(.subheadline.monospacedDigit())
            Text(
              pose.sensitivity > 2
                ? "Sensitive aim · capture only" : "Range  /  2 px aim sensitivity"
            ).foregroundStyle(quiet).font(.caption)
          } else {
            Text(
              state.ballConfirmed || state.demo
                ? "Check height, tilt and target." : "Waiting for a stable ball in the box."
            ).font(.caption).foregroundStyle(caution)
          }
          if !locked {
            HStack {
              Text("Aim").font(.caption).foregroundStyle(quiet)
              Spacer()
              nudge("left", -1, 0)
              nudge("right", 1, 0)
              nudge("up", 0, -1)
              nudge("down", 0, 1)
            }.buttonStyle(.plain)
          }
          if state.demo {
            Text("Capture only · Example scoring retired").font(.caption).foregroundStyle(caution)
          } else if missingTrailModel {
            Text("Capture only · 3D detector unavailable").font(.caption).foregroundStyle(caution)
          }
          if !state.demo && !locked {
            Button("Reset ball zone") { state.findBall() }.font(.caption).foregroundStyle(
              accent)
          }
        }.frame(maxWidth: .infinity, alignment: .leading)
      }
      if state.phase == .ready {
        Button("Adjust alignment") { state.phase = .setup }.font(.caption.weight(.semibold))
          .foregroundStyle(quiet)
      }
      Button {
        switch state.phase {
        case .setup:
          state.lock()
        case .ready: state.capture()
        case .recording: state.stop()
        case .processing: break
        }
      } label: {
        HStack {
          switch state.phase {
          case .setup:
            Label("Lock alignment", systemImage: "lock")
          case .ready:
            Label(
              state.demo ? "Run replay" : "Record swing",
              systemImage: state.demo ? "play.fill" : "record.circle")
          case .recording: Label("Stop  0:0\(state.seconds)", systemImage: "stop.fill")
          case .processing:
            ProgressView().tint(ink)
            Text("Processing")
          }
        }
      }.buttonStyle(GoButton(fill: state.phase == .recording ? live : accent))
        .disabled(state.phase == .processing).accessibilityIdentifier("primary")
    }
  }
}

struct AlignmentView: View {
  let step: SetupStep?
  @Binding var aimStage: AimStage
  @ObservedObject var state: Session
  var body: some View {
    GeometryReader { geo in
      let scale = min(geo.size.width / 960, geo.size.height / 540)
      let w = 960 * scale
      let h = 540 * scale
      let origin = state.demo ? state.calibration.ball : (state.candidate ?? state.zone.center)
      let a = CGPoint(x: (origin.x + 0.5) * scale, y: (origin.y + 0.5) * scale)
      let b = CGPoint(
        x: (state.calibration.target.x + 0.5) * scale, y: (state.calibration.target.y + 0.5) * scale
      )
      ZStack {
        if let frame = state.preview {
          Image(decorative: frame, scale: 1).resizable()
        } else {
          ProgressView()
        }
        if state.ballSetupActive {
          SideBallGuide(level: state.preview == nil ? nil : MountLevel(trailUp: state.calibration.up),
            zone: state.zone.center, ball: state.ballSetupPoint,
            stableCount: state.ballSetupCount, mark: state.markSetupBall)
        } else if !state.demo && state.trailStereoBlocking {
          StereoMountGuide(
            level: state.preview == nil ? nil : MountLevel(trailUp: state.calibration.up),
            checking: state.trailStereoState == .checking, retry: state.trailStereoState == .unavailable,
            ar: state.trailCheckingAR)
        } else if !state.busy && step != .camera {
          if let step {
            Color.clear.contentShape(Rectangle())
              .accessibilityElement().accessibilityIdentifier("setupFrame")
              .accessibilityLabel(step == .aim ? "Mark aim on the mat" : "Set the ball zone")
              .onTapGesture { location in
                let point = Pixel(
                  max(0, min(959, location.x / scale - 0.5)),
                  max(0, min(539, location.y / scale - 0.5)))
                if step == .zone {
                  if state.demo { state.markBall(point) } else { state.setZone(point) }
                }
                if step == .aim, state.trailMountIssue == nil {
                  if aimStage == .first {
                    state.beginTrailAim(point)
                    aimStage = .second
                  } else if !state.demo && aimStage == .second {
                    if state.finishTrailAim(point) { aimStage = .aligned }
                  } else {
                    state.calibration.target = point
                    if aimStage == .second { aimStage = .aligned }
                  }
                }
              }
          }
          if state.demo {
            marker(a, ball: true, scale: scale)
          } else {
            PlacementOverlay(
              state: state, scale: scale, interactive: state.phase == .setup,
              draggable: step != .aim, manualMark: step == nil
            )
            .allowsHitTesting(step != .aim)
          }
          if let strip = state.stripPreview, step == .zone {
            Path { path in
              for edge in [strip.left, strip.right] {
                path.move(to: CGPoint(x: (edge.near.x + 0.5) * scale, y: (edge.near.y + 0.5) * scale))
                path.addLine(to: CGPoint(x: (edge.far.x + 0.5) * scale, y: (edge.far.y + 0.5) * scale))
              }
            }.stroke(.yellow, style: StrokeStyle(lineWidth: 3, dash: [8, 4]))
              .allowsHitTesting(false)
          }
          if step == .aim || (step == .zone && !state.demo),
            let start = state.calibration.matStart, aimStage != .first
          {
            let near = CGPoint(x: (start.x + 0.5) * scale, y: (start.y + 0.5) * scale)
            if aimStage == .aligned {
              Path { path in
                path.move(to: near)
                path.addLine(to: b)
              }.stroke(accent, lineWidth: 2).allowsHitTesting(false)
              matMarker(b, first: false, scale: scale)
            }
            matMarker(near, first: true, scale: scale)
          } else if step == nil || (step == .aim && aimStage == .example) {
            let line = Path { p in
              p.move(to: a)
              p.addLine(to: b)
            }
            line.stroke(.black.opacity(0.55), lineWidth: 3).allowsHitTesting(false)
            line.stroke(accent, style: StrokeStyle(lineWidth: 1.5, dash: [7, 5]))
              .allowsHitTesting(false)
            marker(b, ball: false, scale: scale)
          }
        }
        if !state.ballSetupActive {
          VStack {
            HStack {
              HStack(spacing: 6) {
                Circle().fill(state.phase == .recording ? live : accent).frame(width: 7, height: 7)
                Text(
                  state.demo
                    ? "Synthetic replay" : state.phase == .recording ? "Recording" : "Live")
              }.padding(.horizontal, 11).frame(height: 28).frost()
              Spacer()
              if !state.demo && step != .camera {
                SurfaceLabel(found: state.surface.visible)
                Spacer()
              }
              if let info = state.format {
                Text("\(info.fps) fps").padding(.horizontal, 11).frame(height: 28).frost()
              }
            }.font(.caption.weight(.semibold).monospacedDigit()).padding(10)
            Spacer()
          }.allowsHitTesting(false)
        }
      }.frame(width: w, height: h).coordinateSpace(name: "viewfinder")
        .clipShape(RoundedRectangle(cornerRadius: 26, style: .continuous))
        .overlay(
          RoundedRectangle(cornerRadius: 26, style: .continuous)
            .strokeBorder(linen.opacity(0.22), lineWidth: 0.8).allowsHitTesting(false)
        )
        .position(x: geo.size.width / 2, y: geo.size.height / 2)
    }
  }
  private func matMarker(_ point: CGPoint, first: Bool, scale: CGFloat) -> some View {
    Text(first ? "1" : "2").font(.callout.bold()).foregroundStyle(.black)
      .frame(width: 24, height: 24).background(accent, in: Circle())
      .overlay(Circle().stroke(.black, lineWidth: 1.5))
      .frame(width: 44, height: 44).contentShape(Circle())
      .gesture(
        DragGesture(minimumDistance: 1, coordinateSpace: .named("viewfinder")).onChanged { value in
          let p = Pixel(
            max(0, min(959, value.location.x / scale - 0.5)),
            max(0, min(539, value.location.y / scale - 0.5)))
          if first {
            if state.demo { state.calibration.matStart = p } else { state.beginTrailAim(p) }
          } else {
            state.calibration.target = p
          }
        }
      )
      .accessibilityLabel(first ? "Mat point 1" : "Mat point 2").position(point)
  }

  func marker(_ point: CGPoint, ball: Bool, scale: CGFloat) -> some View {
    ZStack {
      Circle().stroke(.black.opacity(0.6), lineWidth: 5).frame(width: 28, height: 28)
      Circle().stroke(
        ball && (state.demo || !state.ballConfirmed) ? linen : accent, lineWidth: 2.5
      ).frame(width: 28, height: 28)
      if !ball {
        let a = state.demo ? state.calibration.ball : (state.candidate ?? state.zone.center)
        let b = state.calibration.target
        Image(systemName: "arrow.right").font(.system(size: 17, weight: .heavy)).foregroundStyle(
          accent
        ).rotationEffect(.radians(atan2(b.y - a.y, b.x - a.x)))
      }
    }.frame(width: 48, height: 48).contentShape(Rectangle())
      .gesture(
        DragGesture(minimumDistance: 0, coordinateSpace: .named("viewfinder")).onChanged { v in
          let p = Pixel(
            max(0, min(959, v.location.x / scale - 0.5)),
            max(0, min(539, v.location.y / scale - 0.5)))
          if ball {
            state.markBall(p)
          } else {
            state.calibration.target = p
          }
        }
      ).allowsHitTesting(state.phase == .setup && (!ball || step != .aim)).accessibilityElement()
      .accessibilityLabel(
        ball ? "Ball center" : "Target direction"
      ).position(point)
  }
}

struct ClubMenu: View {
  @ObservedObject var state: Session

  var body: some View {
    let current = state.reference.club
    LiveClubButton(id: "liveClub", choices: ClubChoices(
      current: current, canClear: true,
      tee: Int((state.calibration.tee * 1000).rounded()),
      applyTee: { [state] height in
        state.reference.club == current && state.applyTee(height, club: current)
      },
      note: { [state] name in
        state.calibration.foam != nil && !ClubBag.foamPlayable(name) ? "Review only" : nil
      },
      issue: state.clubSelectionIssue,
      select: { [state] club in state.selectClub(club) }
    )).disabled(!state.canSelectClub)
  }
}

/// The three setup steps, shown as a short progress rail that also switches step.
struct StepBar: View {
  @Binding var step: SetupStep
  var body: some View {
    let current = SetupStep.allCases.firstIndex(of: step) ?? 0
    HStack(spacing: 5) {
      ForEach(Array(SetupStep.allCases.enumerated()), id: \.offset) { index, item in
        let color = index == current ? accent : index < current ? linen : faint
        Button {
          step = item
        } label: {
          VStack(alignment: .leading, spacing: 6) {
            Capsule().fill(index > current ? linen.opacity(0.2) : color).frame(height: 3)
            Text(item.rawValue).font(.caption.weight(.semibold)).foregroundStyle(color)
          }.frame(maxWidth: .infinity, minHeight: 34, alignment: .topLeading)
            .contentShape(Rectangle())
        }.buttonStyle(.plain)
          .accessibilityAddTraits(index == current ? .isSelected : [])
      }
    }
  }
}
