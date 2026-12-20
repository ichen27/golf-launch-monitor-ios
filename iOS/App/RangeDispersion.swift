import SwiftUI

enum RangeEndpoint: String, CaseIterable {
  case carry = "Carry", total = "Total"
}

/// Rotate each saved endpoint into its own aim line before combining shots.
/// A rightward aim is not a push. Preserve the sign and convert metres once.
struct RangeMark: Identifiable {
  static func clubName(for shot: Shot) -> String {
    let name = shot.game?.club ?? shot.reference.club
    return name.isEmpty ? "Unknown club" : name
  }

  let shot: Shot
  let club: String
  let forward, side, carry: Double
  var id: UUID { shot.id }

  init?(_ shot: Shot, endpoint: RangeEndpoint) {
    guard let stroke = shot.game, stroke.id == shot.id, stroke.mulligan != true,
          stroke.start.count == 2, stroke.aim.isFinite, stroke.carry.isFinite else { return nil }
    let point = endpoint == .carry ? stroke.first : stroke.end
    guard point.count == 2 else { return nil }
    let x = (point[0] - stroke.start[0]) / 0.9144
    let y = (point[1] - stroke.start[1]) / 0.9144
    guard x.isFinite, y.isFinite, abs(x) < 10_000, abs(y) < 10_000 else { return nil }
    self.shot = shot
    club = Self.clubName(for: shot)
    carry = stroke.carry / 0.9144
    forward = x * cos(stroke.aim) + y * sin(stroke.aim)
    side = stroke.signedOffline(at: point) / 0.9144
  }

  static func median(_ values: [Double]) -> Double? {
    guard !values.isEmpty else { return nil }
    let sorted = values.sorted()
    return (sorted[(sorted.count - 1) / 2] + sorted[sorted.count / 2]) / 2
  }
}

struct RangeProjection {
  let mid: CGPoint
  let center, scale, step: Double

  init(marks: [RangeMark], size: CGSize) {
    let minY = marks.map(\.forward).min() ?? 0
    let maxY = marks.map(\.forward).max() ?? 0
    center = (minY + maxY) / 2
    let side = marks.map { abs($0.side) }.max() ?? 0
    mid = CGPoint(x: size.width / 2, y: size.height / 2)
    scale = min(max(1, size.width - 78) / max(50, side * 2),
                max(1, size.height - 56) / max(55, maxY - minY))
    let perYard = scale
    step = [5.0, 10, 25, 50, 100, 200, 500, 1000, 2000, 5000].first { $0 * perYard >= 36 } ?? 10000
  }

  func point(_ mark: RangeMark) -> CGPoint {
    CGPoint(x: mid.x + mark.side * scale, y: mid.y - (mark.forward - center) * scale)
  }
}

struct RangeDispersion: View {
  let shots: [Shot]
  @Binding var club: String?
  let inspect: (Shot) -> Void
  @State private var endpoint = RangeEndpoint.carry
  @State private var nearby = [RangeMark]()
  @State private var showNeighbors = false

  private var marks: [RangeMark] { shots.compactMap { RangeMark($0, endpoint: endpoint) } }

  var body: some View {
    let samples = marks
    let groups = Dictionary(grouping: samples, by: \.club)
    let clubs = groups.keys.sorted()
    let styles = Dictionary(uniqueKeysWithValues: clubs.enumerated().map { ($1, $0) })
    let visible = samples.filter { club == nil || club == $0.club }
    VStack(alignment: .leading, spacing: 0) {
      if let summary = CarrySummary(visible.map(\.carry)), Set(visible.map(\.club)).count == 1 {
        HStack {
          figure(String(format: "%.0f yd", summary.average), "Avg carry")
          Divider()
          figure("\(summary.withinFive) of \(visible.count)", "Within 5 yd of avg")
        }.padding(16)
        Divider()
      }
      Text("Dispersion").font(.title2.bold()).padding(.horizontal, 16).padding(.top, 12)
      HStack {
        Menu {
          Button("All clubs") { club = nil }
          ForEach(clubs, id: \.self) { name in
            Button(name) { club = name }
          }
        } label: {
          HStack {
            Text(club ?? "All clubs").font(.subheadline.weight(.medium))
            Image(systemName: "chevron.down").font(.caption2)
          }.frame(minHeight: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityIdentifier("dispersionClub")
        Spacer()
        Picker("Endpoint", selection: $endpoint) {
          ForEach(RangeEndpoint.allCases, id: \.self) { Text($0.rawValue).tag($0) }
        }.pickerStyle(.segmented).frame(maxWidth: 210).accessibilityIdentifier("dispersionEndpoint")
      }.padding(.horizontal, 16).padding(.vertical, 6)
      chart(visible, styles: styles)
      Text("5 yd rings · Yards along each shot’s aim line · \(visible.count) plotted")
        .font(.caption).foregroundStyle(quiet).padding(.horizontal, 16).padding(.top, 10)
      VStack(alignment: .leading, spacing: 0) {
        Text("Median carry by club").font(.headline).padding(.vertical, 12)
        ForEach(clubs, id: \.self) { name in
          let group = groups[name] ?? []
          let width = (group.map(\.side).max() ?? 0) - (group.map(\.side).min() ?? 0)
          Button {
            club = name == club ? nil : name
          } label: {
            HStack(spacing: 10) {
              symbol(styles[name] ?? 0)
              VStack(alignment: .leading, spacing: 4) {
                Text(name).font(.subheadline.weight(.semibold))
                Text(group.count > 1
                  ? "\(group.count) shots · \(String(format: "%.1f", width)) yd wide at \(endpoint.rawValue.lowercased())"
                  : "1 shot").font(.caption).foregroundStyle(quiet)
              }
              Spacer()
              if name == club { Image(systemName: "checkmark").foregroundStyle(accent) }
              if let median = RangeMark.median(group.map(\.carry)) {
                Text(String(format: "%.0f yd", median)).monospacedDigit().fontWeight(.medium)
              }
            }.frame(minHeight: 54).contentShape(Rectangle())
          }.buttonStyle(.plain)
          Divider()
        }
        if let last = visible.first {
          Button("View latest shot") { inspect(last.shot) }
            .buttonStyle(GoButton()).padding(.vertical, 15).accessibilityIdentifier("inspectLatest")
        }
      }.padding(.horizontal, 16)
    }.confirmationDialog("Choose a shot", isPresented: $showNeighbors, titleVisibility: .visible) {
      ForEach(nearby) { mark in
        Button(label(mark)) { inspect(mark.shot) }
      }
    }
  }

  private func figure(_ value: String, _ title: String) -> some View {
    VStack(alignment: .leading) {
      Text(value).font(.title.bold().monospacedDigit()).lineLimit(1).minimumScaleFactor(0.7)
      Text(title).font(.caption).foregroundStyle(quiet)
    }.frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }

  private func label(_ mark: RangeMark) -> String {
    let number = mark.shot.sequence.map { "#\($0)" } ?? mark.shot.date.formatted(date: .omitted, time: .standard)
    let side = String(format: "%.1f yd %@", abs(mark.side), mark.side < 0 ? "left" : "right")
    return "\(mark.club) \(number) · \(Int(mark.forward.rounded())) yd · \(side)"
  }

  private func symbol(_ index: Int) -> some View {
    let colors: [Color] = [linen, accent, clubColor, quiet, glow, .mint, .purple]
    return RoundedRectangle(cornerRadius: index.isMultiple(of: 2) ? 8 : 2)
      .fill(colors[index % colors.count])
      .overlay(RoundedRectangle(cornerRadius: index.isMultiple(of: 2) ? 8 : 2)
        .strokeBorder(.white, lineWidth: 1.8))
      .rotationEffect(.degrees(index % 3 == 2 ? 45 : 0))
      .frame(width: 14, height: 14).shadow(color: .black.opacity(0.5), radius: 2, y: 1)
  }

  private func chart(_ visible: [RangeMark], styles: [String: Int]) -> some View {
    GeometryReader { geo in
      let map = RangeProjection(marks: visible, size: geo.size)
      ZStack {
        Canvas { context, size in
          let height = size.height
          let first = floor((map.center - map.mid.y / map.scale) / map.step) * map.step
          let count = Int(ceil(height / (map.step * map.scale))) + 2
          for i in 0..<count {
            let yards = first + Double(i) * map.step
            let y = map.mid.y - (yards - map.center) * map.scale
            var line = Path()
            line.move(to: CGPoint(x: 0, y: y))
            line.addLine(to: CGPoint(x: size.width, y: y))
            context.stroke(line, with: .color(.white.opacity(0.16)), lineWidth: 0.6)
            if y > 3 && y < height - 12 {
              let label = Text(String(Int(yards))).font(.caption2.bold()).foregroundColor(.white)
              context.draw(label, at: CGPoint(x: 6, y: y + 9), anchor: .leading)
            }
          }
          var aim = Path()
          aim.move(to: CGPoint(x: map.mid.x, y: 0))
          aim.addLine(to: CGPoint(x: map.mid.x, y: height))
          context.stroke(aim, with: .color(.white.opacity(0.75)),
                         style: StrokeStyle(lineWidth: 1.5, dash: [5, 6]))
          for yards in [5.0, 10, 15] {
            let radius = yards * map.scale
            let ring = CGRect(x: map.mid.x - radius, y: map.mid.y - radius,
                              width: 2 * radius, height: 2 * radius)
            context.stroke(Path(ellipseIn: ring), with: .color(quiet.opacity(0.55)), lineWidth: 0.7)
          }
        }.background(InstrumentGrid()).background(ink)
        ForEach(visible) { mark in
          symbol(styles[mark.club] ?? 0)
            .overlay {
              if mark.id == visible.first?.id {
                Circle().stroke(accent, lineWidth: 2).frame(width: 22, height: 22)
              }
            }.accessibilityElement().accessibilityLabel(label(mark))
            .accessibilityAddTraits(.isButton).accessibilityAction { inspect(mark.shot) }
            .position(map.point(mark))
        }
      }.clipped().contentShape(Rectangle())
        .onTapGesture { location in
          let hits = visible.filter {
            let p = map.point($0)
            return hypot(p.x - location.x, p.y - location.y) <= 22
          }
          if let first = hits.first {
            if hits.count == 1 { inspect(first.shot) }
            else {
              nearby = hits
              showNeighbors = true
            }
          }
        }
    }.frame(height: 282)
  }
}
