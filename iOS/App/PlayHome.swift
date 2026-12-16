import SwiftUI

struct GameHost: View {
  @StateObject private var state = Session()
  var body: some View {
    Group {
      if let round = state.round, let map = round.map {
        switch map.renderer {
        case .practice: RecorderView(state: state)
        case .analytics:
          #if targetEnvironment(macCatalyst)
            RecorderView(state: state)
          #else
            HorizontalLab(state: state).id(round.id)
          #endif
        case .web(let resource):
          #if targetEnvironment(macCatalyst)
            RecorderView(state: state)
          #else
            CourseView(state: state, resource: resource).id(round.id)
          #endif
        }
      } else {
        PlayHome(state: state)
      }
    }.tint(accent).foregroundStyle(linen).background(ink.ignoresSafeArea())
      .onChange(of: state.round?.camera, initial: true) { _, camera in
        DimpleOrientation.apply(camera)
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
}

private enum HomeSheet: Identifiable {
  case game(GameMap, GameCamera), catalog, more, lab, settings
  var id: String {
    switch self {
    case .game(let map, _): return map.id
    case .catalog: return "catalog"
    case .more: return "more"
    case .lab: return "lab"
    case .settings: return "settings"
    }
  }
}

struct PlayHome: View {
  @ObservedObject var state: Session
  @State private var history = false
  @State private var tour = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var camera: CameraEntry? =
    CommandLine.arguments.contains("-openFullSwing") ? CameraEntry(map: .range) : nil
  @State private var sheet: HomeSheet?
  @State private var strike = false
  @State private var returnToSwing = false
  // Present exactly one controller at a time, even on a slow sheet dismissal.
  @State private var afterSheet: (() -> Void)?

  var body: some View {
    Group {
      if history {
        NavigationStack {
          SessionHistory(state: state, resume: { round in
            start(round.map, resume: round)
            history = false
          }, clips: { camera = CameraEntry(clips: true) })
          .safeAreaInset(edge: .bottom, spacing: 0) { tabs }
        }
      } else {
        play.safeAreaInset(edge: .bottom, spacing: 0) { tabs }
      }
    }
    .background(backdrop)
    .sheet(item: $sheet, onDismiss: {
      let launch = afterSheet
      afterSheet = nil
      launch?()
    }) { item in
      sheetContent(item).foregroundStyle(linen).tint(accent)
        .presentationBackground(panel).presentationCornerRadius(30)
    }
    .fullScreenCover(isPresented: $tour) { TourPractice() }
    .fullScreenCover(isPresented: $lab) { ShotBuilder() }
    .fullScreenCover(isPresented: $strike, onDismiss: {
      if returnToSwing {
        returnToSwing = false
        sheet = .game(.range, .swing)
      }
    }) {
      StrikeView {
        returnToSwing = true
        strike = false
      } done: { strike = false }
    }
    .fullScreenCover(item: $camera, onDismiss: {
      state.saved = Store.list()
      state.rounds = RoundRecord.list()
    }) { entry in
      FullSwingView(map: entry.map, resume: entry.resume, options: entry.options, showClips: entry.clips)
    }
    .alert("Could not open session", isPresented: Binding(
      get: { state.notice != nil }, set: { if !$0 { state.notice = nil } }
    )) {
      Button("OK") {}
    } message: { Text(state.notice ?? "") }
  }

  private var play: some View {
    GeometryReader { geo in
      let resume = state.rounds.firstResumable
      let height = geo.size.height
      ScrollView {
        VStack(spacing: 0) {
          HStack {
            Lockup(height: 25)
            Spacer()
            #if !targetEnvironment(macCatalyst)
              Button { sheet = .more } label: {
                Image(systemName: "ellipsis").font(.title3.weight(.semibold))
                  .frame(width: 44, height: 44).contentShape(Rectangle())
              }.buttonStyle(.plain).accessibilityLabel("More").accessibilityIdentifier("morePlay")
            #endif
          }.padding(.leading, 24).padding(.trailing, 12).frame(minHeight: 70)
          CoursePhoto(height: min(295, max(112, height - (resume == nil ? 402 : 526))))
          VStack(spacing: 0) {
            Text("PLAY").font(.caption2.bold()).tracking(2).foregroundStyle(quiet)
              .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 24).padding(.bottom, 4)
            #if targetEnvironment(macCatalyst)
              gameRow("Recorder", icon: "video", id: "range") { start(.range) }
            #else
              gameRow("Range", icon: "figure.golf", id: "range") { start(.range) }
              Divider()
              gameRow("Play a Course", icon: "flag", id: "course") {
                if GameMap.courses.count == 1 { start(GameMap.courses.first) }
                else { sheet = .catalog }
              }
              Divider()
              gameRow(GameMap.closest.name, icon: "scope", id: "closest") { start(.closest) }
              Divider()
              gameRow(GameMap.shotLab.name, icon: GameMode.shotLab.icon, id: "shotLabMode") {
                start(.shotLab)
              }
            #endif
            if let resume {
              Spacer(minLength: 16)
              Button { start(resume.map, resume: resume) } label: {
                HStack {
                  VStack(alignment: .leading, spacing: 3) {
                    Text("Resume " + resume.title).font(.headline)
                    Text(resume.camera.label).font(.subheadline).foregroundStyle(quiet)
                    Text(resume.mode == .course
                      ? "Hole \(resume.currentHole) · \((resume.options?.holes ?? .all).rawValue)"
                      : resume.started.formatted(date: .abbreviated, time: .shortened))
                      .font(.subheadline).foregroundStyle(quiet)
                  }
                  Spacer()
                  Image(systemName: "arrow.right")
                }.padding(16).background(raised, in: RoundedRectangle(cornerRadius: 17))
              }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
            }
          }.padding(.horizontal, 24).padding(.bottom, 16)
        }.frame(minHeight: height, alignment: .top)
      }.scrollBounceBehavior(.basedOnSize)
    }
  }

  private func gameRow(_ title: String, icon: String, id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      HStack(spacing: 16) {
        Image(systemName: icon).frame(width: 26).accessibilityHidden(true)
        Text(title)
        Spacer()
        Image(systemName: "chevron.right").font(.subheadline.weight(.medium)).foregroundStyle(quiet)
      }.font(.title3.weight(.medium)).padding(.vertical, 12).frame(minHeight: 67)
        .contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }

  private var tabs: some View {
    VStack(spacing: 0) {
      Divider()
      HStack(spacing: 0) {
        tab("Play", icon: "figure.golf", selected: !history) { history = false }
        tab("Sessions", icon: "clock.arrow.circlepath", selected: history) { history = true }
      }.padding(.vertical, 6)
    }.background(ink)
  }

  private func tab(_ name: String, icon: String, selected: Bool, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      VStack(spacing: 5) {
        Image(systemName: icon).font(.system(size: 21, weight: .medium))
        Text(name).font(.caption.weight(.semibold))
      }.foregroundStyle(selected ? accent : quiet).frame(maxWidth: .infinity, minHeight: 49)
        .contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(name.lowercased())
      .accessibilityAddTraits(selected ? .isSelected : [])
  }

  private func advance(_ action: @escaping () -> Void) {
    afterSheet = action
    sheet = nil
  }

  @ViewBuilder private func sheetContent(_ item: HomeSheet) -> some View {
    switch item {
    case .game(let map, let initialCamera):
      GameSetup(map: map, initialCamera: initialCamera, openStrike: { advance { strike = true } }) {
        options, model in
        advance {
          switch model {
          case .swing: camera = CameraEntry(map: map, options: options)
          case .horizontal: state.prepareHorizontal(map, options: options)
          }
        }
      }
    case .catalog:
      NavigationStack {
        List(GameMap.courses) { course in
          Button {
            advance { start(course) }
          } label: {
            VStack(alignment: .leading) {
              if course.id == "pebble" { CoursePhoto(height: 135).clipShape(.rect(cornerRadius: 14)) }
              Text(course.name).font(.headline)
              Text("\(course.holes) holes").foregroundStyle(quiet)
            }
          }.buttonStyle(.plain)
        }.reviewSurface().navigationTitle("Courses")
      }
    case .more:
      ScrollView {
        VStack(alignment: .leading, spacing: 0) {
          SetupTitle(title: "More")
          gameRow("Record only", icon: "video", id: "fullSwing") {
            advance { camera = CameraEntry() }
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
    #if targetEnvironment(macCatalyst)
      if let resume { state.open(resume) } else { state.begin(map) }
    #else
      #if targetEnvironment(simulator)
        if CommandLine.arguments.contains("-exampleRecorder") {
          if let resume { state.open(resume) } else { state.begin(map) }
          return
        }
      #endif
      if let resume {
        switch resume.camera {
        case .swing: camera = CameraEntry(map: map, resume: resume)
        case .horizontal: state.open(resume)
        }
      } else {
        sheet = .game(map, .preferred())
      }
    #endif
  }
}

extension Array where Element == RoundRecord {
  var firstResumable: RoundRecord? {
    first { $0.ended == nil && $0.map != nil }
  }
}
