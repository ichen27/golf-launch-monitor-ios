import SwiftUI
import simd

struct SwingReviewButton: View {
  let mount: StereoCalibration?
  var live3D: LiveBall3D? = nil
  let source: () throws -> SwingSource
  @State private var showing = false

  var body: some View {
    if live3D != nil || mount?.heightMeters != nil {
      if live3D != nil ? live3D?.space != nil : mount?.address != nil {
        Button { showing = true } label: {
          Label("Review in 3D", systemImage: "view.3d").font(.headline)
            .frame(maxWidth: .infinity, minHeight: 46)
        }.buttonStyle(ToolButton()).accessibilityIdentifier("reviewSwing3D")
          .sheet(isPresented: $showing) { SwingReview(source: source) }
      } else {
        Text(live3D?.issue ?? "3D replay needs a resting ball position.").font(.footnote).foregroundStyle(quiet)
      }
    }
  }
}

private struct SwingReview: View {
  let source: () throws -> SwingSource
  @Environment(\.dismiss) private var dismiss
  @State private var result: SwingReconstruction?
  @State private var message: String?
  @State private var url: URL?
  @State private var attempt = 0

  var body: some View {
    NavigationStack {
      Group {
        if let result { SwingScene(report: result) }
        else if let message {
          ContentUnavailableView {
            Label("3D replay unavailable", systemImage: "view.3d")
          } description: {
            Text(message)
          } actions: {
            Button("Try again") { self.message = nil; attempt += 1 }
          }
        } else {
          ProgressView("Matching camera frames and body joints…").tint(accent)
        }
      }.frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(ink).foregroundStyle(linen)
        .navigationTitle("3D swing").navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
          ToolbarItem(placement: .primaryAction) {
            if let url {
              ShareLink(item: url) { Image(systemName: "square.and.arrow.up") }
                .accessibilityLabel("Share 3D measurements")
            }
          }
        }
    }.tint(accent).preferredColorScheme(.dark)
      .task(id: attempt) {
        do {
          let item = try source()
          let saved = try await SwingArchive.shared.review(item)
          try Task.checkCancellation()
          url = item.output
          result = saved
        } catch {
          if !Task.isCancelled { message = error.localizedDescription }
        }
      }
  }
}

/// Render the actual time samples. Occlusions are gaps, not interpolated poses.
struct SwingScene: View {
  let report: SwingReconstruction
  @State private var azimuth = 0.53
  @State private var elevation = 0.31
  @State private var time = 0.0
  @State private var playing = false
  @State private var slow = true
  @GestureState private var drag = CGSize.zero
  private let bodyColor = Color(red: 0.33, green: 0.83, blue: 0.80)
  private let clubColor = Color.orange
  private let flightColor = Color.white

  private var limits: ClosedRange<Double> {
    let first = min(report.skeleton.first?.time ?? 0, report.shaft?.heads.first?.time ?? 0)
    let last = max(report.skeleton.last?.time ?? 0, report.shaft?.heads.last?.time ?? 0,
      report.airborne?.points.last?.time ?? 0)
    return slow ? max(-0.08, min(-0.02, first))...min(0.10, max(0.05, last))
      : min(first, -0.02)...max(last, 0.05)
  }

  private var hasMotion: Bool {
    report.airborne != nil || report.shaft != nil || !report.skeleton.isEmpty
  }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 16) {
        HStack {
          Text(report.club.isEmpty ? "Swing" : report.club).font(.title2.bold())
          Spacer()
          Text("Experimental · Review only").font(.caption).foregroundStyle(quiet)
        }
        if hasMotion {
          Canvas { context, size in
            draw(&context, size: size, yaw: azimuth + Double(drag.width) * 0.012,
              pitch: min(1.55, max(0.04, elevation - Double(drag.height) * 0.009)))
          }
          .frame(height: 300).background(Color(white: 0.085), in: RoundedRectangle(cornerRadius: 18))
          .clipShape(RoundedRectangle(cornerRadius: 18)).contentShape(Rectangle())
          .gesture(DragGesture().updating($drag) { gesture, state, _ in state = gesture.translation }
            .onEnded { v in
              azimuth += Double(v.translation.width) * 0.012
              elevation = min(1.55, max(0.04, elevation - Double(v.translation.height) * 0.009))
            })
          .accessibilityLabel("3D reconstruction. Drag to rotate or choose a view below.")
          HStack {
            Button("Oblique") { azimuth = 0.53; elevation = 0.31 }
            Spacer()
            Button("Side") { azimuth = 0; elevation = 0.08 }
            Spacer()
            Button("Top") { azimuth = 0.01; elevation = 1.55 }
          }.buttonStyle(.bordered).font(.subheadline.bold())
          HStack {
            Button {
              if time >= limits.upperBound { time = limits.lowerBound }
              playing.toggle()
            } label: {
              Image(systemName: playing ? "pause.fill" : "play.fill").frame(width: 38, height: 44)
            }.accessibilityLabel(playing ? "Pause" : "Play slowly")
            Slider(value: $time, in: limits, onEditingChanged: { if $0 { playing = false } })
              .accessibilityLabel("Time around the swing")
            Text(String(format: "%+.0f ms", time * 1000)).font(.caption.monospacedDigit())
              .frame(width: 68, alignment: .trailing)
          }
          Picker("Replay window", selection: $slow) {
            Text("Near impact").tag(true)
            Text("Full window").tag(false)
          }.pickerStyle(.segmented).onChange(of: slow) {
            playing = false
            time = limits.lowerBound
          }
          Text("Drag to rotate. Grid spacing is 0.5 m. Zero is the event reference. Gaps indicate missing observations.")
            .font(.caption).foregroundStyle(quiet)
        } else {
          Text("No supported 3D motion for this attempt. The original capture is unchanged.")
        }
        details
      }.padding(18)
    }
    .task(id: playing) {
      guard playing else { return }
      let start = ProcessInfo.processInfo.systemUptime
      let initial = time
      while !Task.isCancelled && playing {
        let elapsed = ProcessInfo.processInfo.systemUptime - start
        time = min(limits.upperBound, initial + elapsed * (slow ? 0.05 : 0.4))
        if time >= limits.upperBound { playing = false; return }
        do { try await Task.sleep(for: .milliseconds(22)) } catch { return }
      }
    }
  }

  @ViewBuilder private var details: some View {
    VStack(alignment: .leading, spacing: 9) {
      count("Ball", report.airborne?.points.count ?? 0, flightColor)
      count("Club and shaft", report.shaft?.heads.count ?? 0, clubColor)
      count("Golfer", report.skeleton.count, bodyColor)
      if let fit = report.airborne {
        Divider()
        if fit.lowConfidence {
          Text("Depth uncertain. The dashed flight path is one possible fit. Launch numbers withheld.")
            .font(.footnote).foregroundStyle(caution)
        } else {
          if let speed = report.launchMPH, let angle = report.elevation {
            LabeledContent("Ball speed", value: String(format: "%.1f mph", speed))
            LabeledContent("Elevation", value: String(format: "%.1f°", angle))
          }
          if let direction = report.direction {
            LabeledContent("Direction", value: String(format: "%+.1f°", direction))
          }
        }
        LabeledContent("Image fit", value: String(format: "%.2f px", fit.residualPixels))
        Text("A close image fit can still have the wrong depth.").font(.caption).foregroundStyle(quiet)
      }
      if let shaft = report.shaft {
        LabeledContent("Assumed grip to head", value: String(format: "%.1f cm", shaft.assumedLengthMeters * 100))
      }
    }.font(.subheadline.monospacedDigit()).padding(14).surface()
    ForEach(report.notes.indices, id: \.self) { i in
      Text(report.notes[i]).font(.footnote).foregroundStyle(quiet)
    }
    Text("Depth is estimated from a single moving-image stream. Body scale assumes a planted ankle 8 cm above the mat. Club depth depends on both wrists and an approximate club length. Replay preserves the saved shot.")
      .font(.footnote).foregroundStyle(quiet)
    Text(report.trialID.map { "Check " + String($0.uuidString.prefix(8)) } ?? "Manual height")
      .font(.caption.monospaced()).foregroundStyle(quiet)
  }

  private func count(_ label: String, _ n: Int, _ color: Color) -> some View {
    HStack {
      Circle().fill(color).frame(width: 8, height: 8)
      Text(label)
      Spacer()
      Text(n > 0 ? "\(n) samples" : "Unavailable").foregroundStyle(quiet)
    }
  }

  private func draw(_ c: inout GraphicsContext, size: CGSize, yaw: Double, pitch: Double) {
    let space = report.space
    let heading = report.displayHeading
    func world(_ point: V3) -> V3 { space.coordinates(point, toward: heading) }
    // Fixed scale throughout the swing, including empty frames.
    let path = report.airborne?.points ?? []
    let arc = report.shaft?.heads ?? []
    let points = path.map { world($0.position) } + arc.map { world($0.position) }
      + report.skeleton.flatMap { $0.joints.values.map { world($0.position) } }
    var lo = V3(-0.55, -0.55, 0), hi = V3(0.80, 0.55, 0.45)
    for p in points { lo = simd_min(lo, p); hi = simd_max(hi, p) }
    let center = (lo + hi) / 2
    let horizontal = V3(cos(yaw), -sin(yaw), 0)
    let vertical = V3(-sin(yaw) * sin(pitch), -cos(yaw) * sin(pitch), cos(pitch))
    let extent = hi - lo
    let scale = min((size.width - 52) / max(0.5, simd_dot(simd_abs(horizontal), extent)),
      (size.height - 54) / max(0.5, simd_dot(simd_abs(vertical), extent)))
    func project(_ p: V3) -> CGPoint {
      CGPoint(x: Double(size.width) / 2 + scale * simd_dot(p - center, horizontal),
        y: Double(size.height) / 2 - scale * simd_dot(p - center, vertical))
    }
    func line(_ a: V3, _ b: V3, _ color: Color, _ weight: CGFloat, dashed: Bool = false) {
      var p = Path()
      p.move(to: project(a))
      p.addLine(to: project(b))
      c.stroke(p, with: .color(color),
        style: StrokeStyle(lineWidth: weight, lineCap: .round, dash: dashed ? [4, 4] : []))
    }
    func dot(_ point: V3, _ color: Color, _ diameter: CGFloat) {
      let p = project(point)
      c.fill(Path(ellipseIn: CGRect(x: p.x - diameter / 2, y: p.y - diameter / 2,
        width: diameter, height: diameter)), with: .color(color))
    }
    for i in -12...12 {
      let d = 0.5 * Double(i)
      line(V3(-6, d, 0), V3(6, d, 0), .white.opacity(0.09), 1)
      line(V3(d, -6, 0), V3(d, 6, 0), .white.opacity(0.09), 1)
    }
    line(.zero, V3(0.77, 0, 0), .white.opacity(0.4), 1.5, dashed: true)
    dot(.zero, .white.opacity(0.65), 5)
    if let frame = report.skeleton.min(by: { abs($0.time - time) < abs($1.time - time) }),
      abs(frame.time - time) < (abs(time) < 0.07 ? 0.011 : 0.037) {
      for (a, b) in GolferFrame.edges {
        if let from = frame.joints[a], let to = frame.joints[b] {
          line(world(from.position), world(to.position), bodyColor.opacity(0.8), 3)
        }
      }
      for (name, point) in frame.joints {
        dot(world(point.position), bodyColor, name == "head" ? 11 : 5)
      }
    }
    for (track, color, weak) in [(arc, clubColor, false), (path, flightColor, report.airborne?.lowConfidence == true)] {
      for (a, b) in zip(track, track.dropFirst()) where b.time - a.time < 0.009 {
        line(world(a.position), world(b.position), color.opacity(b.time <= time ? 0.93 : 0.22), 2, dashed: weak)
      }
      for p in track { dot(world(p.position), color.opacity(p.time <= time ? 0.82 : 0.28), 3) }
    }
    if let shaft = report.shaft, let i = arc.indices.min(by: { abs(arc[$0].time-time) < abs(arc[$1].time-time) }),
      abs(arc[i].time - time) < 0.008, shaft.grips.indices.contains(i) {
      line(world(arc[i].position), world(shaft.grips[i].position), clubColor, 3)
      dot(world(arc[i].position), clubColor, 9)
    }
    if time <= (report.airborne?.impactTime ?? 0) { dot(world(space.rest), .white, 8) }
    else if let p = path.min(by: { abs($0.time-time) < abs($1.time-time) }), abs(p.time-time) < 0.004 {
      dot(world(p.position), .white, 9)
    }
    let label = space.forward == nil ? "Camera reference" : "Target reference"
    c.draw(Text(label).font(.caption2.bold()).foregroundColor(.white.opacity(0.75)),
      at: CGPoint(x: 14, y: 12), anchor: .topLeading)
  }
}
