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
  @State private var courses = false
  @State private var resume: RoundRecord?
  @State private var detail: RoundRecord?
  var body: some View {
    VStack(spacing: 14) {
      HStack {
        Image(systemName: "scope").font(.title).foregroundStyle(accent)
        Text("SwingScope").font(.title2.bold())
        Spacer()
        Button {
          history = true
        } label: {
          Label("Sessions", systemImage: "clock.arrow.circlepath")
        }
        .buttonStyle(.bordered).accessibilityIdentifier("sessions")
      }
      HStack(spacing: 16) {
        card(course: false, title: "Range", note: "Practice & review", id: "range") {
          state.begin(.range)
        }
        card(
          course: true, title: "Play a Course",
          note: GameMap.courses.first?.name ?? "Choose a course", id: "course"
        ) {
          if GameMap.courses.count == 1, let first = GameMap.courses.first {
            state.begin(first)
          } else {
            courses = true
          }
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
                ? "Hole \(last.checkpoint?.number ?? 1)  ·  \(state.shots(in:last.id).count) shots"
                : "\(state.shots(in:last.id).count) shots"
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
  func card(course: Bool, title: String, note: String, id: String, action: @escaping () -> Void)
    -> some View
  {
    Button(action: action) {
      ZStack(alignment: .bottomLeading) {
        Landscape(coast: course)
        LinearGradient(
          colors: [.clear, ink.opacity(0.2), ink.opacity(0.98)], startPoint: .init(x: 0.5, y: 0.25),
          endPoint: .bottom)
        HStack(alignment: .center) {
          VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: 30, weight: .bold, design: .rounded)).minimumScaleFactor(
              0.62
            ).lineLimit(1)
            Text(note).font(.subheadline).foregroundStyle(.white.opacity(0.82))
          }
          Spacer()
          Image(systemName: "arrow.up.right").font(.headline).foregroundStyle(ink).frame(
            width: 36, height: 36
          ).background(accent, in: Circle())
        }.padding(18)
      }.clipShape(RoundedRectangle(cornerRadius: 21)).overlay(
        RoundedRectangle(cornerRadius: 21).stroke(.white.opacity(0.12)))
    }.buttonStyle(.plain).accessibilityIdentifier(id)
  }
}

// Original illustrations keep the mode picker independent of the installed course engine.
private struct Landscape: View {
  let coast: Bool
  var body: some View {
    Canvas { ctx, s in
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
        coast
        ? [Color(red: 0.35, green: 0.40, blue: 0.57), Color(red: 1, green: 0.75, blue: 0.51)]
        : [Color(red: 0.11, green: 0.38, blue: 0.42), Color(red: 0.68, green: 0.87, blue: 0.76)]
      ctx.fill(
        Path(CGRect(origin: .zero, size: s)),
        with: .linearGradient(Gradient(colors: sky), startPoint: .zero, endPoint: pt(0, 0.47)))
      let sun = pt(coast ? 0.71 : 0.27, 0.24)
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
      if coast {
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
        for (x, y) in [(0.17, 0.56), (0.51, 0.51), (0.81, 0.6)] {
          let p = pt(x, y)
          for i in [3, 2, 1] {
            let a = Double(i) * w * 0.032
            ctx.fill(
              Path(
                ellipseIn: CGRect(x: p.x - a, y: p.y - 0.22 * a, width: 2 * a, height: 0.44 * a)),
              with: .color(i == 2 ? .white.opacity(0.7) : accent))
          }
        }
        var arc = Path()
        arc.move(to: pt(0.32, 0.87))
        arc.addQuadCurve(to: pt(0.81, 0.6), control: pt(0.65, -0.43))
        ctx.stroke(arc, with: .color(.white.opacity(0.88)), lineWidth: 2)
      }
      let flag = pt(coast ? 0.39 : 0.81, coast ? 0.57 : 0.60)
      let l = min(w, h) * (coast ? 0.31 : 0.15)
      var line = Path()
      line.move(to: flag)
      line.addLine(to: CGPoint(x: flag.x, y: flag.y - l))
      ctx.stroke(line, with: .color(.white), lineWidth: 2)
      polygon(
        [
          CGPoint(x: flag.x, y: flag.y - l), CGPoint(x: flag.x + 0.44 * l, y: flag.y - 0.89 * l),
          CGPoint(x: flag.x, y: flag.y - 0.75 * l),
        ], .orange)
    }
  }
}
