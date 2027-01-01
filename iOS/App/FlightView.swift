import SwiftUI

struct ProjectionCard: View {
  let projection: RegulationProjection
  let show: () -> Void
  var body: some View {
    Button(action: show) {
      HStack(spacing: 16) {
        VStack(alignment: .leading, spacing: 3) {
          Text(projection.usesLegacyTranslation ? "LEGACY CARRY" : "ESTIMATED CARRY")
            .font(.caption2.bold()).foregroundStyle(quiet)
          Text(String(format: "%.0f yd", projection.carryYards)).font(
            .system(size: 30, weight: .bold)
          ).monospacedDigit().foregroundStyle(accent)
          Text(offsetLabel(projection.sideYards)).font(.caption).foregroundStyle(linen)
        }
        TraceView(projection: projection, progress: 1, overhead: false, compact: true).frame(
          height: 76)
        Label("Flight", systemImage: "arrow.up.right.circle").font(.subheadline.bold())
          .foregroundStyle(accent)
      }
    }.buttonStyle(.plain).accessibilityIdentifier("projectedFlight")
  }
}

private func offsetLabel(_ yards: Double) -> String {
  if abs(yards) < 0.5 { return "On line" }
  return String(format: "%.0f yd %@", abs(yards), yards < 0 ? "left" : "right")
}

struct TraceView: View {
  let projection: RegulationProjection
  let progress: Double
  let overhead: Bool
  var compact = false
  var body: some View {
    Canvas { ctx, size in
      let path = projection.points
      guard let last = path.last, path.count > 1 else { return }
      let inset = compact ? 6.0 : 16.0
      let width = max(1, size.width - 2 * inset)
      let height = max(1, size.height - 2 * inset)
      let base = overhead ? size.height * 0.5 : size.height - inset
      let maxY = path.reduce(1.0) { max($0, abs($1.y)) }
      let maxZ = path.reduce(1.0) { max($0, $1.z) }
      let scale = overhead ? height / (2.4 * maxY) : height * 0.86 / maxZ
      func project(_ p: V3) -> CGPoint {
        let x = inset + width * p.x / max(last.x, 0.1)
        return CGPoint(x: x, y: base + (overhead ? p.y : -p.z) * scale)
      }
      var grid = Path()
      for index in 0...4 {
        let x = inset + Double(index) * width / 4
        grid.move(to: CGPoint(x: x, y: inset))
        grid.addLine(to: CGPoint(x: x, y: inset + height))
      }
      ctx.stroke(grid, with: .color(quiet.opacity(0.20)), lineWidth: 1)
      var ground = Path()
      ground.move(to: CGPoint(x: inset, y: base))
      ground.addLine(to: CGPoint(x: inset + width, y: base))
      ctx.stroke(
        ground, with: .color(quiet.opacity(0.7)), style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
      var arc = Path()
      let stop = Int(progress * Double(path.count - 1))
      let current = project(path[stop])
      arc.move(to: project(path[0]))
      for p in path.prefix(stop + 1).dropFirst() { arc.addLine(to: project(p)) }
      if !overhead {
        var fill = arc
        fill.addLine(to: CGPoint(x: current.x, y: base))
        fill.closeSubpath()
        ctx.fill(
          fill,
          with: .linearGradient(
            Gradient(colors: [accent.opacity(0.34), accent.opacity(0.01)]), startPoint: .zero,
            endPoint: CGPoint(x: 0, y: base)))
      }
      if !compact {
        ctx.fill(
          Path(ellipseIn: CGRect(x: current.x - 10, y: current.y - 10, width: 20, height: 20)),
          with: .color(accent.opacity(0.22)))
      }
      ctx.stroke(arc, with: .color(accent), lineWidth: compact ? 2 : 3)
      let r = compact ? 3.5 : 5.5
      ctx.fill(
        Path(ellipseIn: CGRect(x: current.x - r, y: current.y - r, width: 2 * r, height: 2 * r)),
        with: .color(.white))
    }
    .accessibilityLabel("Simulated regulation flight")
  }
}

struct FlightView: View {
  let projection: RegulationProjection
  var foam = true
  var autoplay = false
  var cameraRelative = false
  @State private var playing = false
  @Environment(\.dismiss) var dismiss
  @State private var overhead = false
  @State private var progress = 1.0

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 18) {
          VStack(spacing: 6) {
            Picker("View", selection: $overhead) {
              Text("Side").tag(false)
              Text("Top").tag(true)
            }.pickerStyle(.segmented)
            TraceView(projection: projection, progress: progress, overhead: overhead)
              .frame(height: 205).surface()
            HStack {
              Button {
                if progress >= 1 { progress = 0 }
                playing.toggle()
              } label: {
                Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 36, height: 38)
              }.accessibilityIdentifier("animateFlight").accessibilityLabel(
                playing ? "Pause flight" : "Play flight")
              Slider(value: $progress, in: 0...1, onEditingChanged: { if $0 { playing = false } })
                .accessibilityLabel("Flight time")
              Text(String(format: "%.2f s", projection.seconds * progress)).font(
                .caption.monospacedDigit())
            }
            let reference = cameraRelative ? "Camera 0°" : "Target line"
            Text(
              overhead
                ? "\(reference) dashed · right is down · lateral scale enlarged"
                : "Height scale enlarged · ends at first landing"
            )
            .font(.caption2).foregroundStyle(quiet)
          }
          VStack(alignment: .leading, spacing: 6) {
            Text(String(format: "%.0f yd carry", projection.carryYards)).font(.title.bold())
              .foregroundStyle(accent)
            Text(offsetLabel(projection.sideYards)).foregroundStyle(quiet)
            Divider()
            row("Speed", "%.1f mph", projection.launch.mph)
            row("Launch", "%.1f°", projection.launch.elevation)
            row(cameraRelative ? "Direction from camera 0°" : "Direction", "%+.1f°", projection.launch.direction)
            row("Spin", "%.0f rpm", projection.launch.rpm)
            row("Axis", "%+.1f°", projection.launch.axis)
            row("Peak", "%.0f ft", projection.peakFeet)
            row("Landing", "%.1f°", projection.landingAngle)
          }.font(.subheadline.monospacedDigit()).frame(maxWidth: .infinity, alignment: .leading)
            .padding(14).surface()
        }
        if foam && (projection.modelVersion == ClubImpact.version || projection.modelVersion == 3) {
          Text("Experimental club simulation · Tracked launch angles and estimated club motion")
            .font(.footnote).foregroundStyle(quiet)
          Text("Assumes centered contact. The regulation flight is simulated.")
            .font(.footnote).foregroundStyle(caution)
        } else if foam {
          Text(
            projection.usedOpticalSpin
              ? "Foam launch and optical spin informed this simulation."
              : "This simulation estimates spin from your foam launch and ball profile."
          ).font(.footnote).foregroundStyle(quiet)
          Text(
            "Deprecated foam conversion. Trained on simulated swings only."
          ).font(.footnote).foregroundStyle(caution)
        } else {
          Text(
            projection.usedOpticalSpin ? "Still air · optical spin" : "Still air · estimated spin"
          ).foregroundStyle(quiet)
        }
      }.padding(.horizontal, 20).background(backdrop)
        .navigationTitle("Simulated regulation ball").navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { dismiss() }.accessibilityIdentifier("closeFlight") }
    }
    .onAppear {
      if autoplay {
        progress = 0
        playing = true
      }
    }
    .task(id: playing) {
      guard playing else { return }
      let duration = max(1.5, min(5, projection.seconds))
      let start = ProcessInfo.processInfo.systemUptime - progress * duration
      while !Task.isCancelled {
        progress = min(1, max(0, (ProcessInfo.processInfo.systemUptime - start) / duration))
        if progress >= 1 {
          playing = false
          return
        }
        try? await Task.sleep(for: .milliseconds(25))
      }
    }
  }

  private func row(_ label: String, _ format: String, _ value: Double) -> some View {
    HStack {
      Text(label).foregroundStyle(quiet)
      Spacer()
      Text(String(format: format, value))
    }
  }
}
