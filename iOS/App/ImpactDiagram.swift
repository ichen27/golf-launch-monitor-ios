import SwiftUI

/// A review snapshot. Missing delivery is left unobserved, including on old
/// scorecards that store only the launch used by the simulator.
struct ImpactReading {
  var ball: Double?
  var launch: Double?
  var direction: Double?
  var spin: Double?
  var axis: Double?
  var speed: Double?
  var loft: Double?
  var attack: Double?
  var face: Double?
  var path: Double?
  var note = "Estimated from video. Angles are relative to the target line."

  var smash: Double? {
    guard let speed, let ball, speed > 0, ball > 0 else { return nil }
    return ball / speed
  }
  var relative: Double? {
    guard let face, let path else { return nil }
    let d = (face - path) * .pi / 180
    return atan2(sin(d), cos(d)) * 180 / .pi
  }
  var spinLoft: Double? {
    guard let loft, let attack, let relative else { return nil }
    let a = loft * .pi / 180, b = attack * .pi / 180
    let dot = sin(a) * sin(b) + cos(a) * cos(b) * cos(relative * .pi / 180)
    return acos(min(1, max(-1, dot))) * 180 / .pi
  }

  static func portrait(_ result: PortraitAnalysis, club: String) -> Self? {
    let v = result.values
    guard v.allSatisfy(\.isFinite) else { return nil }
    if let foam = result.foam {
      guard let launch = foam.launch else { return nil }
      return camera(launch, club: club, delivery: foam.clubDelivery, spin: foam.spin, foam: true)
    }
    guard v.count == 12, v[0] > 0 else { return nil }
    var data = Self(
      ball: v[0], launch: v[1], direction: v[2], spin: v[10], axis: v[11],
      speed: v[3] > 0 ? v[3] : nil, loft: v[4], attack: v[7], face: v[6], path: v[5])
    data.note = result.clubFromLaunch == true
      ? "Club delivery inferred from launch and club choice. Spin is estimated."
      : "Face angle and spin are estimates. The orange bar shows the estimated face at impact. White marks the visible edge in the video."
    return data
  }

  static func camera(
    _ launch: Launch, club: String, delivery: ClubImpact.Delivery?, spin: SpinReading?, foam: Bool
  ) -> Self {
    let angles = delivery.flatMap { d in
      ClubImpact.headMass(club).flatMap {
        ClubImpact.orientation(head: $0, delivery: d, elevation: launch.elevation,
          direction: launch.direction, foam: foam)
      }
    }
    var data = Self(
      ball: launch.mph, launch: launch.elevation, direction: launch.direction,
      spin: spin?.rpm, axis: spin?.axisDegrees, speed: delivery?.speed,
      loft: angles?.loft, attack: delivery?.attack, face: angles?.face, path: delivery?.path)
    data.note = foam ? "Foam ball launch. No simulated regulation values are mixed in." : "Camera estimates."
    if angles != nil { data.note += " Face and loft assume centered contact." }
    if delivery == nil { data.note += " No reliable club delivery." }
    return data
  }

  static func saved(_ shot: Shot, reading: ClubLab.Reading? = nil) -> Self? {
    if let launch = shot.analysis?.launch {
      return camera(launch, club: shot.reference.club,
        delivery: reading?.delivery ?? shot.analysis?.clubDelivery, spin: shot.analysis?.spin,
        foam: shot.calibration.foam != nil)
    }
    guard let l = shot.game?.launch ?? shot.launchForPlay else { return nil }
    return Self(ball: l.speed, launch: l.loft, direction: l.direction, spin: l.spin, axis: l.axis,
      note: "Saved game launch. Club delivery was not recorded with this result.")
  }

  static func angle(_ value: Double?, lateral: Bool = false) -> String {
    guard let value, value.isFinite else { return "—" }
    let side = lateral && abs(value) >= 0.05 ? (value < 0 ? " L" : " R") : ""
    return String(format: "%.1f°", lateral || abs(value) < 0.05 ? abs(value) : value) + side
  }
}

/// The target points right. Positive elevation goes up, positive lateral
/// angles go down in the overhead view. All three rays share one origin.
private struct ImpactPlot: View {
  let side: Bool
  let normal: Double?
  let travel: Double?
  let launch: Double?
  let faceColor: Color
  let launchColor: Color

  var body: some View {
    Canvas { ctx, size in
      let w = size.width, h = size.height
      let origin = CGPoint(x: w * 0.40, y: h * 0.56)
      func point(_ theta: Double, _ length: CGFloat, from p: CGPoint) -> CGPoint {
        let t = theta * .pi / 180
        return CGPoint(x: p.x + cos(t) * length, y: p.y + sin(t) * length)
      }
      func stroke(_ a: CGPoint, _ b: CGPoint, _ color: Color, _ thickness: CGFloat, dash: [CGFloat] = []) {
        var line = Path()
        line.move(to: a)
        line.addLine(to: b)
        ctx.stroke(line, with: .color(color),
          style: StrokeStyle(lineWidth: thickness, lineCap: .round, dash: dash))
      }
      for x in stride(from: origin.x.truncatingRemainder(dividingBy: 19), to: w, by: 19) {
        stroke(CGPoint(x: x, y: 0), CGPoint(x: x, y: h), .white.opacity(0.06), 0.7)
      }
      for y in stride(from: origin.y.truncatingRemainder(dividingBy: 19), to: h, by: 19) {
        stroke(CGPoint(x: 0, y: y), CGPoint(x: w, y: y), .white.opacity(0.06), 0.7)
      }
      stroke(CGPoint(x: 0, y: origin.y), CGPoint(x: w, y: origin.y), .white.opacity(0.4), 1, dash: [4,5])
      stroke(CGPoint(x: origin.x, y: 0), CGPoint(x: origin.x, y: h), .white.opacity(0.3), 1, dash: [4,5])
      func arrow(_ degrees: Double?, _ color: Color, _ fraction: CGFloat, dashed: Bool = false) {
        guard let degrees else { return }
        let t = side ? -degrees : degrees
        let vertical = (sin(t * .pi / 180) < 0 ? origin.y : h - origin.y) - 7
        let length = min(w * fraction, vertical / max(0.01, abs(sin(t * .pi / 180))))
        let end = point(t, length, from: origin)
        stroke(origin, point(t, -7, from: end), color, 2.3, dash: dashed ? [5,4] : [])
        var tip = Path()
        tip.addLines([end, point(t + 157, 10, from: end), point(t - 157, 10, from: end)])
        tip.closeSubpath()
        ctx.fill(tip, with: .color(color))
      }
      if let travel {
        stroke(point(side ? -travel : travel, -0.32 * w, from: origin), origin, clubColor, 2)
      }
      arrow(travel, clubColor, 0.55)
      if let normal {
        let a = side ? -normal : normal
        let contact = point(a, -9, from: origin)
        let top = point(a - 90, side ? 20 : 27, from: contact)
        let bottom = point(a + 90, side ? 13 : 27, from: contact)
        let hosel = point(a, -9, from: top)
        stroke(hosel, CGPoint(x: hosel.x - 39, y: -8), Color.gray, 6)
        stroke(hosel, CGPoint(x: hosel.x - 39, y: -8), .white.opacity(0.7), 1.5)
        var head = Path()
        head.move(to: top)
        head.addLine(to: bottom)
        head.addQuadCurve(to: point(a, -15, from: bottom), control: point(a + 90, 7, from: bottom))
        head.addQuadCurve(to: hosel, control: point(a, -13, from: contact))
        head.closeSubpath()
        ctx.fill(head, with: .linearGradient(Gradient(colors: [.gray, .white, .gray]), startPoint: hosel, endPoint: bottom))
        stroke(top, bottom, faceColor, 3)
        arrow(normal, faceColor, 0.43)
        if let travel {
          var arc = Path()
          arc.addArc(center: origin, radius: min(w * 0.20, h * 0.38),
            startAngle: .degrees(min(a, side ? -travel : travel)),
            endAngle: .degrees(max(a, side ? -travel : travel)), clockwise: false)
          ctx.stroke(arc, with: .color(.white.opacity(0.6)), lineWidth: 1)
        }
      }
      arrow(launch, launchColor, 0.34, dashed: true)
      let ball = CGRect(x: origin.x - 8, y: origin.y - 8, width: 16, height: 16)
      ctx.fill(Path(ellipseIn: ball), with: .radialGradient(
        Gradient(colors: [.white, .white, .gray]), center: CGPoint(x: origin.x - 3, y: origin.y - 4),
        startRadius: 0, endRadius: 14))
      ctx.draw(Text("Target →").font(.caption2).foregroundColor(quiet),
        at: CGPoint(x: w - 8, y: h - 6), anchor: .bottomTrailing)
    }.frame(height: 122).background(Color(red: 0.07, green: 0.11, blue: 0.125), in: RoundedRectangle(cornerRadius: 12))
      .accessibilityHidden(true)
  }
}

struct ImpactDiagram: View {
  let data: ImpactReading
  private let face = Color(red: 1, green: 0.62, blue: 0.42)
  private let launch = Color(red: 0.75, green: 0.96, blue: 0.46)

  private func value(_ label: String, _ text: String, _ shade: Color = linen) -> some View {
    VStack(alignment: .leading, spacing: 4) {
      Text(label).font(.caption).foregroundStyle(shade)
      Text(text).font(.headline.monospacedDigit())
    }.lineLimit(1).minimumScaleFactor(0.64).frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
  }

  private func plane(side: Bool) -> some View {
    let normal = side ? data.loft : data.face
    let travel = side ? data.attack : data.path
    return VStack(alignment: .leading, spacing: 9) {
      Text(side ? "Side view" : "Top view").font(.subheadline.bold())
      ImpactPlot(side: side, normal: normal, travel: travel,
        launch: side ? data.launch : data.direction, faceColor: face, launchColor: launch)
      HStack(spacing: 6) {
        value(side ? "Dynamic loft" : "Face angle", ImpactReading.angle(normal, lateral: !side), face)
        value(side ? "Attack angle" : "Club path", ImpactReading.angle(travel, lateral: !side), clubColor)
        value(side ? "Spin loft · 3D" : "Face to path",
          ImpactReading.angle(side ? data.spinLoft : data.relative, lateral: !side))
      }
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 15) {
      HStack(spacing: 10) {
        Text("Impact").font(.serif(23))
        Spacer()
        Text("━ Face").foregroundStyle(face)
        Text("━ Path").foregroundStyle(clubColor)
        Text("┄ Launch").foregroundStyle(launch)
      }.font(.caption.bold()).lineLimit(1).minimumScaleFactor(0.75)
      plane(side: true)
      Divider()
      plane(side: false)
      Divider()
      HStack {
        value("Ball speed", data.ball.map { String(format: "%.1f mph", $0) } ?? "—")
        value("Club speed", data.speed.map { String(format: "%.1f mph", $0) } ?? "—")
        value("Smash factor", data.smash.map { String(format: "%.2f", $0) } ?? "—")
      }
      HStack {
        value("Launch angle", ImpactReading.angle(data.launch), launch)
        value("Direction", ImpactReading.angle(data.direction, lateral: true), launch)
        value("Spin rate", data.spin.map { String(format: "%.0f rpm", $0) } ?? "—")
      }
      HStack {
        value("Spin axis", ImpactReading.angle(data.axis, lateral: true))
        if let delta = data.relative {
          Text(abs(delta) < 0.05 ? "Square to path" : (delta > 0 ? "Open to path" : "Closed to path"))
            .font(.caption).foregroundStyle(quiet)
        }
      }
      Text(data.note).font(.caption).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
    }.foregroundStyle(linen).padding(14).surface().accessibilityIdentifier("impactDiagram")
  }
}
