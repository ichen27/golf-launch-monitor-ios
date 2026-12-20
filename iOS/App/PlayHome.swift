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
}

// Keep the camera and the originating game in the same presentation item.
// A separate state property can still have its previous value when the cover opens.
private struct ImpactEntry: Identifiable {
  let id = UUID()
  let map: GameMap
  let pilot: ImpactPilot
  var options: GameOptions?
  var resume: RoundRecord?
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
  @Environment(\.dynamicTypeSize) private var typeSize
  @State private var history = false
  @State private var tour = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var camera: CameraEntry? =
    CommandLine.arguments.contains("-openFullSwing") ? CameraEntry(map: .range) : nil
  @State private var sheet: HomeSheet?
  @State private var impact: ImpactEntry?
  @State private var returnAfterImpact: HomeSheet?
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
    .fullScreenCover(item: $impact, onDismiss: {
      if let destination = returnAfterImpact {
        returnAfterImpact = nil
        sheet = destination
      }
    }) { entry in
      StrikeView(pilot: entry.pilot, state: state, map: entry.map,
        options: entry.options, resume: entry.resume) {
        if entry.resume == nil {
          returnAfterImpact = .game(entry.map, entry.pilot == .strike ? .lead : .horizontal)
        }
        impact = nil
      } done: { impact = nil }
    }
    .fullScreenCover(item: $camera, onDismiss: {
      state.reloadLibrary()
    }) { entry in
      FullSwingView(map: entry.map, resume: entry.resume, options: entry.options, showClips: entry.clips, golferID: state.golferID)
    }
    .alert("Could not open session", isPresented: Binding(
      get: { state.notice != nil }, set: { if !$0 { state.notice = nil } }
    )) {
      Button("OK") {}
    } message: { Text(state.notice ?? "") }
  }

  private var play: some View {
    GeometryReader { geo in
      let top = geo.safeAreaInsets.top
      let height = geo.size.height
      let resume = state.rounds.firstResumable
      let margin: CGFloat = geo.size.width < 375 ? 18 : 26
      ScrollView {
        VStack(spacing: 0) {
          masthead(top: top, margin: margin)
          VStack(spacing: 0) {
            #if targetEnvironment(macCatalyst)
              gameRow("Recorder", icon: "video", id: "range") { start(.range) }
            #else
              let rowHeight = min(86, max(66, height * (resume == nil ? 0.115 : 0.102)))
              destination("Range", artwork: "PlayDrive", id: "range", height: rowHeight) {
                start(.range)
              }
              Divider()
              destination("Play a Course", artwork: "PlayCourse", id: "course", height: rowHeight) {
                sheet = .catalog
              }
              Divider()
              destination(GameMap.closest.name, artwork: "PlayPrecision", id: "closest", height: rowHeight) {
                start(.closest)
              }
              Divider()
              destination(GameMap.shotLab.name, artwork: "PlayLab", id: "shotLabMode", height: rowHeight) {
                start(.shotLab)
              }
            #endif
            if let resume {
              continuation(resume).padding(.top, 18)
            }
          }
          .font((geo.size.width < 375 ? Font.title2 : .title).weight(.medium))
          .padding(.horizontal, margin).padding(.bottom, 22)
        }
        .frame(minHeight: height + top, alignment: .top)
      }
      .scrollBounceBehavior(.basedOnSize)
      .ignoresSafeArea(.container, edges: .top)
    }
  }

  // Only the photograph extends under the status bar. On a short display the
  // photograph gives up space first, then the entire menu can scroll.
  private func masthead(top: CGFloat, margin: CGFloat) -> some View {
    HStack {
      Lockup(height: 31)
      Spacer()
      #if !targetEnvironment(macCatalyst)
        Button { sheet = .more } label: {
          Image(systemName: "ellipsis").font(.title3.weight(.semibold))
            .frame(width: 44, height: 44)
            .background(.white.opacity(0.09), in: Circle())
            .contentShape(Circle())
        }.buttonStyle(.plain).accessibilityLabel("More").accessibilityIdentifier("morePlay")
      #endif
    }
    .padding(.horizontal, margin).padding(.top, top + 12)
    .frame(minHeight: top + 208, maxHeight: .infinity, alignment: .top)
    .background {
      GeometryReader { size in
        Image("TeeBox").resizable().scaledToFill()
          .frame(width: size.size.width, height: size.size.height + 38)
          .clipped()
          .overlay {
            LinearGradient(stops: [
              .init(color: .clear, location: 0.63),
              .init(color: ink.opacity(0.26), location: 0.76),
              .init(color: ink, location: 1)
            ], startPoint: .top, endPoint: .bottom)
          }
      }.allowsHitTesting(false).accessibilityHidden(true)
    }
  }

  private func destination(
    _ title: String, artwork: String, id: String, height: CGFloat, action: @escaping () -> Void
  ) -> some View {
    Button(action: action) {
      HStack(spacing: 16) {
        Image(artwork).resizable().frame(width: 34, height: 34).accessibilityHidden(true)
        Text(title).tracking(-0.65)
          .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
        Spacer(minLength: 0)
        Image(systemName: "arrow.right").font(.title3).foregroundStyle(quiet)
          .accessibilityHidden(true)
      }
      .padding(.vertical, 14).frame(minHeight: height).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }

  private func continuation(_ round: RoundRecord) -> some View {
    let detail = round.mode == .course
      ? "Hole \(round.currentHole) · \((round.options?.holes ?? .all).rawValue)"
      : round.started.formatted(date: .abbreviated, time: .shortened)
    let layout = typeSize.isAccessibilitySize
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
      : AnyLayout(HStackLayout(spacing: 12))
    return Button { start(round.map, resume: round) } label: {
      layout {
        VStack(alignment: .leading, spacing: 4) {
          Text(round.title).font(.headline)
          Text(round.camera.label).font(.subheadline).foregroundStyle(quiet)
          Text(detail).font(.subheadline).foregroundStyle(quiet)
        }
        if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
        Label("Resume", systemImage: "play.fill")
          .font(.subheadline.weight(.semibold)).foregroundStyle(accent)
      }
      .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(.horizontal, 18).padding(.vertical, 15)
      .background(panel, in: RoundedRectangle(cornerRadius: 18))
    }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
      .accessibilityLabel("Resume \(round.title)").accessibilityValue("\(round.camera.label), \(detail)")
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
      GameSetup(map: map, initialCamera: initialCamera, backToCourses: {
        advance { sheet = .catalog }
      }, openPilot: { pilot, options in
        advance { impact = ImpactEntry(map: map, pilot: pilot, options: options) }
      }) {
        options, model in
        advance {
          switch model {
          case .swing: camera = CameraEntry(map: map, options: options)
          case .horizontal: state.prepareHorizontal(map, options: options)
          case .lead, .closeTrail:
            impact = ImpactEntry(map: map, pilot: model == .lead ? .strike : .closeIron, options: options)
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
              VStack(spacing: 0) {
                if course.id == "pebble" { CoursePhoto(height: 184) }
                HStack {
                  VStack(alignment: .leading, spacing: 4) {
                    Text(course.name).font(.title2.bold())
                    Text(course.summary).font(.subheadline).foregroundStyle(quiet)
                  }
                  Spacer()
                  Image(systemName: "arrow.right").font(.title3).foregroundStyle(accent)
                    .accessibilityHidden(true)
                }.padding(16)
              }.surface(fill: raised).contentShape(Rectangle())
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
        sheet = .game(map, .preferred())
      }
    #endif
  }
}

extension Array where Element == RoundRecord {
  var firstResumable: RoundRecord? {
    first { $0.ended == nil && $0.map != nil && $0.previewSession != true }
  }
}
