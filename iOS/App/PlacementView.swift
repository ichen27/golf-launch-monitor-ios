import SwiftUI

/// Draw in the same aspect-fitted image rectangle as the detector.
struct PlacementOverlay: View {
  @ObservedObject var state: Session
  let scale: CGFloat
  let interactive: Bool
  var draggable = true
  @State private var dragStart: Pixel?

  private var tint: Color { state.ballConfirmed ? accent : linen }
  private var side: CGFloat { 2 * PlacementZone.half * scale }
  private func viewPoint(_ p: Pixel) -> CGPoint {
    CGPoint(x: (p.x + 0.5) * scale, y: (p.y + 0.5) * scale)
  }

  var body: some View {
    let center = viewPoint(state.zone.center)
    ZStack {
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

        let rect = CGRect(x: center.x - side / 2, y: center.y - side / 2, width: side, height: side)
        let outline = Path(roundedRect: rect, cornerRadius: 8)
        context.fill(outline, with: .color(tint.opacity(0.055)))
        if state.calibration.focal > 100 {
          var invalid = Path()
          for row in 0..<16 {
            for col in 0..<16 {
              let dx = Double(col) * 12.5 - 100
              let dy = Double(row) * 12.5 - 100
              let sample = Pixel(state.zone.center.x + dx + 6.25, state.zone.center.y + dy + 6.25)
              let valid =
                interactive
                ? state.calibration.inRange(sample) : state.calibration.placed(at: sample) != nil
              if !valid {
                invalid.move(
                  to: CGPoint(x: center.x + dx * scale, y: center.y + (dy + 12.5) * scale))
                invalid.addLine(
                  to: CGPoint(x: center.x + (dx + 12.5) * scale, y: center.y + dy * scale))
              }
            }
          }
          context.stroke(invalid, with: .color(.black.opacity(0.45)), lineWidth: 3.5)
          context.stroke(invalid, with: .color(caution.opacity(0.95)), lineWidth: 1.7)
        }
        context.stroke(outline, with: .color(.black.opacity(0.5)), lineWidth: 2.5)
        context.stroke(
          outline, with: .color(tint.opacity(0.86)),
          style: StrokeStyle(lineWidth: 1.4, dash: [5, 4]))
        var corners = Path()
        for x: CGFloat in [-1, 1] {
          for y: CGFloat in [-1, 1] {
            let a = center.x + x * side / 2
            let b = center.y + y * side / 2
            corners.move(to: CGPoint(x: a - x * side * 0.18, y: b))
            corners.addLine(to: CGPoint(x: a, y: b))
            corners.addLine(to: CGPoint(x: a, y: b - y * side * 0.18))
          }
        }
        let stroke = StrokeStyle(lineWidth: 3.5, lineCap: .round, lineJoin: .round)
        context.stroke(
          corners, with: .color(.black.opacity(0.55)),
          style: StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round))
        context.stroke(corners, with: .color(tint), style: stroke)
        if let candidate = state.candidate ?? state.outsideBall {
          let p = viewPoint(candidate)
          let r = max(11, 21 * scale)
          let box = Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r))
          context.stroke(box, with: .color(.black.opacity(0.7)), lineWidth: 4)
          context.stroke(box, with: .color(state.ballConfirmed ? accent : caution), lineWidth: 2)
        }
      }.allowsHitTesting(false)
      Text(
        state.ballConfirmed
          ? "Ball found"
          : state.candidate == nil
            ? "Ball zone" : state.candidateUsable ? "Hold still" : "Out of range"
      )
      .font(.system(size: 12, weight: .bold))
      .padding(.horizontal, 10).padding(.vertical, 5)
      .foregroundStyle(state.ballConfirmed ? ink : linen)
      .background(state.ballConfirmed ? accent : ink.opacity(0.9), in: Capsule())
      .position(x: center.x, y: center.y - side / 2 - 15).allowsHitTesting(false)
      if interactive && draggable {
        Color.clear.frame(width: side, height: side).contentShape(Rectangle())
          .gesture(
            DragGesture(minimumDistance: 2, coordinateSpace: .named("viewfinder")).onChanged {
              gesture in
              let start = dragStart ?? state.zone.center
              dragStart = start
              state.markBall(
                Pixel(
                  start.x + gesture.translation.width / scale,
                  start.y + gesture.translation.height / scale))
            }.onEnded { _ in dragStart = nil }
          )
          .onTapGesture(coordinateSpace: .named("viewfinder")) { location in
            if state.phase == .setup {
              state.markBall(Pixel(location.x / scale - 0.5, location.y / scale - 0.5))
            }
          }
          .accessibilityElement().accessibilityLabel("Ball placement square")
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
