import SwiftUI

/// The slider covers common changes quickly. The stepper allows 1 mm adjustments.
struct PortraitTeeControl: View {
  @Binding var height: Int

  var body: some View {
    VStack(spacing: 2) {
      Stepper("Tee height · \(height) mm", value: $height, in: PortraitGeometry.teeRange)
        .accessibilityIdentifier("portraitTeeHeight")
      Slider(
        value: Binding(get: { Double(height) }, set: { height = Int($0.rounded()) }),
        in: 0...Double(PortraitGeometry.teeRange.upperBound), step: 1
      )
      .accessibilityLabel("Tee height in millimeters")
    }
  }
}

struct PortraitPlayView: View {
  @Environment(\.golfBag) private var bag
  @ObservedObject var play: PortraitPlay
  @ObservedObject var recorder: FullSwingRecorder
  @ObservedObject var countdown: FlightCountdown
  @ObservedObject var session: Session
  let leave: () -> Void
  @StateObject private var assist = HandsFree()
  @State private var loading = true
  @State private var failed = false
  @State private var unavailable = false
  @State private var end = false
  @State private var surface = PortraitSurface.automatic
  @State private var followingBall = false
  @State private var mapRequest = 0
  @State private var showMenu = false
  @State private var reviewShots = false
  @State private var reviewClips = [FullSwingClip]()
  @State private var replayShot: Shot?
  @State private var replayClip: FullSwingClip?
  @State private var resultID: UUID?
  @State private var inspection: Inspection?
  @State private var lastGameShot: Shot?

  private enum Inspection: Identifiable {
    case shot(Shot, ShotInspection.Page)
    case clip(FullSwingClip)
    var id: UUID {
      switch self {
      case .shot(let shot, _): return shot.id
      case .clip(let clip): return clip.id
      }
    }
  }

  init(play: PortraitPlay, recorder: FullSwingRecorder, leave: @escaping () -> Void) {
    self.play = play
    self.recorder = recorder
    self.countdown = play.countdown
    self.session = play.session
    self.leave = leave
  }

  private var finished: Bool { session.round?.ended != nil }
  private var awaitingChoice: Bool { session.round?.checkpoint?.pending != nil }
  private var practice: Bool { play.mode == .practice }
  private var lab: Bool { play.mode == .shotLab }
  private var mostRecent: Shot? { lab ? play.latestLabShot : lastGameShot }
  private var rendererError: Bool { play.mode.rendersGame && (failed || unavailable || resource == nil) }
  private var inFlight: Bool { play.flightID != nil || countdown.remaining > 0 }
  private var finishing: Bool { play.finishingSwing || play.checking || inFlight }
  private var ready: Bool {
    play.armed && play.canPlay && play.captureFailure == nil && !finished && !rendererError
      && (!play.mode.rendersGame || !loading)
      && !awaitingChoice && !inFlight
  }
  private var resource: URL? {
    guard let map = session.round?.map, case .web(let file) = map.renderer else { return nil }
    return Bundle.main.url(forResource: file, withExtension: "html")
  }
  private var focus: PortraitFocus {
    .resolve(
      available: play.mode.rendersGame && !rendererError && !loading, ready: ready,
      inFlight: inFlight || play.reservation != nil || play.checking,
      result: resultID != nil, awaitingChoice: awaitingChoice)
  }
  private var gameVisible: Bool {
    play.mode.rendersGame
      && surface.showsGame(
        followingBall: followingBall, inspectingMap: play.inspecting, finished: finished)
  }
  private var title: String {
    if finished { return "Round complete" }
    if let round = session.round, round.mode == .course { return "Hole \(round.currentHole)" }
    return practice ? "Record only" : play.mode.rawValue
  }
  private var prompt: String {
    if let problem = play.problem { return problem }
    if rendererError { return "Game unavailable · Change setup to retry" }
    if finished { return "Round saved" }
    if play.paused { return "Paused" }
    if inFlight { return countdown.remaining > 0 ? "Shot saved" : "Shot playback" }
    if awaitingChoice { return gameVisible ? "Review shot" : "Open Game to review shot" }
    if let failure = play.captureFailure { return "Save failed · " + failure }
    if recorder.club.isEmpty { return "Choose your first club" }
    if ready { return "Ready to swing" }
    if play.checking || play.reservation != nil || play.saving > 0 { return play.message }
    if play.mode.rendersGame && (loading || !play.pending) { return "Getting ready…" }
    if let id = play.missedID {
      if let result = PortraitLibrary.shared.results[id], result.launchOnly {
        if let latest = play.latest, result.reviewSpin(latest) != nil { return play.feedback }
        return "Ball tracked · No score"
      }
      return lab || play.feedback.isEmpty ? "Video saved · Try again" : play.feedback
    }
    if resultID != nil { return "Shot complete" }
    return play.message
  }

  var body: some View {
    VStack(spacing: 0) {
      header
      ZStack {
        if lab {
          LabDashboard(
            shot: play.displayedLabShot, noRead: play.missedID == nil ? nil : play.feedback
          ) { camera }
        } else {
          if !practice { game }
          if !gameVisible { camera }
          if countdown.remaining > 0 {
            Button("Play now · \(countdown.remaining) s") { countdown.finish(play: true) }
              .buttonStyle(GoButton()).fixedSize().accessibilityIdentifier("playNow")
          }
        }
      }
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .clipped()
      .overlay(alignment: .bottom) {
        if let status = play.keepStatus {
          Text(status).font(.footnote.weight(.semibold)).foregroundStyle(.white)
            .padding(12).background(.black.opacity(0.8), in: RoundedRectangle(cornerRadius: 14))
            .padding(12).allowsHitTesting(false)
            .task(id: status) {
              do { try await Task.sleep(for: .seconds(4)) } catch { return }
              play.keepStatus = nil
            }
        }
      }
      footer
    }
    .background(ink.ignoresSafeArea()).tint(accent).foregroundStyle(linen)
    .handsFree(
      assist, active: !finished && !play.paused && !rendererError && !end,
      canSelect: play.active && play.canPlay && !finishing && !awaitingChoice,
      club: recorder.club, ready: ready
    ) { name in
      guard play.canPlay, !finishing, !awaitingChoice else { return false }
      play.changeClub(name, recorder: recorder)
      return recorder.club == name
    }
    .onAppear {
      UIApplication.shared.isIdleTimerDisabled = true
      if play.mode.rendersGame {
        lastGameShot = session.currentShots.first { $0.game != nil && $0.game?.mulligan != true }
      }
    }
    .onDisappear {
      UIApplication.shared.isIdleTimerDisabled = false
    }
    .onChange(of: rendererError, initial: true) { _, error in
      play.rendererFailed = error
      if error {
        play.landed()
        play.inspecting = false
      }
    }
    .onChange(of: play.paused) { _, paused in
      if !paused { play.recheckBall(recorder) }
    }
    .onChange(of: play.checking) { _, checking in
      if checking { assist.silence() }
    }
    .onChange(of: play.captureFailure) { _, failure in
      if failure != nil { assist.error() }
    }
    .onChange(of: play.missedID) { _, id in
      guard let id, !play.paused, !inFlight else { return }
      if PortraitLibrary.shared.results[id]?.launchOnly == true {
        assist.launchOnly(id, nil)
      } else {
        assist.noRead(id)
      }
    }
    .onChange(of: play.reading?.id) { _, _ in
      if practice, let reading = play.reading {
        assist.result(id: reading.id, carry: reading.carry, side: reading.side)
      }
    }
    .onChange(of: play.displayedLabShot?.id) { _, _ in
      if let shot = play.displayedLabShot { assist.shot(shot) }
    }
    .onChange(of: recorder.club) { _, _ in
      resultID = nil
    }
    .onChange(of: play.reservation) { _, id in
      if id != nil { resultID = nil }
    }
    .onChange(of: session.round?.checkpoint?.pending) { prior, current in
      guard current == nil, let prior, mostRecent?.id == prior,
        session.saved.first(where: { $0.id == prior })?.game?.mulligan == true
      else { return }
      resultID = nil
      lastGameShot = session.currentShots.first { $0.game != nil && $0.game?.mulligan != true }
    }
    .onChange(of: play.pending) { _, waiting in
      if waiting && play.flightID != nil { landed() }
    }
    .task(id: focus) {
      switch focus {
      case .camera: followingBall = false
      case .game: followingBall = true
      case .waitForBall:
        // Clear Ready immediately. Keep the scene steady for a brief occlusion.
        guard followingBall else { return }
        do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
        if !Task.isCancelled { followingBall = false }
      }
    }
    .task(id: resultID) {
      guard resultID != nil else { return }
      do { try await Task.sleep(for: .seconds(4)) } catch { return }
      if !Task.isCancelled { resultID = nil }
    }
    .sheet(item: $inspection, onDismiss: { play.reviewing = false }) { item in
      Group {
        switch item {
        case .shot(let shot, let page): ShotInspection(shot: shot, initial: page)
        case .clip(let clip): ShotReplay(clip: clip)
        }
      }.safeAreaInset(edge: .bottom) {
        Label(lab ? "Shot analysis paused" : "Scoring paused", systemImage: "pause.fill")
          .font(.caption.weight(.medium)).foregroundStyle(quiet).padding(8)
          .frame(maxWidth: .infinity).background(ink)
      }.preferredColorScheme(.dark)
    }
    .sheet(isPresented: $showMenu, onDismiss: { play.reviewing = false }) {
      sessionMenu
    }
    .alert(
      "Dimple",
      isPresented: Binding(get: { session.notice != nil }, set: { if !$0 { session.notice = nil } })
    ) {
      Button("OK") {}
    } message: {
      Text(session.notice ?? "")
    }
  }

  private var header: some View {
    HStack(spacing: 0) {
      Text(title).font(.title2.bold()).tracking(-0.5).lineLimit(1).minimumScaleFactor(0.7)
      Spacer(minLength: 0)
      if finished {
        Button("Done") {
          play.pause(recorder)
          leave()
        }.frame(minHeight: 44)
      }
      if !finished {
        HandsFreeButton(assist: assist)
        Button {
          play.keepRecent()
        } label: {
          Image(systemName: play.keeping ? "hourglass" : "gobackward")
            .frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityLabel(play.keeping ? "Saving…" : "Keep last 6s")
        .accessibilityHint("Save up to six seconds of recent video in Clips without scoring.")
        .accessibilityIdentifier("portraitKeepRecent")
        .disabled(play.keeping || play.paused)
      }
      views
      if !finished {
        Button {
          guard !finishing && !play.paused else { return }
          // Use the same fresh-lock requirement as inspecting a shot.
          play.reviewing = true
          showMenu = true
        } label: {
          Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
        }.disabled(finishing || play.inspecting)
          .accessibilityLabel("Session menu").accessibilityIdentifier("portraitSessionMenu")
      }
    }.buttonStyle(.plain).padding(.leading, 20).padding(.trailing, 8).padding(.vertical, 4)
  }

  private var sessionMenu: some View {
    VStack(spacing: 0) {
      ScrollView {
        VStack(alignment: .leading, spacing: 0) {
          HStack {
            Text(title).font(.largeTitle.bold()).tracking(-1)
            Spacer()
            Circle().fill(accent).frame(width: 10, height: 10)
            Text("Paused").font(.subheadline)
          }
          Text("\(play.count) saved · \(play.reads) read" + (recorder.club.isEmpty ? "" : " · " + recorder.club))
            .font(.subheadline).foregroundStyle(quiet).padding(.bottom, 18)
          Divider()
          if let shot = mostRecent, shot.hasMovie {
            menuRow("Replay last shot", icon: "gobackward") { replayShot = shot }
          } else if let clip = play.latest {
            menuRow("Replay last clip", icon: "gobackward") { replayClip = clip }
          }
          if let clip = play.lastReview {
            menuRow("Replay latest review video", icon: "film") { replayClip = clip }
          }
          if session.round != nil {
            menuRow("Review shots", icon: "list.bullet") { reviewShots = true }
          }
          if play.mode.rendersGame {
            ShotDelayMenu().frame(minHeight: 54)
            Divider()
          }
          menuRow("Change setup", icon: "slider.horizontal.3") { play.pause(recorder) }
          if !practice {
            menuRow("Save and exit") {
              play.pause(recorder)
              leave()
            }
          }
          menuRow("End session") { end = true }
            .disabled(awaitingChoice)
          if awaitingChoice {
            Text("Review the pending shot before ending the session.").font(.footnote).foregroundStyle(quiet)
          }
        }.padding(.top, 28)
      }.scrollBounceBehavior(.basedOnSize)
      Button("Resume") { showMenu = false }.buttonStyle(GoButton())
        .accessibilityIdentifier("resumePlay").padding(.vertical, 14)
    }.padding(.horizontal, 22).foregroundStyle(linen).tint(accent)
      .presentationDetents([.fraction(0.72), .large]).presentationDragIndicator(.visible)
      .presentationBackground(ink).preferredColorScheme(.dark)
      .sheet(isPresented: $reviewShots) {
        NavigationStack {
          SessionDetail(state: session, round: session.round, recordings: reviewClips)
        }.preferredColorScheme(.dark)
          .task(id: session.round?.id) {
            guard let id = session.round?.id else { return }
            let owner = session.golferID
            let clips = await Task.detached(priority: .userInitiated) {
              FullSwingClip.recent(for: owner).filter { $0.automatic?.session == id }
            }.value
            if !Task.isCancelled { reviewClips = clips }
          }
      }
      .sheet(item: $replayShot) { ShotReplay(shot: $0) }
      .sheet(item: $replayClip) { ShotReplay(clip: $0) }
      .confirmationDialog("End this session?", isPresented: $end, titleVisibility: .visible) {
        Button("End session", role: .destructive) {
          guard !finishing && !awaitingChoice else { return }
          play.pause(recorder, finish: true)
          if let notice = session.notice { recorder.markFailure(notice) } else { leave() }
        }
        Button("Keep going", role: .cancel) {}
      }
  }

  private func menuRow(_ title: String, icon: String? = nil, action: @escaping () -> Void) -> some View {
    VStack(spacing: 0) {
      Button(action: action) {
        HStack(spacing: 14) {
          if let icon { Image(systemName: icon).frame(width: 22) }
          Text(title).font(.headline)
          Spacer()
          Image(systemName: "chevron.right").font(.subheadline).foregroundStyle(quiet)
        }.frame(minHeight: 54).contentShape(Rectangle())
      }.buttonStyle(.plain)
      Divider()
    }
  }

  private var views: some View {
    Menu {
      if play.mode.rendersGame {
        Button {
          guard play.canPlay && !finishing && !awaitingChoice && !rendererError else { return }
          mapRequest += 1
        } label: {
          Label("Map", systemImage: "map")
        }
        .disabled(!play.canPlay || finishing || loading || rendererError || awaitingChoice)
      }
      if let shot = mostRecent {
        Section("Shot \(shot.sequence ?? 1) · \(shot.reference.club)") {
          Button {
            inspect(.shot(shot, .impact))
          } label: {
            Label("Impact", systemImage: "scope")
          }
          Button {
            inspect(.shot(shot, .data))
          } label: {
            Label("Data", systemImage: "chart.bar")
          }
          Button {
            inspect(.shot(shot, .replay))
          } label: {
            Label("Replay", systemImage: "play.circle")
          }
          .disabled(!shot.hasMovie)
        }
      }
      if let clip = play.latest, clip.id != mostRecent?.id {
        Button {
          inspect(.clip(clip))
        } label: {
          Label("Last clip", systemImage: "film")
        }
      } else if mostRecent == nil && play.lastKept == nil && play.lastReview == nil {
        Text("Swing to see Impact, Data and Replay.")
      }
      if let clip = play.lastReview {
        Button {
          inspect(.clip(clip))
        } label: {
          Label("Latest review video", systemImage: "film")
        }
      }
      if let clip = play.lastKept {
        Button {
          inspect(.clip(clip))
        } label: {
          Label("Last kept video", systemImage: "film")
        }
      }
    } label: {
      Image(systemName: "square.grid.2x2").frame(width: 44, height: 44)
    }.accessibilityLabel("Views").accessibilityIdentifier("portraitViews")
      .disabled(finishing || play.inspecting)
  }

  private func inspect(_ item: Inspection) {
    guard !finishing && !play.paused else { return }
    play.reviewing = true
    inspection = item
  }

  @ViewBuilder private var game: some View {
    if let room = session.round, let file = resource, !rendererError {
      // Always mount one renderer. Hiding the game must not dismiss its watch,
      // interrupt a flight or allocate another camera/Unity player.
      CoursePage(
        file: file, room: room, state: session,
        record: { $0(nil, "Use a live swing.") }, automatic: true,
        countdown: countdown, watch: { play.watch($0) },
        loading: $loading, failed: $failed, playerFailed: $unavailable,
        saving: $play.committing, inspecting: $play.inspecting,
        swingBusy: finishing || play.reviewing, mapRequest: mapRequest, onLanding: landed
      )
      .id(room.id)
      .allowsHitTesting(gameVisible && !finishing && !play.reviewing)
      .accessibilityHidden(!gameVisible)
      if loading && gameVisible {
        ProgressView("Loading game…").tint(accent)
      }
    } else {
      Text("Game unavailable. Choose Change setup to try again.")
        .multilineTextAlignment(.center).padding()
    }
  }

  private var camera: some View {
    Color.black.overlay {
      if let frame = recorder.preview {
        Image(decorative: frame, scale: 1, orientation: .right).resizable()
          .aspectRatio(9.0 / 16, contentMode: .fit)
          .overlay {
            if let zone = play.zone {
              PortraitZoneGuide(recorder: recorder, zone: zone, locked: ready, liveBall: play.restingBall)
            } else if let mark = recorder.marks.first {
              GeometryReader { geo in
                Circle().stroke(ready ? Color.green : .white, lineWidth: 2)
                  .frame(width: 24, height: 24)
                  .position(x: mark.x * geo.size.width, y: mark.y * geo.size.height)
              }
            }
          }
      }
    }
    .overlay(alignment: .topLeading) {
      if !ready && !finishing && !awaitingChoice && !rendererError && !play.paused
        && play.displayedLabShot == nil
      {
        Text(play.zone == nil ? "Place the ball on the mark" : "Place one ball in the box")
          .font(.footnote.weight(.semibold)).foregroundStyle(.white)
          .padding(.horizontal, 12).padding(.vertical, 9)
          .background(.black.opacity(0.72), in: RoundedRectangle(cornerRadius: 14))
          .padding(14)
      }
    }
    .accessibilityElement(children: .contain)
    .accessibilityIdentifier("portraitCamera")
  }

  private var footer: some View {
    VStack(spacing: 4) {
      Divider()
      HStack(spacing: 7) {
        Circle().fill(ready ? accent : (play.captureFailure == nil ? quiet : caution))
          .frame(width: 8, height: 8)
        Text(prompt).font(.subheadline.weight(.semibold)).lineLimit(3).minimumScaleFactor(0.8)
          .accessibilityIdentifier("portraitWatchStatus")
          .accessibilityValue("Auto · \(play.count) saved · \(play.reads) read")
        Spacer(minLength: 0)
        if !finished { clubMenu }
      }.frame(minHeight: 44)
      if play.armed, play.zone != nil {
        let mm = play.estimatedTee ?? recorder.teeMM
        let position = mm == 0 ? "On mat" : "Tee · ~\(mm) mm"
        Text(position + (play.estimatedTee == nil ? " (assumed)" : " (estimated)"))
          .font(.caption).foregroundStyle(quiet)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      if recorder.useFoam {
        Text(recorder.ballLabel + " · Simulated regulation flight").font(.caption).foregroundStyle(quiet)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      if let result = mostRecent?.game, !inFlight, play.missedID == nil, play.reservation == nil,
        resultID == result.id || awaitingChoice || (result.club == recorder.club && gameVisible)
      {
        Divider()
        results(result)
      } else if practice, let reading = play.reading {
        HStack {
          metric("Ball speed", String(format: "%.1f mph", reading.speed))
          metric("Carry", String(format: "%.1f yd", reading.carry))
        }
      }
      if play.mode.rendersGame && !finished {
        Divider()
        HStack(spacing: 0) {
          ForEach(PortraitSurface.allCases, id: \.self) { option in
            Button {
              surface = option
            } label: {
              PlayTab(title: option.rawValue, selected: surface == option)
            }.accessibilityAddTraits(surface == option ? .isSelected : [])
          }
        }.buttonStyle(.plain)
          .disabled(play.inspecting)
      }
    }.padding(.horizontal, 19).padding(.vertical, 9).frame(maxWidth: 620)
  }

  private func landed() {
    guard let id = play.flightID else { return }
    play.landed()
    guard let shot = session.saved.first(where: { $0.id == id && $0.roundID == session.round?.id }),
      let game = shot.game
    else { return }
    lastGameShot = shot
    resultID = id
    assist.game(game)
  }

  private func results(_ shot: GameStroke) -> some View {
    VStack(spacing: 6) {
      if play.mode == .closest, let target = shot.target {
        let strokes = session.currentShots.compactMap(\.game).filter {
          $0.target == target && $0.mulligan != true
        }
        let best = GameStroke.closestByTarget(Array(strokes.reversed()))[target]
        let attempt = max(1, strokes.count)
        let progress = (attempt - 1) % 10 + 1
        HStack {
          Text("Set \((attempt - 1) / 10 + 1) · Shot \(progress) of 10").font(.subheadline.bold())
          Spacer()
          Text(String(format: "%.0f yd target", target)).foregroundStyle(quiet)
        }
        HStack {
          metric(shot.onGreen == true ? "From pin" : "From pin · Miss", shot.pinDistance)
          metric("Best on green", best?.pinDistance ?? "—")
        }
        HStack(spacing: 6) {
          ForEach(1...10, id: \.self) { index in
            Capsule().fill(index == progress ? accent : (index < progress ? linen : raised))
              .frame(height: 5)
          }
        }.accessibilityHidden(true)
      } else {
        HStack {
          metric("Carry", String(format: "%.0f yd", shot.carry / 0.9144))
          if play.mode == .course {
            metric("Lie", shot.lie.capitalized)
            metric("To pin", String(format: "%.0f yd", shot.remaining / 0.9144))
          } else {
            metric("Total", String(format: "%.0f yd", shot.total / 0.9144))
            metric("Ball speed", String(format: "%.0f mph", shot.launch.speed))
          }
        }
      }
    }.padding(.vertical, 6)
  }

  private func metric(_ label: String, _ reading: String) -> some View {
    VStack(alignment: .leading, spacing: 2) {
      let parts = reading.split(separator: " ", maxSplits: 1)
      HStack(alignment: .firstTextBaseline, spacing: 3) {
        Text(parts.first.map(String.init) ?? "—").font(.title.bold().monospacedDigit())
        if parts.count == 2 { Text(parts[1]).font(.subheadline.bold()) }
      }
      Text(label).font(.caption).foregroundStyle(quiet)
    }.lineLimit(1).minimumScaleFactor(0.6)
      .frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
  }

  private var clubMenu: some View {
    Menu {
      ForEach(ClubBag.groups(with: bag).reversed(), id: \.title) { group in
        let clubs = group.clubs.filter {
          practice || !recorder.useFoam || PortraitGeometry.clubKey($0) != nil
        }
        if !clubs.isEmpty {
          Section(group.title) {
            ForEach(clubs, id: \.self) { club in
              let next = recorder.selection(for: club)
              let reMark = play.zone == nil && recorder.teeMM != next.teeMM
              let title = club + (next.launchOnly && !recorder.useFoam ? " · Ball only" : "")
                + (reMark ? " · Mark again" : "")
              Button {
                guard !finishing && !play.paused && !awaitingChoice else { return }
                play.changeClub(club, recorder: recorder)
              } label: {
                if next == recorder.selection {
                  Label(title, systemImage: "checkmark")
                } else {
                  Text(title)
                }
              }
            }
          }
        }
      }
    } label: {
      HStack(spacing: 6) {
        Text(recorder.club.isEmpty ? "Club" : recorder.club).font(.subheadline.weight(.semibold))
        Image(systemName: "chevron.down").font(.footnote.weight(.semibold)).foregroundStyle(quiet)
      }.lineLimit(1).minimumScaleFactor(0.8).frame(minHeight: 44).contentShape(Rectangle())
    }
    .disabled(finishing || play.inspecting || awaitingChoice)
    .accessibilityIdentifier("portraitLiveClub")
    .accessibilityLabel("Change club")
    .accessibilityValue(recorder.club)
  }
}
