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
  var body: some Scene { WindowGroup { GameHost().preferredColorScheme(.dark) } }
}

struct RecorderView: View {
  @ObservedObject var state: Session
  var courseReturn: ((Shot?) -> Void)? = nil
  var startGame: ((Bool) -> Void)? = nil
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
          if let startGame {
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
            Button {
              if state.demo { state.startLive() } else { state.loadReplay() }
            } label: {
              Label(
                state.demo ? "Use camera" : "Try replay",
                systemImage: state.demo ? "camera" : "play.rectangle")
            }.disabled(state.busy)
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
          AlignmentView(state: state)
          controls.padding(12).frame(width: min(330, max(230, geo.size.width * 0.345)))
            .surface(radius: 18, fill: panel.opacity(0.68))
        }
      }.padding(.horizontal, 12).padding(.vertical, 8)
    }
    .background(backdrop)
    .statusBarHidden()
    .onAppear {
      state.enter()
      #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
        if startGame != nil && state.demo { state.startLive() }
      #endif
    }
    .onDisappear { if startGame == nil { state.leave() } }
    .onChange(of: scene) { _, value in
      if value == .active { state.enter() } else if value == .background { state.leave() }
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
    } label: {
      Image(systemName: "arrow." + label).frame(width: 30, height: 34).background(
        panel, in: RoundedRectangle(cornerRadius: 9))
    }
    .accessibilityLabel("Adjust target " + label)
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
              : startGame != nil && !state.demo
                ? (state.ballConfirmed
                  ? "Ball found. Aim the arrow along the ground, then lock."
                  : "Drag the square over the mat or floor. Place one ball inside, away from stripes. Wait for green.")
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
      if startGame != nil && state.demo {
        Text("Example video · no live camera").font(.caption).foregroundStyle(quiet)
      }
      if state.phase == .ready {
        Button("Adjust alignment") { state.phase = .setup }.font(.caption.weight(.semibold))
          .foregroundStyle(quiet)
      }
      Button {
        switch state.phase {
        case .setup:
          if let startGame {
            guard Assets.hasDetector else {
              state.notice = "Ball tracking is unavailable in this build. Choose Preview controls."
              return
            }
            guard state.canStartTracking else {
              state.notice =
                "Ball not confirmed. Place a stationary ball inside the square and wait for green."
              return
            }
            guard let pose = try? state.calibration.solve(), pose.sensitivity <= 2 else {
              state.notice =
                "Check camera tilt and height. Move the arrow farther down the ground line."
              return
            }
            state.lock()
            if state.phase == .ready { startGame(true) }
          } else {
            state.lock()
          }
        case .ready: state.capture()
        case .recording: state.stop()
        case .processing: break
        }
      } label: {
        HStack {
          switch state.phase {
          case .setup:
            Label(
              startGame == nil
                ? "Lock alignment"
                : state.demo
                  ? "Play example swing" : state.ballConfirmed ? "Lock & start" : "Finding ball…",
              systemImage: startGame == nil ? "lock" : "play.fill")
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
      }.disabled(
        state.phase == .processing
          || (startGame != nil && !state.demo && !locked && !state.ballConfirmed)
      ).accessibilityIdentifier("primary")
    }
  }
}

struct AlignmentView: View {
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
        if !state.busy {
          Path { p in
            p.move(to: a)
            p.addLine(to: b)
          }.stroke(.black.opacity(0.55), lineWidth: 3).allowsHitTesting(false)
          Path { p in
            p.move(to: a)
            p.addLine(to: b)
          }.stroke(accent, style: StrokeStyle(lineWidth: 1.5, dash: [7, 5]))
            .allowsHitTesting(false)
          if state.demo {
            marker(a, ball: true, scale: scale)
          } else {
            PlacementOverlay(state: state, scale: scale, interactive: state.phase == .setup)
          }
          marker(b, ball: false, scale: scale)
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
      ).allowsHitTesting(state.phase == .setup).accessibilityElement().accessibilityLabel(
        ball ? "Ball center" : "Target direction"
      ).position(point)
  }
}

struct ClubMenu: View {
  @ObservedObject var state: Session

  private func choice(_ club: String) -> some View {
    Button {
      state.selectClub(club)
    } label: {
      let label = club.isEmpty ? "Clear club" : club
      if state.reference.club == club {
        Label(label, systemImage: "checkmark")
      } else {
        Text(label)
      }
    }
  }

  var body: some View {
    Menu {
      ForEach(ClubBag.groups, id: \.title) { group in
        Menu(group.title) {
          ForEach(group.clubs, id: \.self) { club in choice(club) }
        }
      }
      if !state.reference.club.isEmpty { choice("") }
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
        state.reference.club.isEmpty ? "No club" : state.reference.club)
  }
}
