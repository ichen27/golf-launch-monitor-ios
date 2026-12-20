import SwiftUI

struct GameHost: View {
  @StateObject private var accounts = GolferAccounts()

  var body: some View {
    GolfSessionHost(state: accounts.session).environmentObject(accounts)
      .environment(\.golfBag, accounts.active?.clubs ?? [])
  }
}

private struct GolfSessionHost: View {
  @ObservedObject var state: Session
  var body: some View {
    Group {
      if let round = state.round, round.portrait == true {
        FullSwingStudio(resume: round, golferID: state.golferID) {
          state.round = nil
          state.reloadLibrary()
          DimpleOrientation.apply(.rear)
        }.id(round.id)
      } else if let round = state.round, let map = round.map {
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

struct PlayHome: View {
  @EnvironmentObject private var accounts: GolferAccounts
  @State private var profile = false
  @ObservedObject var state: Session
  @State private var history = false
  @State private var tour = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var fullSwing = CommandLine.arguments.contains("-openFullSwing")
  @State private var courses = false
  @State private var resume: RoundRecord?
  @State private var detail: RoundRecord?
  var body: some View {
    VStack(spacing: 14) {
      HStack(spacing: 10) {
        Lockup().padding(.leading, 4)
        Spacer()
        #if !targetEnvironment(macCatalyst)
          if GolfRuntime.available() {
            Button {
              tour = true
            } label: {
              Label("Tour Range", systemImage: "mountain.2")
            }.accessibilityIdentifier("tourRange")
          }
          Button {
            fullSwing = true
          } label: {
            ViewThatFits(in: .horizontal) {
              Label("Full swing", systemImage: "person.fill.viewfinder")
              Image(systemName: "person.fill.viewfinder")
            }
          }.accessibilityLabel("Full swing").accessibilityIdentifier("fullSwing")
          Button {
            lab = true
          } label: {
            Label("Shot Lab", systemImage: "slider.horizontal.3")
          }.accessibilityIdentifier("shotLab")
        #endif
        Button {
          history = true
        } label: {
          Label("Sessions", systemImage: "clock.arrow.circlepath")
        }.accessibilityIdentifier("sessions")
        Button { profile = true } label: {
          if let golfer = accounts.active {
            GolferAvatar(golfer: golfer, size: 38)
          } else {
            Image(systemName: "person.crop.circle").font(.title).foregroundStyle(accent)
          }
        }.buttonStyle(.plain).frame(width: 44, height: 44)
          .accessibilityLabel(accounts.active.map { "Me, " + $0.name } ?? "Me, Guest")
          .accessibilityIdentifier("me")
      }.buttonStyle(ToolButton()).lineLimit(1).minimumScaleFactor(0.76)
      HStack(spacing: 12) {
        #if targetEnvironment(macCatalyst)
          card(mode: .range, title: "Recorder", note: "Analyze example clips", id: "range") {
            state.begin(.range)
          }
        #else
          card(mode: .range, title: "Range", note: "Open practice", id: "range") {
            state.begin(.range)
          }
          card(
            mode: .course, title: "Play a Course",
            note: GameMap.courses.first?.name ?? "Choose a course", id: "course"
          ) {
            if GameMap.courses.count == 1, let first = GameMap.courses.first {
              state.begin(first)
            } else {
              courses = true
            }
          }
          card(
            mode: .closest, title: GameMap.closest.name, note: "Precision challenge", id: "closest"
          ) {
            state.begin(.closest)
          }
        #endif
      }.frame(maxHeight: 380)
      if let last = state.rounds.first {
        Button {
          if last.ended == nil && last.map != nil { state.open(last) } else { detail = last }
        } label: {
          HStack(spacing: 10) {
            Image(systemName: last.ended == nil ? "play.fill" : "list.bullet")
              .font(.footnote.bold()).foregroundStyle(ink).frame(width: 34, height: 34)
              .background(accent, in: Circle())
            Text(last.ended == nil ? "Resume" : "Last session").fontWeight(.semibold)
            Text(last.title).foregroundStyle(quiet)
            Spacer()
            Text(
              last.mode == .course
                ? "Hole \(last.checkpoint?.number ?? 1)  ·  \(state.shots(in:last.id).shotCount)"
                : "\(state.shots(in:last.id).shotCount)"
            ).foregroundStyle(quiet)
            Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(faint)
          }.font(.subheadline.monospacedDigit()).lineLimit(1).padding(.leading, 9)
            .padding(.trailing, 18).frame(height: 52).frost()
        }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
      } else {
        Label("Shots and videos save on this device", systemImage: "internaldrive").font(
          .footnote
        ).foregroundStyle(quiet)
      }
    }.padding(.horizontal, 18).padding(.vertical, 14).frame(maxWidth: 1050, maxHeight: .infinity)
      .frame(maxWidth: .infinity).background(backdrop).statusBarHidden()
      .confirmationDialog("Choose a course", isPresented: $courses) {
        ForEach(GameMap.courses) { map in Button(map.name) { state.begin(map) } }
      }
      .fullScreenCover(isPresented: $profile, onDismiss: {
        DimpleOrientation.apply(.rear)
        openSelection()
      }) {
        GolferView(resume: $resume)
      }
      .fullScreenCover(isPresented: $tour) { TourPractice() }
      .fullScreenCover(isPresented: $fullSwing, onDismiss: {
        state.reloadLibrary()
        DimpleOrientation.apply(.rear)
      }) {
        FullSwingStudio(golferID: state.golferID)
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
  func openSelection() {
    if let resume {
      state.open(resume)
      self.resume = nil
    }
  }
  func card(mode: GameMode, title: String, note: String, id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      GeometryReader { geo in
        let compact = geo.size.height < 200
        ZStack(alignment: .bottom) {
          Image(mode == .range ? "Range" : mode == .course ? "Coast" : "Pin")
            .resizable().scaledToFill()
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped().accessibilityHidden(true)
          // The art stays bright at the top and fades to warm black under the title.
          LinearGradient(
            stops: [
              .init(color: ink.opacity(0.95), location: 0),
              .init(color: ink.opacity(0.7), location: 0.28),
              .init(color: ink.opacity(0), location: 0.62),
            ], startPoint: .bottom, endPoint: .top)
          HStack(alignment: .bottom, spacing: 6) {
            VStack(alignment: .leading, spacing: 2) {
              Text(title).font(.serif(compact ? 22 : 27)).minimumScaleFactor(0.66)
              Text(note).foregroundStyle(quiet).font(.subheadline).minimumScaleFactor(0.8)
            }.lineLimit(1)
            Spacer(minLength: 0)
            Image(systemName: "arrow.up.right").font(.footnote.bold())
              .foregroundStyle(linen).frame(width: 32, height: 32)
              .background(linen.opacity(0.14), in: Circle())
          }.padding(.horizontal, compact ? 12 : 16).padding(.bottom, compact ? 10 : 14)
        }.surface(radius: 26)
      }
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
