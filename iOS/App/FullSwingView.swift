import AVFoundation
import QuickLook
import SwiftUI
import simd

/// Portrait capture has its own ball and club choices. Never infer the
/// physical ball from its color or replace a saved round's ball profile.
struct PortraitSetup: Codable {
  let club: String
  let useFoam: Bool
  let profile: PracticeBall

  static let preset = URL.applicationSupportDirectory.appending(path: "PortraitSetup.json")
  private static let key = "SwingScope.portraitSetup"
  private var valid: Bool { ClubBag.valid(club) && profile.isValid }

  static func load(defaults: UserDefaults, preset: URL) -> Self? {
    guard let data = defaults.data(forKey: key) ?? (try? Data(contentsOf: preset)),
      let saved = try? JSONDecoder().decode(Self.self, from: data), saved.valid
    else { return nil }
    return saved
  }

  func save(to defaults: UserDefaults) {
    guard valid, let data = try? JSONEncoder().encode(self) else { return }
    defaults.set(data, forKey: Self.key)
  }
}

/// Both the manual take and the automatic portrait monitor share this camera.
@MainActor final class FullSwingRecorder: ObservableObject {
  private let camera = Camera()
  private var requested = false
  private var timer: Task<Void, Never>?
  private var up = V3.zero
  private var focal = 0.0
  private var active: FullSwingClip?
  @Published private(set) var preview: CGImage?
  @Published private(set) var info: CaptureInfo?
  @Published private(set) var remaining = 0
  @Published private(set) var savedPortrait: FullSwingClip?
  @Published private(set) var saving = false
  @Published private(set) var status = "Starting camera…"
  @Published var club: String
  private let defaults: UserDefaults
  private let resumingPortrait: Bool

  let viewpoint: FullSwingViewpoint
  @Published var lensCM: Int
  @Published var teeMM = 0
  @Published var marks: [Pixel] = []
  @Published var zone: PortraitZone?
  @Published private(set) var markingLine = false
  @Published private(set) var firstFloorMark: Pixel?
  private var lineUp: V3?
  @Published var useZone = true
  @Published var lowFraming = true
  @Published var useFoam = false
  @Published var profile = PracticeBall()
  var selection: PortraitClubSelection { PortraitClubSelection(club, teeMM: teeMM) }
  private var teeByClub: [String: Int] = [:]

  func selection(for name: String) -> PortraitClubSelection {
    if name == club { return selection }
    return PortraitClubSelection(name, teeMM: teeByClub[name])
  }

  func setTeeHeight(_ height: Int) {
    guard !busy, viewpoint == .trailArm, PortraitGeometry.teeRange.contains(height) else { return }
    if teeMM != height { marks = [] }
    teeMM = height
    teeByClub[club] = height
    if info != nil { status = "" }
  }

  func selectClub(_ name: String) {
    let next = selection(for: name)
    if viewpoint == .trailArm || (club == "Driver") != (name == "Driver") {
      if teeMM != next.teeMM { marks = [] }
      teeMM = next.teeMM
    }
    club = next.name
    if info != nil { status = "" }
  }
  var zoneMode: Bool { viewpoint == .trailArm && useZone && PortraitAnalysis.available }
  func setZone(_ box: PortraitZone?) {
    guard !busy else { return }
    status = ""
    let line = box?.targetLine ?? zone?.targetLine
    zone = box
    if box == nil { clearLine() } else { zone?.targetLine = line }
    marks = []
  }
  func toggleLine() {
    guard zone != nil, !busy else { return }
    status = ""
    if markingLine || zone?.targetLine != nil {
      clearLine()
    } else {
      markingLine = true
    }
  }
  private func clearLine() {
    markingLine = false
    firstFloorMark = nil
    lineUp = nil
    zone?.targetLine = nil
  }
  func markFloor(_ raw: Pixel) {
    guard markingLine, mounted, !busy else { return }
    status = ""
    guard let start = firstFloorMark else {
      firstFloorMark = raw
      lineUp = up
      return
    }
    let line = PortraitTargetLine(nearRaw: start, farRaw: raw)
    do {
      _ = try PortraitGeometry.zoneForward(line, up: up, focal: focal / 2, lensCM: lensCM)
      zone?.targetLine = line
      markingLine = false
      firstFloorMark = nil
    } catch {
      firstFloorMark = nil
      lineUp = nil
      status = error.localizedDescription + " Tap the near point again."
    }
  }
  var aimStatus: String {
    if zoneMode { return zone?.targetLine == nil ? "Camera aim" : "Floor aim" }
    return marks.count == 2 ? "Two marks" : "Aim unmarked"
  }

  var floorAimSummary: String? {
    guard zoneMode, let line = zone?.targetLine else { return nil }
    guard
      let angle = try? PortraitGeometry.floorAimDegrees(
        line, up: up, focal: focal / 2, lensCM: lensCM)
    else { return "Check floor marks" }
    if abs(angle) < 0.05 { return "Floor aim matches camera" }
    return String(format: "Aim %.1f° %@ of camera", abs(angle), angle > 0 ? "right" : "left")
  }

  func canStart(_ mode: PortraitMode) -> Bool {
    guard ready, mode == .practice || selection.problem == nil else { return false }
    if zoneMode { return !markingLine && zone?.valid == true }
    return !marks.isEmpty && (mode == .practice || gameProblem == nil)
  }
  @Published private(set) var sweeping = false
  @Published private(set) var readout: Double?
  private var sweepID = 0

  // Legacy full-swing preferences do not identify the mount. Keep them for
  // landscape, but never label them as a measured upright sweep.
  func timingKey(for info: CaptureInfo) -> String {
    (viewpoint == .trailArm ? "fullSwing.portrait." : "fullSwing.") + info.timingKey
  }

  func acceptsTiming(_ value: Double, for info: CaptureInfo) -> Bool {
    value.isFinite && abs(value) <= info.readoutLimit && (viewpoint != .trailArm || value >= 0)
  }

  var timingStatus: String {
    if sweeping { return "Measuring timing…" }
    if let readout { return String(format: "Timing %.2f ms", readout * 1000) }
    return "Timing unmeasured"
  }

  #if targetEnvironment(simulator)
    private var zoneFixtureID: UUID?
    func prepareZoneFixture(_ take: FullSwingClip) async throws {
      guard take.capture.camera == "Synthetic preview", take.automatic == nil,
        take.viewpoint == .trailArm, take.upRaw.count == 3
      else { return }
      let generator = AVAssetImageGenerator(asset: AVURLAsset(url: take.movie))
      let (image, _) = try await generator.image(at: .zero)
      preview = image
      club = take.club
      useFoam = take.foam != nil
      if let foam = take.foam { profile = foam }
      teeMM = take.teeMM ?? 0
      lensCM = take.lensCM ?? 90
      info = take.capture
      up = V3(take.upRaw)
      focal = take.focalPixels
      readout = take.configuredReadoutSeconds
      status = ""
      // Retain only the movie reference. Use the live selection at Start Auto.
      zoneFixtureID = take.id
    }
  #endif

  init(
    viewpoint: FullSwingViewpoint, resume: RoundRecord? = nil, defaults: UserDefaults = .standard,
    preset: URL = PortraitSetup.preset
  ) {
    self.viewpoint = viewpoint
    self.defaults = defaults
    resumingPortrait = resume?.portrait == true
    lensCM = viewpoint.lensCM
    let saved = viewpoint == .trailArm ? PortraitSetup.load(defaults: defaults, preset: preset) : nil
    club = saved?.club ?? ClubBag.current(defaults: defaults)
    if viewpoint == .trailArm {
      useFoam = resumingPortrait ? resume?.portraitFoam != nil : saved?.useFoam == true
      profile = resume?.portraitFoam ?? saved?.profile ?? Session.liveProfile(defaults: defaults)
        ?? PracticeBall()
    }
    teeMM = PortraitClubSelection(club).teeMM
  }

  func rememberSetup() {
    guard viewpoint == .trailArm, !resumingPortrait else { return }
    PortraitSetup(club: club, useFoam: useFoam, profile: profile).save(to: defaults)
  }

  var ballLabel: String {
    useFoam ? String(format: "Foam %.1f g", profile.grams) : "Regulation"
  }

  var mount: FullSwingMount { viewpoint.mount }
  var mounted: Bool { FullSwingMount(up: up) == mount }
  var busy: Bool { remaining > 0 || saving || sweeping }
  var ready: Bool { info != nil && mounted && !busy && !club.isEmpty }
  var tiltOK: Bool { PortraitGeometry.tiltCorrection(up) == nil }

  var stanceHint: String {
    if let zone, zoneMode {
      return String(format: "Zone center · %.0f%% down", zone.displayed.midY * 100)
    }
    let ideal = PortraitGeometry.stancePitch(
      focal: focal / 2, lensCM: lensCM, teeMM: teeMM,
      row: zoneMode && lowFraming ? PortraitGeometry.zoneStanceRow : PortraitGeometry.stanceRow)
    let target = zoneMode ? ideal : max(-3, min(4, ideal))
    let delta = target - pitch
    if abs(delta) < 1.2 { return "Check both feet and the top of the swing" }
    return String(format: "At 2.5 m · tilt lens %.1f° %@", abs(delta), delta < 0 ? "up" : "down")
  }
  var lean: Double { abs(atan2(up.y, -up.x)) * 180 / .pi }
  var pitch: Double { asin(max(-1, min(1, -up.z))) * 180 / .pi }
  var alignment: FullSwingAlignment? {
    guard let info else { return nil }
    return try? FullSwingAlignment(
      viewpoint: viewpoint, marks: marks, up: up,
      focal: focal * 960 / Double(info.width), lensCM: lensCM, teeMM: teeMM)
  }

  func tap(_ p: Pixel) {
    guard mounted && !busy else { return }
    if marks.count == 2 { marks.removeAll() }
    status = ""
    if viewpoint == .trailArm, !useFoam, marks.isEmpty, let preview,
      let center = PortraitTrigger.snappedBall(in: preview, near: p)
    {
      marks.append(center)
    } else {
      marks.append(p)
    }
  }

  func sweep() {
    guard let info, mounted && !busy else { return }
    sweeping = true
    // The player moves an edge through the view. Keep an existing floor
    // line unless the mount moves. An incomplete pair must be started over.
    if markingLine { clearLine() }
    status = ""
    marks = []
    sweepID += 1
    let token = sweepID
    camera.setSweep(true)
    DispatchQueue.main.asyncAfter(deadline: .now() + 6) { [weak self] in
      guard let self, self.sweepID == token else { return }
      self.camera.setSweep(false) { [weak self] data in
        guard let self, self.sweepID == token else { return }
        self.sweeping = false
        guard let estimate = data.estimate(limit: info.readoutLimit), self.mounted,
          self.info?.timingKey == info.timingKey, self.acceptsTiming(estimate, for: info)
        else {
          self.status = "Inconsistent sweep. Timing unchanged."
          return
        }
        UserDefaults.standard.set(estimate, forKey: self.timingKey(for: info))
        self.readout = estimate
        self.status = String(format: "Timing saved · %+.2f ms", estimate * 1000)
      }
    }
  }

  func start() {
    guard !requested else { return }
    #if targetEnvironment(simulator) || targetEnvironment(macCatalyst)
      #if targetEnvironment(simulator)
        if zoneFixtureID != nil { return }
      #endif
      status = "Use an iPhone to record a full swing."
    #else
      requested = true
      Task { [self] in
        let allowed = await AVCaptureDevice.requestAccess(for: .video)
        guard requested else { return }
        guard allowed else {
          status = "Allow camera access in Settings, then reopen the camera."
          requested = false
          return
        }
        // Automatic exposure at 240 fps can exceed the portrait model's 2.6 ms ceiling.
        let preferred = ExposureLimit.saved()
        let limit: ExposureLimit = viewpoint == .trailArm && preferred == .auto ? .twoMS : preferred
        camera.start(exposureLimit: limit, scanPreview: false) {
          [weak self] frame, up, f, _, _, info in
          guard let self, self.requested else { return }
          self.preview = frame
          self.up = up
          if let lineUp = self.lineUp, simd_distance(up, lineUp) >= 0.035 {
            self.clearLine()
            self.zone = nil
            self.status = "Phone moved. Check the zone and mark the line again."
          }
          self.focal = f * Double(info.width) / 960
          if self.info?.timingKey != info.timingKey {
            if self.info == nil {
              self.status = ""
            } else {
              self.clearLine()
              self.marks = []
              self.zone = nil
              self.status = "Camera format changed. Check the framing again."
            }
            let saved = UserDefaults.standard.object(forKey: self.timingKey(for: info)) as? Double
            self.readout = saved.flatMap { self.acceptsTiming($0, for: info) ? $0 : nil }
          }
          self.info = info
          let pose = FullSwingMount(up: up)
          if self.remaining > 0 {
            if pose != self.mount { self.active?.mountChanged = true }
          } else if pose != self.mount && !self.marks.isEmpty {
            self.marks = []
          }
        } failed: { [weak self] error in
          self?.status = error
          self?.stop()
        }
      }
    #endif
  }

  func stop() {
    guard requested else { return }
    requested = false
    clearLine()
    sweepID += 1
    camera.setSweep(false)
    sweeping = false
    marks = []
    if remaining > 0 {
      active?.interrupted = true
      end()
    }
    camera.stop()
    preview = nil
    info = nil
    readout = nil
  }

  var placement: (ball: Pixel, line: Pixel)? {
    guard mounted, viewpoint == .trailArm else { return nil }
    return PortraitGeometry.guide(up: up, focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
  }

  func aimLane(from ball: Pixel, line: PortraitTargetLine? = nil)
    -> (left: [Pixel], right: [Pixel], end: Pixel)?
  {
    PortraitGeometry.aimLane(
      ball: ball, line: line, up: up, focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
  }

  private func snapshot(_ info: CaptureInfo, id: UUID = UUID()) -> FullSwingClip {
    FullSwingClip(
      id: id, requestedAt: Date(), club: club, mount: mount, capture: info,
      viewpoint: viewpoint, lensCM: lensCM, teeMM: teeMM, alignment: alignment,
      focalPixels: focal, upRaw: [up.x, up.y, up.z], configuredReadoutSeconds: readout,
      foam: viewpoint == .trailArm && useFoam ? profile : nil)
  }

  var gameProblem: String? {
    guard let info, mounted else { return "Mount the phone upright." }
    if let correction = PortraitGeometry.tiltCorrection(up) { return correction }
    if marks.isEmpty {
      return "Frame the ball inside the ring. Tap the ball’s center."
    }
    if marks.count == 1 {
      return "Tap the floor 1–2 m beyond the ball, straight toward the target."
    }
    do {
      if alignment == nil {
        _ = try FullSwingAlignment(
          viewpoint: viewpoint, marks: marks, up: up,
          focal: focal / 2, lensCM: lensCM, teeMM: teeMM)
      }
      _ = try PortraitGeometry(snapshot(info))
    } catch { return error.localizedDescription }
    return nil
  }

  func message(for mode: PortraitMode) -> String {
    if remaining > 0 { return "Recording · \(remaining) s" }
    if saving { return "Checking saved frames…" }
    if !status.isEmpty { return status }
    if sweeping {
      return viewpoint == .trailArm
        ? "Keep the phone still. Move a horizontal edge up and down across the center for 6 seconds."
        : "Slide a vertical edge left and right…"
    }
    if !mounted {
      return viewpoint == .trailArm
        ? "Stand upright, charging port down." : "Turn sideways, top edge left."
    }
    if zoneMode && zone == nil {
      return "Arrows follow the camera. Tap or drag on the mat, then mark your aim."
    }
    if markingLine {
      return firstFloorMark == nil
        ? "Tap the near end of a floor line parallel to your target."
        : "Tap 1–2 m farther along that line, toward the target."
    }
    if club.isEmpty { return "Choose the club you’re using." }
    if viewpoint == .trailArm, PortraitAnalysis.available, let issue = selection.problem {
      return mode == .practice ? "Video only · No estimates for this club and tee." : issue
    }
    if zoneMode {
      if zone?.targetLine == nil {
        return
          "\(club) · \(selection.position). If the phone is angled, use Mark aim before Start Auto."
      }
      return
        "\(club) · \(selection.position). Tap Start Auto, then place one \(useFoam ? "foam" : "white") ball in the square."
    }
    if viewpoint == .trailArm, PortraitAnalysis.available {
      if mode == .practice {
        if marks.isEmpty { return "Tap the center of the ball to start Auto." }
        return gameProblem == nil
          ? "Capture only · Video and estimates" : "Capture only · Video without a score"
      }
      if let gameProblem { return gameProblem }
      return readout == nil ? "Ready for Auto · Sensor timing unmeasured" : "Ready for Auto"
    }
    if marks.count == 1 { return "Tap a ground mark toward the target." }
    if marks.count == 2 && alignment == nil {
      return "Alignment unavailable. Tap ball center again."
    }
    return "Check the ball and club in the frame."
  }

  func monitor(_ source: PortraitMonitor?) {
    camera.setPortraitMonitor(source)
    status = ""
  }

  func markFailure(_ message: String) {
    marks.removeAll()
    clearLine()
    status = message
  }

  func startAuto(_ play: PortraitPlay) {
    guard canStart(play.mode), viewpoint == .trailArm, let info else { return }
    do {
      var id = UUID()
      #if targetEnvironment(simulator)
        if let zoneFixtureID, zoneMode { id = zoneFixtureID }
      #endif
      try play.start(
        snapshot(info, id: id), recorder: self,
        ballOnly: marks.first.map(viewpoint.rawPoint), zone: zoneMode ? zone : nil)
      rememberSetup()
      savedPortrait = nil
    } catch { status = error.localizedDescription }
  }

  func record() {
    guard ready, let info else { return }
    let clip = snapshot(info)
    do {
      try FileManager.default.createDirectory(at: clip.folder, withIntermediateDirectories: true)
      try clip.write()
    } catch {
      status = error.localizedDescription
      return
    }
    active = clip
    savedPortrait = nil
    status = ""
    remaining = 10
    camera.record(to: clip.movie, mount: mount) { error in
      self.finish(error: error)
    }
    timer = Task {
      let deadline = ContinuousClock.now + .seconds(10)
      while !Task.isCancelled && remaining > 0 {
        do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
        if .now >= deadline {
          end()
          return
        }
        remaining = Int(ContinuousClock.now.duration(to: deadline).components.seconds) + 1
      }
    }
  }

  func end() {
    guard remaining > 0 else { return }
    timer?.cancel()
    remaining = 0
    saving = true
    camera.end()
  }

  private func finish(error: String?) {
    timer?.cancel()
    remaining = 0
    guard var clip = active else { return }
    active = nil
    saving = true
    Task {
      defer { saving = false }
      do {
        if let error { throw Issue(error) }
        clip.clock = try await FullSwingClock.read(
          clip.movie, mount: clip.mount, capture: clip.capture)
        try clip.write()
        status = "Saved · \(clip.summary)"
        if clip.viewpoint == .trailArm, PortraitAnalysis.available {
          savedPortrait = clip
          PortraitLibrary.shared.run(clip)
        }
      } catch {
        status = error.localizedDescription
      }
    }
  }
}

struct FullSwingView: View {
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var scene
  @StateObject private var recorder: FullSwingRecorder
  @StateObject private var play: PortraitPlay
  #if targetEnvironment(simulator)
    @State private var ranFixture = false
  #endif
  @State private var guide = true
  @State private var selecting = false
  @State private var library = false
  @State private var clips: [FullSwingClip] = []
  @State private var movie: URL?
  @State private var replay: FullSwingClip?
  @State private var studyClip: FullSwingClip?
  @State private var review: FullSwingClip?
  @ObservedObject private var analysis = PortraitLibrary.shared
  init(map: GameMap?, resume: RoundRecord? = nil, showClips: Bool = false) {
    _play = StateObject(wrappedValue: PortraitPlay(map: map, resume: resume))
    _recorder = StateObject(
      wrappedValue: FullSwingRecorder(viewpoint: .trailArm, resume: resume))
    _library = State(initialValue: showClips)
    if showClips { _clips = State(initialValue: FullSwingClip.recent()) }
  }

  var body: some View {
    Group {
      if play.active {
        PortraitPlayView(play: play, recorder: recorder)
      } else {
        controls
      }
    }
    .onChange(of: scene, initial: true) { _, phase in
      if phase == .active && !library && review == nil && replay == nil { recorder.start() }
      if phase == .background {
        play.pause(recorder)
        recorder.stop()
      }
    }
    .onDisappear {
      play.pause(recorder)
      recorder.stop()
    }
    .interactiveDismissDisabled(play.active || recorder.busy)
    .statusBarHidden()
  }

  private var controls: some View {
    VStack(spacing: 8) {
      HStack {
        Button("Done") { dismiss() }.disabled(recorder.busy)
        Spacer()
        Button {
          guide.toggle()
          selecting = false
        } label: {
          Label(
            library ? "Clips" : play.mode.rawValue,
            systemImage: library ? "play.rectangle" : "info.circle"
          )
          .lineLimit(1).minimumScaleFactor(0.73)
          .font(.subheadline.bold())
        }.disabled(recorder.busy || library).buttonStyle(.plain)
          .accessibilityLabel(library ? "Clips" : play.mode.rawValue + " setup")
          .accessibilityIdentifier("cameraGuide")
        Spacer()
        Button(library ? "Camera" : "Clips") {
          selecting = false
          library.toggle()
          if library {
            recorder.stop()
            clips = FullSwingClip.recent()
          } else {
            recorder.start()
          }
        }.disabled(recorder.busy).accessibilityIdentifier("cameraClips")
      }.buttonStyle(ToolButton())
      if library {
        archive
      } else if selecting {
        clubs
      } else if guide {
        setup
      } else {
        preview
        if let saved = recorder.savedPortrait { resultButton(saved) }
        Text(recorder.ballLabel + " · " + recorder.message(for: play.mode)).font(
          .footnote.bold().monospacedDigit()
        )
        .foregroundStyle(recorder.remaining > 0 ? live : linen).multilineTextAlignment(.center)
        .lineLimit(3).minimumScaleFactor(0.85)
        if PortraitAnalysis.available && recorder.remaining == 0 {
          HStack {
            Picker("Auto mode", selection: $play.mode) {
              ForEach(PortraitMode.allCases, id: \.self) { mode in Text(mode.rawValue).tag(mode) }
            }.pickerStyle(.menu).accessibilityIdentifier("portraitMode")
            Spacer()
            Button(
              play.session.round?.mapID == play.gameMap?.id && play.gameMap != nil
                ? "Resume" : "Start Auto"
            ) { recorder.startAuto(play) }
            .buttonStyle(GoButton()).fixedSize()
            .disabled(!recorder.canStart(play.mode))
            .accessibilityIdentifier("startPortraitAuto")
          }.frame(maxWidth: 530)
          if recorder.zoneMode {
            zoneControls
          } else if recorder.ready && !recorder.marks.isEmpty {
            HStack {
              Button("Clear marks") { recorder.marks = [] }
              Spacer()
              if play.mode != .practice, recorder.gameProblem != nil {
                Button("Auto video only") {
                  play.mode = .practice
                  recorder.startAuto(play)
                }.accessibilityIdentifier("portraitVideoOnly")
              }
            }.font(.footnote.bold()).frame(maxWidth: 530)
          }
        }
        HStack {
          Button(recorder.club.isEmpty ? "Club" : recorder.club) { selecting = true }
            .buttonStyle(ToolButton()).disabled(recorder.busy)
          if recorder.remaining > 0 {
            Button("Stop") { recorder.end() }.buttonStyle(GoButton(fill: live))
          } else {
            Button("Record 10 s") { recorder.record() }.buttonStyle(GoButton())
              .disabled(!recorder.ready).accessibilityIdentifier("recordFullSwing")
            Button("Timing") { recorder.sweep() }.buttonStyle(ToolButton())
              .disabled(!recorder.mounted || recorder.busy || recorder.markingLine)
              .accessibilityHint("Move a horizontal edge up and down for six seconds.")
          }
        }.lineLimit(1).minimumScaleFactor(0.7).frame(maxWidth: 530)
      }
    }
    .padding(12)
    .background(backdrop).foregroundStyle(linen).tint(accent)
    .statusBarHidden().interactiveDismissDisabled(recorder.busy)
    .quickLookPreview($movie)
    .fullScreenCover(item: $replay) { ShotReplay(clip: $0) }
    .sheet(item: $studyClip) { StudyReview(clip: $0) }
    .sheet(item: $review) { clip in
      PortraitReview(clip: clip)
        .onDisappear { if !library && scene == .active { recorder.start() } }
    }
    #if targetEnvironment(simulator)
      .task {
        guard !ranFixture else { return }
        ranFixture = true
        if CommandLine.arguments.contains("-portraitZoneFixture"),
          let take = FullSwingClip.recent().first(where: {
            $0.capture.camera == "Synthetic preview" && $0.automatic == nil && $0.club == "7 iron"
          })
        {
          do {
            try await recorder.prepareZoneFixture(take)
            guide = false
          } catch { recorder.markFailure(error.localizedDescription) }
        } else if let mode = UserDefaults.standard.string(forKey: "portraitAutoReplay"),
          let fixture = FullSwingClip.recent().first(where: {
            $0.capture.camera == "Synthetic preview" && $0.automatic == nil && $0.club == "7 iron"
          })
        {
          try? await Task.sleep(for: .milliseconds(650))
          guide = false
          recorder.selectClub(fixture.club)
          recorder.useFoam = fixture.foam != nil
          if let foam = fixture.foam { recorder.profile = foam }
          if mode != "selected" {
            play.mode =
              PortraitMode.allCases.first(where: { $0.map?.mode.rawValue == mode }) ?? .practice
          }
          do { try play.start(fixture, recorder: recorder) } catch {
            recorder.markFailure(error.localizedDescription)
          }
        } else if CommandLine.arguments.contains("-reviewPortraitFixture") {
          try? await Task.sleep(for: .milliseconds(650))
          clips = FullSwingClip.recent().filter { $0.capture.camera == "Synthetic preview" }
          guide = false
          library = true
          for clip in clips { analysis.run(clip) }
          review = clips.first
        }
      }
    #endif
  }

  private var zoneControls: some View {
    let measured = recorder.zone?.targetLine != nil
    return HStack {
      Label(recorder.aimStatus, systemImage: measured ? "checkmark.circle" : "viewfinder")
        .foregroundStyle(measured ? accent : quiet)
      Spacer()
      Button(recorder.markingLine ? "Cancel" : measured ? "Clear aim" : "Mark aim") {
        recorder.toggleLine()
      }
      .accessibilityIdentifier("markPortraitAim")
      Spacer()
      Button("Clear zone") { recorder.setZone(nil) }
        .accessibilityIdentifier("clearPortraitZone")
    }
    .font(.footnote.bold()).frame(maxWidth: 530)
    .disabled(recorder.zone == nil || recorder.busy)
  }

  private var setup: some View {
    VStack(spacing: 12) {
      ScrollView {
        VStack(alignment: .leading, spacing: 14) {
          if PortraitAnalysis.available {
            Picker("Ball type", selection: $recorder.useFoam) {
              Text("Regulation").tag(false)
              Text("Foam").tag(true)
            }.pickerStyle(.segmented).disabled(play.session.round?.portrait == true)
              .accessibilityIdentifier("portraitBallType")
            Button {
              selecting = true
            } label: {
              HStack {
                Text(recorder.ballLabel)
                Spacer()
                Text(recorder.club.isEmpty ? "Choose club" : recorder.club)
                Image(systemName: "chevron.down")
              }.font(.subheadline.bold()).padding(12).surface()
            }.buttonStyle(.plain).accessibilityIdentifier("portraitSetupClub")
              .accessibilityHint("Change club or tee height")
            if recorder.useFoam {
              Text(
                "Dimple learns each foam ball’s color. Use a contrasting mat and keep the club in view. Unclear swings stay unscored."
              )
              .foregroundStyle(quiet)
              DisclosureGroup(recorder.profile.summary) {
                PracticeBallControls(profile: $recorder.profile)
              }.disabled(play.session.round?.portrait == true)
              if !ClubLab.available {
                Text("Club model missing. Choose Capture only.").foregroundStyle(caution)
              }
            }
            Picker("Ball setup", selection: $recorder.useZone) {
              Text("Hitting zone").tag(true)
              Text("Two marks").tag(false)
            }.pickerStyle(.segmented)
              .onChange(of: recorder.useZone) { _, _ in recorder.setZone(nil) }
          }
          if recorder.zoneMode {
            Text("Set a hitting zone").font(.serif(29))
            Picker("Framing", selection: $recorder.lowFraming) {
              Text("Low guide").tag(true)
              Text("Level guide").tag(false)
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("portraitFraming")
            .disabled(recorder.zone != nil)
            Label(
              recorder.zone != nil
                ? "Clear the zone before changing the framing or moving the phone."
                : recorder.lowFraming
                  ? "Start 2.5 m back with the lens 90 cm high. Tilt up to put both shoes low in frame. Keep the raised club visible."
                  : "Start 2.5 m back with the lens level and 90 cm high. Leave extra room below both shoes and the clubhead.",
              systemImage: "iphone")
            Label(
              "Enter your actual lens height. Tap the mat for a square or drag to set its size. The zone can start empty.",
              systemImage: "viewfinder")
            Label(
              "Hit between the blue and red walls. If the phone is angled, use Mark aim. Tap a floor line parallel to the target at two points 1–2 m apart, near end first.",
              systemImage: "scope")
            Label(
              "Optional timing check. Tap Timing and move a straight horizontal edge up and down across the center for six seconds. Keep the phone still.",
              systemImage: "timer")
            Label(
              "Pick your club and tap Start Auto. Place one \(recorder.useFoam ? "foam" : "white") ball anywhere in the square and wait for Ready to swing.",
              systemImage: "circle.dotted")
            Text(
              "The arrows follow the camera until you mark your aim. Mark again if you move the phone."
            )
            .foregroundStyle(quiet)
          } else {
            Text("Beside your trail arm").font(.serif(29))
            Label(
              "Stand the phone upright on your trail side. Point the rear camera toward the target, parallel to the shot line.",
              systemImage: "iphone")
            Label(
              "Start 2.5 m back from the ball and 48 cm toward your feet, in line with your hands. Set the lens 90 cm high. Start level and line up with the outline.",
              systemImage: "ruler")
            Label(
              "Look for your side profile, with the ball to your right on screen. Check your feet, head and raised club.",
              systemImage: "viewfinder")
          }
          VStack(spacing: 6) {
            Stepper("Lens height · \(recorder.lensCM) cm", value: $recorder.lensCM, in: 30...160)
            PortraitTeeControl(height: Binding(get: { recorder.teeMM }, set: recorder.setTeeHeight))
          }.font(.subheadline.weight(.semibold)).monospacedDigit().padding(12).surface()
          if PortraitAnalysis.available {
            Text(
              "Measure from the mat to the bottom of the ball. Use 0 mm on the mat. Adjust the height for each club from the club menu during play."
            )
            .foregroundStyle(quiet)
          }
          if recorder.zoneMode {
            ShotDelayMenu()
            Text(
              "Each shot uses the ball’s detected position. Check Clips for saved video even when there’s no flight estimate."
            ).foregroundStyle(quiet)
          } else {
            Label(
              "Mark the ball and a point on the floor 1–2 m ahead toward the target. For video alone, tap the ball and choose Auto video only.",
              systemImage: "scope")
            Label(
              "Tap Timing to check sensor timing. Slide a horizontal edge up and down across the middle for six seconds.",
              systemImage: "timer")
            Label(
              PortraitAnalysis.available
                ? "Choose a club and mark both points. Select Range, Closest to the Pin, Play a Course or Capture only. Tap Start Auto once. Wait for Ready to swing before each shot."
                : "Choose your club. Tap Record and swing once near the middle of the 10 seconds.",
              systemImage: "record.circle")
            if PortraitAnalysis.available {
              ShotDelayMenu()
              Text("Portrait estimates").font(.headline)
              Text(
                "Use a \(recorder.useFoam ? "foam" : "white") ball against a contrasting mat. Choose a driver, 3 or 5 wood, 4–9 iron, PW, GW, SW or LW. Other clubs save video only."
              )
              Text(
                "Replace the ball on the same mark each time. Setup pauses the game. Re-mark after changing tee height. Check Clips for saved swings, including no-reads. Game shots use experimental estimates."
              ).foregroundStyle(quiet)
            } else {
              Text("Clips stay on this device for analysis. No score is issued.").foregroundStyle(
                quiet)
            }
          }
        }.font(.subheadline).frame(maxWidth: 630, alignment: .leading)
      }
      Button("Frame swing") {
        recorder.rememberSetup()
        guide = false
      }
        .buttonStyle(GoButton()).frame(maxWidth: 380).accessibilityIdentifier("frameFullSwing")
    }
  }

  private var preview: some View {
    GeometryReader { geo in
      ZStack {
        Color.black
        if let frame = recorder.preview {
          Image(decorative: frame, scale: 1, orientation: .right).resizable()
          RoundedRectangle(cornerRadius: 9)
            .strokeBorder(.white.opacity(0.55), style: StrokeStyle(lineWidth: 1, dash: [5]))
            .padding(10)
          if !recorder.zoneMode && !recorder.busy && recorder.marks.count < 2,
            let guide = recorder.placement
          {
            Path { path in
              path.move(
                to: CGPoint(x: geo.size.width * guide.ball.x, y: geo.size.height * guide.ball.y))
              path.addLine(
                to: CGPoint(x: geo.size.width * guide.line.x, y: geo.size.height * guide.line.y))
            }
            .stroke(.white.opacity(0.85), style: StrokeStyle(lineWidth: 2, dash: [4, 4]))
            .allowsHitTesting(false)
            if recorder.marks.isEmpty {
              if let walls = recorder.aimLane(from: guide.ball) {
                PortraitAimLane(ball: guide.ball, walls: walls, marked: false)
              }
              PortraitStanceGuide(ball: guide.ball)
            }
          }
          ForEach(Array(recorder.marks.enumerated()), id: \.offset) { index, mark in
            Circle().stroke(index == 0 ? accent : clubColor, lineWidth: 2)
              .frame(width: 14, height: 14)
              .position(x: geo.size.width * mark.x, y: geo.size.height * mark.y)
          }
        }
        VStack {
          if let info = recorder.info {
            VStack(spacing: 3) {
              Text(info.exposureSummary)
              if recorder.mounted {
                Text(recorder.stanceHint)
                  .accessibilityIdentifier("portraitStanceHint")
                if !recorder.zoneMode {
                  Text(
                    String(
                      format: "Tilt %.1f° %@ · Lean %.1f°", abs(recorder.pitch),
                      recorder.pitch < 0 ? "up" : "down", recorder.lean)
                  )
                  .foregroundStyle(recorder.tiltOK ? linen : caution)
                }
                Text("Lens \(recorder.lensCM) cm · Tee \(recorder.teeMM) mm")
                if let aim = recorder.floorAimSummary {
                  Text(aim).accessibilityIdentifier("portraitFloorAngle")
                }
                Text(recorder.timingStatus)
                  .foregroundStyle(recorder.readout == nil ? caution : linen)
                  .accessibilityIdentifier("portraitTimingStatus")
              }
            }.font(.caption.monospacedDigit()).padding(7).frost()
          } else {
            Image(systemName: "iphone")
              .font(.largeTitle).foregroundStyle(quiet)
          }
          Spacer()
        }.padding(14)
        if recorder.zoneMode && !recorder.busy {
          PortraitZonePicker(recorder: recorder)
        }
        if !recorder.zoneMode && !recorder.busy {
          Color.clear.contentShape(Rectangle())
            .onTapGesture { point in
              recorder.tap(Pixel(point.x / geo.size.width, point.y / geo.size.height))
            }
        }
      }
    }
    .aspectRatio(9.0 / 16, contentMode: .fit)
    .clipShape(RoundedRectangle(cornerRadius: 12))
    .overlay(
      RoundedRectangle(cornerRadius: 12).strokeBorder(
        recorder.remaining > 0 ? live : .clear, lineWidth: 4)
    )
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  private var clubs: some View {
    ScrollView {
      VStack {
        Text("Tee for " + recorder.club).font(.subheadline.bold())
        PortraitTeeControl(height: Binding(get: { recorder.teeMM }, set: recorder.setTeeHeight))
        Button("Use \(recorder.club)") { selecting = false }.buttonStyle(ToolButton())
      }.padding(12).surface()
      LazyVGrid(columns: [GridItem(.adaptive(minimum: 98))]) {
        ForEach(ClubBag.groups.flatMap(\.clubs), id: \.self) { club in
          Button(club) {
            recorder.selectClub(club)
            if !guide { recorder.rememberSetup() }
            selecting = false
          }.buttonStyle(ToolButton())
        }
      }
    }
  }

  private func resultButton(_ clip: FullSwingClip) -> some View {
    Button {
      if !library { recorder.stop() }
      review = clip
    } label: {
      HStack {
        if analysis.running.contains(clip.id) {
          ProgressView().tint(accent)
          Text("Analyzing swing…")
        } else if analysis.errors[clip.id] != nil {
          Label("Check take", systemImage: "exclamationmark.triangle")
        } else if let result = analysis.results[clip.id] {
          if let flight = result.projection {
            Text(
              String(
                format: clip.foam == nil ? "%.1f mph · %.1f yd" : "Simulated · %.1f mph · %.1f yd",
                flight.launch.mph, flight.carryYards))
          } else {
            Text(clip.foam == nil ? "No flight" : "Foam · No score")
          }
        } else {
          Text("Analyze swing")
        }
        Spacer()
        Text("Review")
        Image(systemName: "chevron.right")
      }.font(.subheadline.bold().monospacedDigit()).foregroundStyle(accent)
        .padding(.vertical, 8).contentShape(Rectangle())
    }.buttonStyle(.plain).disabled(recorder.busy).onAppear { analysis.load(clip) }
  }

  private var archive: some View {
    ScrollView {
      if clips.isEmpty {
        Text("No full swings saved yet. Record a take to review it here.")
          .foregroundStyle(quiet).padding()
      }
      LazyVStack(spacing: 10) {
        ForEach(clips, id: \.id) { clip in
          VStack {
            HStack {
              VStack(alignment: .leading, spacing: 3) {
                Text("\(clip.club) · \(clip.mount.rawValue.capitalized)").font(.headline)
                Text(clip.requestedAt.formatted()).font(.caption)
                Text(clip.summary).font(.caption.monospacedDigit()).foregroundStyle(quiet)
              }
              Spacer()
              if StudyReview.supported(clip) {
                Button {
                  studyClip = clip
                } label: {
                  Image(systemName: "scope").frame(width: 42, height: 44)
                }.accessibilityLabel("Inspect experimental ball detections")
              }
              Button {
                if clip.viewpoint == .trailArm && clip.mount == .portrait {
                  replay = clip
                } else {
                  movie = clip.movie
                }
              } label: {
                Image(systemName: "play.fill").frame(width: 42, height: 44)
              }.accessibilityLabel("Play swing")
              ShareLink(items: [clip.movie, clip.sidecar]) {
                Image(systemName: "square.and.arrow.up").frame(width: 42, height: 44)
              }.accessibilityLabel("Share movie and camera data")
            }
            if clip.viewpoint == .trailArm, PortraitAnalysis.available {
              resultButton(clip)
            }
          }.padding(12).surface()
        }
      }
    }
  }
}

/// Visual reference at address. These points never enter calibration or ball detection.
struct PortraitStanceGuide: View {
  // The vector artwork has a 540 × 960 viewBox. Move everything together
  // when Two marks projects a ball from the phone pose instead.
  private static let reference = Pixel(375 / 540, 720 / 960)
  // The ring spans both nominal ball positions, 69% across with the phone
  // angled inward and 74% across with the lens parallel to the target line.
  static func zoneBall(low: Bool) -> Pixel {
    Pixel(0.718, low ? PortraitGeometry.zoneStanceRow : PortraitGeometry.stanceRow)
  }
  let ball: Pixel

  var body: some View {
    GeometryReader { geo in
      let w = geo.size.width
      let h = geo.size.height
      let center = CGPoint(x: w * ball.x, y: h * ball.y)
      let diameter = w * 44 / 540
      Image("AddressOutline").resizable()
        .frame(width: w, height: h)
        .offset(x: w * (ball.x - Self.reference.x), y: h * (ball.y - Self.reference.y))
        .shadow(color: .black.opacity(0.65), radius: 0.9)
        .opacity(0.38)
      Circle().stroke(accent.opacity(0.85), lineWidth: 1.5)
        .frame(width: diameter, height: diameter)
        .shadow(color: .black.opacity(0.55), radius: 1)
        .position(center)
    }
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(
      "Framing guide. Keep both shoes low on the left and the ball in the orange ring on the right."
    )
    .accessibilityIdentifier("portraitStanceGuide")
  }
}

/// A preview aid only. The walls and chevrons are drawn above the image,
/// never into the buffer seen by the trigger, detector or movie writer.
struct PortraitAimLane: View {
  let ball: Pixel
  let walls: (left: [Pixel], right: [Pixel], end: Pixel)
  let marked: Bool

  var body: some View {
    Canvas { context, size in
      func point(_ p: Pixel) -> CGPoint { CGPoint(x: p.x * size.width, y: p.y * size.height) }
      func wall(_ corners: [Pixel], color: Color) {
        let p = corners.map(point)
        var panel = Path()
        panel.addLines(p)
        panel.closeSubpath()
        context.fill(
          panel,
          with: .linearGradient(
            Gradient(colors: [color.opacity(0.28), color.opacity(0.10)]), startPoint: p[0],
            endPoint: p[2]))
        context.stroke(panel, with: .color(color.opacity(0.55)), lineWidth: 0.8)
        var base = Path()
        base.addLines([p[0], p[1]])
        context.stroke(base, with: .color(color.opacity(0.88)), lineWidth: 1.45)
      }
      wall(walls.left, color: Color(red: 0.20, green: 0.65, blue: 1))
      wall(walls.right, color: Color(red: 1, green: 0.32, blue: 0.32))

      let start = point(ball)
      let end = point(walls.end)
      let distance = hypot(end.x - start.x, end.y - start.y)
      guard distance > 30 else { return }
      context.translateBy(x: start.x, y: start.y)
      context.rotate(by: .radians(atan2(end.y - start.y, end.x - start.x)))
      for fraction in [0.34, 0.53, 0.71] {
        let d = distance * fraction
        let span = min(distance * 0.10, size.width * 0.045) * (1 - fraction * 0.66)
        var chevron = Path()
        chevron.addLines([
          CGPoint(x: d - span * 0.7, y: -span), CGPoint(x: d, y: 0),
          CGPoint(x: d - span * 0.7, y: span),
        ])
        context.stroke(
          chevron, with: .color(.black.opacity(0.28)),
          style: StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
        context.stroke(
          chevron, with: .color(.white.opacity(0.86)),
          style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
      }
    }
    .allowsHitTesting(false)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("Aim between the blue left wall and red right wall.")
    .accessibilityValue(marked ? "Floor aim" : "Camera aim")
    .accessibilityIdentifier("portraitAimLane")
  }
}

struct PortraitZoneBox: View {
  let zone: PortraitZone
  var locked = false
  var body: some View {
    GeometryReader { geo in
      let rect = zone.displayed
      let color = locked ? accent : Color.white
      RoundedRectangle(cornerRadius: 7)
        .fill(color.opacity(locked ? 0.16 : 0.07))
        .overlay(
          RoundedRectangle(cornerRadius: 7).strokeBorder(
            color, style: StrokeStyle(lineWidth: 2, dash: locked ? [] : [6, 3]))
        )
        .shadow(color: .black.opacity(0.7), radius: 2)
        .frame(width: geo.size.width * rect.width, height: geo.size.height * rect.height)
        .position(x: geo.size.width * rect.midX, y: geo.size.height * rect.midY)
    }.allowsHitTesting(false)
  }
}

private struct PortraitZonePicker: View {
  @ObservedObject var recorder: FullSwingRecorder
  @GestureState private var drawing: PortraitZone?
  var body: some View {
    GeometryReader { geo in
      let box: (DragGesture.Value) -> PortraitZone = { drag in
        func point(_ p: CGPoint) -> Pixel {
          Pixel(p.x / max(1, geo.size.width), p.y / max(1, geo.size.height))
        }
        return PortraitZone.drawing(from: point(drag.startLocation), to: point(drag.location))
      }
      if recorder.preview != nil && recorder.mounted && !recorder.markingLine {
        let box = recorder.zone?.displayed
        let origin =
          box.map { Pixel($0.midX, $0.midY) }
          ?? PortraitStanceGuide.zoneBall(low: recorder.lowFraming)
        let line = recorder.zone?.targetLine
        if let walls = recorder.aimLane(from: origin, line: line) {
          PortraitAimLane(ball: origin, walls: walls, marked: line != nil)
            .opacity(drawing == nil ? 1 : 0)
        }
        if recorder.zone == nil {
          PortraitStanceGuide(ball: origin).opacity(drawing == nil ? 1 : 0)
        }
      }
      ZStack {
        Color.clear
        if let current = drawing ?? recorder.zone { PortraitZoneBox(zone: current) }
        if let first = recorder.firstFloorMark ?? recorder.zone?.targetLine?.nearRaw {
          let start = display(first, size: geo.size)
          Circle().strokeBorder(accent, lineWidth: 2).frame(width: 14, height: 14).position(start)
          if let line = recorder.zone?.targetLine {
            let end = display(line.farRaw, size: geo.size)
            Path { path in
              path.move(to: start)
              path.addLine(to: end)
            }.stroke(accent, lineWidth: 2)
            Circle().fill(accent).frame(width: 9, height: 9).position(end)
          }
        }
      }
      .contentShape(Rectangle())
      .gesture(
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
          .updating($drawing) { value, state, _ in
            if !recorder.markingLine { state = box(value) }
          }
          .onEnded { value in
            if recorder.markingLine {
              let tapped = Pixel(
                value.location.x / max(1, geo.size.width),
                value.location.y / max(1, geo.size.height))
              recorder.markFloor(FullSwingViewpoint.trailArm.rawPoint(tapped))
            } else {
              recorder.setZone(box(value))
            }
          }
      )
      .accessibilityElement(children: .ignore)
      .accessibilityLabel(recorder.markingLine ? "Mark floor line" : "Hitting zone")
      .accessibilityValue(recorder.zone == nil ? "Choose area" : "Zone selected")
      .accessibilityIdentifier("portraitZone")
    }
  }

  private func display(_ p: Pixel, size: CGSize) -> CGPoint {
    CGPoint(x: (539.5 - p.y) / 540 * size.width, y: (p.x + 0.5) / 960 * size.height)
  }
}
