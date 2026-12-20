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
  init() { Brand.prepare() }
  var body: some Scene {
    WindowGroup {
      #if targetEnvironment(simulator)
        if CommandLine.arguments.contains("-testClubSelection") {
          ClubSelectionFixture().preferredColorScheme(.dark)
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
  // A simulator cannot arm the rear camera. Exercise the same live picker
  // at the low landscape anchor used while waiting for a swing.
  private struct ClubSelectionFixture: View {
    @StateObject var state = Session()
    var body: some View {
      ClubMenu(state: state).padding(.leading, 12).padding(.bottom, 66)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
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

  init?(_ input: String, position: PhonePosition) {
    let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
      .replacingOccurrences(of: ",", with: ".")
    guard text.range(of: #"^[0-9]+([.][0-9]{1,3})?$"#, options: .regularExpression) != nil,
      let feet = Double(text) else { return nil }
    self.init(feet: feet, position: position)
  }

  static func load(_ position: PhonePosition, defaults: UserDefaults = .standard) -> Self? {
    Self(feet: defaults.double(forKey: "Dimple.\(position.rawValue)LensFeet"), position: position)
  }

  func save(_ position: PhonePosition, defaults: UserDefaults = .standard) {
    guard Self(feet: feet, position: position) != nil else { return }
    defaults.set(feet, forKey: "Dimple.\(position.rawValue)LensFeet")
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
          Group {
            if let startGame {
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
        && !enteringHeight && !leaveMenu,
      canSelect: state.phase == .setup && state.selected == nil, club: state.reference.club
    ) { state.selectDetectedClub($0) }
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
    .onChange(of: state.calibration.height) { _, _ in
      guard height && !state.demo else { return }
      // The optional ball-outline tool and legacy centimetre slider change the same setting.
      let feet = state.calibration.height / PortraitLensHeight.metersPerFoot
      if let entry = SideLensHeight(String(format: "%.3f", max(0.33, feet)), position: .trail) {
        trailHeight = entry
        entry.save(.trail)
      }
    }
    .onDisappear { if startGame == nil { state.leave() } }
    .onChange(of: scene) { _, value in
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
    .sheet(isPresented: $height) { Heights(state: state) }
    .sheet(isPresented: $help) { Help() }
    .sideHeightEntry(.trail, presented: $enteringHeight, input: $lensFeet) { entry in
      trailHeight = entry
      entry.save(.trail)
      state.calibration.height = Double(entry.centimeters) / 100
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
      if let trailHeight { state.calibration.height = Double(trailHeight.centimeters) / 100 }
      state.calibration.screenEdge = false
      clearAim()
    }
  }

  private func clearAim() {
    aimStage = .first
    state.beginTrailAim(nil)
  }

  private func editTrailHeight() {
    lensFeet = trailHeight?.display ?? ""
    enteringHeight = true
  }

  private var aimIssue: String? {
    guard let setup = state.gameSetup, state.demo || state.zone.ground(setup) != nil else {
      return "Move the center of the box onto the mat and check lens height."
    }
    if aimStage == .first || (aimStage != .example && state.calibration.matStart == nil) {
      if state.calibration.screenEdge == true {
        return "Tap the left end of the screen’s level bottom edge."
      }
      return "Tap the near end of a mat edge parallel to play."
    }
    if aimStage == .second {
      return state.calibration.screenEdge == true
        ? "Tap the right end of the same physical edge below the horizon."
        : "Tap the far end toward the target."
    }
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

  private var trailIssue: String? {
    if !Assets.hasDetector { return "Ball detector missing. Use Record only for video." }
    if state.preview == nil || state.format == nil { return "Starting camera…" }
    if state.busy { return "Finishing the previous capture…" }
    if let issue = state.trailScoringIssue { return issue }
    if let issue = state.trailMountIssue { return issue }
    return aimIssue
  }

  private var trailHint: String {
    if !Assets.hasDetector, let issue = trailIssue { return issue }
    if trailHeight == nil { return "Measure from the mat to the rear lens in feet." }
    if let issue = state.trailMountIssue { return issue }
    if step == .aim { return aimIssue ?? "Drag either point to adjust." }
    if aimStage != .aligned { return "Tap the hitting spot or drag the box. Leave the mat empty if needed." }
    if let issue = trailIssue { return issue }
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
    let issue = trailIssue
    return VStack(alignment: .leading, spacing: 7) {
      Text(trailHint).font(.subheadline.weight(.medium))
        .foregroundStyle(aligned && issue != nil ? caution : linen)
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
        .accessibilityIdentifier("trailSetupHint")
      ScrollView {
        VStack(alignment: .leading, spacing: 6) {
          if marking {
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
            if let trailHeight {
              HStack {
                Button(action: editTrailHeight) {
                  Label(trailHeight.display + " ft", systemImage: "ruler")
                }.frame(minHeight: 44).accessibilityIdentifier("trailLensHeight")
                Spacer()
                if aligned {
                  Button("Realign") { clearAim(); step = .aim }
                    .frame(minHeight: 44).accessibilityIdentifier("trailQuickAim")
                }
              }.font(.subheadline.bold()).foregroundStyle(accent)
            }
            trailEquipment
            if !lab { ShotDelayMenu() }
          }
        }
      }.scrollBounceBehavior(.basedOnSize)
      if trailHeight == nil {
        Button("Enter camera height", action: editTrailHeight)
          .buttonStyle(GoButton()).accessibilityIdentifier("trailLensHeight")
      } else if let issue = state.trailMountIssue, !marking {
        Button("Check setup") { state.notice = issue }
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
        Text("Capture only · BallNet unavailable").font(.caption).foregroundStyle(caution)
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
          if !Assets.hasDetector {
            Text("Capture only · BallNet unavailable").font(.caption).foregroundStyle(caution)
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
        if !state.busy && step != .camera {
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
          if first { state.calibration.matStart = p } else { state.calibration.target = p }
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
  @Environment(\.golfBag) private var bag
  @ObservedObject var state: Session

  @State private var showing = false

  var body: some View {
    Button {
      showing = true
    } label: {
      HStack(spacing: 6) {
        Image(systemName: "figure.golf")
        Text(state.reference.club.isEmpty ? "Club" : state.reference.club)
        if state.reference.club == "Driver" || state.calibration.tee > 0 {
          Text("\(Int((state.calibration.tee * 1000).rounded())) mm")
            .font(.caption.bold()).foregroundStyle(accent)
        }
        Image(systemName: "chevron.up.chevron.down").font(.caption2.bold()).foregroundStyle(quiet)
      }
      .lineLimit(1).font(.subheadline.weight(.semibold)).foregroundStyle(linen)
      .padding(.horizontal, 16).frame(minHeight: 44)
      .frost()
    }.buttonStyle(.plain).accessibilityIdentifier("liveClub")
      .accessibilityLabel("Select club").accessibilityValue(
        state.reference.club == "Driver" || state.calibration.tee > 0
          ? "\(state.reference.club), tee \(Int((state.calibration.tee * 1000).rounded())) mm"
          : (state.reference.club.isEmpty ? "No club" : state.reference.club)
      )
      .popover(isPresented: $showing) {
        ClubPicker(state: state, showing: $showing, bag: bag)
      }
  }
}

// Each presentation starts with the saved group and a fresh tee editor.
private struct ClubPicker: View {
  @ObservedObject var state: Session
  @Binding var showing: Bool
  @State private var group: Int

  @State private var teeClub: String?
  @State private var gap = 0

  private let groups: [ClubBag.Group]

  init(state: Session, showing: Binding<Bool>, bag: [String]) {
    groups = ClubBag.groups(with: bag)
    self.state = state
    _showing = showing
    _group = State(initialValue: groups.firstIndex {
      $0.clubs.contains(state.reference.club)
    } ?? 0)
  }

  var body: some View {
    if let teeClub { teePicker(teeClub) } else { picker }
  }

  private func select(_ club: String) {
    if club == "Driver" || (state.reference.club == "Driver" && state.calibration.tee > 0) {
      editTee(club)
    } else {
      state.selectClub(club)
      showing = false
    }
  }

  private func editTee(_ club: String) {
    let measured = Int((state.calibration.tee * 1000).rounded())
    gap = club == state.reference.club ? measured : ClubBag.TeeSetup.trail.height(club)
    teeClub = club
  }

  private func teePicker(_ club: String) -> some View {
    VStack(spacing: 10) {
      HStack {
        Button("Back") { teeClub = nil }.frame(minHeight: 44)
        Spacer()
        Text(club.isEmpty ? "Clear club" : club).font(.headline)
        Spacer()
        Button("Apply") {
          state.applyTee(gap, club: club)
          showing = false
        }.font(.headline).foregroundStyle(accent).frame(minHeight: 44)
      }
      Text("Measure from the mat to the bottom of the ball.").font(.subheadline)
      Stepper("Tee height · \(gap) mm", value: $gap, in: Calibration.teeRangeMM)
        .accessibilityIdentifier("teeStepper")
      Slider(value: Binding(get: { Double(gap) }, set: { gap = Int($0.rounded()) }),
        in: 0...Double(Calibration.teeRangeMM.upperBound), step: 1).tint(accent).accessibilityLabel("Tee height in millimeters")
      Button("Ball on mat · 0 mm") {
        state.applyTee(0, club: club)
        showing = false
      }.frame(minHeight: 44)
    }.padding(.horizontal, 18)
      .frame(width: 460, height: 260)
      .background(panel).foregroundStyle(linen)
      .presentationCompactAdaptation(.popover)
  }

  private var picker: some View {
    VStack(spacing: 8) {
      HStack {
        Button("Tee · \(Int((state.calibration.tee * 1000).rounded())) mm") {
          editTee(state.reference.club)
        }.accessibilityIdentifier("editClubTee").foregroundStyle(accent)
        Spacer()
        Button("Clear club") { select("") }
          .disabled(state.reference.club.isEmpty)
        Button {
          showing = false
        } label: {
          Image(systemName: "xmark.circle.fill").frame(width: 44, height: 44)
        }.accessibilityLabel("Close club picker")
      }
      Picker("Club type", selection: $group) {
        ForEach(groups.indices, id: \.self) { index in
          Text(groups[index].title).tag(index)
        }
      }.pickerStyle(.segmented)
      ScrollView {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 8) {
          ForEach(groups[group].clubs, id: \.self) { club in
            let selected = state.reference.club == club
            Button {
              select(club)
            } label: {
              Text(club).font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75)
                .foregroundStyle(selected ? ink : linen)
                .frame(maxWidth: .infinity, minHeight: 44)
                .surface(radius: 22, fill: selected ? accent : raised)
                .contentShape(Rectangle())
            }.accessibilityAddTraits(selected ? .isSelected : [])
          }
        }
      }.id(group)
    }
    .buttonStyle(.plain).padding(.horizontal, 14).padding(.vertical, 8)
    .frame(width: 460, height: 260)
    .background(panel).foregroundStyle(linen)
    .presentationCompactAdaptation(.popover)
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
