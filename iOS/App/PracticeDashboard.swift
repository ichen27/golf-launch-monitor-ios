import SwiftUI

enum HomeTab: String, CaseIterable { case play = "Play", progress = "Progress", sessions = "Sessions" }

struct PracticeDashboard: View {
  @Binding var tab: HomeTab
  let golfer: Golfer?
  let shots: [PracticeShot]
  let resume: RoundRecord?
  let profile: () -> Void
  let more: () -> Void
  let open: (GameMap) -> Void
  let courses: () -> Void
  let continueGame: (RoundRecord) -> Void
  @Environment(\.dynamicTypeSize) private var type
  @State private var selection: PracticeShot.Club?
  @State private var weeks = 4
  @State private var confirm = false
  @State private var challenge: CarryChallenge?
  @State private var now = Date()
  private let orange = accent
  private var key: String { CarryChallenge.key(golfer?.id) }

  var body: some View {
    let stats = PracticeProgress(shots, weeks: weeks, now: now)
    let selected = selection ?? challenge?.club ?? shots.first?.club
    let club = stats.clubs.first { $0.id == selected } ?? stats.clubs.first
    GeometryReader { geometry in
      // The inset tab bar can occupy part of the ScrollView's proposed size.
      let available = geometry.size.height - geometry.safeAreaInsets.bottom
      let compact = available < 705
      let gap: CGFloat = compact ? 7 : 11
      ScrollViewReader { scroll in
        ScrollView {
          VStack(alignment: .leading, spacing: 0) {
            header.padding(.bottom, compact ? 2 : 7).id("dashboardTop")
            if tab == .play {
              greeting.padding(.bottom, gap)
              Divider()
              week(stats).padding(.vertical, gap)
              Divider()
              if let club {
                highlights(club, stats: stats).padding(.vertical, gap)
              } else {
                welcome.padding(.vertical, gap + 6)
              }
              Divider()
              if let resume {
                continuation(resume).padding(.vertical, compact ? 6 : 10)
                Divider()
              }
              Text("NEW SESSION").font(.caption.weight(.medium)).tracking(2)
                .foregroundStyle(quiet).padding(.top, gap + 4).padding(.bottom, gap)
              let reserved: CGFloat = (compact ? 409 : 455) + (resume == nil ? 0 : 65)
              modes(height: min(138, max(85, (available - reserved) / 2)))
            } else {
              progress(stats, club: club, scroll: scroll)
            }
          }.frame(maxWidth: 560, alignment: .leading)
            .padding(.horizontal, geometry.size.width < 375 ? 17 : 24)
            .padding(.top, 3).padding(.bottom, 8).frame(maxWidth: .infinity)
        }.scrollBounceBehavior(.basedOnSize).id(tab)
      }
    }.foregroundStyle(.white).background(Color.black.ignoresSafeArea())
      .onAppear {
        now = Date()
        if let data = UserDefaults.standard.data(forKey: key) {
          challenge = try? JSONDecoder().decode(CarryChallenge.self, from: data)
        }
      }
      .onChange(of: shots.first?.date) { _, _ in now = Date() }
      .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification)) { _ in now = Date() }
      .onReceive(NotificationCenter.default.publisher(for: .NSCalendarDayChanged)) { _ in now = Date() }
      .alert("Start a Range challenge?", isPresented: $confirm) {
        Button("Start challenge") {
          guard let club else { return }
          let goal = CarryChallenge(club: club.id, target: Int(club.average.rounded()), started: Date())
          challenge = goal
          UserDefaults.standard.set(try? JSONEncoder().encode(goal), forKey: key)
          open(.range)
        }
        Button("Cancel", role: .cancel) {}
      } message: {
        Text("Choose \(club?.id.label ?? "your club") in Range. Your next 10 valid carries with this club and ball count across sessions. Estimated distances are for practice only.")
      }
  }

  private var header: some View {
    HStack(spacing: 8) {
      Lockup(height: 19)
      Spacer()
      if tab == .progress, let handicap = golfer?.handicap, !handicap.isEmpty {
        Button(action: profile) {
          Text("\(handicap) HCP").font(.footnote).foregroundStyle(quiet)
            .lineLimit(1).minimumScaleFactor(0.65).frame(minHeight: 44)
        }.accessibilityLabel("Self-reported handicap \(handicap)")
          .accessibilityIdentifier("progressHandicap")
      }
      #if !targetEnvironment(macCatalyst)
        Button(action: more) {
          Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityLabel("More").accessibilityIdentifier("morePlay")
      #endif
      Button(action: profile) {
        if let golfer {
          GolferAvatar(golfer: golfer, size: 38)
        } else {
          Image(systemName: "person.circle").font(.system(size: 30)).foregroundStyle(quiet)
        }
      }.frame(width: 44, height: 44).accessibilityLabel("Me").accessibilityIdentifier("me")
    }.buttonStyle(.plain)
  }

  private var row: AnyLayout {
    type.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
      : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 10))
  }
  private var greeting: some View {
    row {
      Text(golfer?.name.split(separator: " ").first.map { "Hello, \($0)" } ?? "Welcome")
        .font(.largeTitle.bold()).tracking(-1).lineLimit(2).minimumScaleFactor(0.72)
        .frame(maxWidth: .infinity, alignment: .leading)
      if let hcp = golfer?.handicap, !hcp.isEmpty {
        Text("\(hcp) HCP").font(.subheadline).foregroundStyle(quiet).fixedSize()
          .accessibilityIdentifier("homeHandicap")
          .accessibilityLabel("Self-reported handicap \(hcp)")
      }
    }
  }

  private func week(_ stats: PracticeProgress) -> some View {
    Button { tab = .progress } label: {
      VStack(spacing: 12) {
        row {
          Text(stats.weeklyCount < 3 ? "\(stats.weeklyCount) of 3 days this week" : "\(stats.weeklyCount) days this week")
            .font(.subheadline.bold()).frame(maxWidth: .infinity, alignment: .leading)
          Text(stats.streak == 0 ? "Weekly goal" : "\(stats.streak)-week streak")
            .font(.subheadline).foregroundStyle(quiet)
        }
        HStack(spacing: 0) {
          ForEach(stats.week, id: \.self) { day in
            let active = stats.played.contains(day)
            Text(day.formatted(.dateTime.weekday(.narrow))).font(.subheadline.weight(.medium))
              .foregroundStyle(active ? Color.black : linen)
              .frame(width: 30, height: 30).background(active ? orange : .clear, in: Circle())
              .overlay { if Calendar.current.isDate(day, inSameDayAs: now) {
                Circle().stroke(.white, lineWidth: 1).padding(-2)
              } }.frame(maxWidth: .infinity)
              .accessibilityLabel(day.formatted(.dateTime.weekday(.wide)) + (active ? ", played" : ""))
          }
        }
      }.contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier("weekProgress")
  }

  private var welcome: some View {
    Button { open(.range) } label: {
      VStack(alignment: .leading, spacing: 10) {
        Image(systemName: "figure.golf").font(.title).foregroundStyle(orange)
        Text("Find your carry").font(.title.bold())
        Text("Take a swing in Range to see your club distances and shot patterns.")
          .font(.subheadline).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      }.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier("firstPractice")
  }

  private func highlights(_ club: ClubCarry, stats: PracticeProgress) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      let layout = type.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading))
        : AnyLayout(HStackLayout(spacing: 12))
      layout {
        VStack(alignment: .leading, spacing: 4) {
          Menu {
            ForEach(stats.clubs) { item in Button(item.id.label) { selection = item.id } }
          } label: {
            HStack { Text(club.id.label).font(.headline); Image(systemName: "chevron.down").font(.caption) }
              .foregroundStyle(.white).frame(minHeight: 36)
          }.accessibilityIdentifier("carryClub")
          HStack(alignment: .firstTextBaseline, spacing: 4) {
            Text("\(Int(club.average.rounded()))").font(.system(size: 56, weight: .bold)).tracking(-2)
            Text("yd").font(.title2.bold())
          }.lineLimit(1).minimumScaleFactor(0.65)
          Text("Avg carry · \(club.shots.count) \(club.shots.count == 1 ? "shot" : "shots")").font(.footnote).foregroundStyle(quiet)
        }.layoutPriority(1)
        FlightFan(shots: Array(club.shots.prefix(12)), orange: orange)
          .frame(minWidth: 80, maxWidth: .infinity).frame(height: 98)
      }
      Button { tab = .progress } label: {
        HStack {
          if club.shots.count >= 5 {
            Text("**\(club.withinFive) of \(club.shots.count)** shots within 5 yd of average")
          } else { Text("See club distances") }
          Spacer()
          Image(systemName: "arrow.up.right").foregroundStyle(orange)
        }.frame(minHeight: 36).contentShape(Rectangle())
      }.font(.subheadline).buttonStyle(.plain).accessibilityIdentifier("carryProgress")
    }
  }

  private func continuation(_ round: RoundRecord) -> some View {
    Button { continueGame(round) } label: {
      HStack {
        VStack(alignment: .leading, spacing: 3) {
          Text(round.title).font(.headline)
          Text(round.mode == .course ? "Hole \(round.currentHole) · \(round.camera.label)"
            : "\(round.started.formatted(.dateTime.month().day())) · \(round.camera.label)")
            .font(.footnote).foregroundStyle(quiet)
        }
        Spacer()
        Text("Resume").font(.subheadline.bold()).foregroundStyle(.black)
          .padding(.horizontal, 18).padding(.vertical, 9).background(linen, in: Capsule())
      }.frame(minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
  }

  private func modes(height: CGFloat) -> some View {
    VStack(spacing: 0) {
      #if targetEnvironment(macCatalyst)
        mode("Recorder", "range", .range, height)
      #else
        let layout = type.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
        layout {
          mode("Range", "range", .range, height)
          Divider()
          mode("Play a Course", "course", nil, height)
        }
        Divider()
        layout {
          mode(GameMap.closest.name, "closest", .closest, height)
          Divider()
          mode("Shot Lab", "shotLabMode", .shotLab, height)
        }
      #endif
    }
  }
  private func mode(_ name: String, _ id: String, _ map: GameMap?, _ height: CGFloat) -> some View {
    Button { if let map { open(map) } else { courses() } } label: {
      VStack(alignment: .leading, spacing: 6) {
        Image(systemName: "arrow.up.right").font(.subheadline)
          .frame(maxWidth: .infinity, alignment: .trailing)
        Spacer(minLength: 0)
        Text(name).font(.title3.bold()).tracking(-0.5).multilineTextAlignment(.leading)
          .fixedSize(horizontal: false, vertical: true)
      }.padding(.vertical, 9).padding(.horizontal, 10)
        .frame(maxWidth: .infinity, minHeight: height, alignment: .leading).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }

  @ViewBuilder private func progress(_ stats: PracticeProgress, club: ClubCarry?, scroll: ScrollViewProxy) -> some View {
    row {
      Text("Progress").font(.largeTitle.bold()).tracking(-1).frame(maxWidth: .infinity, alignment: .leading)
      Menu {
        ForEach([4, 8, 12], id: \.self) { n in Button("Last \(n) weeks") { weeks = n } }
      } label: {
        HStack(spacing: 5) {
          Text("Last \(weeks) weeks")
          Image(systemName: "chevron.down").font(.caption)
        }.font(.subheadline).foregroundStyle(quiet).frame(minHeight: 44)
      }.accessibilityIdentifier("dateWindow")
    }.padding(.bottom, 12)
    Divider()
    if let club {
      ProgressSummary(club: club, clubs: stats.clubs) { selection = $0 }
    } else {
      emptyProgress
    }
    if let challenge {
      activeChallenge(challenge).padding(.top, 16)
    } else if let club {
      challengeOffer(club).padding(.top, 16)
    }
    if let club {
      ProgressDistances(clubs: stats.clubs, selected: club.id) { chosen in
        selection = chosen
        withAnimation { scroll.scrollTo("dashboardTop", anchor: .top) }
      }.padding(.top, 21)
    }
    ProgressPractice(stats: stats, now: now).padding(.top, 12)
  }

  private var emptyProgress: some View {
    VStack(spacing: 12) {
      ChallengeGreen().frame(width: 280, height: 190).offset(x: -36)
      if shots.isEmpty {
        Text("Find your carry").font(.title.bold())
        Text("Start with a few swings in Range. Your first estimated carry will appear here.")
          .foregroundStyle(quiet).multilineTextAlignment(.center)
      } else {
        Text("No qualifying shots in the last \(weeks) weeks").font(.title2.bold()).multilineTextAlignment(.center)
        if weeks < 12 { Button("Show the last 12 weeks") { weeks = 12 }.frame(minHeight: 44) }
      }
      Button { open(.range) } label: {
        Label("Open Range", systemImage: "arrow.up.right")
      }.buttonStyle(GoButton()).padding(.top, 8).accessibilityIdentifier("firstPractice")
      Text("Only qualifying shots count. Foam carries are projections and stay separate.")
        .font(.footnote).foregroundStyle(quiet).multilineTextAlignment(.center)
    }.padding(.bottom, 16)
  }

  @ViewBuilder private func challengeOffer(_ club: ClubCarry) -> some View {
    let count = club.shots.count
    if count < 5 {
      VStack(alignment: .leading, spacing: 8) {
        Text(count == 4 ? "1 more swing" : "\(5 - count) more swings").font(.title3.bold())
        Text("Record five qualifying \(club.id.label) shots to unlock your carry challenge.")
          .font(.subheadline).foregroundStyle(quiet)
        HStack(spacing: 6) {
          ForEach(0..<5, id: \.self) { index in
            Capsule().fill(index < count ? accent : raised).frame(height: 5)
          }
        }.padding(.top, 6).accessibilityHidden(true)
      }.padding(18).surface(radius: 19)
    } else {
      let target = Int(club.average.rounded())
      let showFlag = type <= .large
      Button { confirm = true } label: {
        VStack(alignment: .leading, spacing: 5) {
          Text("\(club.id.label) challenge").font(.title3.bold()).tracking(-0.5)
          Text("8 of 10 carries at \(target - 5)–\(target + 5) yd")
            .font(.subheadline).foregroundStyle(quiet)
          HStack(spacing: 6) {
            Text("Start challenge")
            Image(systemName: "arrow.up.right")
          }.font(.subheadline.bold()).foregroundStyle(accent).padding(.top, 7)
        }.multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(.vertical, 16).padding(.horizontal, 18).padding(.trailing, showFlag ? 80 : 0)
          .background(alignment: .trailing) {
            if showFlag { ChallengeGreen().frame(width: 138, height: 115) }
          }
          .background(LinearGradient(colors: [Color(white: 0.11), panel], startPoint: .leading, endPoint: .trailing))
          .surface(radius: 19).contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityIdentifier("startChallenge")
    }
  }

  private func activeChallenge(_ goal: CarryChallenge) -> some View {
    let score = goal.score(shots)
    return VStack(alignment: .leading, spacing: 8) {
      Label("\(goal.club.label) challenge", systemImage: "target").font(.title3.bold())
      Text(goal.goal).font(.subheadline).foregroundStyle(quiet)
      Text("\(score.hits) on target · \(score.attempts) of 10 taken").font(.headline)
      if score.attempts < 10 {
        Button("Continue in Range") { open(.range) }.buttonStyle(GoButton())
      } else {
        Text(score.hits >= 8 ? "Goal reached" : "Challenge complete").foregroundStyle(orange)
      }
      Button(score.attempts < 10 ? "End challenge" : "Done") {
        challenge = nil
        UserDefaults.standard.removeObject(forKey: key)
      }.foregroundStyle(quiet).frame(minHeight: 44)
    }.frame(maxWidth: .infinity, alignment: .leading).padding(18).surface(radius: 19)
  }
}

private struct FlightFan: View {
  let shots: [PracticeShot]
  let orange: Color
  var body: some View {
    Canvas { context, size in
      let width = size.width - 10, base = size.height - 8
      var grid = Path()
      for x in stride(from: 4.0, through: size.width, by: 11) {
        for y in stride(from: 5.0, to: base, by: 11) {
          grid.addEllipse(in: CGRect(x: x, y: y, width: 1.2, height: 1.2))
        }
      }
      context.fill(grid, with: .color(.white.opacity(0.25)))
      var ground = Path()
      ground.move(to: CGPoint(x: 0, y: base))
      ground.addLine(to: CGPoint(x: size.width, y: base))
      context.stroke(ground, with: .color(.gray), lineWidth: 0.7)
      let points = shots.flatMap(\.path)
      guard let span = points.map(\.x).max(), let peak = points.map(\.y).max(),
        span > 0, peak > 0 else { return }
      for (index, shot) in shots.enumerated().reversed() where shot.path.count > 1 {
        let path = shot.path.map { CGPoint(x: 4 + $0.x * width / span, y: base - $0.y * base * 0.85 / peak) }
        var line = Path()
        line.addLines(path)
        context.stroke(line, with: .color(index == 0 ? orange : .white.opacity(0.26)), lineWidth: index == 0 ? 2 : 0.75)
        if index == 0, let last = path.last {
          context.fill(Path(ellipseIn: CGRect(x: last.x - 3, y: last.y - 3, width: 6, height: 6)), with: .color(.white))
        }
      }
    }.accessibilityLabel("Recent flight paths, most recent in orange")
  }
}
