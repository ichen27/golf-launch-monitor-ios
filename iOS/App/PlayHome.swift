import SwiftUI

struct GameHost: View {
  @StateObject private var state = Session()
  var body: some View {
    Group {
      if let round = state.round, let map = round.map {
        switch map.renderer {
        case .practice: RecorderView(state: state)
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
  }
}

/// Setup is transient. A new round only becomes part of history when
/// the player starts the camera, so backing out never creates an empty round.
private struct CameraEntry: Identifiable {
  let id = UUID()
  var map: GameMap?
  var resume: RoundRecord?
  var clips = false
}

struct PlayHome: View {
  @ObservedObject var state: Session
  @State private var history = false
  @State private var tour = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var camera: CameraEntry? =
    CommandLine.arguments.contains("-openFullSwing")
    ? CameraEntry(map: .range) : nil
  @State private var courses = false
  @State private var resume: RoundRecord?
  @State private var detail: RoundRecord?
  var body: some View {
    VStack(spacing: 12) {
      HStack {
        Lockup(height: 26)
        Spacer()
        Button {
          history = true
        } label: {
          Label("Sessions", systemImage: "clock.arrow.circlepath")
        }.buttonStyle(ToolButton()).accessibilityIdentifier("sessions")
      }
      VStack(spacing: 12) {
        #if targetEnvironment(macCatalyst)
          card(mode: .range, title: "Recorder", note: "Analyze example clips", id: "range") {
            start(.range)
          }
        #else
          card(mode: .range, title: "Range", note: "Open practice", id: "range") {
            start(.range)
          }
          card(
            mode: .course, title: "Play a Course",
            note: GameMap.courses.first?.name ?? "Choose a course", id: "course"
          ) {
            if GameMap.courses.count == 1, let first = GameMap.courses.first {
              start(first)
            } else {
              courses = true
            }
          }
          card(
            mode: .closest, title: GameMap.closest.name, note: "Precision challenge", id: "closest"
          ) {
            start(.closest)
          }
        #endif
      }.frame(maxHeight: .infinity)
      if let last = state.rounds.first {
        Button {
          if last.ended == nil && last.map != nil {
            start(last.map, resume: last)
          } else {
            detail = last
          }
        } label: {
          HStack(spacing: 10) {
            Image(systemName: last.ended == nil ? "play.fill" : "list.bullet")
              .font(.footnote.bold()).foregroundStyle(ink).frame(width: 34, height: 34)
              .background(accent, in: Circle())
            VStack(alignment: .leading, spacing: 1) {
              Text(last.ended == nil ? "Resume" : "Last session").font(.caption).foregroundStyle(
                quiet)
              Text(last.title).fontWeight(.semibold)
            }
            Spacer()
            Text(
              last.mode == .course
                ? "Hole \(last.checkpoint?.number ?? 1)  ·  \(state.shots(in:last.id).shotCount)"
                : "\(state.shots(in:last.id).shotCount)"
            ).foregroundStyle(quiet).font(.caption)
            Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(faint)
          }.font(.subheadline.monospacedDigit()).lineLimit(1).padding(.leading, 9)
            .padding(.trailing, 18).frame(height: 52).frost()
        }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
      }
      #if !targetEnvironment(macCatalyst)
        Divider()
        HStack(spacing: 4) {
          tool("Record", "video", "fullSwing") { camera = CameraEntry() }
          tool("Clips", "play.rectangle", "clips") { camera = CameraEntry(clips: true) }
          tool("Shot Lab", "slider.horizontal.3", "shotLab") { lab = true }
          if GolfRuntime.available() {
            tool("Tour Range", "mountain.2", "tourRange") { tour = true }
          }
        }
      #endif
    }.padding(.horizontal, 18).padding(.vertical, 14).frame(maxWidth: 620, maxHeight: .infinity)
      .frame(maxWidth: .infinity).background(backdrop).statusBarHidden()
      .confirmationDialog("Choose a course", isPresented: $courses) {
        ForEach(GameMap.courses) { map in Button(map.name) { start(map) } }
      }
      .fullScreenCover(isPresented: $tour) { TourPractice() }
      .fullScreenCover(
        item: $camera,
        onDismiss: {
          state.saved = Store.list()
          state.rounds = RoundRecord.list()
        }
      ) { entry in
        FullSwingView(map: entry.map, resume: entry.resume, showClips: entry.clips)
      }
      .fullScreenCover(isPresented: $lab) { ShotLab() }
      .sheet(isPresented: $history, onDismiss: openSelection) {
        SessionHistory(state: state, resume: $resume)
      }
      .sheet(item: $detail) { item in NavigationStack { SessionDetail(state: state, round: item) } }
      .alert(
        "Could not open session",
        isPresented: Binding(get: { state.notice != nil }, set: { if !$0 { state.notice = nil } })
      ) {
        Button("OK") {}
      } message: {
        Text(state.notice ?? "")
      }
  }
  private func start(_ map: GameMap?, resume: RoundRecord? = nil) {
    guard let map else { return }
    #if targetEnvironment(macCatalyst)
      if let resume { state.open(resume) } else { state.begin(map) }
    #else
      #if targetEnvironment(simulator)
        // Keep the bundled landscape movie fixtures available to regression
        // tests without changing the normal simulator or device entry path.
        if CommandLine.arguments.contains("-exampleRecorder") {
          if let resume { state.open(resume) } else { state.begin(map) }
          return
        }
      #endif
      camera = CameraEntry(map: map, resume: resume)
    #endif
  }

  private func tool(_ title: String, _ icon: String, _ id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      VStack(spacing: 6) {
        Image(systemName: icon).font(.system(size: 19, weight: .medium)).frame(height: 24)
        Text(title).font(.caption.weight(.medium)).lineLimit(1).minimumScaleFactor(0.8)
      }.frame(maxWidth: .infinity, minHeight: 52).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }

  func openSelection() {
    if let resume {
      start(resume.map, resume: resume)
      self.resume = nil
    }
  }
  func card(mode: GameMode, title: String, note: String, id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      GeometryReader { geo in
        let compact = geo.size.height < 135
        ZStack(alignment: .bottom) {
          Image(mode == .range ? "Range" : mode == .course ? "Coast" : "Pin")
            .resizable().scaledToFill()
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped().allowsHitTesting(false).accessibilityHidden(true)
          // The art stays bright at the top and fades to warm black under the title.
          LinearGradient(
            stops: [
              .init(color: ink.opacity(0.95), location: 0),
              .init(color: ink.opacity(0.7), location: 0.28),
              .init(color: ink.opacity(0), location: 0.8),
            ], startPoint: .bottom, endPoint: .top)
          HStack(alignment: .bottom, spacing: 6) {
            VStack(alignment: .leading, spacing: 2) {
              Text(title).font(.serif(compact ? 22 : 27)).minimumScaleFactor(0.66)
              Text(note).foregroundStyle(quiet).font(.subheadline).minimumScaleFactor(0.8)
            }.lineLimit(1)
            Spacer(minLength: 0)
            Image(systemName: "chevron.right").font(.footnote.bold())
              .foregroundStyle(linen).frame(width: 32, height: 32)
              .background(linen.opacity(0.14), in: Circle())
          }.padding(.horizontal, compact ? 12 : 16).padding(.bottom, compact ? 10 : 14)
        }.surface(radius: 26)
      }.contentShape(Rectangle())
    }.buttonStyle(ModePress()).accessibilityIdentifier(id)
  }
}

private struct ModePress: ButtonStyle {
  @Environment(\.accessibilityReduceMotion) var reduceMotion
  func makeBody(configuration: Configuration) -> some View {
    configuration.label
      .scaleEffect(configuration.isPressed && !reduceMotion ? 0.975 : 1)
      .opacity(configuration.isPressed ? 0.8 : 1)
      .animation(reduceMotion ? nil : .easeOut(duration: 0.15), value: configuration.isPressed)
  }
}
