import SwiftUI

/// Paths are stored in metres from the start of the flight. Keep one distance
/// scale across shots, including when a course landing is below the tee.
struct ProgressFlights: View {
  let club: ClubCarry

  var body: some View {
    let flights = club.recentFlights
    let highlight = club.latestHasFlight
    if flights.isEmpty {
      Text("No flight paths saved for these shots.")
        .font(.subheadline).foregroundStyle(quiet)
        .frame(maxWidth: .infinity, minHeight: 80)
        .background(InstrumentGrid())
    } else {
      Canvas { context, size in
        let points = flights.flatMap(\.path)
        let metresPerYard: CGFloat = 0.9144
        let span = max(1, (points.map(\.x).max() ?? 0) / metresPerYard * 1.03)
        let peak = max(0, points.map(\.y).max() ?? 0)
        let low = min(0, points.map(\.y).min() ?? 0)
        let width = max(1, size.width - 14), bottom = size.height - 26
        let scale = (bottom - 6) / max(peak - low, 0.1)
        func x(_ yards: CGFloat) -> CGFloat { 5 + width * (yards / span) }
        func plot(_ p: CGPoint) -> CGPoint {
          CGPoint(x: x(p.x / metresPerYard), y: bottom - (p.y - low) * scale)
        }

        for (index, shot) in flights.enumerated() {
          let latest = highlight && index == flights.count - 1
          var path = Path()
          path.addLines(shot.path.map(plot))
          if latest, let last = path.currentPoint {
            var wash = path
            wash.addLine(to: CGPoint(x: last.x, y: bottom))
            wash.addLine(to: CGPoint(x: x(0), y: bottom))
            wash.closeSubpath()
            let colors = Gradient(colors: [accent.opacity(0.17), .clear])
            context.fill(wash, with: .linearGradient(colors, startPoint: .zero, endPoint: CGPoint(x: 0, y: bottom)))
          }
          context.stroke(path, with: .color(latest ? accent : linen.opacity(0.33)),
            style: StrokeStyle(lineWidth: latest ? 2.8 : 0.85, lineCap: .round, lineJoin: .round))
        }

        var axis = Path()
        axis.move(to: CGPoint(x: x(0), y: bottom))
        axis.addLine(to: CGPoint(x: size.width - 2, y: bottom))
        let increments: [CGFloat] = [1, 2, 5, 10, 15, 20, 25, 30, 40, 50, 75, 100, 150, 200, 250, 300]
        let step = increments.first { $0 * 4 >= span } ?? 400
        let intervals = Int(span / step)
        for i in 0...intervals {
          let yards = CGFloat(i) * step, position = x(yards)
          axis.move(to: CGPoint(x: position, y: bottom))
          axis.addLine(to: CGPoint(x: position, y: bottom + 4))
          let label = String(Int(yards)) + (i == intervals ? " yd" : "")
          let text = Text(label).font(.system(size: 12)).foregroundColor(faint)
          context.draw(text, at: CGPoint(x: min(size.width - 24, position), y: bottom + 17), anchor: .center)
        }
        context.stroke(axis, with: .color(quiet.opacity(0.55)), lineWidth: 0.7)
        let start = plot(.zero)
        context.fill(Path(ellipseIn: CGRect(x: start.x - 3, y: start.y - 3, width: 6, height: 6)), with: .color(linen))
        if highlight, let end = flights.last?.path.last {
          let p = plot(end)
          let dot = Path(ellipseIn: CGRect(x: p.x - 5, y: p.y - 5, width: 10, height: 10))
          context.fill(dot, with: .color(linen))
          context.stroke(dot, with: .color(ink), lineWidth: 1.2)
        }
      }
      .frame(height: 162)
      .background(InstrumentGrid().padding(.bottom, 26))
      .accessibilityLabel("\(flights.count) flight paths. " + (highlight ? "Latest shot in orange." : "Latest path unavailable."))
    }
  }
}

struct ProgressConsistency: View {
  let club: ClubCarry
  @Environment(\.dynamicTypeSize) private var type
  private let labelWidth: CGFloat = 38

  var body: some View {
    let shots = club.recentCarries
    let mean = club.average
    let comparison = club.comparison
    VStack(spacing: 2) {
      Canvas { context, size in
        let width = max(1, size.width - labelWidth)
        let deviation = shots.map { abs($0.yards - mean) }.max() ?? 0
        let span = max(10, ceil(deviation / 5) * 5)
        let scale = (size.height - 18) / (2 * span)
        let mid = size.height / 2
        func y(_ delta: Double) -> CGFloat { mid - delta * scale }
        let band = CGRect(x: 0, y: y(5), width: width, height: 10 * scale)
        let colors = Gradient(colors: [accent.opacity(0.065), accent.opacity(0.155)])
        context.fill(Path(band), with: .linearGradient(colors, startPoint: .zero, endPoint: CGPoint(x: width, y: 0)))
        for delta in [-span, -5, 0, 5, span] {
          let center = delta == 0
          let edge = abs(delta) == 5
          var line = Path()
          line.move(to: CGPoint(x: 0, y: y(delta)))
          line.addLine(to: CGPoint(x: width, y: y(delta)))
          let color = center ? accent.opacity(0.65) : edge ? accent.opacity(0.35) : raised
          context.stroke(line, with: .color(color),
            style: StrokeStyle(lineWidth: 0.85, dash: center ? [3, 4] : []))
          // Wide spreads can push the two band labels on top of the mean.
          guard mean + delta >= 0, !edge || 5 * scale >= 16 else { continue }
          let value = String(Int((mean + delta).rounded()))
          let label = Text(value).font(.system(size: 13, weight: .medium)).foregroundColor(center ? accent : faint)
          context.draw(label, at: CGPoint(x: size.width, y: y(delta)), anchor: .trailing)
        }
        if comparison != nil {
          var divider = Path()
          divider.move(to: CGPoint(x: width / 2, y: 9))
          divider.addLine(to: CGPoint(x: width / 2, y: size.height - 9))
          context.stroke(divider, with: .color(quiet.opacity(0.45)), style: StrokeStyle(lineWidth: 1, dash: [2, 4]))
        }
        for (i, shot) in shots.enumerated() {
          let x = width * (CGFloat(i) + 0.5) / CGFloat(shots.count)
          let hit = CarrySummary.inBand(shot.yards, around: mean)
          let dot = Path(ellipseIn: CGRect(x: x - 4.2, y: y(shot.yards - mean) - 4.2, width: 8.4, height: 8.4))
          context.fill(dot, with: .color(hit ? accent : ink))
          if !hit { context.stroke(dot, with: .color(linen.opacity(0.8)), lineWidth: 1.5) }
        }
      }
      .frame(height: 150)
      .accessibilityLabel("Last \(shots.count) carries in chronological order. Filled dots are within five yards of average.")
      if let comparison {
        HStack(spacing: 0) {
          group(club.shots.count > 20 ? "Previous 10" : "First 10", comparison.previous, color: linen)
          Divider().frame(height: 22)
          group("Latest 10", comparison.latest, color: accent)
        }.padding(.trailing, type.isAccessibilitySize ? 0 : labelWidth).frame(minHeight: 40)
      } else {
        HStack {
          Text("Oldest")
          Spacer()
          Text("Latest")
        }.font(.footnote).foregroundStyle(quiet).padding(.trailing, labelWidth)
      }
    }
  }

  private func group(_ name: String, _ hits: Int, color: Color) -> some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 10) {
        Text(name).font(.subheadline).foregroundStyle(quiet)
        Text("\(hits) \(hits == 1 ? "hit" : "hits")").font(.headline).foregroundStyle(color)
      }.fixedSize()
      VStack(spacing: 3) {
        Text(name).font(.footnote).foregroundStyle(quiet)
        Text("\(hits) of 10").font(.headline).foregroundStyle(color)
      }
    }.frame(maxWidth: .infinity).accessibilityElement(children: .combine)
  }
}
