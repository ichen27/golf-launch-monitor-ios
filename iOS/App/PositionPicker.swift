import SwiftUI

/// These names describe where to put the phone. Only the two game positions
/// have a persistent GameCamera value. The lead-side trial never starts a round.
enum PhonePosition: String {
  case behind, trail, lead

  init(_ camera: GameCamera) {
    self = camera == .swing ? .behind : .trail
  }

  var camera: GameCamera? {
    switch self {
    case .behind: return .swing
    case .trail: return .horizontal
    case .lead: return nil
    }
  }

  var title: String {
    switch self {
    case .behind: return "Behind · Full body"
    case .trail: return "Trail-side close-up"
    case .lead: return "Lead-side close-up"
    }
  }

  var label: String {
    switch self {
    case .behind: return "Behind"
    case .trail: return "Trail side"
    case .lead: return "Lead side"
    }
  }

  var instructions: String {
    switch self {
    case .behind:
      return "Stand the phone upright behind you. Keep your feet, the ball and the top of your swing in frame."
    case .trail:
      return "Facing the target, place the phone behind the ball and to the right. Turn the top edge left to frame the clubhead and early flight."
    case .lead:
      return "Mount the phone high across from you, just ahead of the ball and clear of the shot. Turn the top edge left. Choose your ball and check for a lock in the square."
    }
  }
}

struct PositionPicker: View {
  @Binding var selection: PhonePosition
  let allowsLead: Bool
  let showGuide: () -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack {
        Text("Position").font(.headline).accessibilityAddTraits(.isHeader)
        Spacer()
        Text("Right-handed view").font(.caption).foregroundStyle(quiet)
      }
      diagram
      VStack(alignment: .leading, spacing: 6) {
        Label(selection.title, systemImage: selection == .behind ? "iphone" : "iphone.landscape")
          .font(.subheadline.bold()).accessibilityIdentifier("positionTitle")
        if selection == .lead {
          Text("Experimental · Unscored impact review")
            .font(.footnote.weight(.semibold)).foregroundStyle(caution)
            .accessibilityIdentifier("leadNotice")
        }
        Text(selection.instructions).font(.footnote).foregroundStyle(quiet)
          .fixedSize(horizontal: false, vertical: true)
        if selection == .trail {
          Button(action: showGuide) {
            Label("Placement guide", systemImage: "viewfinder")
              .font(.footnote.weight(.semibold)).frame(minHeight: 44)
          }.buttonStyle(.plain).foregroundStyle(accent).accessibilityIdentifier("horizontalGuide")
        }
      }.padding(.top, 3)
    }
  }

  /// Schematic, looking downrange. Keep the dots and their labels in one
  /// hit target. Only the separate placement guide represents measured offsets.
  private var diagram: some View {
    GeometryReader { geo in
      let width = geo.size.width
      let ball = CGPoint(x: width * 0.44, y: 87)
      let behind = CGPoint(x: max(88, width * 0.34), y: 176)
      let trail = CGPoint(x: min(width - 100, width * 0.59), y: 144)
      let lead = CGPoint(x: min(width - 100, width * 0.67), y: 55)

      ZStack(alignment: .topLeading) {
        AddressDiagram(ball: ball, selection: selection, behind: behind, trail: trail, lead: lead)
          .accessibilityHidden(true)
        marker(.behind, point: behind)
        marker(.trail, point: trail)
        if allowsLead { marker(.lead, point: lead) }
      }
    }
    .frame(height: 210)
    .background(LinearGradient(colors: [Color(red: 0.12, green: 0.23, blue: 0.19),
      Color(red: 0.08, green: 0.15, blue: 0.14)], startPoint: .top, endPoint: .bottom))
    .clipShape(RoundedRectangle(cornerRadius: 18))
    .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(linen.opacity(0.12)).allowsHitTesting(false))
    .environment(\.layoutDirection, .leftToRight)
  }

  private func marker(_ position: PhonePosition, point: CGPoint) -> some View {
    let selected = selection == position
    let left = position == .behind
    let labelWidth: CGFloat = left ? 82 : 98
    let diameter: CGFloat = 21
    let inset: CGFloat = 12
    // Anchor the dot, not the center of the button (which includes its label).
    let offset = (labelWidth - diameter - inset) / 2
    let dot = Circle().fill(selected ? accent : ink)
      .frame(width: diameter, height: diameter)
      .overlay(Circle().strokeBorder(selected ? accent : linen, lineWidth: 2))
      .overlay {
        if selected {
          Image(systemName: "checkmark").font(.system(size: 11, weight: .black)).foregroundStyle(ink)
        } else {
          Circle().fill(linen).frame(width: 6, height: 6)
        }
      }
      .background(Circle().fill(accent.opacity(selected ? 0.24 : 0)).frame(width: 34, height: 34))

    return Button { selection = position } label: {
      HStack(spacing: 9) {
        if !left { dot }
        Text(position.label).font(.subheadline.weight(.semibold)).dynamicTypeSize(...DynamicTypeSize.large)
          .foregroundStyle(selected ? accent : linen).lineLimit(1).minimumScaleFactor(0.8)
        if left { dot }
      }
      .frame(width: labelWidth, height: 48, alignment: left ? .trailing : .leading)
      .padding(left ? .trailing : .leading, inset).contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityIdentifier("position." + position.rawValue)
    .accessibilityLabel(position.title)
    .accessibilityHint(position == .lead ? "Experimental, unscored impact review. " + position.instructions : position.instructions)
    .accessibilityAddTraits(selected ? .isSelected : [])
    .position(x: point.x + (left ? -offset : offset), y: point.y)
  }
}

/// Overhead view of a right-handed golfer at address, facing the ball.
/// The translucent sector shows the framing of the selected camera.
private struct AddressDiagram: View {
  let ball: CGPoint
  let selection: PhonePosition
  let behind, trail, lead: CGPoint

  var body: some View {
    Canvas { context, size in
      for x in stride(from: ball.x - 210, to: size.width, by: 60) {
        context.fill(Path(CGRect(x: x, y: 0, width: 30, height: size.height)), with: .color(linen.opacity(0.025)))
      }

      let origin: CGPoint
      let edgeA, edgeB: CGPoint
      switch selection {
      case .behind:
        origin = behind
        edgeA = CGPoint(x: ball.x - 135, y: 34)
        edgeB = CGPoint(x: ball.x + 48, y: 34)
      case .trail:
        origin = trail
        edgeA = CGPoint(x: ball.x - 61, y: 63)
        edgeB = CGPoint(x: ball.x + 21, y: 27)
      case .lead:
        origin = lead
        edgeA = CGPoint(x: ball.x - 33, y: -10)
        edgeB = CGPoint(x: ball.x - 33, y: 120)
      }
      var field = Path()
      field.move(to: origin)
      field.addLine(to: edgeA)
      field.addLine(to: edgeB)
      field.closeSubpath()
      context.fill(field, with: .linearGradient(Gradient(colors: [accent.opacity(0.4), accent.opacity(0)]),
        startPoint: origin, endPoint: CGPoint(x: (edgeA.x + edgeB.x) / 2, y: (edgeA.y + edgeB.y) / 2)))

      var line = Path()
      line.move(to: CGPoint(x: ball.x, y: 22))
      line.addLine(to: CGPoint(x: ball.x, y: size.height))
      context.stroke(line, with: .color(linen.opacity(0.42)), style: StrokeStyle(lineWidth: 1, dash: [4, 5]))
      var arrow = Path()
      arrow.addLines([CGPoint(x: ball.x - 5, y: 21), CGPoint(x: ball.x, y: 15), CGPoint(x: ball.x + 5, y: 21)])
      arrow.move(to: CGPoint(x: ball.x, y: 15))
      arrow.addLine(to: CGPoint(x: ball.x, y: 31))
      context.stroke(arrow, with: .color(linen), style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
      context.draw(Text("Target").font(.caption.weight(.medium)).foregroundColor(linen),
        at: CGPoint(x: ball.x - 12, y: 22), anchor: .trailing)

      context.translateBy(x: ball.x, y: ball.y)
      drawGolfer(in: context)
      context.fill(Path(ellipseIn: CGRect(x: -7, y: -4, width: 14, height: 14)), with: .color(ink.opacity(0.5)))
      context.fill(Path(ellipseIn: CGRect(x: -7, y: -7, width: 14, height: 14)),
        with: .radialGradient(Gradient(colors: [.white, .white, Color(white: 0.74)]),
          center: CGPoint(x: -2, y: -3), startRadius: 0, endRadius: 10))
      context.draw(Text("Ball").font(.caption.weight(.medium)).foregroundColor(linen),
        at: CGPoint(x: 13, y: 0), anchor: .leading)
    }
  }

  private func drawGolfer(in context: GraphicsContext) {
    // Coordinates are in points relative to the ball. The club rests just behind it.
    func stroke(_ points: [CGPoint], _ color: Color, _ width: CGFloat) {
      var path = Path()
      path.addLines(points)
      context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
    }
    func oval(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ color: Color) {
      context.fill(Path(ellipseIn: CGRect(x: x, y: y, width: w, height: h)), with: .color(color))
    }
    let shirt = Color(red: 0.38, green: 0.61, blue: 0.68)
    let skin = Color(red: 0.84, green: 0.6, blue: 0.42)
    oval(-110, -28, 53, 68, ink.opacity(0.35))
    for side: CGFloat in [-1, 1] {
      stroke([CGPoint(x: -102, y: 24 * side), CGPoint(x: -89, y: 27 * side)], linen, 9)
      stroke([CGPoint(x: -97, y: 23 * side), CGPoint(x: -88, y: 8 * side)], ink, 13)
      stroke([CGPoint(x: -72, y: 20 * side), CGPoint(x: -57, y: 16 * side), CGPoint(x: -42, y: 1 * side)], skin, 7)
      stroke([CGPoint(x: -78, y: 18 * side), CGPoint(x: -64, y: 20 * side)], shirt, 14)
    }
    oval(-99, -22, 37, 44, shirt)
    oval(-87, -23, 23, 46, shirt)
    oval(-86, -11, 26, 26, ink.opacity(0.35))
    oval(-73, -8, 14, 18, Color(white: 0.82))
    oval(-85, -12, 22, 24, linen)
    oval(-76, -2, 4, 4, Color(white: 0.76))
    stroke([CGPoint(x: -45, y: 0), CGPoint(x: -3, y: 11)], .white, 2)
    stroke([CGPoint(x: -49, y: -1), CGPoint(x: -34, y: 3)], ink, 4)
    oval(-48, -5, 9, 10, linen)
    oval(-42, 0, 8, 7, skin)
    stroke([CGPoint(x: -4, y: 11), CGPoint(x: 7, y: 11)], ink, 6)
    stroke([CGPoint(x: -5, y: 9), CGPoint(x: 6, y: 9)], quiet, 1.5)
  }
}

/// One choice for the physical ball in new camera sessions. The last foam
/// measurements survive a trip to the range with regulation balls.
struct SetupBallPreference: Codable {
  private static let key = "Dimple.setupBall.v1"
  let useFoam: Bool
  let profile: PracticeBall

  static func current(_ defaults: UserDefaults = .standard) -> Self? {
    guard let data = defaults.data(forKey: key),
      let choice = try? JSONDecoder().decode(Self.self, from: data), choice.profile.isValid
    else { return nil }
    return choice
  }

  static func foamProfile(_ defaults: UserDefaults = .standard) -> PracticeBall {
    current(defaults)?.profile ?? Session.liveProfile(defaults: defaults)
      ?? PortraitSetup.load(defaults: defaults, preset: PortraitSetup.preset)?.profile
      ?? PracticeBall()
  }

  static func save(
    _ ball: PracticeBall?, remembering profile: PracticeBall? = nil,
    defaults: UserDefaults = .standard
  ) {
    let choice = Self(useFoam: ball != nil, profile: ball ?? profile ?? foamProfile(defaults))
    guard choice.profile.isValid, let data = try? JSONEncoder().encode(choice) else { return }
    defaults.set(data, forKey: key)
  }
}

struct SetupBallPicker: View {
  @Binding var useFoam: Bool
  var body: some View {
    Picker("Ball type", selection: $useFoam) {
      Text("Regulation").tag(false)
      Text("Foam").tag(true)
    }.pickerStyle(.segmented)
  }
}

let setupBlue = Color(red: 0.20, green: 0.65, blue: 1)
let setupRed = Color(red: 1, green: 0.32, blue: 0.30)

/// Receives the exact search bounds in preview coordinates. Only a measured
/// lock can turn the dashed search boundary solid.
struct SetupBox: View {
  let rect: CGRect
  let locked: Bool

  var body: some View {
    Canvas { context, _ in
      let color = locked ? Color.mint : .white
      let box = Path(roundedRect: rect, cornerRadius: 7)
      context.fill(box, with: .color(color.opacity(locked ? 0.10 : 0.05)))
      context.stroke(box, with: .color(.black.opacity(0.36)), lineWidth: 3.6)
      context.stroke(box, with: .color(color),
        style: StrokeStyle(lineWidth: 2, lineCap: .round, dash: locked ? [] : [7, 5]))
    }.allowsHitTesting(false).accessibilityHidden(true)
  }
}

/// Horizontal previews supply the direction in their displayed coordinate
/// system. The projected floor line and the search box remain independent.
struct SetupLane: View {
  let origin: CGPoint
  let target: CGPoint
  let width: CGFloat

  var body: some View {
    Canvas { context, size in
      let dx = target.x - origin.x
      let dy = target.y - origin.y
      let distance = hypot(dx, dy)
      guard distance.isFinite, distance > 1, width.isFinite, width > 0 else { return }
      context.clip(to: Path(CGRect(origin: .zero, size: size)))
      context.translateBy(x: origin.x, y: origin.y)
      context.rotate(by: .radians(atan2(dy, dx)))
      let edge = width / 2
      func wall(_ side: CGFloat, _ color: Color) {
        let start = CGPoint(x: 0, y: side * edge)
        let end = CGPoint(x: distance, y: side * edge * 0.52)
        let depth = min(edge * 0.32, 18) * side
        var shape = Path()
        shape.addLines([start, end, CGPoint(x: distance, y: end.y + depth * 0.55),
          CGPoint(x: 0, y: start.y + depth)])
        shape.closeSubpath()
        context.fill(shape, with: .linearGradient(
          Gradient(colors: [color.opacity(0.36), color.opacity(0.12)]),
          startPoint: start, endPoint: end))
        context.stroke(shape, with: .color(color.opacity(0.65)), lineWidth: 1)
        var base = Path()
        base.addLines([start, end])
        context.stroke(base, with: .color(color), lineWidth: 1.8)
      }
      wall(-1, setupBlue)
      wall(1, setupRed)
      var line = Path()
      line.addLines([.zero, CGPoint(x: distance, y: 0)])
      context.stroke(line, with: .color(.white.opacity(0.86)),
        style: StrokeStyle(lineWidth: 1.5, dash: [5, 6]))
      let span = min(9, edge / 3, distance * 0.09)
      for fraction: CGFloat in [0.37, 0.60, 0.83] {
        let x = distance * fraction
        var arrow = Path()
        arrow.addLines([CGPoint(x: x - span, y: -span), CGPoint(x: x, y: 0),
          CGPoint(x: x - span, y: span)])
        context.stroke(arrow, with: .color(.black.opacity(0.45)), lineWidth: 3.5)
        context.stroke(arrow, with: .color(.white), lineWidth: 1.8)
      }
    }.allowsHitTesting(false).accessibilityHidden(true)
  }
}
