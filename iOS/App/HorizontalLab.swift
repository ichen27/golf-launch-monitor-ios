import SwiftUI

/// Use the horizontal recorder and its saved estimates directly. Lab sessions
/// have no course, pending stroke or renderer to mediate the next swing.
struct HorizontalLab: View {
  @ObservedObject var state: Session
  @Environment(\.scenePhase) private var scene
  @StateObject private var assist = HandsFree()
  @State private var started = false
  @State private var paused = false
  @State private var menu = false
  @State private var library = false
  @State private var replay: Shot?
  @State private var latest: Shot?

  private var suspended: Bool { paused || menu || library || replay != nil }
  private var unavailable: Bool { state.busy || state.savingHistory }
  private var live: Bool {
    started && scene == .active && !state.demo && !suspended && !state.alignmentLost
      && state.round?.mode == .shotLab && state.round?.ended == nil && state.notice == nil
  }
  private var canSelect: Bool {
    !unavailable && state.automatic && (state.locatingBall || state.readyToSwing)
  }

  var body: some View {
    Group {
      if started {
        dashboard
      } else {
        RecorderView(state: state, startGame: { automatic in
          guard automatic, state.startHorizontal(preview: state.demo) else {
            state.phase = .setup
            return
          }
          started = true
          paused = false
          listen()
        })
      }
    }
    .onChange(of: state.alignmentLost) { _, lost in
      if lost && started { resetCamera() }
    }
    .onChange(of: scene) { _, phase in
      if started && phase == .background { resetCamera() }
    }
    .onChange(of: started && !state.demo && !suspended) { _, active in
      UIApplication.shared.isIdleTimerDisabled = active
    }
    .onDisappear {
      guard replay == nil, !library else { return }
      UIApplication.shared.isIdleTimerDisabled = false
      state.leave()
    }
  }

  private var dashboard: some View {
    let result = latest?.labReading(in: state.round)
    return VStack(spacing: 0) {
      header
      LabDashboard(shot: result, noRead: result == nil ? latest?.status : nil) {
        if !state.demo && state.showDetection {
          LivePlacementView(state: state)
        } else if let frame = state.preview {
          Image(decorative: frame, scale: 1).resizable().scaledToFit()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
          ProgressView("Starting camera…")
        }
      }
    }
    .background(backdrop).statusBarHidden().persistentSystemOverlays(.hidden)
    .handsFree(assist, active: live, canSelect: canSelect, club: state.reference.club,
      ready: canSelect && state.readyToSwing) { state.selectDetectedClub($0) }
    .onReceive(state.$saved) { shots in
      // Writers can finish out of order. A saved backup video is not a swing.
      guard let id = state.round?.id else { return }
      latest = shots.lazy.filter { $0.roundID == id && $0.sourceSignal?.countsAsAttempt != false }
        .max { ($0.sequence ?? 0) < ($1.sequence ?? 0) }
    }
    .onChange(of: suspended) { _, stop in
      guard started, !state.demo else { return }
      if stop { state.disarm("Lab paused") } else { listen() }
    }
    .accessibilityHidden(menu)
    .overlay {
      if menu {
        LandscapePause(title: "Shot Lab", presented: $menu) {
          if let latest, latest.hasMovie {
            Button("Replay last shot", systemImage: "gobackward") { replay = latest; menu = false }
          }
          Button("Review shots", systemImage: "list.bullet") { library = true; menu = false }
          Button("Camera setup", systemImage: "slider.horizontal.3") { menu = false; resetCamera() }
          Button("Save & exit") { menu = false; state.closeGame(finish: false) }
          Button("Finish session") { menu = false; state.closeGame(finish: true) }
        }
      }
    }
    .sheet(isPresented: $library) {
      NavigationStack { SessionDetail(state: state, round: state.round) }
    }
    .fullScreenCover(item: $replay) { ShotReplay(shot: $0) }
    .alert(Brand.name, isPresented: Binding(
      get: { state.notice != nil }, set: { if !$0 { state.notice = nil } }
    )) {
      Button("OK") {}
    } message: { Text(state.notice ?? "") }
  }

  private var status: String {
    if paused { return "Paused" }
    if !state.captureMessage.isEmpty { return state.captureMessage }
    if state.busy { return "Reading swing…" }
    if state.demo { return "Example · " + state.example.rawValue }
    return state.locatingBall ? state.placementHint : state.swingStatus
  }

  private var header: some View {
    HStack(spacing: 8) {
      Button { menu = true } label: {
        Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
      }.disabled(unavailable).accessibilityLabel("Session menu").accessibilityIdentifier("roundMenu")
      Text("Shot Lab").font(.headline)
      Text(status).font(.subheadline.weight(.medium)).foregroundStyle(
        state.readyToSwing && !state.busy ? accent : quiet
      ).frame(maxWidth: .infinity, alignment: .leading).padding(.leading, 6)
        .accessibilityIdentifier("horizontalLabStatus")
      if state.demo {
        if !state.busy {
          Button("Next example") { listen() }
            .foregroundStyle(accent).frame(minHeight: 44).accessibilityIdentifier("nextExample")
        }
      } else {
        HandsFreeButton(assist: assist)
        ClubMenu(state: state).disabled(unavailable || (!state.locatingBall && !state.readyToSwing))
        Button { state.saveLastSwing() } label: {
          Image(systemName: "gobackward").frame(width: 44, height: 44)
        }.disabled(!state.automatic || state.savingHistory).accessibilityLabel("Keep last six seconds")
          .accessibilityIdentifier("saveLastSwing")
        Button { paused.toggle() } label: {
          Image(systemName: paused ? "play.fill" : "pause.fill").frame(width: 44, height: 44)
        }.disabled(unavailable).accessibilityLabel(paused ? "Resume capture" : "Pause capture")
          .accessibilityIdentifier("pauseLab")
      }
      if let latest, latest.hasMovie {
        Button { replay = latest } label: {
          Image(systemName: "play.circle").font(.title2).frame(width: 44, height: 44)
        }.disabled(unavailable).accessibilityLabel("Replay last swing").accessibilityIdentifier("replayLast")
      }
    }.padding(.horizontal, 8).padding(.vertical, 2)
      .buttonStyle(.plain)
      .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.75)
  }

  private func listen() {
    guard started, !suspended, !state.automatic, state.round?.mode == .shotLab else { return }
    // The dashboard also loads history on resume. Only announce a new live analysis,
    // and never let an older writer finishing late replace a more recent result.
    state.watchSwing { shot in
      guard live, let round = state.round, shot.roundID == round.id, shot.error == nil,
        shot.sourceSignal?.reviewOnly != true,
        state.currentShots.first(where: { $0.sourceSignal?.countsAsAttempt != false })?.id == shot.id
      else { return }
      if SessionSummary.standalone(shot, in: round) {
        assist.shot(shot)
      } else if shot.labReading(in: round) != nil {
        assist.launchOnly(shot.id, shot.analysis?.launch)
      } else {
        assist.noRead(shot.id)
      }
    }
  }

  private func resetCamera() {
    started = false
    paused = false
    state.leave()
    state.phase = .setup
  }
}
