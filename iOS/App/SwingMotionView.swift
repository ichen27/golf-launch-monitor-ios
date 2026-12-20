import SwiftUI

struct SwingMotionOverlay: View {
  let motion: SwingMotion
  let trace: CameraTrace?
  let time: Double
  let zoom: CGFloat
  let inspecting: Bool

  static let links = [
    ("leftShoulder", "rightShoulder"), ("leftHip", "rightHip"),
    ("leftShoulder", "leftElbow"), ("leftElbow", "leftWrist"),
    ("rightShoulder", "rightElbow"), ("rightElbow", "rightWrist"),
    ("leftShoulder", "leftHip"), ("rightShoulder", "rightHip"),
    ("leftHip", "leftKnee"), ("leftKnee", "leftAnkle"),
    ("rightHip", "rightKnee"), ("rightKnee", "rightAnkle")
  ]

  var body: some View {
    Canvas { ctx, size in
      guard let frame = motion.frame(at: time) else { return }
      func screen(_ p: Pixel) -> CGPoint { CameraTrace.portraitPoint(p, in: size) }
      func mark(_ path: Path, _ color: Color, width: CGFloat) {
        for (w, c) in [(width + 1.4, Color.black.opacity(0.35)), (width, color)] {
          ctx.stroke(path, with: .color(c),
            style: StrokeStyle(lineWidth: w / zoom, lineCap: .round, lineJoin: .round))
        }
      }
      if inspecting, let reference = motion.reference {
        let a = screen(reference.bottom)
        let b = screen(reference.top)
        let dx = b.x - a.x, dy = b.y - a.y
        var line = Path()
        line.move(to: CGPoint(x: a.x - dx * 0.16, y: a.y - dy * 0.16))
        line.addLine(to: CGPoint(x: b.x + dx, y: b.y + dy))
        ctx.stroke(line, with: .color(.white.opacity(0.72)),
          style: StrokeStyle(lineWidth: 1 / zoom, dash: [5 / zoom, 5 / zoom]))
      }
      if let pose = frame.pose {
        var skeleton = Path()
        for (a, b) in Self.links {
          guard let u = pose.joints[a], let v = pose.joints[b] else { continue }
          skeleton.addLines([screen(u), screen(v)])
        }
        mark(skeleton, .mint.opacity(0.84), width: 1.25)
        for (name, p) in pose.joints {
          let r: CGFloat = (name.hasSuffix("Wrist") ? 3.3 : 2.4) / zoom
          let center = screen(p)
          let point = Path(ellipseIn: CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2))
          ctx.stroke(point, with: .color(.black.opacity(0.75)), lineWidth: 2 / zoom)
          ctx.fill(point, with: .color(.mint))
        }
      }
      if let shaft = frame.shaft {
        var line = Path()
        line.addLines([screen(shaft.top), screen(shaft.bottom)])
        mark(line, .yellow, width: 1.8)
      }
      if inspecting, let contact = motion.contact, abs(contact.seconds - frame.time) <= contact.uncertainty,
        let address = trace?.samples.first?.point
      {
        let p = screen(address)
        let r = 15 / zoom
        mark(Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)),
          .white, width: 1.2)
      }
    }.allowsHitTesting(false).accessibilityHidden(true)
  }
}

struct SwingMotionControls: View {
  let motion: SwingMotion
  let time: Double
  let seek: (Double) -> Void
  let details: () -> Void

  private func step(_ forward: Bool) -> some View {
    let next = motion.step(from: time, forward: forward)
    return Button {
      if let next { seek(next) }
    } label: {
      Image(systemName: forward ? "forward.frame" : "backward.frame").frame(width: 40, height: 44)
    }.disabled(next == nil).accessibilityLabel(forward ? "Next sample" : "Previous sample")
  }

  var body: some View {
    let frame = motion.frame(at: time)
    return HStack(spacing: 3) {
      step(false)
      Button(action: details) {
        HStack(spacing: 8) {
          VStack(alignment: .leading, spacing: 3) {
            Text(frame?.shaft.map { String(format: "Shaft %+.0f°", $0.tilt) } ?? "Shaft —")
              .foregroundStyle(.yellow)
            Text(frame?.handSpeed.map { String(format: "Hands %.0f px/s", $0) } ?? "Hands —")
              .foregroundStyle(.mint)
          }.font(.caption.bold().monospacedDigit())
          Image(systemName: "info.circle")
        }.frame(maxWidth: .infinity, minHeight: 44).contentShape(Rectangle())
      }.accessibilityIdentifier("motionDetails")
      if motion.contact != nil {
        Button("Contact") { seek(motion.reviewTime) }.font(.footnote.bold())
          .frame(minHeight: 44).accessibilityIdentifier("motionContact")
      }
      step(true)
    }.buttonStyle(.plain).lineLimit(1).minimumScaleFactor(0.78)
      .padding(.horizontal, 6).background(Color.black.opacity(0.75))
  }
}

struct SwingMotionDetails: View {
  let motion: SwingMotion
  let time: Double
  let result: PortraitAnalysis?
  let data: ImpactReading?
  let prediction: SwingPrediction?
  let seek: (Double) -> Void
  @Environment(\.dismiss) private var dismiss

  private func value(_ number: Double?, _ format: String = "%+.1f°") -> String {
    number.map { String(format: format, $0) } ?? "—"
  }

  @ViewBuilder
  private func comparison(_ estimate: SwingPrediction) -> some View {
    Section("Motion estimates · Experimental") {
      Text("Original → Estimate").font(.caption).foregroundStyle(.secondary)
      reading("Attack angle", 7, estimate.values, "%+.1f°")
      reading("Strike across", 8, estimate.values, "%+.1f mm")
      Text("The shaft and grip agreed with the club track in \(estimate.support) of 5 frames. These are model estimates. The original flight and score stay unchanged.")
        .font(.footnote).foregroundStyle(.secondary)
    }
    if let prior = estimate.rangeEstimate {
      Section("Earlier range data · Experimental") {
        Text("Original → Estimate").font(.caption).foregroundStyle(.secondary)
        reading("Club speed", 3, prior, "%.1f mph")
        reading("Dynamic loft", 4, prior, "%.1f°")
        reading("Spin rate", 10, prior, "%.0f rpm")
        Text("These estimates use ball launch and earlier range shots. They appear when club speeds agree. Spin is inferred and does not drive the flight.")
          .font(.footnote).foregroundStyle(.secondary)
      }
    }
  }

  @ViewBuilder private func reading(_ title: String, _ index: Int, _ updated: [Double], _ format: String)
    -> some View
  {
    if let result, result.values.indices.contains(index), updated.indices.contains(index) {
      LabeledContent(title) {
        Text(value(result.values[index], format) + " → " + value(updated[index], format))
          .monospacedDigit().multilineTextAlignment(.trailing)
      }
    }
  }

  private func jump(_ title: String, _ seconds: Double) -> some View {
    Button {
      seek(seconds)
      dismiss()
    } label: {
      Label(title, systemImage: "scope").frame(maxWidth: .infinity, minHeight: 38)
    }.buttonStyle(.bordered)
  }

  var body: some View {
    let frame = motion.frame(at: time)
    let pose = frame?.pose
    let shafts = motion.frames.filter { $0.shaft != nil }
    let poses = motion.frames.filter { $0.pose != nil }
    return NavigationStack {
      List {
        Section("Swing video") {
          LabeledContent("Sample time", value: value(frame?.time, "%.3f s"))
          LabeledContent("Body poses", value: "\(poses.count) / \(motion.frames.count) samples")
          LabeledContent("Visible shafts", value: "\(shafts.count) / \(motion.frames.count) samples")
          if motion.poseError { Text("Body tracking failed on some frames.").foregroundStyle(.secondary) }
          Text("Mint follows visible joints. Yellow follows the shaft. Missing readings stay blank. Step through the samples with the arrows below the movie.")
            .font(.footnote)
          if let nominal = motion.nominal,
            let sample = shafts.min(by: { abs($0.time - nominal) < abs($1.time - nominal) }) {
            let near = result != nil && abs(sample.time - nominal) < 0.04
            jump(near ? "Inspect shaft near impact" : "Inspect visible shaft", sample.time)
          } else if let sample = poses.first { jump("Inspect body position", sample.time) }
        }
        if let prediction {
          comparison(prediction)
        } else if let result, result.foam == nil && result.clubFromLaunch == true {
          Section("Motion estimates") {
            Text("No alternate estimate. This needs the delivery model, a timed contact and a clear view of the club, shaft and hands before impact.")
              .font(.footnote).foregroundStyle(.secondary)
          }
        }
        Section("In the camera view") {
          LabeledContent("Shaft from vertical", value: value(frame?.shaft?.tilt))
          LabeledContent("Setup shaft", value: value(motion.reference?.tilt))
          if let shaft = frame?.shaft, let reference = motion.reference {
            let delta = (shaft.tilt - reference.tilt).remainder(dividingBy: 180)
            LabeledContent("Shaft change from setup", value: value(delta))
          }
          LabeledContent("Wrist speed", value: value(frame?.handSpeed, "%.0f px/s"))
          LabeledContent("Shoulder tilt", value: value(pose?.shoulders))
          LabeledContent("Hip tilt", value: value(pose?.hips))
          if let baseline = poses.first(where: { $0.pose?.shoulders != nil })?.pose {
            LabeledContent("Shoulder change", value: value(pose?.shoulderChange(since: baseline)))
          }
          if let baseline = poses.first(where: { $0.pose?.hips != nil })?.pose {
            LabeledContent("Hip change", value: value(pose?.hipChange(since: baseline)))
          }
          Text("The dashed line extends the setup shaft when stable. Angles are screen projections, positive clockwise. Shoulder and hip changes start when each line first becomes visible. A single view cannot resolve 3D rotation, forward lean or swing plane. Speeds use the 540 × 960 video grid.")
            .font(.footnote)
        }
        Section("Contact estimate") {
          if let impact = motion.contact {
            LabeledContent("Time in video", value: value(impact.seconds, "%.3f s"))
            LabeledContent("Review window", value: value(impact.uncertainty * 1000, "±%.1f ms"))
            LabeledContent("Head speed in image", value: value(impact.headPixelsPerSecond, "%.0f px/s"))
            Text("A white ring marks where the ball began to move as the head approached. The time window is approximate.").font(.footnote)
            jump("Go to contact", motion.reviewTime)
          } else {
            Text("The ball and club tracks could not confirm a contact time.").font(.footnote)
          }
          if let result, result.timingUncertain != true, result.foam == nil, result.values.count == 12 {
            LabeledContent("Estimated face", value: value(data?.face))
            LabeledContent("Estimated strike across", value: value(result.values[8], "%+.1f mm"))
            LabeledContent("Estimated strike height", value: value(result.values[9], "%+.1f mm"))
            Text(result.clubFromLaunch == true
              ? "The shot model inferred face and strike from launch and club choice. The camera cannot verify either value at contact."
              : "Face and strike are shot model estimates. The video cannot verify the exact contact point.")
              .font(.footnote)
          }
        }
      }.navigationTitle("Swing motion").navigationBarTitleDisplayMode(.inline)
        .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() }.accessibilityIdentifier("closeMotion") } }
    }.preferredColorScheme(.dark)
  }
}
