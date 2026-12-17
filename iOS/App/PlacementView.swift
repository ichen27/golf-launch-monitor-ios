import SwiftUI

/// Draw in the same aspect-fitted image rectangle as the detector.
struct PlacementOverlay: View {
  @ObservedObject var state: Session
  let scale: CGFloat
  let interactive: Bool
  var draggable = true
  var manualMark = false
  @State private var dragStart: Pixel?

  private var confirmed: Bool { state.canStartTracking && state.candidateUsable }

  private func move(_ point: Pixel) {
    if manualMark { state.markBall(point) } else { state.setZone(point) }
  }
  private var side: CGFloat { 2 * PlacementZone.half * scale }
  private func viewPoint(_ p: Pixel) -> CGPoint {
    CGPoint(x: (p.x + 0.5) * scale, y: (p.y + 0.5) * scale)
  }

  var body: some View {
    let guide = state.zone.ground(state.calibration, ball: state.candidate)
    let center = viewPoint(state.zone.center)
    let rect = CGRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side)
    ZStack {
      if let guide {
        GroundOverlay(guide: guide, portrait: false, locked: confirmed, surface: state.surface,
          handles: interactive && draggable)
          .accessibilityElement(children: .ignore)
          .accessibilityLabel("Projected mat and direction walls")
          .accessibilityValue(state.calibration.matStart == nil ? "Camera aim" : "Floor aim")
          .accessibilityIdentifier("trailGroundGuide")
        if confirmed, let ball = guide.ball, let frame = state.preview {
          AddressShaft(frame: frame, ball: ball, diameter: guide.diameter, portrait: false)
        }
      } else {
        SetupBox(rect: rect, locked: false).allowsHitTesting(false)
      }
      Canvas { context, _ in
        let surface = state.surface
        if surface.visible {
          var patch = Path()
          for y in 0..<SurfaceMap.rows {
            var left: Int?
            for x in 0...SurfaceMap.columns {
              let inside =
                x < SurfaceMap.columns
                && surface.contains(SurfaceMap.point(y * SurfaceMap.columns + x))
              if inside && left == nil { left = x }
              if !inside, let start = left {
                let step = CGFloat(SurfaceMap.step) * scale
                patch.addRect(
                  CGRect(
                    x: CGFloat(start) * step, y: CGFloat(y) * step,
                    width: CGFloat(x - start) * step, height: step))
                left = nil
              }
            }
          }
          context.fill(patch, with: .color(linen.opacity(0.07)))
          var dots = Path()
          for p in surface.grid(state.calibration, zone: state.zone) {
            if let ball = state.candidate, ball.distance(p) < 22 { continue }
            let pt = viewPoint(p)
            dots.addEllipse(in: CGRect(x: pt.x - 1.2, y: pt.y - 1.2, width: 2.4, height: 2.4))
          }
          context.stroke(dots, with: .color(.black.opacity(0.24)), lineWidth: 1.4)
          context.fill(dots, with: .color(linen.opacity(0.92)))
        }

        if state.calibration.focal > 100 {
          var invalid = Path()
          for row in 0..<16 {
            for col in 0..<16 {
              let sample = state.zone.sample(row: row, column: col)
              if guide?.contains(sample) == false { continue }
              let valid =
                interactive
                ? state.calibration.inRange(sample) : state.calibration.placed(at: sample) != nil
              if !valid {
                let p = viewPoint(sample)
                let d = PlacementZone.cell * scale / 2
                invalid.move(to: CGPoint(x: p.x - d, y: p.y + d))
                invalid.addLine(to: CGPoint(x: p.x + d, y: p.y - d))
              }
            }
          }
          context.stroke(invalid, with: .color(.black.opacity(0.45)), lineWidth: 3.5)
          context.stroke(invalid, with: .color(caution.opacity(0.95)), lineWidth: 1.7)
        }
        if let candidate = state.candidate ?? state.outsideBall {
          let p = viewPoint(candidate)
          let r = max(11, 21 * scale)
          let box = Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r))
          context.stroke(box, with: .color(.black.opacity(0.7)), lineWidth: 4)
          context.stroke(box, with: .color(confirmed ? .mint : caution), lineWidth: 2)
        }
      }.allowsHitTesting(false)
      Text(state.zoneStatus)
        .font(.system(size: 12, weight: .bold))
        .padding(.horizontal, 10).padding(.vertical, 5)
        .foregroundStyle(confirmed ? ink : linen)
        .background(confirmed ? Color.mint : ink.opacity(0.9), in: Capsule())
        .accessibilityIdentifier("trailZoneStatus")
        .position(x: min(960 * scale - 60, max(60, center.x)),
                  y: rect.minY > 68 ? rect.minY - 15 : rect.maxY + 15)
        .allowsHitTesting(false)
      if interactive && draggable {
        Color.clear.frame(width: side, height: side).contentShape(Rectangle())
          .gesture(
            DragGesture(minimumDistance: 2, coordinateSpace: .named("viewfinder")).onChanged {
              gesture in
              let start = dragStart ?? state.zone.center
              dragStart = start
              move(
                Pixel(
                  start.x + gesture.translation.width / scale,
                  start.y + gesture.translation.height / scale))
            }.onEnded { _ in dragStart = nil }
          )
          .onTapGesture(coordinateSpace: .named("viewfinder")) { location in
            if state.phase == .setup {
              move(Pixel(location.x / scale - 0.5, location.y / scale - 0.5))
            }
          }
          .accessibilityElement().accessibilityLabel("Ball placement box")
          .position(center)
      }
    }
  }
}

struct SurfaceLabel: View {
  let found: Bool
  var body: some View {
    Label(found ? "Estimated ground" : "Scanning ground", systemImage: "square.grid.3x3")
      .lineLimit(1).font(.caption.weight(.semibold)).foregroundStyle(found ? accent : linen)
      .padding(.horizontal, 11).frame(height: 28).frost()
  }
}

struct LivePlacementView: View {
  @ObservedObject var state: Session
  var body: some View {
    GeometryReader { geometry in
      let scale = min(geometry.size.width / 960, geometry.size.height / 540)
      ZStack {
        ink.opacity(0.20)
        if let frame = state.preview {
          ZStack {
            let image = Image(decorative: frame, scale: 1).resizable()
            image.opacity(0.80)
            // Keep the actual ball clear of the course underneath.
            let side = 2 * PlacementZone.half * scale
            image.mask {
              Rectangle().frame(width: side, height: side)
                .position(
                  x: (state.zone.center.x + 0.5) * scale, y: (state.zone.center.y + 0.5) * scale)
            }
            PlacementOverlay(state: state, scale: scale, interactive: false)
            VStack {
              HStack {
                SurfaceLabel(found: state.surface.visible)
                Spacer()
              }
              Spacer()
            }.padding(14)
          }.frame(width: 960 * scale, height: 540 * scale)
        }
      }.frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    .allowsHitTesting(false)
  }
}

/// One renderer for the three camera mounts. The dashed ring is the exact
/// ball-center acceptance boundary. Mesh and walls sit on the mat underneath.
struct GroundOverlay: View {
  let guide: GroundGuide
  let portrait: Bool
  let locked: Bool
  var surface = SurfaceMap()
  var handles = false

  var body: some View {
    Canvas { context, size in
      context.clip(to: Path(CGRect(origin: .zero, size: size)))
      func point(_ p: Pixel) -> CGPoint {
        let u = (p.x + 0.5) / 960, v = (p.y + 0.5) / 540
        return CGPoint(x: (portrait ? 1 - v : u) * size.width, y: (portrait ? u : v) * size.height)
      }
      func path(_ pixels: [Pixel], closed: Bool = false) -> Path {
        var p = Path()
        p.addLines(pixels.map(point))
        if closed { p.closeSubpath() }
        return p
      }
      let color = locked ? Color.mint : .white
      let floor = path(guide.floor, closed: true)
      context.fill(floor, with: .color(color.opacity(locked ? 0.12 : 0.065)))
      for line in guide.grid {
        context.stroke(path(line), with: .color(color.opacity(0.42)), lineWidth: 0.9)
      }
      if surface.visible {
        var dots = Path()
        for i in 0..<(SurfaceMap.rows * SurfaceMap.columns) {
          let sample = SurfaceMap.point(i)
          guard surface.contains(sample), guide.contains(sample),
            (guide.ball?.distance(sample) ?? .infinity) > 14 else { continue }
          let p = point(sample)
          dots.addEllipse(in: CGRect(x: p.x - 1, y: p.y - 1, width: 2, height: 2))
        }
        context.fill(dots, with: .color(.mint.opacity(0.78)))
      }
      func wall(_ panel: [Pixel], _ tint: Color) {
        let shape = path(panel, closed: true)
        context.fill(shape, with: .linearGradient(
          Gradient(colors: [tint.opacity(0.38), tint.opacity(0.11)]),
          startPoint: point(panel[0]), endPoint: point(panel[1])))
        context.stroke(shape, with: .color(tint.opacity(0.90)), lineWidth: 1.2)
        context.stroke(path([panel[0], panel[1]]), with: .color(tint), lineWidth: 2.1)
      }
      wall(guide.left, setupBlue)
      wall(guide.right, setupRed)
      for section in guide.sections {
        context.stroke(path([section[1], section[2]]), with: .color(.white.opacity(0.22)), lineWidth: 0.8)
        context.stroke(path([section[0], section[1]]), with: .color(setupBlue.opacity(0.85)), lineWidth: 1.1)
        context.stroke(path([section[2], section[3]]), with: .color(setupRed.opacity(0.85)), lineWidth: 1.1)
      }
      context.stroke(path(guide.axis), with: .color(.white.opacity(0.85)),
        style: StrokeStyle(lineWidth: 1.4, dash: [5, 6]))
      for arrow in guide.chevrons {
        let mark = path(arrow)
        context.stroke(mark, with: .color(.black.opacity(0.48)), lineWidth: 3.7)
        context.stroke(mark, with: .color(.white),
          style: StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round))
      }
      context.stroke(floor, with: .color(color.opacity(0.65)), lineWidth: 1.0)
      context.stroke(path(guide.roof, closed: true), with: .color(color.opacity(0.58)), lineWidth: 1)
      for i in 0..<4 {
        context.stroke(path([guide.floor[i], guide.roof[i]]),
          with: .color(color.opacity(0.86)), lineWidth: 1.5)
      }
      let outline = path(guide.corners, closed: true)
      context.stroke(outline, with: .color(.black.opacity(0.42)), lineWidth: 3.8)
      context.stroke(outline, with: .color(color),
        style: StrokeStyle(lineWidth: 2, lineCap: .round, dash: locked ? [] : [7, 5]))
      if handles {
        for corner in guide.corners {
          let p = point(corner)
          let handle = Path(ellipseIn: CGRect(x: p.x - 4, y: p.y - 4, width: 8, height: 8))
          context.stroke(handle, with: .color(.black.opacity(0.5)), lineWidth: 2)
          context.fill(handle, with: .color(color))
        }
      }
    }.allowsHitTesting(false)
  }
}

/// Trace only a narrow shaft ridge near a confirmed ball at address. A
/// plausible line in one image is insufficient. Never infer the head location
/// from this line or let an address hint affect the high-speed trigger.
struct AddressShaft: View {
  let frame: CGImage
  let ball: Pixel
  let diameter: Double
  let portrait: Bool

  @State private var running = false
  @State private var last = -Double.infinity
  @State private var prior: SwingShaft?
  @State private var observed: SwingShaft?

  var body: some View {
    Canvas { context, size in
      guard let observed else { return }
      func point(_ p: Pixel) -> CGPoint {
        CGPoint(x: (p.x + 0.5) * size.width / (portrait ? 540 : 960),
                y: (p.y + 0.5) * size.height / (portrait ? 960 : 540))
      }
      var line = Path()
      line.addLines([point(observed.top), point(observed.bottom)])
      context.stroke(line, with: .color(.black.opacity(0.55)), lineWidth: 4)
      context.stroke(line, with: .color(.yellow), lineWidth: 2)
    }.allowsHitTesting(false)
      .onChange(of: frame, initial: true) { _, image in
        let now = ProcessInfo.processInfo.systemUptime
        if now - last > 0.35 { observed = nil; prior = nil }
        guard !running, now - last >= 0.13, (4...24).contains(diameter) else { return }
        running = true
        last = now
        let upright = portrait
        let seed = upright ? Pixel(539 - ball.y, ball.x) : ball
        let d = diameter
        Task {
          let shaft = await Task.detached(priority: .utility) {
            Self.measure(image, seed: seed, diameter: d, portrait: upright)
          }.value
          defer { running = false }
          guard ProcessInfo.processInfo.systemUptime - now < 0.25 else {
            prior = nil
            observed = nil
            return
          }
          observed = Self.agrees(prior, shaft, diameter: d) ? shaft : nil
          prior = shaft
        }
      }
  }

  nonisolated static func agrees(_ a: SwingShaft?, _ b: SwingShaft?, diameter: Double) -> Bool {
    guard let a, let b else { return false }
    return abs(a.tilt - b.tilt) <= 6 && a.bottom.distance(b.bottom) <= 2 * diameter
  }

  nonisolated static func measure(
    _ frame: CGImage, seed: Pixel, diameter: Double, portrait: Bool
  ) -> SwingShaft? {
    guard frame.width * 9 == frame.height * 16 else { return nil }
    var luma = [UInt8](repeating: 0, count: 960 * 540)
    let ok = luma.withUnsafeMutableBytes { bytes -> Bool in
      guard let ctx = CGContext(data: bytes.baseAddress, width: 960, height: 540,
        bitsPerComponent: 8, bytesPerRow: 960, space: CGColorSpaceCreateDeviceGray(),
        bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
      ctx.interpolationQuality = .low
      ctx.draw(frame, in: CGRect(x: 0, y: 0, width: 960, height: 540))
      return true
    }
    guard ok else { return nil }
    if portrait {
      var vertical = [UInt8](repeating: 0, count: luma.count)
      for y in 0..<540 {
        for x in 0..<960 { vertical[x * 540 + 539 - y] = luma[y * 960 + x] }
      }
      luma = vertical
    }
    return SwingShaft.detect(luma: luma, head: seed, grip: nil, ballDiameter: diameter,
      width: portrait ? 540 : 960, height: portrait ? 960 : 540)
  }
}
