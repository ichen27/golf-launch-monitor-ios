import SwiftUI

/// The renderer asks for one launch. Looking at a map, reviewing a shot or
/// saving a no-read must leave that exact request outstanding.
@MainActor final class StrikeGameTurn: ObservableObject {
  private var reply: GameReply?
  private var queued: [String: Any]?
  private var sent = Set<UUID>()
  private var closed = false
  @Published private(set) var waiting = false
  @Published private(set) var flight: UUID?
  @Published private(set) var suspended = false

  struct PlaybackWindow: Equatable {
    let id: UUID
    let seconds: Double
  }

  /// A missing response must not lock the player in a disabled game. Offer
  /// recovery after the expected flight, without automatically advancing play.
  func playbackWindow(duration: Double?, saving: Bool, delay: Int) -> PlaybackWindow? {
    guard let flight, !suspended, !saving, delay == 0 else { return nil }
    return PlaybackWindow(id: flight, seconds: (duration ?? 0) + 15)
  }

  func watch(_ callback: @escaping GameReply) {
    guard !closed, reply == nil, flight == nil else {
      callback(nil, "Inactive or duplicate swing request.")
      return
    }
    reply = callback
    waiting = true
  }

  @discardableResult
  func submit(id: UUID, club: String, launch: GameLaunch?, coefficients: [Double]?) -> Bool {
    guard waiting, let launch, launch.valid, let coefficients, sent.insert(id).inserted else {
      return false
    }
    waiting = false
    flight = id
    queued = [
      "id": id.uuidString, "club": club, "speed": launch.speed, "loft": launch.loft,
      "direction": launch.direction, "spin": launch.spin, "axis": launch.axis,
      "aero": coefficients,
    ]
    deliver()
    return true
  }

  func suspend(_ value: Bool) {
    suspended = value
    if !value { deliver() }
  }

  private func deliver() {
    guard !suspended, let callback = reply, let payload = queued else { return }
    reply = nil
    queued = nil
    callback(payload, nil)
  }

  func landed() -> UUID? {
    guard queued == nil else { return nil }
    let id = flight
    flight = nil
    return id
  }

  func close() {
    closed = true
    let callback = reply
    reply = nil
    queued = nil
    waiting = false
    flight = nil
    callback?(NSNull(), nil)
  }
}

/// Native landscape player for regulation shots from either impact position.
/// Keep a single CoursePage alive while the camera, map or review is visible.
struct StrikeGame: View {
  @ObservedObject var state: Session
  @ObservedObject var monitor: StrikeMonitor
  @ObservedObject var assist: HandsFree
  let setup: () -> Void
  let done: () -> Void

  @StateObject private var turn = StrikeGameTurn()
  @StateObject private var countdown = FlightCountdown()
  @Environment(\.scenePhase) private var scene
  @State private var loading = true
  @State private var failed = false
  @State private var playerFailed = false
  @State private var saving = false
  @State private var inspecting = false
  @State private var cameraOverride: Bool?
  @State private var menu = false
  @State private var reviewMenu = false
  @State private var replay: Shot?
  @State private var menuReplay: Shot?
  @State private var leaving = false
  @State private var abandon = false
  @State private var missed: String?
  @State private var delayed: StrikeGameTurn.PlaybackWindow?

  private var resource: URL? {
    guard let map = state.round?.map, case .web(let file) = map.renderer else { return nil }
    return Bundle.main.url(forResource: file, withExtension: "html")
  }

  private var reviewing: Bool { reviewMenu || replay != nil }
  private var finished: Bool { state.round?.ended != nil }
  private var rendererError: Bool { failed || playerFailed || resource == nil }
  private var paused: Bool {
    inspecting || menu || reviewing || abandon || leaving || scene != .active || state.notice != nil
  }
  private var active: Bool {
    !paused && !rendererError && !loading && !finished && state.round != nil
  }
  private var shouldWatch: Bool {
    active && turn.waiting && !saving && !monitor.saveFailed && monitor.status == nil
      && state.round?.checkpoint?.pending == nil
  }
  private var canPause: Bool {
    !saving && !monitor.captureLocked && !monitor.keeping && turn.flight == nil && !inspecting
  }
  private var playbackWindow: StrikeGameTurn.PlaybackWindow? {
    guard let id = turn.flight else { return nil }
    let duration = state.saved.first { $0.id == id }?.game?.time
    return turn.playbackWindow(duration: duration, saving: saving, delay: countdown.remaining)
  }

  private var stalled: Bool { delayed != nil && delayed == playbackWindow }
  private var showCamera: Bool {
    shouldWatch && !monitor.processing && (cameraOverride ?? !monitor.ready)
  }
  private var last: Shot? {
    guard let room = state.round else { return nil }
    if let pending = room.checkpoint?.pending {
      return state.saved.first { $0.roundID == room.id && $0.id == pending }
    }
    return state.saved.first { $0.roundID == room.id && $0.game?.mulligan != true }
  }

  var body: some View {
    VStack(spacing: 0) {
      controls
      ZStack {
        game
        if showCamera {
          Color.black
          StrikePreview(monitor: monitor).allowsHitTesting(false)
        }
        if countdown.remaining > 0 {
          Button("Play now · \(countdown.remaining) s") { countdown.finish(play: true) }
            .buttonStyle(GoButton()).fixedSize().accessibilityIdentifier("playNow")
        }
        if monitor.saveFailed {
          failure
        } else if let problem = monitor.status, !rendererError, !finished {
          VStack {
            Text(problem).multilineTextAlignment(.center)
            Button("Retry camera") { monitor.start() }.buttonStyle(GoButton())
          }.padding().background(ink, in: RoundedRectangle(cornerRadius: 14))
        }
      }.frame(maxWidth: .infinity, maxHeight: .infinity).clipped()
      results
    }
    .background(ink.ignoresSafeArea()).foregroundStyle(linen).tint(accent)
    .statusBarHidden().persistentSystemOverlays(.hidden)
    .handsFree(
      assist, active: active && monitor.status == nil, canSelect: shouldWatch && monitor.canSelectClub,
      club: monitor.club, ready: shouldWatch && monitor.ready
    ) { monitor.selectClub($0) }
    .task(id: playbackWindow) {
      delayed = nil
      guard let window = playbackWindow else { return }
      do { try await Task.sleep(for: .seconds(window.seconds)) } catch { return }
      if !Task.isCancelled && playbackWindow == window { delayed = window }
    }
    .onAppear(perform: start)
    .onDisappear { if !reviewing { stop() } }
    .onChange(of: scene) { _, phase in
      turn.suspend(phase != .active)
      if phase == .active {
        if !finished && !rendererError && !leaving { monitor.start() }
      } else {
        monitor.setWatching(false)
        monitor.stop()
      }
    }
    .onChange(of: shouldWatch && monitor.canStart && !monitor.watching, initial: true) { _, arm in
      if arm { monitor.setWatching(true) }
    }
    .onChange(of: shouldWatch) { _, watch in
      if !watch && monitor.watching { monitor.setWatching(false) }
      cameraOverride = nil
    }
    .onChange(of: monitor.ready) { _, ready in if ready { cameraOverride = nil } }
    .onChange(of: monitor.processing) { _, busy in
      if busy { assist.silence(); missed = nil }
    }
    .onChange(of: monitor.saveFailed) { _, failed in if failed { assist.error() } }
    .onChange(of: rendererError || finished) { _, unavailable in
      if unavailable {
        inspecting = false
        turn.close()
        countdown.finish(play: false)
        monitor.setWatching(false)
        monitor.stop()
      }
    }
    .confirmationDialog("Game", isPresented: $menu) {
      if !finished {
        Button("Camera setup") { leaveForSetup() }
        Button("Save & exit") { exit(finish: false) }
        if !stalled && state.round?.checkpoint?.pending == nil {
          Button(state.round?.mode == .course ? "Finish round" : "Finish session") {
            exit(finish: true)
          }
        }
      } else {
        Button("Done") { exit(finish: false) }
      }
      if !stalled { Button("Review shots and settings") { reviewMenu = true } }
    }
    .confirmationDialog("Leave without saving this shot?", isPresented: $abandon,
      titleVisibility: .visible) {
      Button("Leave without this shot", role: .destructive) { exit(finish: false) }
      Button("Cancel", role: .cancel) {}
    }
    .sheet(isPresented: $reviewMenu) {
      review.fullScreenCover(item: $menuReplay) { ImpactFrames(shot: $0) }
    }
    .fullScreenCover(item: $replay) { ImpactFrames(shot: $0) }
    .alert("Game paused", isPresented: Binding(
      get: { state.notice != nil }, set: { if !$0 { state.notice = nil } }
    )) { Button("OK") {} } message: { Text(state.notice ?? "") }
  }

  private var controls: some View {
    HStack(spacing: 10) {
      StrikeClubPicker(monitor: monitor).disabled(!shouldWatch)
      if let room = state.round, room.mode == .course {
        Text("Hole \(room.currentHole)").font(.caption.bold()).foregroundStyle(quiet)
      }
      Text(prompt).font(.subheadline.weight(.semibold))
        .foregroundStyle(shouldWatch && monitor.ready ? accent : linen)
        .lineLimit(2).minimumScaleFactor(0.72).multilineTextAlignment(.center)
        .frame(maxWidth: .infinity).accessibilityIdentifier("impactGameStatus")
      Button { cameraOverride = !showCamera } label: {
        Image(systemName: showCamera ? "flag" : "camera.viewfinder").frame(width: 44, height: 44)
      }.disabled(!shouldWatch || monitor.captureLocked)
        .accessibilityLabel(showCamera ? "Show game" : "Show live camera")
      HandsFreeButton(assist: assist)
      Button {
        guard canPause || stalled, monitor.pauseForInspection() else { return }
        menu = true
      } label: {
        Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
      }.disabled((!canPause && !stalled) || monitor.saveFailed).accessibilityLabel("Game menu")
        .accessibilityIdentifier("roundMenu")
    }.buttonStyle(.plain).padding(.horizontal, 12).frame(minHeight: 46)
  }

  private var prompt: String {
    if finished { return "Round complete" }
    if rendererError { return "Game unavailable · Return to setup to retry" }
    if monitor.saveFailed { return "Save failed" }
    if monitor.processing || monitor.captureLocked { return "Checking swing…" }
    if stalled { return "Playback delayed · Open Game menu to return to setup" }
    if turn.flight != nil { return countdown.remaining > 0 ? "Shot saved" : "Shot playback" }
    if inspecting { return "Scoring paused" }
    if state.round?.checkpoint?.pending != nil { return "Review shot" }
    if saving { return "Saving…" }
    if loading || !turn.waiting { return "Getting ready…" }
    if !monitor.watching, !monitor.checkingStereo, monitor.status == nil,
      (monitor.needsStereo && monitor.stereo != nil) ||
        (!monitor.needsStereo && (!monitor.hasHeight || (!monitor.close && monitor.target == nil))) {
      return "Game menu → Camera setup to check height and aim"
    }
    return monitor.guidance
  }

  @ViewBuilder private var game: some View {
    if playerFailed {
      PlayerUnavailable()
    } else if let room = state.round, let file = resource, !failed {
      CoursePage(
        file: file, room: room, state: state, record: { $0(nil, "Use a live swing.") },
        automatic: true, countdown: countdown,
        watch: { callback in
          announceLanding()
          turn.watch(callback)
        }, loading: $loading, failed: $failed, playerFailed: $playerFailed, saving: $saving,
        inspecting: $inspecting, swingBusy: !canPause || paused || monitor.saveFailed,
        onLanding: announceLanding, nativeResults: true,
        beginInspection: { monitor.pauseForInspection() }
      )
      .id(room.id)
      .allowsHitTesting(!showCamera && !monitor.captureLocked && !monitor.saveFailed
        && turn.flight == nil && !saving && !reviewing && !menu && monitor.status == nil)
      .accessibilityHidden(showCamera || monitor.saveFailed)
      if loading { ProgressView("Loading game…").tint(accent) }
    } else {
      Text("Open Camera setup to reload this game.").padding()
    }
  }

  private var failure: some View {
    VStack(spacing: 10) {
      Text(monitor.saveStatus).multilineTextAlignment(.center)
      HStack {
        Button("Retry save") { monitor.save() }.buttonStyle(GoButton())
        Button("Leave game") { abandon = true }.padding()
      }
    }.padding().background(ink, in: RoundedRectangle(cornerRadius: 14))
  }

  private var results: some View {
    HStack(spacing: 12) {
      if monitor.saveFailed {
        Text("Scoring paused").foregroundStyle(caution)
      } else if let missed {
        Text(missed).foregroundStyle(caution)
      } else if let stroke = last?.game, turn.flight == nil, !monitor.processing {
        metric("Ball speed", String(format: "%.0f mph", stroke.launch.speed))
        metric("Carry", String(format: "%.0f yd", stroke.carry / 0.9144))
        if state.round?.mode == .course {
          metric("Lie", stroke.lie.capitalized)
          metric("To pin", String(format: "%.0f yd", stroke.remaining / 0.9144))
        } else if state.round?.mode == .closest {
          metric("Landing", stroke.onGreen == true ? "Green" : "Missed")
          metric("To pin", stroke.pinDistance)
        } else {
          metric("Total", String(format: "%.0f yd", stroke.total / 0.9144))
          let side = stroke.signedOffline(at: stroke.first) / 0.9144
          metric("Offline at carry", abs(side) < 0.5 ? "On line" :
            String(format: "%.0f yd ", abs(side)) + (side < 0 ? "L" : "R"))
        }
      } else {
        Text(state.round?.camera.label ?? "Impact").foregroundStyle(quiet)
      }
      Spacer(minLength: 0)
      if shouldWatch && monitor.watching {
        Button { monitor.keepHistory() } label: {
          Label("Keep last 6s", systemImage: "gobackward").frame(minHeight: 44)
        }.disabled(monitor.keeping || monitor.historyError != nil || monitor.captureLocked)
          .accessibilityIdentifier("impactKeepRecent")
      }
      if let shot = last, shot.impactCamera != nil && turn.flight == nil && !monitor.processing {
        Button {
          guard canPause, monitor.pauseForInspection() else { return }
          replay = shot
        } label: {
          Image(systemName: "play.circle").font(.title2).frame(width: 44, height: 44)
        }.disabled(!canPause || monitor.saveFailed)
          .accessibilityLabel("Replay last impact").accessibilityIdentifier("replayLast")
      }
      Button {
        guard canPause, monitor.pauseForInspection() else { return }
        reviewMenu = true
      } label: {
        Label("Review", systemImage: "list.bullet.rectangle").frame(minHeight: 44)
      }.disabled(!canPause || monitor.saveFailed).accessibilityIdentifier("impactGameReview")
    }.font(.footnote.weight(.semibold)).lineLimit(2).minimumScaleFactor(0.7)
      .padding(.horizontal, 14).frame(minHeight: 48)
      .overlay(alignment: .topTrailing) {
        if shouldWatch, let text = monitor.historyError ?? (monitor.historyStatus.isEmpty ? nil : monitor.historyStatus) {
          Text(text).font(.caption.bold()).foregroundStyle(linen).padding(8)
            .background(ink, in: Capsule()).offset(y: -40).allowsHitTesting(false)
        }
      }
  }

  private func metric(_ name: String, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 1) {
      Text(name).foregroundStyle(quiet)
      Text(value).font(.headline.monospacedDigit())
    }.accessibilityElement(children: .combine)
  }

  private var review: some View {
    NavigationStack {
      List {
        if let shot = last {
          if shot.impactCamera == .lead && SavedImpact.hasFrames(for: shot) {
            Button("Swing replay") { menuReplay = shot }
              .accessibilityIdentifier("reviewLeadReplay")
          }
          NavigationLink("Shot data") { ShotInspection(shot: shot, initial: .data) }
          if shot.game != nil {
            NavigationLink("Replay flight") { CourseReplay(shot: shot) }
          }
        }
        NavigationLink("Session shots") { SessionDetail(state: state, round: state.round) }
        NavigationLink("Saved impacts") { ImpactHistory(golferID: state.golferID) }
        ShotDelayMenu()
      }.reviewSurface()
        .navigationTitle("Scoring paused").navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { reviewMenu = false } }
    }.preferredColorScheme(.dark)
  }

  private func start() {
    guard !leaving, !rendererError, !finished, let room = state.round, room.camera.usesBurst else {
      monitor.stop()
      return
    }
    UIApplication.shared.isIdleTimerDisabled = true
    monitor.setSessionID(room.id)
    let feedback = $missed
    monitor.onSavedImpact = { [weak state, weak monitor, weak turn, weak assist] attempt in
      guard let state, let turn, let monitor, let round = state.round, round.id == room.id,
        round.camera == (attempt.burst.close ? .closeTrail : .lead), round.camera == room.camera,
        round.ended == nil, round.checkpoint?.pending == nil,
        attempt.burst.sessionID == room.id, attempt.burst.foam == nil
      else { throw Issue("This swing does not belong to the active turn.") }
      let shot = try state.saveImpact(attempt, in: round)
      guard shot.id == attempt.burst.id, shot.roundID == room.id, shot.impactCamera == room.camera,
        shot.game == nil else { throw Issue("Reopen the game to check this shot.") }
      // A renderer crash during inference can close the request. Persist the
      // attempt, but never forward that shot to a replacement renderer.
      guard turn.waiting else {
        feedback.wrappedValue = "Impact saved · No score"
        return
      }
      let usable = turn.submit(id: shot.id, club: shot.impactGameClub, launch: shot.launchForPlay,
        coefficients: StudyFlight.gameCoefficients(for: shot.rangeFlight))
      if usable {
        monitor.setWatching(false)
      } else if let launch = attempt.launch {
        feedback.wrappedValue = launch.partialSummary
        assist?.launchOnly(shot.id, launch)
      } else {
        feedback.wrappedValue = "No read · Impact saved"
        assist?.noRead(shot.id)
      }
    }
    turn.suspend(scene != .active)
    if scene == .active { monitor.start() }
  }

  private func announceLanding() {
    guard let id = turn.landed(), active, let stroke = state.saved.first(where: { $0.id == id })?.game
    else { return }
    assist.game(stroke)
  }

  private func stop() {
    turn.close()
    countdown.finish(play: false)
    monitor.onSavedImpact = nil
    monitor.setWatching(false)
    monitor.stop()
    UIApplication.shared.isIdleTimerDisabled = false
  }

  private func leaveForSetup() {
    leaving = true
    stop()
    setup()
  }

  private func exit(finish: Bool) {
    do {
      try state.exitImpact(finish: finish)
      leaving = true
      stop()
      done()
    } catch {
      state.notice = error.localizedDescription
    }
  }
}
