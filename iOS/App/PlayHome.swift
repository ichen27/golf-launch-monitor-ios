import SwiftUI

struct GameHost: View {
  @StateObject private var accounts = GolferAccounts()
  var body: some View {
    GolfSessionHost(state: accounts.session)
      .environmentObject(accounts)
      .environment(\.golfBag, accounts.active?.clubs ?? [])
  }
}

private struct GolfSessionHost: View {
  @ObservedObject var state: Session
  var body: some View {
    Group {
      // Impact views own capture and presentation through setup, play and review.
      if let round = state.round, !round.camera.usesBurst, let map = round.map {
        switch map.renderer {
        case .practice: RecorderView(state: state)
        case .analytics:
          #if targetEnvironment(macCatalyst)
            RecorderView(state: state)
          #else
            HorizontalLab(state: state).id(round.mapID)
          #endif
        case .web(let resource):
          #if targetEnvironment(macCatalyst)
            RecorderView(state: state)
          #else
            // Preview isolation can replace the round during the Start tap.
            // Keep setup mounted and give only the player the new session identity.
            CourseView(state: state, resource: resource).id(round.mapID)
          #endif
        }
      } else {
        PlayHome(state: state)
      }
    }.tint(accent).foregroundStyle(linen).background(ink.ignoresSafeArea())
      .onChange(of: state.round?.camera, initial: true) { _, camera in
        if camera?.usesBurst != true { DimpleOrientation.apply(camera) }
      }
  }
}

/// Setup is transient. A new round only becomes part of history when
/// the player starts the camera, so backing out never creates an empty round.
private struct CameraEntry: Identifiable {
  let id = UUID()
  var map: GameMap?
  var resume: RoundRecord?
  var options: GameOptions?
  var clips = false
  var position = PhonePosition.behind
  var scan: MatScanSnapshot?
}

// Keep the camera and the originating game in the same presentation item.
// A separate state property can still have its previous value when the cover opens.
private struct ImpactEntry: Identifiable {
  let id = UUID()
  let map: GameMap
  let pilot: ImpactPilot
  var options: GameOptions?
  var resume: RoundRecord?
  var scan: MatScanSnapshot?
}

private struct ScanEntry: Identifiable {
  let id = UUID()
  let position: MatScanPosition
  let closeTrail: Bool
  let open: (MatScanSnapshot?) -> Void
}

private enum HomeSheet: Identifiable {
  case game(GameMap, GameCamera, returning: Bool = false), catalog, more, recording, lab, settings
  var id: String {
    switch self {
    case .game(let map, _, _): return map.id
    case .catalog: return "catalog"
    case .more: return "more"
    case .recording: return "recording"
    case .lab: return "lab"
    case .settings: return "settings"
    }
  }
}

/// New games and resumable sessions use the same physical Lead capture path.
/// Dedicated simulator fixtures can still exercise archived camera workflows.
enum PlayCamera {
  static var legacyFixture: Bool {
    #if targetEnvironment(simulator)
      CommandLine.arguments.contains("-legacyPlayFixture")
    #else
      false
    #endif
  }

  static func allows(_ camera: GameCamera) -> Bool {
    #if targetEnvironment(simulator)
      if legacyFixture || CommandLine.arguments.contains("-exampleRecorder") { return true }
    #endif
    return camera == .lead
  }

  static var initial: GameCamera { legacyFixture ? .preferred() : .lead }
}

struct PlayHome: View {
  @ObservedObject var state: Session
  @Environment(\.dynamicTypeSize) private var typeSize
  @EnvironmentObject private var accounts: GolferAccounts
  @State private var tab: HomeTab = .play
  @State private var profile = false
  @State private var tour = false
  @State private var cameraLab = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var camera: CameraEntry? =
    CommandLine.arguments.contains("-openFullSwing") ? CameraEntry(map: .range) : nil
  @State private var sheet: HomeSheet?
  @State private var impact: ImpactEntry?
  @State private var scanEntry: ScanEntry?
  @State private var afterScan: (() -> Void)?
  @State private var returnAfterImpact: HomeSheet?
  // Present exactly one controller at a time, even on a slow sheet dismissal.
  @State private var afterSheet: (() -> Void)?

  var body: some View {
    Group {
      if tab == .sessions {
        NavigationStack {
          SessionHistory(state: state, resume: { round in
            start(round.map, resume: round)
            tab = .play
          }, clips: { camera = CameraEntry(clips: true) })
          .safeAreaInset(edge: .bottom, spacing: 0) { tabs }
        }
      } else {
        play.safeAreaInset(edge: .bottom, spacing: 0) { tabs }
      }
    }
    .background(Color.black.ignoresSafeArea())
    .fullScreenCover(isPresented: $profile) {
      GolferView { tab = .sessions; profile = false }
    }
    .sheet(item: $sheet, onDismiss: {
      let launch = afterSheet
      afterSheet = nil
      launch?()
    }) { item in
      sheetContent(item).foregroundStyle(linen).tint(accent)
        .presentationBackground(ink).presentationCornerRadius(26)
    }
    .fullScreenCover(isPresented: $tour) { TourPractice() }
    .fullScreenCover(isPresented: $cameraLab, onDismiss: { DimpleOrientation.apply(nil) }) {
      CameraLabView(golfer: state.golferID)
    }
    .fullScreenCover(isPresented: $lab) { ShotBuilder() }
    .fullScreenCover(item: $scanEntry, onDismiss: {
      // Wait for AR to release the camera and the cover to finish dismissing
      // before starting any of the three high-speed capture paths.
      let open = afterScan
      afterScan = nil
      open?()
    }) { entry in
      MatScanView(position: entry.position, closeTrail: entry.closeTrail, onFinish: { result in
        afterScan = { entry.open(result) }
        scanEntry = nil
      }, onSkip: {
        afterScan = { entry.open(nil) }
        scanEntry = nil
      })
    }
    .fullScreenCover(item: $impact, onDismiss: {
      if let destination = returnAfterImpact {
        returnAfterImpact = nil
        sheet = destination
      }
    }) { entry in
      StrikeView(pilot: entry.pilot, state: state, map: entry.map,
        options: entry.options, resume: entry.resume, scan: entry.scan) {
        if entry.resume == nil {
          returnAfterImpact = .game(entry.map, entry.pilot == .strike ? .lead : .horizontal, returning: true)
        }
        impact = nil
      } done: { impact = nil }
    }
    .fullScreenCover(item: $camera, onDismiss: {
      DimpleOrientation.apply(nil)
      state.reloadLibrary()
    }) { entry in
      FullSwingView(map: entry.map, resume: entry.resume, options: entry.options,
        showClips: entry.clips, golferID: state.golferID, position: entry.position,
        scan: entry.scan)
    }
    .alert("Could not open session", isPresented: Binding(
      get: { state.notice != nil }, set: { if !$0 { state.notice = nil } }
    )) {
      Button("OK") {}
    } message: { Text(state.notice ?? "") }
  }

  private var play: some View {
    var golfer = accounts.active
    var shots = PracticeShot.collect(state.saved, rounds: state.rounds, owner: state.golferID)
    var resume = state.rounds.firstPlayable
    #if targetEnvironment(simulator)
      if PracticeFixture.enabled {
        golfer = PracticeFixture.golfer
        shots = PracticeFixture.shots
        resume = PracticeFixture.round
      }
    #endif
    return PracticeDashboard(tab: $tab, golfer: golfer, shots: shots,
      resume: resume, profile: { profile = true }, more: { sheet = .more },
      open: { start($0) }, courses: { sheet = .catalog },
      continueGame: { start($0.map, resume: $0) })
      .id(state.golferID)
  }

  private func gameRow(_ title: String, icon: String, id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      HStack(spacing: 16) {
        Image(systemName: icon).font(.body).foregroundStyle(quiet).frame(width: 24).accessibilityHidden(true)
        Text(title)
        Spacer()
        Image(systemName: "arrow.up.right").font(.subheadline.weight(.medium)).foregroundStyle(quiet)
      }.font(.title3.weight(.medium)).padding(.vertical, 12).frame(minHeight: 67)
        .contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }

  private var tabs: some View {
    VStack(spacing: 0) {
      Divider()
      HStack(spacing: 0) {
        ForEach(HomeTab.allCases, id: \.self) { item in
          Button { tab = item } label: {
            HStack(spacing: 5) {
              Text(item.rawValue).font(.subheadline.weight(tab == item ? .bold : .medium))
              if tab == item { Circle().fill(accent).frame(width: 6, height: 6) }
            }.foregroundStyle(tab == item ? linen : quiet).frame(maxWidth: .infinity, minHeight: 54)
              .contentShape(Rectangle())
          }.buttonStyle(.plain).accessibilityIdentifier(item.rawValue.lowercased())
            .accessibilityAddTraits(tab == item ? .isSelected : [])
        }
      }
    }.background(Color.black.ignoresSafeArea())
  }

  private func advance(_ action: @escaping () -> Void) {
    afterSheet = action
    sheet = nil
  }

  private func setup(
    _ position: PhonePosition, scan: Bool, closeTrail: Bool = false,
    open: @escaping (MatScanSnapshot?) -> Void
  ) {
    advance {
      if scan {
        let entry = ScanEntry(position: position.scanPosition, closeTrail: closeTrail, open: open)
        state.releaseTrailCameraForScan {
          scanEntry = entry
        }
      } else {
        open(nil)
      }
    }
  }

  @ViewBuilder private func sheetContent(_ item: HomeSheet) -> some View {
    switch item {
    case .game(let map, let initialCamera, let returning):
      GameSetup(map: map, returningToPosition: returning, initialCamera: initialCamera, backToCourses: {
        advance { sheet = .catalog }
      }, openPilot: { pilot, options, scanMat in
        guard PlayCamera.legacyFixture else { return }
        setup(.trail, scan: scanMat, closeTrail: true) { scan in
          impact = ImpactEntry(map: map, pilot: pilot, options: options, scan: scan)
        }
      }) {
        options, model, scanMat in
        guard PlayCamera.allows(model) else { return }
        setup(PhonePosition(model), scan: scanMat, closeTrail: model == .closeTrail) { scan in
          switch model {
          case .swing: camera = CameraEntry(map: map, options: options, scan: scan)
          case .horizontal: state.prepareHorizontal(map, options: options, scan: scan)
          case .lead, .closeTrail:
            impact = ImpactEntry(map: map, pilot: model == .lead ? .strike : .closeIron, options: options, scan: scan)
          }
        }
      }
    case .catalog:
      ScrollView {
        VStack(spacing: 16) {
          SetupTitle(title: "Courses")
          ForEach(GameMap.courses) { course in
            Button {
              advance { start(course) }
            } label: {
              ZStack(alignment: .bottomLeading) {
                if course.id == "pebble" { CoursePhoto(height: 242) }
                LinearGradient(colors: [.clear, .black.opacity(0.9)], startPoint: .top, endPoint: .bottom)
                HStack {
                  VStack(alignment: .leading, spacing: 4) {
                    Text(course.summary.uppercased()).font(.caption2.bold()).tracking(1.5)
                    Text(course.name).font(.title.bold()).tracking(-0.6)
                  }
                  Spacer()
                  Image(systemName: "arrow.up.right").font(.title3).accessibilityHidden(true)
                }.padding(18)
              }.frame(minHeight: 150).clipShape(RoundedRectangle(cornerRadius: 12))
                .contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityIdentifier("course.\(course.id)")
          }
        }.padding(22)
      }.scrollBounceBehavior(.basedOnSize)
        .presentationDetents(typeSize.isAccessibilitySize ? [.large] : [.medium, .large])
    case .more:
      ScrollView {
        VStack(alignment: .leading, spacing: 0) {
          SetupTitle(title: "More")
          gameRow("Record only", icon: "video", id: "fullSwing") {
            advance { sheet = .recording }
          }
          Divider()
          gameRow("Camera Lab", icon: "camera.aperture", id: "cameraLab") {
            advance { state.releaseTrailCameraForScan { cameraLab = true } }
          }
          Divider()
          gameRow("Arc Lab", icon: "slider.horizontal.3", id: "arcLab") {
            advance { sheet = .lab }
          }
          Divider()
          gameRow("Settings", icon: "gearshape", id: "playSettings") {
            advance { sheet = .settings }
          }
        }.padding(24)
      }.scrollBounceBehavior(.basedOnSize).presentationDetents([.medium, .large])
    case .recording:
      RecordingSetup { position, scanMat in
        setup(position, scan: scanMat) { scan in
          camera = CameraEntry(position: position, scan: scan)
        }
      }
    case .settings:
      PlaySettings()
    case .lab:
      VStack(alignment: .leading, spacing: 0) {
        SetupTitle(title: "Arc Lab")
        gameRow("Build a shot", icon: "slider.horizontal.3", id: "shotLab") {
          advance { lab = true }
        }
        if GolfRuntime.available() {
          Divider()
          gameRow("Watch in 3D", icon: "mountain.2", id: "tourRange") {
            advance { tour = true }
          }
        }
        Text("Experiments stay out of your score and session history.")
          .foregroundStyle(quiet).font(.footnote).padding(.top, 12)
      }.padding(24).presentationDetents([.medium, .large])
    }
  }

  private func start(_ map: GameMap?, resume: RoundRecord? = nil) {
    guard let map else { return }
    if let resume, !PlayCamera.allows(resume.camera) { return }
    if let resume, resume.camera.usesBurst {
      let last = state.shots(in: resume.id).first
      guard let pilot = resume.impactPilot(lastClub: last?.impactClub ?? last?.game?.club) else { return }
      impact = ImpactEntry(map: map, pilot: pilot, options: resume.options, resume: resume)
      return
    }
    #if targetEnvironment(macCatalyst)
      if let resume { state.open(resume) } else { state.begin(map) }
    #else
      #if targetEnvironment(simulator)
        if CommandLine.arguments.contains("-exampleRecorder") {
          if let resume { state.open(resume) }
          else if case .practice = map.renderer { state.begin(map) }
          else { state.prepareHorizontal(map, options: GameOptions()) }
          return
        }
      #endif
      if let resume {
        switch resume.camera {
        case .swing: camera = CameraEntry(map: map, resume: resume)
        case .horizontal: state.open(resume)
        case .lead, .closeTrail: break  // Routed before any recorder fallback.
        }
      } else {
        sheet = .game(map, PlayCamera.initial)
      }
    #endif
  }
}

/// Choosing a video position never changes the camera for the next game.
private struct RecordingSetup: View {
  @State private var position = PhonePosition.behind
  @State private var placement = false
  let proceed: (PhonePosition, Bool) -> Void

  var body: some View {
    VStack(spacing: 0) {
      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          SetupTitle(title: "Record only")
          PositionPicker(selection: $position, recordOnly: true) { placement = true }
          Text("Record continuously until you tap Stop. No ball detection or scoring. You can skip height and alignment for video.")
            .font(.subheadline).foregroundStyle(quiet)
        }.padding(22)
      }.scrollBounceBehavior(.basedOnSize)
      CameraSetupActions(title: "Set up camera") { proceed(position, $0) }
    }
    .presentationDetents([.large]).presentationDragIndicator(.visible)
    .sheet(isPresented: $placement) { HorizontalGuide() }
  }
}

extension Array where Element == RoundRecord {
  var firstPlayable: RoundRecord? {
    filter { PlayCamera.allows($0.camera) }.firstResumable
  }

  var firstResumable: RoundRecord? {
    first { $0.ended == nil && $0.map != nil && $0.previewSession != true }
  }
}
