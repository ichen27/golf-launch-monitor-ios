import SwiftUI

/// The two Trail mounts share a position on the placement diagram.
enum PhonePosition: String {
  case behind, trail, lead

  var scanPosition: MatScanPosition {
    switch self {
    case .behind: .behind
    case .trail: .trail
    case .lead: .lead
    }
  }

  init(_ camera: GameCamera) {
    switch camera {
    case .swing: self = .behind
    case .horizontal, .closeTrail: self = .trail
    case .lead: self = .lead
    }
  }

  var camera: GameCamera {
    switch self {
    case .behind: return .swing
    case .trail: return .horizontal
    case .lead: return .lead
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

  func instructions(recordOnly: Bool) -> String {
    if recordOnly && self == .lead {
      return "Mount across from you, clear of the shot. Turn the top edge left. Move back until you can see the club approach and early ball flight."
    }
    return instructions
  }

  var instructions: String {
    switch self {
    case .behind:
      return "Stand the phone upright behind you. Keep your feet, the ball and the top of your swing in frame."
    case .trail:
      return "Facing the target, place the phone behind the ball and to the right. Turn the top edge left to frame the clubhead and early flight."
    case .lead:
      return "Mount across from you, slightly ahead of the ball and clear of the swing. Turn the top edge left, level the long edge and aim about \(MainCameraOptics.leadTiltDegrees)° down. Frame the club approach and early flight."
    }
  }
}

/// The same overhead view as Record only, with a single fixed position and
/// no interactive markers. The target arrow is a setup guide, not a saved aim.
struct LeadPlacement: View {
  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      HStack {
        Text("Lead horizontal").font(.title3.bold()).accessibilityAddTraits(.isHeader)
          .accessibilityIdentifier("positionTitle")
        Spacer()
        Text("Right-handed view").font(.caption).foregroundStyle(quiet)
      }
      GeometryReader { geo in
        let ball = CGPoint(x: geo.size.width * 0.44, y: 108)
        let phone = CGPoint(x: geo.size.width * 0.76, y: 70)
        ZStack(alignment: .topLeading) {
          AddressDiagram(ball: ball, selection: .lead, behind: .zero, trail: .zero, lead: phone)
          VStack(spacing: 5) {
            Image(systemName: "iphone.landscape")
              .font(.title2.bold()).foregroundStyle(accent)
            Text("Lead").font(.caption.bold()).foregroundStyle(linen)
          }.position(x: phone.x, y: phone.y + 10)
        }
      }
      .frame(height: 174)
      .background(InstrumentGrid())
      .environment(\.layoutDirection, .leftToRight)
      .accessibilityHidden(true)
      Text("1× Main · 1080p at 240 fps")
        .font(.subheadline.weight(.semibold)).foregroundStyle(accent)
        .accessibilityIdentifier("leadNotice")
      Text(PhonePosition.lead.instructions)
        .font(.footnote).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      Text("Set height with a white regulation ball on the mat. Then mark a straight edge toward the target.")
        .font(.footnote).foregroundStyle(linen).fixedSize(horizontal: false, vertical: true)
    }
  }
}

struct PositionPicker: View {
  @Binding var selection: PhonePosition
  var recordOnly = false
  let showGuide: () -> Void

  var body: some View {
    VStack(alignment: .leading, spacing: 10) {
      HStack {
        Text("Position").font(.title3.bold()).accessibilityAddTraits(.isHeader)
        Spacer()
        Text("Right-handed view").font(.caption).foregroundStyle(quiet)
      }
      diagram
      VStack(alignment: .leading, spacing: 6) {
        Label(selection.title, systemImage: selection == .behind ? "iphone" : "iphone.landscape")
          .font(.title3.bold()).accessibilityIdentifier("positionTitle")
        if selection == .lead {
          Text("1× Main · 1080p at 240 fps")
            .font(.footnote.weight(.semibold)).foregroundStyle(accent)
            .accessibilityIdentifier("leadNotice")
        }
        Text(selection.instructions(recordOnly: recordOnly)).font(.footnote).foregroundStyle(quiet)
          .fixedSize(horizontal: false, vertical: true)
        if selection == .trail {
          Button(action: showGuide) {
            Label("Placement guide", systemImage: "viewfinder")
              .font(.footnote.weight(.semibold)).frame(minHeight: 44)
          }.buttonStyle(.plain).foregroundStyle(accent).accessibilityIdentifier("horizontalGuide")
        }
      }.padding(.top, 4)
      if !recordOnly && FlightDetector.installed != nil {
        Divider()
        Label("3D ball tracking", systemImage: "view.3d").font(.subheadline.bold())
        Text("Start with one white regulation ball on the mat, off the tee. Once height locks, align the target.")
          .font(.footnote).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      }
    }
  }

  /// Schematic, looking downrange. Keep the dots and their labels in one
  /// hit target. Only the separate placement guide represents measured offsets.
  private var diagram: some View {
    GeometryReader { geo in
      let width = geo.size.width
      let ball = CGPoint(x: width * 0.44, y: 119)
      let behind = CGPoint(x: max(88, width * 0.34), y: 228)
      let trail = CGPoint(x: min(width - 100, width * 0.59), y: 180)
      let lead = CGPoint(x: min(width - 100, width * 0.67), y: 66)

      ZStack(alignment: .topLeading) {
        AddressDiagram(ball: ball, selection: selection, behind: behind, trail: trail, lead: lead)
          .accessibilityHidden(true)
        marker(.behind, point: behind)
        marker(.trail, point: trail)
        marker(.lead, point: lead)
      }
    }
    .frame(height: 258)
    .background(InstrumentGrid())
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
    .accessibilityHint(position.instructions(recordOnly: recordOnly))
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
      context.fill(field, with: .linearGradient(Gradient(colors: [accent.opacity(0.35), accent.opacity(0.025)]),
        startPoint: origin, endPoint: CGPoint(x: (edgeA.x + edgeB.x) / 2, y: (edgeA.y + edgeB.y) / 2)))

      var line = Path()
      line.move(to: CGPoint(x: ball.x, y: 22))
      line.addLine(to: ball)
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
    let shirt = Color(white: 0.46)
    let skin = Color(white: 0.79)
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
