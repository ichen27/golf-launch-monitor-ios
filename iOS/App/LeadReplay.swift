import SwiftUI
import simd

/// Draw target geometry on the mat, not through the center of a teed ball.
/// The same pixel-center mapping is used by the native and trigger planes.
enum LeadGround {
  static func point(_ space: SwingSpace, _ x: Double, _ y: Double, in size: CGSize) -> CGPoint? {
    guard let f = space.forward,
      let p = space.project(space.origin + x * f + y * simd_cross(space.up, f)),
      p.x.isFinite, p.y.isFinite else { return nil }
    return CGPoint(x: (p.x + 0.5) * size.width / 960, y: (p.y + 0.5) * size.height / 540)
  }

  // Pick one position for the whole replay, including the final trail. A
  // low shot can cross the target line next to the arrow.
  static func labelBox(tip: CGPoint, right: Bool, size: CGSize, trails: [[CGPoint]]) -> CGRect {
    let x = right ? size.width - 86 : 8
    let bands = trails.flatMap { points in
      zip(points, points.dropFirst()).map { a, b in
        CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(b.x-a.x), height: abs(b.y-a.y))
          .insetBy(dx: -10, dy: -10)
      }
    }
    for gap: CGFloat in [9, 34, 59, 84] {
      for y in [tip.y + gap, tip.y - gap - 19] where y >= 6 && y + 25 <= size.height {
        let box = CGRect(x: x, y: y, width: 78, height: 19)
        if !bands.contains(where: { $0.intersects(box) }) { return box }
      }
    }
    return CGRect(x: x, y: size.height - 25, width: 78, height: 19)
  }

  static func paint(_ space: SwingSpace, in size: CGSize, trails: [[CGPoint]],
    cameraRelative: Bool, context: inout GraphicsContext) {
    func p(_ x: Double, _ y: Double) -> CGPoint? { point(space, x, y, in: size) }
    guard let origin = p(0, 0), let ahead = p(0.1, 0), ahead.x != origin.x else { return }
    var grid = Path()
    func line(_ a: CGPoint?, _ b: CGPoint?) {
      guard let a, let b else { return }
      grid.move(to: a)
      grid.addLine(to: b)
    }
    for i in -11...11 { line(p(Double(i)/10, -0.4), p(Double(i)/10, 0.4)) }
    for i in -4...4 where i != 0 { line(p(-1.1, Double(i)/10), p(1.1, Double(i)/10)) }
    context.stroke(grid, with: .color(.mint.opacity(0.17)), lineWidth: 0.7)
    let right = ahead.x > origin.x
    let slope = (ahead.y - origin.y) / (ahead.x - origin.x)
    func at(_ x: CGFloat) -> CGPoint { CGPoint(x: x, y: origin.y + (x - origin.x) * slope) }
    let tip = at(right ? size.width - 12 : 12)
    guard (0...size.height).contains(tip.y) else { return }
    var arrow = Path()
    arrow.move(to: at(right ? 10 : size.width - 10))
    arrow.addLine(to: tip)
    let style = StrokeStyle(lineWidth: 1.4, lineCap: .round, dash: [8, 6])
    context.stroke(arrow, with: .color(.black.opacity(0.65)), lineWidth: 2.4)
    context.stroke(arrow, with: .color(.mint), style: style)
    var head = Path()
    let base = at(tip.x + (right ? -8 : 8))
    head.move(to: CGPoint(x: base.x, y: base.y - 4))
    head.addLine(to: tip)
    head.addLine(to: CGPoint(x: base.x, y: base.y + 4))
    context.stroke(head, with: .color(.mint), lineWidth: 2)
    let box = labelBox(tip: tip, right: right, size: size, trails: trails)
    context.fill(Path(roundedRect: box, cornerRadius: 5), with: .color(.black.opacity(0.8)))
    let label = cameraRelative ? "Camera  0°" : "Straight  0°"
    context.draw(Text(label).font(.system(size: 11, weight: .bold)).foregroundColor(.mint),
      at: CGPoint(x: box.midX, y: box.midY))
  }
}

/// Scrubbing uses actual exposure times. Held values always carry the event
/// label. Missing observations never become zero or a synthetic speed trace.
struct LeadReadout {
  let club, ball, shaft, attack, path, launch: Double?
  let face: LeadFaceFit?
  let clubHeld, ballHeld: Bool
  let time: Double?
  let estimatedContact: Bool
  let warning: String?
  let summary: Bool

  init(_ trace: ImpactTrace, index: Int, summary: Bool) {
    self.summary = summary
    var notices = [String]()
    if trace.flightIssue != nil { notices.append("Launch unavailable") }
    if let fit = trace.fit, fit.clubMPH != nil, fit.frames.compactMap(\.clubMPH).count <= 3 {
      notices.append("Short club track")
    }
    warning = notices.isEmpty ? nil : notices.joined(separator: " · ")
    let row = trace.reading(index)
    let pts = trace.times.indices.contains(index) ? trace.times[index] : nil
    let origin = trace.contact ?? trace.departure
    estimatedContact = trace.contact != nil
    time = pts.flatMap { t in origin.map { (t - $0) * 1000 } }
    let show = summary || (time ?? -.infinity) >= 0
    let first = trace.ball.dropFirst().first?.time
    let after = summary || (show && (pts ?? -.infinity) >= (first ?? .infinity))
    clubHeld = show
    let last = trace.fit?.frames.last(where: { $0.ballMPH != nil })?.time
    ballHeld = summary || (after && (pts ?? -.infinity) > (last ?? -.infinity))
    if let launch = trace.launch {
      ball = ballHeld ? launch.mph : (after ? row?.ballMPH : nil)
    } else { ball = nil }
    club = show ? trace.fit?.clubMPH : row?.clubMPH
    shaft = row?.shaftDegrees
    attack = show ? trace.fit?.attackDegrees : nil
    path = show ? trace.fit?.pathDegrees : nil
    launch = after ? trace.launch?.elevation : nil
    face = show ? trace.fit?.faceFit : nil
  }
}

struct LeadMeasurements: View {
  let reading: LeadReadout

  private func value(_ number: Double?, angle: Bool = false, signed: Bool = false) -> String {
    guard let number, number.isFinite else { return "—" }
    let n = abs(number) < 0.05 ? 0 : number
    return String(format: signed && n != 0 ? "%+.1f" : "%.1f", n) + (angle ? "°" : "")
  }

  private func speed(_ title: String, _ number: Double?, _ color: Color) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(title).font(.caption2.weight(.medium)).foregroundStyle(quiet)
      HStack(alignment: .firstTextBaseline, spacing: 3) {
        Text(value(number)).font(.title3.bold().monospacedDigit()).foregroundStyle(color)
        Text("mph").font(.caption2).foregroundStyle(quiet)
      }
    }.frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }

  private func angle(_ title: String, _ number: Double?, _ color: Color, signed: Bool = true) -> some View {
    HStack(spacing: 4) {
      Text(title).foregroundStyle(quiet)
      Spacer(minLength: 4)
      Text(value(number, angle: true, signed: signed)).foregroundStyle(color)
        .fontWeight(.bold).monospacedDigit()
    }.font(.footnote).accessibilityElement(children: .combine)
  }

  private var strike: some View {
    HStack(spacing: 10) {
      Canvas { ctx, size in
        let mid = CGPoint(x: size.width / 2, y: size.height / 2)
        var axis = Path()
        axis.move(to: CGPoint(x: 1, y: mid.y))
        axis.addLine(to: CGPoint(x: size.width - 1, y: mid.y))
        axis.move(to: CGPoint(x: mid.x, y: 1))
        axis.addLine(to: CGPoint(x: mid.x, y: size.height - 1))
        ctx.stroke(axis, with: .color(quiet), lineWidth: 1)
        let ring = CGRect(x: mid.x - 3, y: mid.y - 3, width: 6, height: 6)
        ctx.stroke(Path(ellipseIn: ring), with: .color(.white), lineWidth: 1)
        if let face = reading.face {
          let scale = min((mid.x - 5) / max(45, abs(face.toeMM)), (mid.y - 5) / max(24, abs(face.highMM)))
          let dot = CGRect(x: mid.x + face.toeMM * scale - 4, y: mid.y - face.highMM * scale - 4,
            width: 8, height: 8)
          ctx.fill(Path(ellipseIn: dot), with: .color(.mint))
        }
      }.frame(width: 78, height: 45).accessibilityHidden(true)
      VStack(alignment: .leading, spacing: 3) {
        Text("Strike estimate").foregroundStyle(quiet)
        if let face = reading.face {
          Text(offset(face.toeMM, "heel", "toe") + " · " + offset(face.highMM, "low", "high"))
            .foregroundStyle(.mint).bold()
        } else { Text("—").foregroundStyle(quiet) }
      }.font(.caption)
    }.frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }

  private func offset(_ x: Double, _ low: String, _ high: String) -> String {
    abs(x) < 0.5 ? "Center" : String(format: "%.0f mm ", abs(x)) + (x < 0 ? low : high)
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 5) {
      HStack(spacing: 6) {
        speed(reading.clubHeld ? "Club at impact" : "Club", reading.club, clubColor)
        speed(reading.ballHeld ? "Ball at launch" : "Ball", reading.ball, .white)
      }
      Divider().overlay(raised)
      angle("Shaft · 2D", reading.shaft, .yellow, signed: false)
      angle("Angle of attack", reading.attack, clubColor)
      angle("Swing path", reading.path, clubColor)
      let limit = abs(reading.face?.yawDegrees ?? 0) == 16
      angle(limit ? "Face angle · fit limit" : "Face angle · coarse", reading.face?.yawDegrees, .orange)
      angle("Launch angle", reading.launch, .white)
      Divider().overlay(raised)
      strike
      if let warning = reading.warning {
        Label(warning, systemImage: "exclamationmark.triangle")
          .font(.caption2.weight(.medium)).foregroundStyle(.orange)
      }
    }.lineLimit(1).minimumScaleFactor(0.68).padding(12)
      .background(panel, in: RoundedRectangle(cornerRadius: 16))
      .accessibilityIdentifier("leadMeasurements")
  }
}

struct LeadPlaybackPanel<Controls: View>: View {
  let item: SavedImpact
  let data: Data
  let trace: ImpactTrace
  let index: Int
  let summary, showOverlay: Bool
  let width, height: CGFloat
  @ViewBuilder var controls: () -> Controls

  private var frame: some View {
    let reading = LeadReadout(trace, index: index, summary: summary)
    return VStack(spacing: 4) {
      if let image = item.image(data, at: index) {
        Image(decorative: image, scale: 1).resizable().aspectRatio(contentMode: .fit)
          .overlay {
            if showOverlay {
              ImpactTracer(track: trace, data: data, index: index, summary: summary)
            }
          }
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(alignment: .topLeading) {
            HStack(spacing: 7) {
              Text(summary ? (reading.estimatedContact ? "IMPACT REVIEW" : "DEPARTURE") : "LEAD  1×")
                .foregroundStyle(.mint)
              if let time = reading.time {
                Text(String(format: "%+.1f ms", time))
                  .foregroundStyle(linen).monospacedDigit()
                if !reading.estimatedContact { Text("from departure").foregroundStyle(quiet) }
              }
            }.font(.caption2.bold()).padding(.vertical, 4).padding(.horizontal, 8)
              .background(.black.opacity(0.75), in: Capsule()).padding(7)
          }
      }
      controls()
    }
  }

  var body: some View {
    let layout = width >= 620 ? AnyLayout(HStackLayout(alignment: .top, spacing: 12))
      : AnyLayout(VStackLayout(spacing: 10))
    layout {
      frame.frame(maxWidth: width >= 620 ? max(168, height - 111) * 16 / 9 : .infinity)
      LeadMeasurements(reading: LeadReadout(trace, index: index, summary: summary))
        .frame(width: width >= 620 ? min(width * 0.32, 290) : nil)
    }.padding(12)
  }
}
