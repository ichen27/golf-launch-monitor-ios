import SwiftUI
import WebKit

typealias GameReply = (Any?, String?) -> Void

enum ShotDelay {
  static let key = "SwingScope.shotDisplayDelay"
  static let options = [0, 3, 5, 10, 15, 20]

  static func label(_ seconds: Int) -> String {
    seconds == 0 ? "Instant" : "\(seconds) s"
  }
}

struct ShotDelayMenu: View {
  @AppStorage(ShotDelay.key) private var delay = 0
  var body: some View {
    Menu {
      Picker("Shot display delay", selection: $delay) {
        ForEach(ShotDelay.options, id: \.self) { seconds in
          Text(seconds == 0 ? "Instant" : "\(seconds) seconds").tag(seconds)
        }
      }
    } label: {
      HStack {
        Label("Shot delay", systemImage: "timer")
        Spacer()
        Text(ShotDelay.label(delay)).monospacedDigit().fontWeight(.semibold)
        Image(systemName: "chevron.up.chevron.down").font(.caption2).foregroundStyle(quiet)
      }.font(.headline).frame(minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier("shotDelay")
      .accessibilityLabel("Shot display delay").accessibilityValue(ShotDelay.label(delay))
  }
}

/// Both renderers wait for the saved stroke acknowledgement before starting their flight clock.
@MainActor final class FlightCountdown: ObservableObject {
  @Published private(set) var remaining = 0
  private var timer: Task<Void, Never>?
  private var completion: ((Bool) -> Void)?

  func begin(seconds: Int, completion: @escaping (Bool) -> Void) {
    finish(play: false)
    guard ShotDelay.options.contains(seconds), seconds > 0 else {
      completion(true)
      return
    }
    self.completion = completion
    remaining = seconds
    let start = ContinuousClock.now
    timer = Task { [weak self] in
      for elapsed in 1...seconds {
        do { try await Task.sleep(until: start + .seconds(elapsed), clock: .continuous) } catch {
          return
        }
        guard !Task.isCancelled else { return }
        if elapsed == seconds {
          self?.finish(play: true)
        } else {
          self?.remaining = seconds - elapsed
        }
      }
    }
  }

  func finish(play: Bool) {
    timer?.cancel()
    timer = nil
    let callback = completion
    completion = nil
    remaining = 0
    callback?(play)
  }
}

/// The bridge accepts messages only from the bundled top-level page.
struct CoursePage: UIViewRepresentable {
  let file: URL
  let room: RoundRecord
  let state: Session
  let record: (@escaping GameReply) -> Void
  let automatic: Bool
  let countdown: FlightCountdown
  let watch: (@escaping GameReply) -> Void
  @Binding var loading: Bool
  @Binding var failed: Bool
  @Binding var playerFailed: Bool
  @Binding var saving: Bool
  @Binding var inspecting: Bool
  var swingBusy: Bool
  var mapRequest = 0
  var onLanding: () -> Void = {}
  var onAccepted: (GameStroke) -> Void = { _ in }
  private var demo: Bool { state.demo && !room.camera.usesBurst }
  // A native results strip also owns map inspection while a swing is pending.
  var nativeResults = false
  var beginInspection: () -> Bool = { true }

  final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandlerWithReply {
    var parent: CoursePage
    private var watching = false
    var active = true
    init(_ parent: CoursePage) { self.parent = parent }

    func webView(
      _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
      decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
      decisionHandler(action.request.url == parent.file ? .allow : .cancel)
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
      parent.loading = false
    }
    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { parent.failed = true }
    func webView(
      _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!,
      withError error: Error
    ) { parent.failed = true }

    func userContentController(
      _ controller: WKUserContentController, didReceive message: WKScriptMessage,
      replyHandler: @escaping (Any?, String?) -> Void
    ) {
      if message.name == "swingWatch" {
        guard active, parent.automatic, message.frameInfo.isMainFrame,
          message.webView?.url == parent.file, let command = message.body as? String
        else {
          replyHandler(nil, "Invalid swing request.")
          return
        }
        switch command {
        case "watch":
          watching = true
          parent.watch { [weak self] value, error in
            self?.watching = false
            replyHandler(value, error)
          }
        case "inspect":
          // Keep the pending watch intact, but prohibit scoring while editing.
          // A swing already departing or being committed wins the race.
          let allowed = watching && !parent.swingBusy && !parent.saving
            && parent.state.pendingImpacts == 0 && parent.beginInspection()
          if allowed { parent.inspecting = true }
          replyHandler(allowed, nil)
        case "return":
          parent.inspecting = false
          replyHandler(true, nil)
        case "landed":
          parent.onLanding()
          replyHandler(true, nil)
        default: replyHandler(nil, "Invalid swing request.")
        }
        return
      }
      guard active, message.frameInfo.isMainFrame, message.webView?.url == parent.file, !parent.saving
      else {
        replyHandler(nil, "Invalid session event.")
        return
      }
      guard let json = message.body as? String, json.utf8.count <= 512000,
        let event = try? JSONDecoder().decode(GameEvent.self, from: Data(json.utf8))
      else {
        if parent.nativeResults {
          parent.state.notice = "The game could not read this event. Return to camera setup."
          parent.failed = true
        }
        replyHandler(nil, "Invalid session event.")
        return
      }
      if parent.automatic
        && (event.action == .record || (event.action == .shot && event.shot?.source != .capture))
      {
        replyHandler(nil, "A tracked swing is required.")
        return
      }
      parent.saving = true
      Task { @MainActor in
        defer { parent.saving = false }
        do {
          // A reopened round can send the same capture again to restore the lie.
          let fresh = event.shot.map { stroke in
            stroke.source == .capture && parent.state.saved.first { $0.id == stroke.id }?.game == nil
          } ?? false
          try await parent.state.accept(event, in: parent.room.id)
          if active, parent.automatic, event.action == .shot, fresh, let stroke = event.shot,
            !parent.demo, parent.state.round?.id == parent.room.id {
            parent.onAccepted(stroke)
          }
          if event.action == .record {
            parent.record(replyHandler)
          } else if parent.automatic && event.action == .shot && active {
            let delay = UserDefaults.standard.integer(forKey: ShotDelay.key)
            parent.countdown.begin(seconds: delay) { play in
              if play {
                replyHandler(true, nil)
              } else {
                replyHandler(nil, "Shot saved. Playback interrupted.")
              }
            }
          } else {
            replyHandler(true, nil)
          }
        } catch {
          if active && (parent.automatic || parent.room.camera == .swing || parent.nativeResults) {
            parent.state.notice = error.localizedDescription
            parent.failed = true
          }
          replyHandler(nil, error.localizedDescription)
        }
      }
    }
  }

  func makeCoordinator() -> Coordinator { Coordinator(self) }
  func makeUIView(context: Context) -> GolfSurface {
    let configuration = WKWebViewConfiguration()
    configuration.applicationNameForUserAgent = "SwingScopeCourse"
    let controller = configuration.userContentController
    controller.addScriptMessageHandler(context.coordinator, contentWorld: .page, name: "swingScope")
    if automatic {
      controller.addScriptMessageHandler(
        context.coordinator, contentWorld: .page, name: "swingWatch")
    }
    do {
      let data = try state.initialGameData(room)
      let options = try state.initialGameOptions(room)
      let script =
        "window.swingScopeOptions = \(options); window.swingScopePortrait = \(room.camera == .swing || nativeResults); "
        + "window.swingScopeDemo = \(demo); window.swingScopeAuto = \(automatic); window.swingScopeMode = '\(room.mode.rawValue)'; window.swingScopeSession = "
        + data + ";"
      controller.addUserScript(
        WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    } catch {
      DispatchQueue.main.async {
        failed = true
        state.notice = error.localizedDescription
      }
      return GolfSurface(startPlayer: { _ in nil }) { failed = true }
    }
    let page = WKWebView(frame: .zero, configuration: configuration)
    page.navigationDelegate = context.coordinator
    page.scrollView.contentInsetAdjustmentBehavior = .never
    page.scrollView.bounces = false
    page.isOpaque = false
    return GolfSurface(page: page, file: file) { playerFailed = true }
  }
  static func dismantleUIView(_ surface: GolfSurface, coordinator: Coordinator) {
    coordinator.active = false
    coordinator.parent.countdown.finish(play: false)
    surface.stop()
    guard let view = surface.page else { return }
    view.configuration.userContentController.removeScriptMessageHandler(
      forName: "swingWatch", contentWorld: .page)
    view.configuration.userContentController.removeScriptMessageHandler(
      forName: "swingScope", contentWorld: .page)
  }
  func updateUIView(_ view: GolfSurface, context: Context) {
    let openMap = mapRequest != context.coordinator.parent.mapRequest
    context.coordinator.parent = self
    if openMap && !loading && !failed && !playerFailed && !swingBusy {
      view.page?.evaluateJavaScript("window.dimpleOpenMap?.()", completionHandler: nil)
    }
  }
}

struct CourseView: View {
  @ObservedObject var state: Session
  let resource: String
  @StateObject private var countdown = FlightCountdown()
  @StateObject private var assist = HandsFree()
  @State private var awaitingLanding: GameStroke?
  @AppStorage(ShotDelay.key) private var delay = 0
  @State private var editingDelay = false
  @State private var loading = true
  @State private var failed = false
  @State private var playerFailed = false
  @State private var saving = false
  @State private var menu = false
  @State private var library = false
  @State private var replay: Shot?
  @State private var recording = false
  @State private var reply: GameReply?
  @State private var captured: Shot?
  @Environment(\.scenePhase) private var scene
  @State private var started = false
  @State private var automatic = false
  @State private var pendingWatch: GameReply?
  @State private var samplePlayed = false
  @State private var inspectingMap = false
  @State private var hint = ""
  private var live: Bool {
    started && automatic && !state.demo && scene == .active && state.round != nil
      && state.round?.ended == nil && !state.alignmentLost && !loading && !failed && !playerFailed
      && !menu && !editingDelay && !library && !inspectingMap && !recording && replay == nil && state.notice == nil
  }
  private var canSelect: Bool {
    pendingWatch != nil && state.automatic && !state.busy && !saving && !state.savingHistory
      && (state.locatingBall || state.readyToSwing)
  }
  var body: some View {
    Group {
      if started {
        game
      } else {
        RecorderView(
          state: state,
          startGame: { enabled in
            guard state.startHorizontal(preview: state.demo) else {
              state.phase = .setup
              return
            }
            loading = true
            automatic = enabled
            samplePlayed = false
            state.alignmentLost = false
            started = true
          })
      }
    }
    .onChange(of: started) { _, playing in
      UIApplication.shared.isIdleTimerDisabled = playing && automatic && !state.demo
    }
    .onChange(of: state.alignmentLost) { _, lost in
      if lost && started && automatic { resetCamera() }
    }
    .onChange(of: scene) { _, phase in
      if started && automatic && phase == .background { resetCamera() }
    }
    .onDisappear {
      guard replay == nil, !library else { return }
      UIApplication.shared.isIdleTimerDisabled = false
      cancelWatch()
      state.leave()
    }
  }
  private var game: some View {
    ZStack(alignment: .topTrailing) {
      ink.ignoresSafeArea()
      if playerFailed {
        PlayerUnavailable()
      } else if let room = state.round,
        let file = Bundle.main.url(forResource: resource, withExtension: "html"), !failed
      {
        CoursePage(
          file: file, room: room, state: state,
          record: { callback in
            reply = callback
            captured = nil
            recording = true
          }, automatic: automatic, countdown: countdown,
          watch: { callback in
            guard pendingWatch == nil else {
              callback(nil, "Already watching.")
              return
            }
            announceLanding() // A skipped flight may advance directly to the next ball.
            pendingWatch = callback
            if !state.demo || !samplePlayed { listen() }
          }, loading: $loading, failed: $failed, playerFailed: $playerFailed, saving: $saving,
          inspecting: $inspectingMap, swingBusy: state.busy || state.savingHistory || state.pendingImpacts > 0, onLanding: announceLanding,
          onAccepted: { if live { awaitingLanding = $0 } }
        ).id(room.id).ignoresSafeArea()
          .allowsHitTesting(!state.showDetection && countdown.remaining == 0)
          .accessibilityHidden(state.showDetection || countdown.remaining > 0)
      } else {
        VStack(spacing: 14) {
          Text("The map could not load.")
          if failed { Button("Try again") { failed = false } }
        }.frame(maxWidth: .infinity, maxHeight: .infinity)
      }
      if state.round?.previewSession == true {
        Text("Preview · separate session").font(.caption.bold()).padding(6)
          .background(.black.opacity(0.75), in: Capsule()).foregroundStyle(.white)
          .frame(maxWidth: .infinity, alignment: .center).allowsHitTesting(false)
      }
      if loading && !failed && !playerFailed {
        ProgressView("Preparing \(state.round?.title ?? "game")")
          .tint(accent).foregroundStyle(linen)
          .frame(maxWidth: .infinity, maxHeight: .infinity)
          .background(backdrop).ignoresSafeArea()
      }
      if automatic && pendingWatch != nil && !state.demo && !loading && !failed {
        if state.showDetection {
          LivePlacementView(state: state).ignoresSafeArea().transition(.opacity)
        }
        if !state.busy, state.locatingBall || state.readyToSwing {
          HStack(spacing: 8) {
            ClubMenu(state: state)
            if state.readyToSwing {
              Button {
                state.inspectCamera.toggle()
              } label: {
                Image(systemName: state.inspectCamera ? "eye.slash" : "camera.viewfinder")
                  .font(.headline).frame(width: 44, height: 44).frost()
              }.foregroundStyle(linen).accessibilityLabel(
                state.inspectCamera ? "Show game" : "Show live detection"
              )
            }
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
          .padding(.leading, 12).padding(.bottom, state.showDetection ? 12 : 66)
        }
        if state.automatic {
          Button { state.saveLastSwing() } label: {
            Label("Keep last 6s", systemImage: "gobackward")
              .font(.caption.bold()).padding(.horizontal, 12).frame(height: 44).frost()
          }.disabled(state.savingHistory).foregroundStyle(linen)
            .accessibilityIdentifier("saveLastSwing")
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .padding(.leading, 12).padding(.top, 65)
        }
      }
      if automatic && !state.demo && !loading && !failed && !playerFailed && state.round?.ended == nil {
        HandsFreeButton(assist: assist).frost()
          .padding(.top, 8).padding(.trailing, 60)
      }
      if automatic && pendingWatch != nil {
        HStack(spacing: 8) {
          let ready = !state.busy && (state.readyToSwing || state.demo && hint.isEmpty)
          Image(systemName: ready ? "checkmark.circle.fill" : "scope")
            .font(.headline).foregroundStyle(ready ? accent : caution)
          if state.busy {
            Text(state.captureMessage.isEmpty ? "Reading flight" : state.captureMessage)
          } else if state.demo && samplePlayed {
            Button(hint.isEmpty ? "Next example" : hint + " · retry") { listen() }
              .accessibilityIdentifier("nextExample")
          } else {
            VStack(spacing: 1) {
              Text(
                state.locatingBall && !hint.isEmpty && state.candidate == nil
                  ? hint + " · Place ball" : (state.locatingBall ? state.placementHint : state.swingStatus))
              if !state.captureMessage.isEmpty {
                Text(state.captureMessage).font(.caption)
              }
            }
          }
        }.font(.subheadline.bold()).foregroundStyle(linen)
          .lineLimit(2).minimumScaleFactor(0.8)
          .padding(.horizontal, 18).frame(minHeight: 44)
          .frost()
          .padding(.horizontal, state.showDetection ? 150 : 176)
          .frame(
            maxWidth: .infinity, maxHeight: .infinity,
            alignment: state.showDetection ? .top : .bottom
          )
          .padding(.top, state.showDetection ? 12 : 0)
          .padding(.bottom, state.showDetection ? 0 : 10)
      }
      if automatic, pendingWatch != nil, !loading, !failed, !saving, !state.busy,
        let last = state.currentShots.first, last.hasMovie || last.game != nil
      {
        Button {
          replay = last
        } label: {
          Label("Replay last", systemImage: "play.fill")
            .font(.subheadline.weight(.semibold)).foregroundStyle(linen)
            .padding(.horizontal, 18).frame(height: 44).frost()
        }.accessibilityIdentifier("replayLast")
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
          .padding(.trailing, 12).padding(.bottom, 10)
      }
      if countdown.remaining > 0 {
        HStack(spacing: 14) {
          ZStack {
            Circle().stroke(linen.opacity(0.18), lineWidth: 4)
            Circle().trim(from: 0, to: min(1, Double(countdown.remaining) / Double(max(1, delay))))
              .stroke(accent, style: StrokeStyle(lineWidth: 4, lineCap: .round))
              .rotationEffect(.degrees(-90))
            Text("\(countdown.remaining)").font(.title2.bold()).monospacedDigit()
          }.frame(width: 48, height: 48).accessibilityHidden(true)
          VStack(alignment: .leading, spacing: 1) {
            Text("Shot saved").font(.headline)
            Text("Playing in \(countdown.remaining) s").font(.subheadline).monospacedDigit()
              .foregroundStyle(quiet)
          }.padding(.trailing, 10)
          Button("Play now") { countdown.finish(play: true) }
            .buttonStyle(GoButton()).fixedSize().accessibilityIdentifier("playNow")
        }.padding(.leading, 12).padding(.trailing, 10).frame(height: 68).frost()
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .padding(.bottom, 16)
      } else {
        Button {
          menu = true
        } label: {
          Group {
            if saving { ProgressView() } else { Image(systemName: "ellipsis").font(.headline) }
          }.frame(width: 44, height: 44).frost()
        }.disabled(saving || state.busy).foregroundStyle(linen).accessibilityLabel("Round menu")
          .accessibilityIdentifier("roundMenu")
          .padding(.top, 8).padding(.trailing, 8)
      }
    }
    .animation(.easeInOut(duration: 0.28), value: state.showDetection)
    .statusBarHidden().persistentSystemOverlays(.hidden)
    .handsFree(assist, active: live, canSelect: canSelect, club: state.reference.club,
      ready: canSelect && state.readyToSwing) { state.selectDetectedClub($0) }
    .onChange(of: live) { _, active in
      if !active { awaitingLanding = nil }
    }
    .onChange(of: menu || editingDelay || library || replay != nil || inspectingMap) { _, paused in
      guard automatic, pendingWatch != nil, !state.busy else { return }
      if paused { state.disarm("play paused") } else if !state.demo { listen() }
    }
    .onChange(of: playerFailed) { _, lost in
      if lost {
        cancelWatch()
        state.leave()
        UIApplication.shared.isIdleTimerDisabled = false
      }
    }
    .onChange(of: failed) { _, lost in
      if lost { cancelWatch() }
    }
    .accessibilityHidden(menu)
    .overlay {
      if menu {
        LandscapePause(title: state.round?.title ?? "Round", presented: $menu) {
          if let last = state.currentShots.first, last.hasMovie || last.game != nil {
            Button("Replay last shot", systemImage: "gobackward") { replay = last; menu = false }
          }
          Button("Review shots", systemImage: "list.bullet") { library = true; menu = false }
          if automatic {
            Button("Shot delay · " + ShotDelay.label(delay), systemImage: "timer") {
              editingDelay = true
              menu = false
            }
          }
          Button("Camera setup", systemImage: "slider.horizontal.3") { menu = false; resetCamera() }
          Button("Save & exit") { menu = false; state.closeGame(finish: false) }
          Button(state.round?.mode == .course ? "Finish round" : "Finish session") {
            menu = false
            state.closeGame(finish: true)
          }
        }
      }
    }
    .accessibilityHidden(editingDelay)
    .overlay {
      if editingDelay {
        ZStack {
          ink.opacity(0.5).ignoresSafeArea().onTapGesture { editingDelay = false }
          VStack(alignment: .leading, spacing: 12) {
            HStack {
              Text("Shot delay").font(.title.bold())
              Spacer()
              Button {
                editingDelay = false
              } label: {
                Image(systemName: "xmark").font(.footnote.bold()).frame(width: 36, height: 36)
                  .background(linen.opacity(0.1), in: Circle()).frame(width: 44, height: 44)
              }.foregroundStyle(linen).accessibilityLabel("Close delay settings")
            }
            Text("Time to walk back before the shot plays.")
              .font(.subheadline).foregroundStyle(quiet)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 3)) {
              ForEach(ShotDelay.options, id: \.self) { seconds in
                Button {
                  delay = seconds
                  editingDelay = false
                } label: {
                  Text(ShotDelay.label(seconds)).monospacedDigit().fontWeight(.semibold)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .foregroundStyle(delay == seconds ? ink : linen)
                    .background(delay == seconds ? accent : linen.opacity(0.1), in: Capsule())
                    .contentShape(Capsule())
                }.buttonStyle(.plain)
                  .accessibilityLabel(seconds == 0 ? "Instant" : "\(seconds) seconds")
                  .accessibilityAddTraits(delay == seconds ? .isSelected : [])
              }
            }
          }.padding(.horizontal, 22).padding(.top, 14).padding(.bottom, 20).frame(maxWidth: 440)
            .frost(radius: 30, tint: ink.opacity(0.62))
        }
      }
    }
    .fullScreenCover(item: $replay) { ShotReplay(shot: $0) }
    .sheet(isPresented: $library) {
      NavigationStack { SessionDetail(state: state, round: state.round) }
    }
    .fullScreenCover(isPresented: $recording, onDismiss: sendCapture) {
      RecorderView(
        state: state,
        courseReturn: { shot in
          captured = shot
          recording = false
        })
    }
    .alert(
      Brand.name,
      isPresented: Binding(
        get: { !recording && state.notice != nil }, set: { if !$0 { state.notice = nil } })
    ) {
      Button("OK") {}
    } message: {
      Text(state.notice ?? "")
    }
  }
  private func announceLanding() {
    guard let stroke = awaitingLanding else { return }
    awaitingLanding = nil
    if live { assist.game(stroke) }
  }
  private func cancelWatch() {
    awaitingLanding = nil
    countdown.finish(play: false)
    state.disarm("watch cancelled")
    pendingWatch?(NSNull(), nil)
    pendingWatch = nil
  }
  private func resetCamera() {
    cancelWatch()
    state.leave()
    state.phase = .setup
    inspectingMap = false
    failed = false
    playerFailed = false
    started = false
    hint = ""
  }
  private func listen(previous: String = "") {
    guard started, automatic, pendingWatch != nil, !menu, !editingDelay, !library, !inspectingMap, replay == nil,
      !state.busy
    else { return }
    hint = previous
    state.watchSwing { shot in
      if state.demo { samplePlayed = true }
      guard let launch = shot.launchForPlay, launch.valid else {
        let report = live && shot.error == nil && shot.sourceSignal?.reviewOnly != true
        if shot.error != nil {
          hint = "Check recording"
        } else if let ball = shot.analysis?.launch {
          hint = ball.partialSummary
          if report { assist.launchOnly(shot.id, ball) }
        } else {
          hint = "No read · shot saved"
          if report { assist.noRead(shot.id) }
        }
        return
      }
      let callback = pendingWatch
      pendingWatch = nil
      callback?(payload(shot, launch), nil)
    }
  }
  private func payload(_ shot: Shot, _ l: GameLaunch) -> Any {
    guard let coefficients = StudyFlight.gameCoefficients(for: shot.rangeFlight) else {
      state.notice = "Flight profile unavailable. Shot saved without a score."
      return NSNull()
    }
    return [
      "id": shot.id.uuidString, "club": shot.reference.club, "speed": l.speed,
      "aero": coefficients,
      "loft": l.loft, "direction": l.direction, "spin": l.spin, "axis": l.axis,
    ] as [String: Any]
  }
  private func sendCapture() {
    defer {
      reply = nil
      captured = nil
    }
    guard let captured else {
      reply?(NSNull(), nil)
      return
    }
    guard let l = captured.launchForPlay, l.valid else {
      if captured.calibration.foam != nil, captured.analysis?.launch != nil {
        state.notice = captured.status + ". Shot saved. Your lie is unchanged."
      } else {
        state.notice =
          "Shot saved. A complete launch and spin reading is needed to play it. Your lie is unchanged."
      }
      reply?(NSNull(), nil)
      return
    }
    reply?(payload(captured, l), nil)
  }
}
