import SwiftUI

/// Activity spans every qualifying club and ball category, even when the charts show just one.
struct ProgressPractice: View {
  let stats: PracticeProgress
  let now: Date
  @Environment(\.dynamicTypeSize) private var type
  @State private var history = false
  @ScaledMetric(relativeTo: .subheadline) private var diameter: CGFloat = 104
  private let calendar = Calendar.current

  var body: some View {
    VStack(spacing: 0) {
      Divider()
      Button { history = true } label: {
        weeklyLayout {
          ring
          VStack(alignment: .leading, spacing: 4) {
            Text("This week").font(.title2.bold()).tracking(-0.6)
            Text(goal).font(.subheadline).foregroundStyle(quiet)
              .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 5) {
              Image(systemName: "flag").foregroundStyle(accent)
              Text(streak)
            }.font(.subheadline.weight(.semibold)).padding(.top, 3)
          }.frame(maxWidth: .infinity, alignment: .leading)
        }.padding(.vertical, 16).contentShape(Rectangle())
      }
      .accessibilityLabel("This week, \(stats.weeklyCount) of 3 practice days. \(goal) \(streak)")
      .accessibilityHint("Show practice history for all clubs")
      .accessibilityIdentifier("progressActivity")
      Divider()
      Button { history = true } label: {
        VStack(spacing: 10) {
          calendarHeading
          dateGrid
        }.padding(.top, 16).contentShape(Rectangle())
      }
      .accessibilityLabel("\(playedTitle), \(range), all clubs")
      .accessibilityHint("Show dates and qualifying shot counts")
      .accessibilityIdentifier("progressCalendar")
    }
    .buttonStyle(.plain)
    .sheet(isPresented: $history) { historySheet }
  }

  private var weeklyLayout: AnyLayout {
    type.isAccessibilitySize
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
      : AnyLayout(HStackLayout(spacing: 20))
  }

  private var goal: String {
    switch stats.weeklyCount {
    case 0: return "Practice on three days to reach your goal."
    case 1: return "Two more practice days to reach your goal."
    case 2: return "One more practice day to reach your goal."
    default: return "You reached your three-day goal."
    }
  }

  private var streak: String {
    stats.streak == 0 ? "No current streak" : "\(stats.streak)-week streak"
  }

  private var ring: some View {
    let size = min(diameter, 148)
    return ZStack {
      Canvas { context, bounds in
        context.scaleBy(x: bounds.width / 146, y: bounds.height / 146)
        let center = CGPoint(x: 73, y: 73)
        for segment in 0..<3 {
          var arc = Path()
          let start = Double(segment * 120 - 82)
          arc.addArc(center: center, radius: 64, startAngle: .degrees(start),
            endAngle: .degrees(start + 104), clockwise: false)
          context.stroke(arc, with: .color(segment < stats.weeklyCount ? accent : Color(white: 0.19)),
            style: StrokeStyle(lineWidth: 11, lineCap: .round))
        }
        context.translateBy(x: center.x, y: center.y)
        for index in 0..<60 {
          let major = index.isMultiple(of: 5)
          var tick = Path()
          tick.move(to: CGPoint(x: 0, y: -51))
          tick.addLine(to: CGPoint(x: 0, y: major ? -46 : -49))
          context.stroke(tick, with: .color(Color(white: major ? 0.58 : 0.34)), lineWidth: major ? 1.1 : 0.7)
          context.rotate(by: .degrees(6))
        }
      }
      VStack(spacing: 1) {
        HStack(alignment: .firstTextBaseline, spacing: 3) {
          Text("\(stats.weeklyCount)").font(.system(size: size * 0.29, weight: .semibold))
          if stats.weeklyCount <= 3 {
            Text("/ 3").font(.system(size: size * 0.19, weight: .medium)).foregroundStyle(faint)
          }
        }
        Text("days").font(.system(size: size * 0.12)).foregroundStyle(quiet)
      }.monospacedDigit()
    }.frame(width: size, height: size)
  }

  private var playedTitle: String {
    stats.played.count == 1 ? "1 day played" : "\(stats.played.count) days played"
  }

  private var range: String {
    let first = stats.days.first ?? now
    let style = Date.FormatStyle.dateTime.month(.abbreviated).day()
    return first.formatted(style) + " – " + now.formatted(style)
  }

  private var calendarHeading: some View {
    let layout = type.isAccessibilitySize
      ? AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
      : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: 6))
    return layout {
      Text(playedTitle).font(.title2.bold()).tracking(-0.6)
        .frame(maxWidth: .infinity, alignment: .leading)
      HStack(spacing: 6) {
        Text(range)
        Image(systemName: "chevron.right").font(.caption.weight(.semibold))
      }.font(.subheadline).foregroundStyle(quiet)
    }
  }

  private var dateGrid: some View {
    let extended = stats.days.count > 28
    let column = GridItem(.flexible(), spacing: 0, alignment: .bottom)
    return LazyVGrid(columns: Array(repeating: column, count: 7), spacing: 5) {
      ForEach(stats.week.indices, id: \.self) { index in
        Text(stats.week[index].formatted(.dateTime.weekday(.narrow)))
          .font(.footnote.weight(.medium)).foregroundStyle(faint).frame(minHeight: 20)
      }
      ForEach(stats.days, id: \.self) { date in
        let active = stats.played.contains(date)
        let today = calendar.isDate(date, inSameDayAs: now)
        let newMonth = calendar.component(.day, from: date) == 1
        VStack(spacing: 1) {
          if extended && newMonth {
            Text(date.formatted(.dateTime.month(.abbreviated))).font(.caption2).foregroundStyle(quiet)
          }
          Text(date.formatted(.dateTime.day()))
            .font(.subheadline.weight(active ? .semibold : .regular)).monospacedDigit()
            .foregroundStyle(active ? ink : date > now ? Color(white: 0.42) : linen)
            .frame(width: 30, height: 30)
            .background(active ? accent : .clear, in: Circle())
            .overlay {
              if today {
                Circle().stroke(linen, lineWidth: 1.4).padding(active ? -2 : 0)
              }
            }
        }
      }
    }
    .dynamicTypeSize(...DynamicTypeSize.xLarge)
  }

  private var historySheet: some View {
    let counts = stats.clubs.reduce(into: [Date: Int]()) { result, club in
      for shot in club.shots { result[calendar.startOfDay(for: shot.date), default: 0] += 1 }
    }
    return NavigationStack {
      List {
        Section {
          Text("Practice counts across all clubs. A day counts with one qualifying shot. One day a week keeps your streak going. Your weekly goal is three days.")
            .font(.subheadline).foregroundStyle(quiet)
          LabeledContent("Days played", value: "\(stats.played.count)")
          LabeledContent("Current streak", value: stats.streak == 1 ? "1 week" : "\(stats.streak) weeks")
        }
        Section("Last \(stats.days.count / 7) weeks · All clubs") {
          if counts.isEmpty {
            Text("No qualifying shots in this period.").foregroundStyle(quiet)
          }
          ForEach(counts.keys.sorted(by: >), id: \.self) { date in
            let count = counts[date, default: 0]
            LabeledContent(date.formatted(.dateTime.weekday().month().day().year()),
              value: count == 1 ? "1 shot" : "\(count) shots")
          }
        }
      }
      .reviewSurface()
      .navigationTitle("Practice history").navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { history = false } }
    }.preferredColorScheme(.dark)
  }
}

/// Decorative green on the challenge card. Contours do not represent ball positions.
struct ChallengeGreen: View {
  private static let contours: [Path] = (0..<18).map { index in
    let i = Double(index)
    var line = Path()
    for step in 0...92 {
      let angle = Double(step) / 92 * 2 * Double.pi
      let ripple = 0.10 * sin(3 * angle + 0.3 + i * 0.07) + 0.08 * cos(2 * angle + 0.8)
      let radius = (12 + 6 * i) * (1 + ripple + 0.04 * cos(5 * angle - 1))
      let x = 105 + cos(angle) * radius - 0.7 * i
      let y = 94 + sin(angle) * radius * 0.52 - 0.23 * (x - 105) - 0.022 * i * i
      let point = CGPoint(x: x, y: y)
      if step == 0 { line.move(to: point) } else { line.addLine(to: point) }
    }
    return line
  }

  var body: some View {
    Canvas { context, size in
      context.scaleBy(x: size.width / 166, y: size.height / 148)
      for (index, line) in Self.contours.enumerated() {
        let color = Color(white: index == 4 ? 0.56 : 0.41)
        let opacity = max(0.25, 0.94 - Double(index) * 0.035)
        context.stroke(line, with: .color(color.opacity(opacity)), lineWidth: index == 4 ? 1.2 : 0.7)
      }
      let cup = Path(ellipseIn: CGRect(x: 98.3, y: 91.3, width: 13.4, height: 5.4))
      context.fill(cup, with: .color(ink))
      context.stroke(cup, with: .color(faint), lineWidth: 1)
      var pole = Path()
      pole.move(to: CGPoint(x: 105, y: 94))
      pole.addLine(to: CGPoint(x: 105, y: 30))
      context.stroke(pole, with: .color(linen), lineWidth: 1.65)
      var flag = Path()
      flag.move(to: CGPoint(x: 105, y: 29))
      flag.addCurve(to: CGPoint(x: 137, y: 36), control1: CGPoint(x: 115, y: 27), control2: CGPoint(x: 122, y: 38))
      flag.addCurve(to: CGPoint(x: 105, y: 45), control1: CGPoint(x: 127, y: 43), control2: CGPoint(x: 115, y: 38))
      flag.closeSubpath()
      context.fill(flag, with: .color(accent))
    }
    .mask(LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .white, location: 0.52)],
      startPoint: .leading, endPoint: .trailing))
    .accessibilityHidden(true).allowsHitTesting(false)
  }
}
