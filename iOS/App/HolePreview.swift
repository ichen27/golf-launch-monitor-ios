import SwiftUI

/// Bundled with the playable course, in its east/south metre coordinates.
struct HoleLayout: Decodable {
  let paths: [[CGPoint]]
  let layers: [String: [[[CGPoint]]]]

  static let pebble: HoleLayout? = {
    guard let file = Bundle.main.url(forResource: "layout", withExtension: "json"),
          let data = try? Data(contentsOf: file) else { return nil }
    return try? JSONDecoder().decode(HoleLayout.self, from: data)
  }()

  func route(_ number: Int) -> [CGPoint] {
    paths.indices.contains(number - 1) ? paths[number - 1] : []
  }
}

/// Use one rotation and scale for terrain, route and recorded shots.
struct HoleProjection {
  private let origin: CGPoint
  private let c, s, scale: CGFloat
  private let offset: CGPoint

  init?(route: [CGPoint], size: CGSize) {
    guard let tee = route.first, let pin = route.last, tee != pin,
      size.width > 60, size.height > 60 else { return nil }
    origin = tee
    let angle = -.pi / 2 - atan2(pin.y - tee.y, pin.x - tee.x)
    let cosA = cos(angle), sinA = sin(angle)
    c = cosA
    s = sinA
    let rotated = route.map { p -> CGPoint in
      let x = p.x - tee.x, y = p.y - tee.y
      return CGPoint(x: x * cosA - y * sinA, y: x * sinA + y * cosA)
    }
    let bounds = rotated.reduce(CGRect.null) { $0.union(CGRect(origin: $1, size: .zero)) }
    let unit = min((size.width - 48) / (bounds.width + 55), (size.height - 60) / (bounds.height + 35))
    scale = unit
    offset = CGPoint(x: size.width / 2 - bounds.midX * unit, y: size.height / 2 - bounds.midY * unit)
  }

  func callAsFunction(_ p: CGPoint) -> CGPoint {
    let x = p.x - origin.x, y = p.y - origin.y
    return CGPoint(x: offset.x + (x * c - y * s) * scale,
                   y: offset.y + (x * s + y * c) * scale)
  }
}

struct HolePreview: View {
  let numbers: [Int]
  let strokes: [GameStroke]
  @State private var hole: Int
  @Environment(\.dismiss) private var dismiss
  init(numbers: [Int], strokes: [GameStroke], initial: Int? = nil) {
    self.numbers = numbers
    self.strokes = strokes
    _hole = State(initialValue: initial.flatMap { numbers.contains($0) ? $0 : nil } ?? numbers.first ?? 1)
  }

  private var played: [GameStroke] { strokes.filter { $0.hole == hole && $0.mulligan != true } }
  private var route: [CGPoint] { HoleLayout.pebble?.route(hole) ?? [] }

  var body: some View {
    NavigationStack {
      VStack(spacing: 12) {
        if let tee = route.first, let pin = route.last {
          let yards = hypot(pin.x - tee.x, pin.y - tee.y) / 0.9144
          Text("\(Int(yards.rounded())) yd · Tee to pin").foregroundStyle(quiet).monospacedDigit()
          Canvas { context, size in
            guard let project = HoleProjection(route: route, size: size),
                  let layout = HoleLayout.pebble else { return }
            let palette: [(String, Color)] = [
              ("fairway", Color(red: 0.25, green: 0.41, blue: 0.22)),
              ("tee", Color(red: 0.44, green: 0.62, blue: 0.31)),
              ("bunker", Color(red: 0.88, green: 0.81, blue: 0.65)),
              ("green", Color(red: 0.55, green: 0.74, blue: 0.35)),
            ]
            for (name, color) in palette {
              for polygon in layout.layers[name] ?? [] {
                var shape = Path()
                for ring in polygon {
                  shape.addLines(ring.map { project($0) })
                  shape.closeSubpath()
                }
                context.fill(shape, with: .color(color), style: FillStyle(eoFill: true))
              }
            }
            var path = Path()
            path.addLines(route.map { project($0) })
            context.stroke(path, with: .color(.white.opacity(0.9)),
              style: StrokeStyle(lineWidth: 1.5, dash: [4, 4]))
            func dot(_ point: CGPoint, _ color: Color) {
              let center = project(point)
              let disk = Path(ellipseIn: CGRect(x: center.x - 5, y: center.y - 5, width: 10, height: 10))
              context.fill(disk, with: .color(color))
              context.stroke(disk, with: .color(.white), lineWidth: 1.5)
            }
            dot(tee, ink)
            dot(pin, .white)
            context.draw(Image(systemName: "flag.fill"),
                         at: CGPoint(x: project(pin).x + 6, y: project(pin).y - 11))
            for game in played where game.start.count == 2 && game.end.count == 2 {
              let start = CGPoint(x: game.start[0], y: game.start[1])
              let end = CGPoint(x: game.end[0], y: game.end[1])
              var leg = Path()
              leg.move(to: project(start))
              leg.addLine(to: project(end))
              context.stroke(leg, with: .color(accent), lineWidth: 2)
              dot(end, accent)
            }
          }.background(Color(red: 0.104, green: 0.205, blue: 0.147))
            .accessibilityLabel("Hole \(hole), tee at bottom. \(played.count) recorded shots.")
          Text(played.isEmpty ? "Hole layout · Dashed route" : "Orange lines connect each shot’s start and finish.")
            .font(.footnote).foregroundStyle(quiet)
        } else {
          ContentUnavailableView("Hole preview unavailable", systemImage: "map")
        }
        HStack {
          Button { hole -= 1 } label: { Image(systemName: "chevron.left").frame(width: 50, height: 48) }
            .disabled(!numbers.contains(hole - 1)).accessibilityLabel("Previous hole")
          Spacer()
          Menu("Hole \(hole)") {
            Picker("Hole", selection: $hole) {
              ForEach(numbers, id: \.self) { n in Text("Hole \(n)").tag(n) }
            }
          }.font(.headline)
          Spacer()
          Button { hole += 1 } label: { Image(systemName: "chevron.right").frame(width: 50, height: 48) }
            .disabled(!numbers.contains(hole + 1)).accessibilityLabel("Next hole")
        }.padding(.horizontal, 24)
      }.background(backdrop).navigationTitle("Pebble Beach").navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { dismiss() } }
    }.tint(accent).foregroundStyle(linen)
  }
}
