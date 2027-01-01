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
  var club = ""
  var strikeAcross: Double?
  var strikeHeight: Double?
  var edgeOffset: Double?
  var projectedFace = false
  var cameraRelative = false
  var inferred = false
  var spinSource = "Estimated spin"
  var note = "Estimated from video. Angles are relative to the target line."

  // Orthogonal components of the same spin vector, in the launch frame.
  // A missing axis is not evidence of pure backspin.
  var spinComponents: (back: Double, side: Double)? {
    guard let spin, let axis, spin.isFinite, spin >= 0, axis.isFinite else { return nil }
    let radians = axis * .pi / 180
    return (spin * cos(radians), spin * sin(radians))
  }

  var wood: Bool {
    let name = club.lowercased()
    return name.contains("wood") || name.contains("driver") || name.contains("hybrid")
  }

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
    guard !result.measurementWithheld, v.allSatisfy(\.isFinite) else { return nil }
    if let foam = result.foam {
      guard let launch = foam.launch else { return nil }
      return camera(launch, club: club, delivery: foam.clubDelivery, spin: foam.spin, foam: true)
    }
    if let native = result.live3D, let launch = native.launch {
      let spin = result.flight.map {
        SpinReading(source: .estimated, rpm: $0.launch.rpm, axisDegrees: $0.launch.axis,
          reason: "Estimated from 3D launch")
      }
      return camera(launch, club: club, delivery: nil, spin: spin, foam: false)
    }
    guard v.count == 12, v[0] > 0 else { return nil }
    let inferred = result.clubFromLaunch == true
    var data = Self(
      ball: v[0], launch: v[1], direction: v[2], spin: v[10], axis: v[11],
      speed: v[3] > 0 ? v[3] : nil, loft: v[4], attack: v[7], face: v[6], path: v[5],
      club: club, strikeAcross: v[8], strikeHeight: v[9], inferred: inferred)
    data.note = inferred
      ? "Club delivery and contact are inferred from launch and club choice. Spin is estimated."
      : "Club delivery, contact and spin are model estimates. The clubhead shows orientation at impact."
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
    data.club = club
    switch spin?.source {
    case .optical: data.spinSource = "Optical spin"
    case .estimated: data.spinSource = "Estimated spin"
    default: data.spinSource = "Spin unavailable"
    }
    data.note = foam ? "Foam ball launch from video." : "Camera estimates."
    if angles != nil { data.note += " Face and loft assume centered contact." }
    if delivery == nil { data.note += " No reliable club delivery." }
    return data
  }

  private static func horizontal(
    _ launch: Launch, club: String, delivery: HorizontalDelivery?, spin: SpinReading?,
    lead: Bool, cameraRelative: Bool
  ) -> Self {
    var data = camera(launch, club: club, delivery: nil, spin: spin, foam: false)
    data.cameraRelative = cameraRelative
    guard let d = delivery else { return data }
    data.speed = d.speed
    data.path = d.path
    data.attack = d.attack
    data.face = d.face
    data.loft = d.loft
    data.strikeHeight = d.heightMM
    data.projectedFace = lead && d.face != nil && !d.inferred.contains(.face)
    // A projected edge and the center of the striking surface have different
    // origins. Never present a signed edge offset as a heel/toe measurement.
    if lead && !d.inferred.contains(.lateralMM) {
      data.edgeOffset = d.lateralMM
    } else {
      data.strikeAcross = d.lateralMM
    }
    data.inferred = d.inferred.contains(.heightMM) || d.inferred.contains(.lateralMM)
    var details = [d.source]
    if d.usesOpticalSpin { details.append("Ball rotation informed the delivery estimate.") }
    if data.projectedFace { details.append("Face angle is projected from the visible edge.") }
    if !d.inferred.isEmpty {
      let fields: [(HorizontalDelivery.Field, String)] = [
        (.attack, "attack"), (.face, "face"), (.loft, "loft"),
        (.lateralMM, "horizontal contact"), (.heightMM, "strike height"),
      ]
      let names = fields.compactMap { d.inferred.contains($0.0) ? $0.1 : nil }
      details.append("The impact model inferred " + names.joined(separator: ", ") + ".")
    }
    if let spin { details.append(spin.reason) }
    data.note = details.joined(separator: " ")
    return data
  }

  static func strike(_ attempt: StrikeAttempt) -> Self? {
    guard let launch = attempt.launch else { return nil }
    let b = attempt.burst
    let club = b.close ? (b.closeDriver ? "Driver" : "7 iron") : (b.club ?? "")
    return horizontal(launch, club: club, delivery: attempt.horizontalDelivery,
      spin: attempt.spin, lead: !b.close, cameraRelative: b.placement?.cameraRelative == true)
  }

  static func saved(_ shot: Shot, reading: ClubLab.Reading? = nil) -> Self? {
    if let impact = shot.sharedImpact, let applied = impact.selected,
      let launch = shot.launchForPlay {
      let head = applied.prediction.delivery
      let source = applied.method == RTXReading.position ? "Position" : "Shared"
      return Self(ball: launch.speed, launch: launch.loft, direction: launch.direction,
        spin: launch.spin, axis: launch.axis, speed: head[.speed], loft: head[.loft],
        attack: head[.attack], face: head[.face], path: head[.path], club: impact.club,
        strikeAcross: head[.lateralMM], strikeHeight: head[.heightMM], inferred: true,
        spinSource: "\(source) spin estimate",
        note: "Flight uses the camera launch and \(source.lowercased()) spin estimate. Club delivery and contact are inferred.")
    }
    if let launch = shot.analysis?.launch {
      if shot.impactCamera != nil || shot.analysis?.horizontalDelivery != nil {
        return horizontal(launch, club: shot.impactClub ?? shot.reference.club,
          delivery: shot.analysis?.horizontalDelivery, spin: shot.analysis?.spin,
          lead: shot.impactCamera == .lead, cameraRelative: shot.capture.cameraRelative == true)
      }
      return camera(launch, club: shot.reference.club,
        delivery: reading?.delivery ?? shot.analysis?.clubDelivery, spin: shot.analysis?.spin,
        foam: shot.calibration.foam != nil)
    }
    guard let l = shot.game?.launch ?? shot.launchForPlay else { return nil }
    return Self(ball: l.speed, launch: l.loft, direction: l.direction, spin: l.spin, axis: l.axis,
      club: shot.game?.club ?? shot.reference.club, spinSource: "Saved spin",
      note: "Saved launch only. Club delivery and strike position are unavailable.")
  }

  static func angle(_ value: Double?, lateral: Bool = false) -> String {
    guard let value, value.isFinite else { return "—" }
    let side = lateral && abs(value) >= 0.05 ? (value < 0 ? " L" : " R") : ""
    return String(format: "%.1f°", lateral || abs(value) < 0.05 ? abs(value) : value) + side
  }
}

/// In the overhead view the target is up and right is positive. From the
/// side, positive loft and attack point up. No visual angle multiplier.
enum ImpactPlane {
  case top, side

  func bearing(_ degrees: Double) -> Double { self == .top ? degrees - 90 : -degrees }

  func vector(_ degrees: Double) -> CGVector {
    let radians = bearing(degrees) * .pi / 180
    return CGVector(dx: cos(radians), dy: sin(radians))
  }
}

private let faceTint = Color(red: 0.78, green: 0.69, blue: 1)

/// Schematic equipment. Only the angle of the face is taken from the
/// reading. The face-on view below shows strike location separately.
private enum ImpactArt {
  static func line(
    _ ctx: inout GraphicsContext, _ start: CGPoint, _ end: CGPoint, _ tint: Color,
    _ width: CGFloat, dash: [CGFloat] = []
  ) {
    var path = Path()
    path.move(to: start)
    path.addLine(to: end)
    ctx.stroke(path, with: .color(tint),
      style: StrokeStyle(lineWidth: width, lineCap: .round, dash: dash))
  }

  static func ball(_ ctx: inout GraphicsContext, center: CGPoint, radius: CGFloat) {
    let outline = Path(ellipseIn: CGRect(x: center.x - radius, y: center.y - radius,
      width: 2 * radius, height: 2 * radius))
    ctx.fill(outline, with: .radialGradient(
      Gradient(colors: [.white, Color(white: 0.88), Color(white: 0.52)]),
      center: CGPoint(x: center.x - radius * 0.4, y: center.y - radius * 0.45),
      startRadius: 0, endRadius: radius * 1.65))
    let d = radius * 0.135
    for row in -5...5 {
      for col in -5...5 {
        let x = (CGFloat(col) + (row.isMultiple(of: 2) ? 0 : 0.5)) * radius * 0.18
        let y = CGFloat(row) * radius * 0.16
        guard hypot(x, y) < radius * 0.91 else { continue }
        let pit = CGRect(x: center.x + x - d / 2, y: center.y + y - d / 2, width: d, height: d)
        ctx.fill(Path(ellipseIn: pit), with: .linearGradient(
          Gradient(colors: [.black.opacity(0.25), .white.opacity(0.6)]),
          startPoint: CGPoint(x: pit.midX, y: pit.minY), endPoint: CGPoint(x: pit.midX, y: pit.maxY)))
      }
    }
  }

  // Local +x points out of the face. The face is tangent to the ball.
  static func club(
    _ context: GraphicsContext, origin: CGPoint, radius: CGFloat, bearing: Double,
    top: Bool, wood: Bool
  ) {
    var ctx = context
    ctx.translateBy(x: origin.x, y: origin.y)
    ctx.rotate(by: .degrees(bearing))
    ctx.translateBy(x: -radius, y: 0)
    ctx.scaleBy(x: radius / 16, y: radius / 16)
    let height: CGFloat = top ? (wood ? 41 : 33) : (wood ? 21 : 17)
    let depth: CGFloat = wood ? 60 : (top ? 17 : 15)
    let heel = CGPoint(x: -8, y: -height * 0.85)
    let shaft = CGPoint(x: top ? -14 : -32, y: -height - (top ? 72 : 38))
    line(&ctx, shaft, heel, .black, 7)
    line(&ctx, shaft, heel, Color(white: 0.56), 4.5)
    line(&ctx, shaft, heel, Color(white: 0.94), 1.2)
    line(&ctx, heel, CGPoint(x: -11, y: -height - 6), Color(white: 0.5), 8)
    var head = Path()
    head.move(to: CGPoint(x: 0, y: -height))
    head.addLine(to: CGPoint(x: 0, y: height))
    if wood {
      head.addCurve(to: CGPoint(x: -depth, y: height * 0.12),
        control1: CGPoint(x: -depth * 0.55, y: height * 1.28),
        control2: CGPoint(x: -depth, y: height * 0.82))
      head.addCurve(to: CGPoint(x: 0, y: -height),
        control1: CGPoint(x: -depth, y: -height * 0.84),
        control2: CGPoint(x: -depth * 0.5, y: -height * 1.15))
    } else {
      head.addQuadCurve(to: CGPoint(x: -depth, y: height * 0.7),
        control: CGPoint(x: -depth * 0.9, y: height * 1.2))
      head.addLine(to: CGPoint(x: -depth * 0.55, y: -height * 0.86))
      head.addQuadCurve(to: CGPoint(x: 0, y: -height),
        control: CGPoint(x: -depth * 0.45, y: -height * 1.06))
    }
    head.closeSubpath()
    let shades: [Color] = wood
      ? [Color(white: 0.46), Color(white: 0.21), Color(white: 0.07), Color(white: 0.26)]
      : [.white, Color(white: 0.48), Color(white: 0.76), Color(white: 0.36)]
    ctx.fill(head, with: .linearGradient(Gradient(colors: shades),
      startPoint: CGPoint(x: -depth * 0.8, y: -height), endPoint: CGPoint(x: 0, y: height)))
    ctx.stroke(head, with: .color(.white.opacity(0.55)), lineWidth: 0.85)
    line(&ctx, CGPoint(x: -4, y: -height + 2), CGPoint(x: -4, y: height - 2), .black.opacity(0.55), 1.4)
    line(&ctx, CGPoint(x: 0, y: -height), CGPoint(x: 0, y: height), faceTint, 3)
  }
}

private struct ImpactPlot: View {
  let plane: ImpactPlane
  let data: ImpactReading

  var body: some View {
    Canvas { ctx, size in
      let top = plane == .top
      let w = size.width, h = size.height
      let ball = CGPoint(x: w * (top ? 0.5 : 0.39), y: h * (top ? 0.56 : 0.65))
      let radius = min(18, w * 0.055)
      let face = top ? data.face : data.loft
      let path = top ? data.path : data.attack
      let launch = top ? data.direction : data.launch
      func point(_ angle: Double, _ length: CGFloat) -> CGPoint {
        let v = plane.vector(angle)
        return CGPoint(x: ball.x + v.dx * length, y: ball.y + v.dy * length)
      }
      func extent(_ angle: Double) -> CGFloat {
        let v = plane.vector(angle)
        let spanX = (v.dx > 0 ? w - ball.x : ball.x) / max(abs(v.dx), 0.0001)
        let spanY = (v.dy > 0 ? h - ball.y : ball.y) / max(abs(v.dy), 0.0001)
        return max(0, min(spanX, spanY) - 7)
      }
      func arrow(_ angle: Double, _ tint: Color, _ factor: CGFloat, _ dash: [CGFloat]) {
        let length = extent(angle) * factor
        let tip = point(angle, length)
        let base = point(angle, length - 9)
        let v = plane.vector(angle)
        var cap = Path()
        cap.addLines([tip, CGPoint(x: base.x + 4 * v.dy, y: base.y - 4 * v.dx),
                      CGPoint(x: base.x - 4 * v.dy, y: base.y + 4 * v.dx)])
        cap.closeSubpath()
        ImpactArt.line(&ctx, ball, base, tint, 2.3, dash: dash)
        ctx.fill(cap, with: .color(tint))
      }
      for offset in [-2, -1, 1, 2] {
        let shift = CGFloat(offset) * 35
        let a = top ? CGPoint(x: ball.x + shift, y: 0) : CGPoint(x: 0, y: ball.y + shift)
        let b = top ? CGPoint(x: a.x, y: h) : CGPoint(x: w, y: a.y)
        ImpactArt.line(&ctx, a, b, linen.opacity(0.055), 1)
      }
      ImpactArt.line(&ctx, point(0, -w), point(0, w), linen.opacity(0.55), 1, dash: [4, 5])
      if let path {
        ImpactArt.line(&ctx, point(path, -extent(path + 180)), ball, clubColor, 2, dash: [4, 4])
      }
      if let face {
        ImpactArt.club(ctx, origin: ball, radius: radius, bearing: plane.bearing(face),
          top: top, wood: data.wood)
        if let path, abs(path - face) < 90 {
          var sector = Path()
          sector.move(to: ball)
          sector.addArc(center: ball, radius: min(extent(face), extent(path)) * 0.57,
            startAngle: .degrees(plane.bearing(face)), endAngle: .degrees(plane.bearing(path)),
            clockwise: plane.bearing(face) > plane.bearing(path))
          sector.closeSubpath()
          ctx.fill(sector, with: .color(faceTint.opacity(0.15)))
        }
      }
      if let launch { arrow(launch, accent, 1, []) }
      if let path { arrow(path, clubColor, 0.81, [5, 4]) }
      if let face { arrow(face, faceTint, 0.62, [1, 4]) }
      ImpactArt.ball(&ctx, center: ball, radius: radius)
    }
    .frame(height: plane == .top ? 212 : 150)
    .background(ink.opacity(0.48), in: RoundedRectangle(cornerRadius: 12))
    .clipShape(RoundedRectangle(cornerRadius: 12))
    .accessibilityHidden(true)
  }
}

/// A face-on schematic in millimetres. The shape is illustrative and never
/// used to infer contact, club size or a score. Omit points outside the face.
private struct StrikeFace: View {
  let across: Double
  let height: Double
  let wood: Bool

  var body: some View {
    Canvas { ctx, size in
      let scale = min(size.width / 128, size.height / 64)
      ctx.translateBy(x: size.width / 2, y: size.height / 2)
      ctx.scaleBy(x: scale, y: scale)
      let outline: Path
      if wood {
        outline = Path(roundedRect: CGRect(x: -49, y: -25, width: 98, height: 50), cornerRadius: 23)
      } else {
        var iron = Path()
        iron.move(to: CGPoint(x: -43, y: -8))
        iron.addCurve(to: CGPoint(x: 37, y: -24), control1: CGPoint(x: -15, y: -10),
          control2: CGPoint(x: 25, y: -33))
        iron.addQuadCurve(to: CGPoint(x: 41, y: 15), control: CGPoint(x: 49, y: -15))
        iron.addQuadCurve(to: CGPoint(x: -41, y: 15), control: CGPoint(x: 10, y: 22))
        iron.closeSubpath()
        outline = iron
      }
      ImpactArt.line(&ctx, CGPoint(x: -51, y: -30), CGPoint(x: -40, y: 9), Color(white: 0.54), 9)
      ctx.fill(outline, with: .linearGradient(
        Gradient(colors: [Color(white: 0.56), Color(white: 0.26), Color(white: 0.44)]),
        startPoint: CGPoint(x: -45, y: -8), endPoint: CGPoint(x: 43, y: 8)))
      ctx.stroke(outline, with: .color(linen.opacity(0.85)), lineWidth: 0.8)
      ctx.clip(to: outline)
      for y in stride(from: -22, through: 22, by: 4) {
        ImpactArt.line(&ctx, CGPoint(x: -35, y: y), CGPoint(x: 35, y: y), .black.opacity(0.52), 1)
      }
      ImpactArt.line(&ctx, CGPoint(x: -47, y: 0), CGPoint(x: 47, y: 0), .white.opacity(0.6), 0.55, dash: [2, 2])
      ImpactArt.line(&ctx, CGPoint(x: 0, y: -25), CGPoint(x: 0, y: 25), .white.opacity(0.6), 0.55, dash: [2, 2])
      guard outline.contains(CGPoint(x: across, y: -height)) else { return }
      let mark = Path(ellipseIn: CGRect(x: across - 3.7, y: -height - 3.7, width: 7.4, height: 7.4))
      ctx.fill(mark, with: .color(accent))
      ctx.stroke(mark, with: .color(.white), lineWidth: 1)
    }.frame(height: 174).background(InstrumentGrid()).accessibilityHidden(true)
  }
}

private struct SpinAxis: View {
  let axis: Double
  var body: some View {
    Canvas { ctx, size in
      let center = CGPoint(x: size.width / 2, y: size.height / 2)
      ImpactArt.ball(&ctx, center: center, radius: 25)
      ctx.translateBy(x: center.x, y: center.y)
      ImpactArt.line(&ctx, CGPoint(x: -53, y: 0), CGPoint(x: 53, y: 0), quiet, 1, dash: [3, 3])
      ctx.rotate(by: .degrees(axis))
      ImpactArt.line(&ctx, CGPoint(x: -42, y: 0), CGPoint(x: 42, y: 0), .black.opacity(0.65), 4)
      ImpactArt.line(&ctx, CGPoint(x: -42, y: 0), CGPoint(x: 42, y: 0), accent, 2.3)
    }.frame(height: 88).accessibilityHidden(true)
  }
}

extension ImpactReading {
  static func number(_ value: Double?, _ unit: String, places: Int = 1, lateral: Bool = false) -> String {
    guard let value, value.isFinite else { return "—" }
    let nonzero = abs(value) >= 0.5 * pow(10.0, -Double(places))
    let side = lateral && nonzero ? (value < 0 ? " L" : " R") : ""
    let suffix = unit.isEmpty ? "" : " " + unit
    return String(format: "%.*f", places, lateral || !nonzero ? abs(value) : value) + suffix + side
  }

  static func strike(_ value: Double?, vertical: Bool) -> String {
    guard let value, value.isFinite else { return "—" }
    let label = vertical ? (value < 0 ? "low" : "high") : (value < 0 ? "heel" : "toe")
    return number(abs(value), "mm") + (abs(value) < 0.05 ? "" : " " + label)
  }
}

struct ImpactDiagram: View {
  let data: ImpactReading
  @Environment(\.dynamicTypeSize) private var textSize

  private func field(_ label: String, _ text: String, _ color: Color = quiet) -> some View {
    VStack(alignment: .leading, spacing: 3) {
      Text(label).font(.caption.weight(.medium)).foregroundStyle(color)
      Text(text).font(.title3.bold().monospacedDigit()).lineLimit(1).minimumScaleFactor(0.68)
    }.frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
  }

  private var pair: AnyLayout {
    textSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
  }

  private func diagram(_ plane: ImpactPlane) -> some View {
    let top = plane == .top
    let reference = data.cameraRelative ? "Camera 0°" : "Target"
    return VStack(alignment: .leading, spacing: 10) {
      HStack {
        Text(top ? "Top view" : "Side view").font(.headline)
        Spacer()
        Text(reference + (top ? " ↑" : " →")).font(.caption).foregroundStyle(quiet)
      }
      ImpactPlot(plane: plane, data: data)
      pair {
        field(top ? "Club path" : "Attack angle",
          ImpactReading.angle(top ? data.path : data.attack, lateral: top), clubColor)
        field(top ? "Launch direction" : "Launch angle",
          ImpactReading.angle(top ? data.direction : data.launch, lateral: top), accent)
      }
      pair {
        field(top ? (data.projectedFace ? "Projected face" : "Face angle") : "Dynamic loft",
          ImpactReading.angle(top ? data.face : data.loft, lateral: top), faceTint)
        field(top ? "Face to path" : "Spin loft · 3D",
          ImpactReading.angle(top ? data.relative : data.spinLoft, lateral: top))
      }
      if top, let delta = data.relative {
        Text(abs(delta) < 0.05 ? "Square to path" : (delta > 0 ? "Open to path" : "Closed to path"))
          .font(.caption).foregroundStyle(quiet)
      }
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 14) {
      Text(data.note).font(.footnote).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      if data.strikeAcross != nil || data.strikeHeight != nil || data.edgeOffset != nil {
        Divider()
        Text(data.inferred ? "Inferred contact" : "Estimated contact").font(.headline)
        if let x = data.strikeAcross, let y = data.strikeHeight {
          StrikeFace(across: x, height: y, wood: data.wood)
        }
        pair {
          if let offset = data.edgeOffset {
            field("From edge center", ImpactReading.number(offset, "mm", lateral: true))
          } else {
            field("Across face", ImpactReading.strike(data.strikeAcross, vertical: false))
          }
          field("Strike height", ImpactReading.strike(data.strikeHeight, vertical: true))
        }
        Text(data.edgeOffset == nil ? "Contact is an estimate. A dash means there was insufficient evidence."
          : "Offset is measured from the visible edge center. The sweet spot may be elsewhere.")
          .font(.caption).foregroundStyle(quiet)
      }
      Divider()
      diagram(.top)
      Divider()
      diagram(.side)
      Divider()
      Text(data.spinSource).font(.headline)
      pair {
        field("Spin rate", ImpactReading.number(data.spin, "rpm", places: 0))
        field("Spin axis", ImpactReading.angle(data.axis, lateral: true))
      }
      if let components = data.spinComponents, let axis = data.axis {
        SpinAxis(axis: axis)
        pair {
          field("Backspin", ImpactReading.number(components.back, "rpm", places: 0))
          field("Sidespin", ImpactReading.number(components.side, "rpm", places: 0, lateral: true))
        }
        Text("Components calculated from the spin rate and axis.")
          .font(.caption).foregroundStyle(quiet)
      }
      Divider()
      pair {
        field("Ball speed", ImpactReading.number(data.ball, "mph"))
        field("Club speed", ImpactReading.number(data.speed, "mph"))
      }
      field("Smash factor", ImpactReading.number(data.smash, "", places: 2))
    }.foregroundStyle(linen).padding(14).surface().accessibilityIdentifier("impactDiagram")
  }
}
