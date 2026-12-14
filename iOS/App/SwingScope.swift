import SwiftUI

let accent = Color(red: 0.39, green: 0.96, blue: 0.77)
let panel = Color(red: 0.085, green: 0.137, blue: 0.17)
let quiet = Color(red: 0.68, green: 0.76, blue: 0.81)
let ink = Color(red: 0.027, green: 0.060, blue: 0.087)
let backdrop: some View = LinearGradient(
  colors: [Color(red: 0.056, green: 0.17, blue: 0.19), ink, ink],
  startPoint: .topLeading, endPoint: .bottomTrailing
).ignoresSafeArea()

extension View {
  func surface(radius: CGFloat = 14, fill: Color = panel) -> some View {
    let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
    return background(fill).clipShape(shape)
      .overlay(shape.strokeBorder(.white.opacity(0.105), lineWidth: 0.8).allowsHitTesting(false))
  }

  func reviewSurface() -> some View {
    scrollContentBackground(.hidden).background(backdrop)
      .tint(accent).monospacedDigit().listSectionSpacing(12)
      .contentMargins(.top, 8, for: .scrollContent)
  }
}

struct ToolButton: ButtonStyle {
  @Environment(\.isEnabled) private var enabled
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.subheadline.weight(.semibold)).foregroundStyle(.white)
      .padding(.horizontal, 13).frame(minHeight: 40)
      .surface(
        radius: 13, fill: configuration.isPressed ? accent.opacity(0.32) : .white.opacity(0.055)
      )
      .opacity(enabled ? 1 : 0.45)
      .contentShape(Rectangle()).frame(minHeight: 44)
  }
}

struct Reading: View {
  let label: String
  let value: String
  var unit = ""
  var highlight = false

  var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      Text(label.uppercased()).tracking(0.85).font(.caption2.weight(.semibold)).foregroundStyle(
        quiet)
      HStack(alignment: .firstTextBaseline, spacing: unit == "°" ? 0 : 3) {
        Text(value).font(.title3.bold().monospacedDigit())
          .foregroundStyle(highlight ? accent : .white)
        if !unit.isEmpty { Text(unit).font(.caption.weight(.medium)).foregroundStyle(quiet) }
      }
    }.lineLimit(1).minimumScaleFactor(0.68)
      .frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }
}

@main struct SwingScope: App {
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

enum SetupStep: String, CaseIterable {
  case camera = "Camera"
  case ball = "Ball"
  case aim = "Aim"
}

struct RecorderView: View {
  @ObservedObject var state: Session
  var courseReturn: ((Shot?) -> Void)? = nil
  var startGame: ((Bool) -> Void)? = nil
  @State private var step: SetupStep = .camera
  @State private var aimed = false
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
              state.round?.mode == .course
                ? "Course" : state.round?.mode == .closest ? "Pin" : "Range",
              systemImage: "chevron.left")
          }.disabled(state.busy).accessibilityIdentifier("exitGame")
          Spacer()
          if !state.demo && state.phase == .setup { ClubMenu(state: state) }
          if let startGame, state.demo {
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
                }
              }
              Button("Reset alignment") { state.loadReplay() }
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
                if let startGame {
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
          AlignmentView(step: startGame == nil ? nil : step, aimed: $aimed, state: state)
          Group {
            if let startGame { setup(startGame) } else { controls }
          }.padding(12).frame(width: min(330, max(246, geo.size.width * 0.36)))
            .surface(radius: 18, fill: panel.opacity(0.68))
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
    .onChange(of: state.demo) { _, _ in resetGuide() }
    .onChange(of: state.example) { _, _ in resetGuide() }
    .onChange(of: state.zone) { _, _ in
      if !state.demo { aimed = false }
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
    .alert(
      "SwingScope",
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
      aimed = true
    } label: {
      Image(systemName: "arrow." + label).frame(width: 30, height: 34).background(
        panel, in: RoundedRectangle(cornerRadius: 9))
    }
    .accessibilityLabel("Adjust target " + label)
  }
  private func resetGuide() {
    step = state.demo ? .aim : .camera
    aimed = state.demo
  }

  private var aimIssue: String? {
    guard state.canStartTracking else { return "Return to Ball and check the green ring." }
    guard aimed else { return "Tap the ground beyond the ball on your target line." }
    do {
      let pose = try state.calibration.solve()
      return pose.sensitivity <= 2 ? nil : "Move the arrow farther along the target line."
    } catch { return error.localizedDescription }
  }

  private var ballGuide: String {
    if state.demo { return "Tap the ball or drag the ring to its center." }
    if state.ballConfirmed { return "Check that the green ring surrounds your ball." }
    if state.candidate != nil { return state.placementHint }
    return "Tap the ball to move the square. Keep one ball inside, clear of orange stripes."
  }

  private func setup(_ startGame: @escaping (Bool) -> Void) -> some View {
    let found = state.canStartTracking
    let issue = aimIssue
    let ready = state.preview != nil && (state.demo || state.calibration.up.y > 0.7)
    let disabled =
      !ready || (step == .ball && !found)
      || (step == .aim && (issue != nil || !Assets.hasDetector))
    return VStack(alignment: .leading, spacing: 9) {
      Picker("Setup", selection: $step) {
        ForEach(SetupStep.allCases, id: \.self) { item in
          Text(item.rawValue).tag(item)
        }
      }.pickerStyle(.segmented)
      ScrollView {
        VStack(alignment: .leading, spacing: 10) {
          switch step {
          case .camera:
            Text("Position your phone").font(.title3.bold())
            Text(
              state.demo
                ? "This example includes the camera measurements."
                : "Mount behind the ball with the top edge left. Check both heights from the mat."
            )
            .font(.subheadline).foregroundStyle(quiet)
            Button {
              height = true
            } label: {
              HStack {
                Label("Lens / tee", systemImage: "ruler")
                Spacer()
                Text(
                  String(
                    format: "%.0f cm / %.0f mm", state.calibration.height * 100,
                    state.calibration.tee * 1000))
                if !state.demo { Image(systemName: "chevron.right") }
              }.font(.footnote.bold()).monospacedDigit().padding(.horizontal, 10)
                .frame(minHeight: 44).surface(radius: 12)
            }.disabled(state.demo).foregroundStyle(.white)
            if !ready {
              Text(state.preview == nil ? "Starting camera…" : "Level the phone in landscape.")
                .foregroundStyle(.orange).font(.footnote)
            }
            if let info = state.format, !info.demo {
              ExposureControl(state: state, info: info)
            }
          case .ball:
            Text(state.demo ? "Check the ball" : found ? "Ball found" : "Place one ball").font(
              .title3.bold())
            Text(ballGuide).font(.subheadline).foregroundStyle(quiet)
            Button {
              ballSheet = true
            } label: {
              HStack {
                Label("Ball type", systemImage: "circle.dotted")
                Spacer()
                Text(state.calibration.ballName).foregroundStyle(accent)
                Image(systemName: "chevron.down").font(.caption)
              }.font(.footnote.bold()).padding(.horizontal, 10).frame(minHeight: 44).surface(
                radius: 12)
            }.buttonStyle(.plain).accessibilityIdentifier("ballProfile")
            if let foam = state.calibration.foam {
              Text(foam.summary).font(.caption).foregroundStyle(quiet)
            }
            if !state.demo {
              Button("Reset ball zone") { state.findBall() }.font(.footnote)
            }
          case .aim:
            Text("Set your line").font(.title3.bold())
            Text(
              issue
                ?? (state.demo
                  ? "Example aligned. Tap the ground to adjust the arrow."
                  : "Keep the phone still. Swing when you see Ready.")
            )
            .font(.subheadline).foregroundStyle(issue != nil && aimed ? Color.orange : quiet)
            if aimed && found {
              HStack {
                Text("Adjust").font(.caption).foregroundStyle(quiet)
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
        Text("Capture only · BallNet unavailable").font(.caption).foregroundStyle(.orange)
      }
      if step == .aim { ShotDelayMenu() }
      Button {
        switch step {
        case .camera: step = .ball
        case .ball: step = .aim
        case .aim:
          guard aimIssue == nil, Assets.hasDetector else { return }
          state.lock()
          if state.phase == .ready { startGame(true) }
        }
      } label: {
        Group {
          switch step {
          case .camera: Label("Locate ball", systemImage: "scope")
          case .ball:
            Label(found ? "Set direction" : "Finding ball…", systemImage: "arrow.up.right")
          case .aim:
            Label(state.demo ? "Play example swing" : "Start playing", systemImage: "play.fill")
          }
        }.font(.subheadline.bold()).foregroundStyle(ink).frame(maxWidth: .infinity, minHeight: 46)
          .background(accent, in: RoundedRectangle(cornerRadius: 13))
      }.buttonStyle(.plain).accessibilityIdentifier("primary")
        .disabled(disabled).opacity(disabled ? 0.48 : 1)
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
        Text(title).font(.system(size: 21, weight: .bold))
        Spacer(minLength: 4)
        Button {
          ballSheet = true
        } label: {
          HStack(spacing: 4) {
            Image(systemName: "circle.dotted")
            Text(state.calibration.ballName)
            if !locked { Image(systemName: "chevron.down").font(.caption2) }
          }.padding(.horizontal, 9).padding(.vertical, 8).surface(radius: 10)
        }.disabled(locked).foregroundStyle(accent).font(.caption.bold()).accessibilityIdentifier(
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
                : "Move the square over the ball. Aim the arrow along the ground."
          ).foregroundStyle(quiet).font(.footnote)
          if !state.demo && !locked, let format = state.format, format.slowShutter {
            Label(
              String(format: "%.2f ms exposure · Add light to reduce blur", format.exposure * 1000),
              systemImage: "sun.max"
            ).font(.caption).foregroundStyle(.orange)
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
          }.allowsHitTesting(!locked && !state.demo).font(.caption.weight(.medium)).padding(10)
            .surface(radius: 10)
          if let pose, state.hasBall && (state.demo || state.ballConfirmed || locked) {
            HStack {
              Label(String(format: "%.2f m", pose.range), systemImage: "ruler")
              Spacer()
              Text(String(format: "±%.1f°", pose.sensitivity)).foregroundStyle(
                pose.sensitivity > 2 ? .orange : accent)
            }
            .font(.subheadline.monospacedDigit())
            Text(
              pose.sensitivity > 2
                ? "Sensitive aim · capture only" : "Range  /  2 px aim sensitivity"
            ).foregroundStyle(quiet).font(.caption)
          } else {
            Text(
              state.ballConfirmed || state.demo
                ? "Check height, tilt and target." : "Waiting for a stable ball in the square."
            ).font(.caption).foregroundStyle(.orange)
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
            Text("Capture only · BallNet unavailable").font(.caption).foregroundStyle(.orange)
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
        }.font(.subheadline.bold()).foregroundStyle(ink).frame(maxWidth: .infinity, minHeight: 45)
          .background(
            state.phase == .recording ? Color.orange : accent,
            in: RoundedRectangle(cornerRadius: 13))
      }.disabled(state.phase == .processing).accessibilityIdentifier("primary")
    }
  }
}

struct AlignmentView: View {
  let step: SetupStep?
  @Binding var aimed: Bool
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
            Color.clear.contentShape(Rectangle()).onTapGesture { location in
              let point = Pixel(
                max(0, min(959, location.x / scale - 0.5)),
                max(0, min(539, location.y / scale - 0.5)))
              if step == .ball { state.markBall(point) }
              if step == .aim && state.canStartTracking {
                state.calibration.target = point
                aimed = true
              }
            }
          }
          if state.demo {
            marker(a, ball: true, scale: scale)
          } else {
            PlacementOverlay(
              state: state, scale: scale, interactive: state.phase == .setup,
              draggable: step != .aim
            )
            .allowsHitTesting(step != .aim)
          }
          if step == nil || (step == .aim && aimed && state.canStartTracking) {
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
            Text(state.demo ? "SYNTHETIC REPLAY" : state.phase == .recording ? "● REC" : "LIVE")
              .foregroundStyle(state.phase == .recording ? .orange : accent)
            Spacer()
            if !state.demo {
              SurfaceLabel(found: state.surface.visible)
              Spacer()
            }
            if let info = state.format { Text("\(info.fps) FPS") }
          }.font(.caption2.bold().monospacedDigit()).tracking(1).padding(10)
            .background(
              LinearGradient(
                colors: [ink.opacity(0.85), .clear], startPoint: .top, endPoint: .bottom))
          Spacer()
        }.allowsHitTesting(false)
      }.frame(width: w, height: h).coordinateSpace(name: "viewfinder").clipShape(
        RoundedRectangle(cornerRadius: 16)
      ).position(x: geo.size.width / 2, y: geo.size.height / 2)
    }
  }
  func marker(_ point: CGPoint, ball: Bool, scale: CGFloat) -> some View {
    ZStack {
      Circle().stroke(.black.opacity(0.6), lineWidth: 5).frame(width: 28, height: 28)
      Circle().stroke(
        ball && (state.demo || !state.ballConfirmed) ? .white : accent, lineWidth: 2.5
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

  @State private var showing = false
  @State private var group = 0

  private func select(_ club: String) {
    state.selectClub(club)
    showing = false
  }

  private var picker: some View {
    VStack(spacing: 8) {
      HStack {
        Text("Select club").font(.headline)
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
        ForEach(ClubBag.groups.indices, id: \.self) { index in
          Text(ClubBag.groups[index].title).tag(index)
        }
      }.pickerStyle(.segmented)
      ScrollView {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 4), spacing: 8) {
          ForEach(ClubBag.groups[group].clubs, id: \.self) { club in
            let selected = state.reference.club == club
            Button {
              select(club)
            } label: {
              Text(club).font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75)
                .foregroundStyle(selected ? ink : .white)
                .frame(maxWidth: .infinity, minHeight: 44)
                .surface(radius: 10, fill: selected ? accent : panel)
                .contentShape(Rectangle())
            }.accessibilityAddTraits(selected ? .isSelected : [])
          }
        }
      }.id(group)
    }
    .buttonStyle(.plain).padding(.horizontal, 14).padding(.vertical, 8)
    .frame(width: 460, height: 260)
    .background(ink).foregroundStyle(.white)
    .presentationCompactAdaptation(.popover)
  }

  var body: some View {
    Button {
      group = ClubBag.groups.firstIndex { $0.clubs.contains(state.reference.club) } ?? 0
      showing = true
    } label: {
      HStack(spacing: 6) {
        Image(systemName: "figure.golf")
        Text(state.reference.club.isEmpty ? "Club" : state.reference.club)
        Image(systemName: "chevron.down").font(.caption2.bold())
      }
      .lineLimit(1).font(.subheadline.bold()).foregroundStyle(accent)
      .padding(.horizontal, 12).frame(minHeight: 44)
      .surface(fill: ink.opacity(0.92))
    }.buttonStyle(.plain).accessibilityIdentifier("liveClub")
      .accessibilityLabel("Select club").accessibilityValue(
        state.reference.club.isEmpty ? "No club" : state.reference.club
      )
      .popover(isPresented: $showing) { picker }
  }
}
