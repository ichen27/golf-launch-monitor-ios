import SwiftUI

struct GameHost: View {
  @StateObject private var state = Session()
  var body: some View {
    Group {
      if let round = state.round, let map = round.map {
        switch map.renderer {
        case .practice: RecorderView(state: state)
        case .web(let resource): CourseView(state: state, resource: resource).id(round.id)
        }
      } else {
        PlayHome(state: state)
      }
    }.tint(accent).background(ink.ignoresSafeArea())
  }
}

struct PlayHome: View {
  @ObservedObject var state: Session
  @State private var history = false
  @State private var tour = false
  @State private var lab = CommandLine.arguments.contains("-openShotLab")
  @State private var courses = false
  @State private var resume: RoundRecord?
  @State private var detail: RoundRecord?
  var body: some View {
    VStack(spacing: 14) {
      HStack {
        Image(systemName: "scope").font(.title).foregroundStyle(accent)
        Text("SwingScope").font(.title2.bold())
        Spacer()
        if GolfRuntime.available() {
          Button("Tour Range") { tour = true }
            .buttonStyle(.bordered).accessibilityIdentifier("tourRange")
        }
        Button {
          lab = true
        } label: {
          Label("Shot Lab", systemImage: "slider.horizontal.3")
        }
        .buttonStyle(.bordered).accessibilityIdentifier("shotLab")
        Button {
          history = true
        } label: {
          Label("Sessions", systemImage: "clock.arrow.circlepath")
        }
        .buttonStyle(.bordered).accessibilityIdentifier("sessions")
      }
      HStack(spacing: 12) {
        card(mode: .range, title: "Range", note: "Practice & review", id: "range") {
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
        card(mode: .closest, title: GameMap.closest.name, note: "Beat your best", id: "closest") {
          state.begin(.closest)
        }
      }.frame(maxHeight: 380)
      if let last = state.rounds.first {
        Button {
          if last.ended == nil && last.map != nil { state.open(last) } else { detail = last }
        } label: {
          HStack {
            Image(systemName: last.ended == nil ? "play.circle.fill" : "list.bullet.rectangle")
              .font(.title2).foregroundStyle(accent)
            Text(last.ended == nil ? "Resume" : "Last session").bold()
            Text(last.title).foregroundStyle(quiet)
            Spacer()
            Text(
              last.mode == .course
                ? "Hole \(last.checkpoint?.number ?? 1)  ·  \(state.shots(in:last.id).shotCount)"
                : "\(state.shots(in:last.id).shotCount)"
            ).foregroundStyle(quiet)
            Image(systemName: "chevron.right").foregroundStyle(accent)
          }.font(.subheadline).lineLimit(1).padding(12).background(
            panel, in: RoundedRectangle(cornerRadius: 14))
        }.buttonStyle(.plain).accessibilityIdentifier("resumeLast")
      } else {
        Label("Shots and videos save on this device", systemImage: "checkmark.circle").font(
          .footnote
        ).foregroundStyle(quiet)
      }
    }.padding(.horizontal, 24).padding(.vertical, 16).frame(maxWidth: 1050, maxHeight: .infinity)
      .frame(maxWidth: .infinity).statusBarHidden()
      .confirmationDialog("Choose a course", isPresented: $courses) {
        ForEach(GameMap.courses) { map in Button(map.name) { state.begin(map) } }
      }
      .fullScreenCover(isPresented: $tour) { TourPractice() }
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
      ZStack(alignment: .bottomLeading) {
        Landscape(mode: mode)
        LinearGradient(
          colors: [.clear, ink.opacity(0.2), ink.opacity(0.98)], startPoint: .init(x: 0.5, y: 0.34),
          endPoint: .bottom)
        VStack(alignment: .leading, spacing: 5) {
          Text(title).font(.system(size: 24, weight: .bold, design: .rounded))
            .minimumScaleFactor(0.59).lineLimit(1)
          HStack {
            Text(note).font(.subheadline).foregroundStyle(.white.opacity(0.84)).lineLimit(1)
              .minimumScaleFactor(0.8)
            Spacer(minLength: 2)
            Image(systemName: "arrow.up.right").font(.caption.bold()).foregroundStyle(ink).frame(
              width: 25, height: 25
            ).background(accent, in: Circle())
          }
        }.padding(14)
      }.clipShape(RoundedRectangle(cornerRadius: 21)).overlay(
        RoundedRectangle(cornerRadius: 21).stroke(.white.opacity(0.12)))
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }
}

// Original illustrations keep the mode picker independent of the installed course engine.
private struct Landscape: View {
  let mode: GameMode
  var body: some View {
    Canvas { ctx, s in
      let coast = mode == .course
      let w = s.width
      let h = s.height
      func pt(_ x: Double, _ y: Double) -> CGPoint { CGPoint(x: w * x, y: h * y) }
      func polygon(_ points: [CGPoint], _ color: Color) {
        var path = Path()
        path.addLines(points)
        path.closeSubpath()
        ctx.fill(path, with: .color(color))
      }
      let sky =
        mode == .closest
        ? [Color(red: 0.50, green: 0.27, blue: 0.43), Color(red: 1, green: 0.70, blue: 0.42)]
        : coast
          ? [Color(red: 0.35, green: 0.40, blue: 0.57), Color(red: 1, green: 0.75, blue: 0.51)]
          : [Color(red: 0.11, green: 0.38, blue: 0.42), Color(red: 0.68, green: 0.87, blue: 0.76)]
      ctx.fill(
        Path(CGRect(origin: .zero, size: s)),
        with: .linearGradient(Gradient(colors: sky), startPoint: .zero, endPoint: pt(0, 0.47)))
      let sun = pt(mode == .closest ? 0.77 : coast ? 0.71 : 0.27, 0.24)
      let r = min(w, h) * 0.09
      ctx.fill(
        Path(ellipseIn: CGRect(x: sun.x - r, y: sun.y - r, width: 2 * r, height: 2 * r)),
        with: .color(.init(white: 1, opacity: 0.83)))
      for k in 0...2 {
        var ridge = [pt(0, 1)]
        for i in 0...70 {
          let x = Double(i) / 70
          let y =
            0.36 + 0.05 * Double(k) + 0.046 * sin(x * 10 + Double(k) * 2) + 0.01
            * sin(50 * x + Double(k))
          ridge.append(pt(x, y))
        }
        ridge.append(pt(1, 1))
        polygon(ridge, (coast ? Color.indigo : Color.teal).opacity(0.25))
      }
      if mode == .closest {
        polygon(
          [pt(0, 0.41), pt(1, 0.33), pt(1, 1), pt(0, 1)], Color(red: 0.18, green: 0.40, blue: 0.26))
        for (scale, color) in [
          (1.0, Color(red: 0.5, green: 0.68, blue: 0.28)),
          (0.76, Color(red: 0.63, green: 0.79, blue: 0.33)), (0.49, Color.white.opacity(0.82)),
          (0.39, Color(red: 0.54, green: 0.73, blue: 0.22)), (0.15, Color.white),
        ] {
          let center = pt(0.50, 0.50)
          ctx.fill(
            Path(
              ellipseIn: CGRect(
                x: center.x - 0.42 * w * scale, y: center.y - 0.125 * h * scale,
                width: 0.84 * w * scale, height: 0.25 * h * scale)), with: .color(color))
        }
        let ball = pt(0.62, 0.51)
        ctx.fill(
          Path(ellipseIn: CGRect(x: ball.x - 5, y: ball.y - 6, width: 10, height: 10)),
          with: .color(.white))
      } else if coast {
        polygon(
          [pt(0, 0.48), pt(1, 0.48), pt(1, 1), pt(0, 1)], Color(red: 0.16, green: 0.47, blue: 0.54))
        for i in 0..<24 {
          let y = 0.49 + Double(i) * 0.012
          let x = 0.73 + 0.12 * sin(Double(i) * 12.3)
          polygon([pt(x - 0.04, y), pt(x + 0.07, y), pt(x, y + 0.007)], .white.opacity(0.35))
        }
        polygon(
          [
            pt(0, 0.41), pt(0.56, 0.55), pt(0.61, 0.68), pt(0.49, 0.72), pt(1, 0.84), pt(1, 1),
            pt(0, 1),
          ], Color(red: 0.31, green: 0.36, blue: 0.25))
        polygon(
          [pt(0, 0.4), pt(0.58, 0.54), pt(0.37, 0.66), pt(1, 0.83), pt(1, 1), pt(0, 1)],
          Color(red: 0.39, green: 0.6, blue: 0.26))
      } else {
        for i in -6...5 {
          let x = Double(i)
          polygon(
            [
              pt(0.5 + x * 0.09, 0.47), pt(0.5 + (x + 1) * 0.09, 0.47), pt(0.5 + (x + 1) * 0.3, 1),
              pt(0.5 + x * 0.3, 1),
            ], Color(red: 0.21, green: i % 2 == 0 ? 0.56 : 0.50, blue: 0.32))
        }
        for y in [0.50, 0.55, 0.63, 0.76] {
          polygon([pt(0, y), pt(1, y), pt(1, y + 0.005), pt(0, y + 0.005)], .white.opacity(0.66))
        }
        polygon([pt(0.495, 0.47), pt(0.505, 0.47), pt(0.515, 1), pt(0.485, 1)], .yellow)
        var arc = Path()
        arc.move(to: pt(0.24, 0.68))
        arc.addQuadCurve(to: pt(0.55, 0.49), control: pt(0.55, -0.19))
        ctx.stroke(arc, with: .color(.white.opacity(0.88)), lineWidth: 2)
      }
      guard mode != .range else { return }
      let flag = pt(coast ? 0.39 : 0.50, coast ? 0.57 : 0.50)
      let l = min(w, h) * (coast ? 0.31 : 0.36)
      var line = Path()
      line.move(to: flag)
      line.addLine(to: CGPoint(x: flag.x, y: flag.y - l))
      ctx.stroke(line, with: .color(.white), lineWidth: 2)
      polygon(
        [
          CGPoint(x: flag.x, y: flag.y - l), CGPoint(x: flag.x + 0.44 * l, y: flag.y - 0.89 * l),
          CGPoint(x: flag.x, y: flag.y - 0.75 * l),
        ], coast ? .orange : .red)
    }
  }
}
