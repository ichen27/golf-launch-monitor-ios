import SwiftUI

/// Unscored cameras stay outside GameCamera and round history.
enum ImpactPilot: String, Identifiable {
  case strike, closeDriver, closeIron
  var id: String { rawValue }
}

/// The app stays portrait-locked. Only this camera surface rotates to match the
/// sensor so it can use the full width of the hitting area without a crop.
struct StrikeView: View {
  let back: () -> Void
  let done: () -> Void
  @StateObject private var monitor: StrikeMonitor
  @Environment(\.scenePhase) private var scene

  init(pilot: ImpactPilot = .strike, back: @escaping () -> Void, done: @escaping () -> Void) {
    self.back = back
    self.done = done
    _monitor = StateObject(wrappedValue: StrikeMonitor(
      close: pilot != .strike, closeDriver: pilot == .closeDriver))
  }

  var body: some View {
    GeometryReader { geometry in
      HStack(spacing: 14) {
        VStack(spacing: 8) {
          HStack {
            Button {
              monitor.stop()
              back()
            } label: {
              Label(monitor.close ? "Range" : "Behind", systemImage: "chevron.left")
            }.accessibilityIdentifier(monitor.close ? "returnToHorizontal" : "returnToSwing")
            Spacer()
            Text(monitor.close ? "Trail-side impact" : "Lead side").font(.serif(monitor.close ? 19 : 23))
              .lineLimit(1).minimumScaleFactor(0.75)
            Text("UNSCORED").foregroundStyle(accent).font(.caption2.bold())
            Spacer()
            Button("Done") {
              monitor.stop()
              done()
            }
          }.font(.subheadline.bold()).buttonStyle(.plain)
          preview
          if monitor.reviewing, let burst = monitor.attempt?.burst {
            scrubber(burst)
          } else {
            Text(monitor.guidance).font(.subheadline.bold())
              .foregroundStyle(monitor.update?.ball == nil ? linen : accent)
              .multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.8)
              .accessibilityIdentifier("strikeGuidance")
          }
        }.frame(maxWidth: .infinity)
        ScrollView {
          VStack(alignment: .leading, spacing: 12) {
            if !monitor.reviewing { setup }
            if monitor.close && !monitor.useFoam && TrailFit.current == nil {
              Text("Impact calibration missing. Launch only.").foregroundStyle(caution)
            }
            if let attempt = monitor.attempt {
              result(attempt)
            } else if monitor.close {
              Text("Keep the target to the right.")
              Text("Rear lens 10 cm back, 75 cm right and 1.20 m high. Keep the top edge left.")
              Text("Aim 16 cm past the ball and 17 cm up. Set 19.12° forward from square and 52.38° down.")
              if !monitor.useFoam { Text("Experimental · Spin is estimated").fontWeight(.bold).foregroundStyle(accent) }
            } else {
              Text(
                "Mount high across from the golfer, clear of the swing and shot. Turn the phone’s top edge left. Aim down about 58° in bright light."
              )
              Text(
                "Align the long edge with the target. Leave two thirds of the frame for flight."
              )
              Text("Practice only · No score").fontWeight(.bold).foregroundStyle(accent)
            }
          }.frame(maxWidth: .infinity, alignment: .leading)
            .font(.footnote).foregroundStyle(quiet).padding(14)
        }.frame(width: min(260, geometry.size.height * 0.37)).surface()
      }
      .padding(12).frame(width: geometry.size.height, height: geometry.size.width)
      .rotationEffect(.degrees(90))
      .position(x: geometry.size.width / 2, y: geometry.size.height / 2)
    }.background(backdrop).foregroundStyle(linen).tint(accent)
      .onChange(of: scene, initial: true) { _, phase in
        if phase == .active { monitor.start() } else { monitor.stop() }
      }
      .onDisappear { monitor.stop() }
  }

  private var setup: some View {
    VStack(alignment: .leading, spacing: 9) {
      SetupBallPicker(useFoam: $monitor.useFoam)
        .accessibilityIdentifier("strikeBall")
      HStack {
        if monitor.close {
          HStack(spacing: 6) {
            Text(monitor.closeDriver ? "Driver" : "7 iron").accessibilityIdentifier("closeClub")
            Image(systemName: "arrow.right").accessibilityLabel("Target right")
          }
        } else {
          Button {
            monitor.turn()
          } label: {
            Label("Target", systemImage: monitor.direction > 0 ? "arrow.right" : "arrow.left")
          }.accessibilityIdentifier("strikeDirection")
        }
        Spacer()
        Button(monitor.marking ? "Cancel" : monitor.target == nil ? "Mark aim" : "Clear aim") {
          monitor.toggleAim()
        }.frame(minHeight: 44).accessibilityIdentifier("strikeAim")
      }.font(.subheadline.bold()).foregroundStyle(accent)
      if monitor.status != nil {
        Button("Retry") { monitor.start() }.foregroundStyle(accent)
      }
      if !monitor.marking {
        Text("Tap or drag to move the box. Mark two points along the target line.")
        if monitor.useFoam {
          Text("Foam · Detection and replay only").foregroundStyle(accent).fontWeight(.semibold)
        }
      }
      if let state = monitor.update {
        Text(
          String(format: "%d fps   %.0f° down   %+.1f° roll", monitor.rate, state.tilt, state.roll)
        )
        .monospacedDigit().font(.caption).minimumScaleFactor(0.75).lineLimit(1)
        if state.exposure > 0 {
          Text(String(format: "Shutter 1/%.0f s", 1 / state.exposure))
            .font(.caption.monospacedDigit())
            .foregroundStyle(!monitor.useFoam && state.exposure > 1.0 / 4000 ? caution : quiet)
        }
      }
      Toggle("Save every burst", isOn: $monitor.autoSave).font(.caption.bold())
      if !monitor.close && !monitor.useFoam {
        Toggle("Asymmetric dots", isOn: $monitor.opticalEnabled).font(.caption.bold())
        if monitor.opticalEnabled {
          Text("Optical test for irregular dots only. Lines or repeating marks can give false spin.")
            .font(.caption2).foregroundStyle(caution)
        }
      }
      if monitor.autoSave && monitor.attempt == nil {
        Text("Up to 27 MB per attempt in Files. Includes no-reads.").font(.caption2)
      }
    }
  }

  private var preview: some View {
    Color.black.aspectRatio(16.0 / 9, contentMode: .fit).overlay {
      GeometryReader { box in
        let w = box.size.width
        let h = box.size.height
        if monitor.reviewing, let attempt = monitor.attempt {
          if let image = attempt.image(at: monitor.index) {
            Image(decorative: image, scale: 1).resizable()
            if let sample = attempt.burst.samples.first(where: {
              $0.time == attempt.burst.frames[monitor.index].time
            }) {
              ring(sample, in: box.size)
            }
            if let head = attempt.club?.points.first(where: {
              $0.time == attempt.burst.frames[monitor.index].time
            }) {
              Circle().stroke(clubColor, lineWidth: 2).frame(width: 14, height: 14)
                .position(x: (head.x + 0.5) * w / 960, y: (head.y + 0.5) * h / 540)
            }
          }
        } else {
          if let image = monitor.preview {
            Image(decorative: image, scale: 1).resizable()
          } else if monitor.status == nil {
            ProgressView().frame(width: w, height: h)
          }
          guides(in: box.size).allowsHitTesting(false)
          Color.clear.contentShape(Rectangle()).gesture(
            DragGesture(minimumDistance: 0).onEnded { drag in
              guard monitor.preview != nil, w > 0, h > 0 else { return }
              monitor.mark(CGPoint(
                x: min(959, max(0, drag.location.x * 960 / w - 0.5)),
                y: min(539, max(0, drag.location.y * 540 / h - 0.5))))
            }
          ).accessibilityIdentifier("strikeZone")
        }
      }
    }.clipShape(RoundedRectangle(cornerRadius: 12))
  }

  private func guides(in size: CGSize) -> some View {
    let scale = size.width / 960
    func project(_ p: CGPoint) -> CGPoint {
      CGPoint(x: (p.x + 0.5) * scale, y: (p.y + 0.5) * scale)
    }
    let center = project(monitor.zoneCenter)
    let radius = CGFloat(StrikeMonitor.zoneRadius) * scale
    let zone = CGRect(x: center.x - radius, y: center.y - radius,
                      width: radius * 2, height: radius * 2)
    let origin = monitor.firstMark.map(project) ?? center
    let target = monitor.target.map(project) ?? CGPoint(
      x: center.x + monitor.direction * 340 * scale,
      y: center.y - (monitor.close ? 95 * scale : 0))
    return ZStack {
      if !monitor.marking {
        SetupLane(origin: origin, target: target, width: zone.width)
      }
      SetupBox(rect: zone, locked: monitor.update?.ball != nil)
      if monitor.firstMark != nil {
        Circle().fill(linen).frame(width: 9, height: 9).position(origin)
      }
      if monitor.target != nil {
        Circle().fill(accent).frame(width: 9, height: 9).position(target)
      }
      if let ball = monitor.update?.detected { ring(ball, in: size) }
    }.frame(width: size.width, height: size.height)
  }

  private func ring(_ ball: StrikeSample, in size: CGSize) -> some View {
    let diameter = max(20, ball.diameter * size.width / 960 + 9)
    return Circle().stroke(accent, lineWidth: 1.5).frame(width: diameter, height: diameter)
      .position(x: (ball.x + 0.5) * size.width / 960, y: (ball.y + 0.5) * size.height / 540)
  }

  private func scrubber(_ burst: StrikeCapture) -> some View {
    HStack {
      Button {
        monitor.index -= 1
      } label: {
        Image(systemName: "backward.frame.fill")
      }
      .disabled(monitor.index == 0).accessibilityLabel("Previous frame")
      Slider(
        value: Binding(get: { Double(monitor.index) }, set: { monitor.index = Int($0) }),
        in: 0...Double(max(1, burst.frames.count - 1)), step: 1
      ).disabled(burst.frames.count < 2).accessibilityLabel(monitor.close ? "Close frame" : "Strike frame")
      Button {
        monitor.index += 1
      } label: {
        Image(systemName: "forward.frame.fill")
      }
      .disabled(monitor.index >= burst.frames.count - 1).accessibilityLabel("Next frame")
      Text("\(monitor.index + 1) / \(burst.frames.count)").font(.caption.monospacedDigit())
    }.foregroundStyle(accent)
  }

  @ViewBuilder private func result(_ shot: StrikeAttempt) -> some View {
    Divider()
    Text(monitor.reviewing ? "Impact review" : "Attempt \(monitor.count) · Unscored")
      .font(.headline).foregroundStyle(linen)
    let count = max(0, shot.burst.samples.count - 1)
    if shot.burst.foam != nil {
      Text(count == 0 ? "Ball lost · No flight read" : "Foam · \(count) flight detections")
        .monospacedDigit()
      Text("Review only · No launch or carry estimate")
    } else {
      Text("\(count) airborne detections").monospacedDigit()
    }
    if !monitor.close && (shot.ballRefinements > 0 || (shot.club?.imageConfidence ?? 0) >= 0.85) {
      let ball = shot.ballRefinements > 0
      let head = (shot.club?.imageConfidence ?? 0) >= 0.85
      Text(ball && head ? "CNN · Ball and club" : (head ? "CNN · Club" : "CNN · Ball"))
        .font(.caption2.bold()).foregroundStyle(accent)
    }
    if let launch = shot.launch {
      Text(String(format: "%.1f mph", launch.mph)).font(.serif(27)).foregroundStyle(linen)
      Text(String(format: "%.1f° launch   %+.1f° direction", launch.elevation, launch.direction))
        .monospacedDigit()
      if let flight = shot.flight {
        Text(String(format: "%.0f yd estimated carry", flight.carryYards))
          .font(.subheadline.bold()).foregroundStyle(accent)
        TraceView(projection: flight, progress: 1, overhead: false, compact: true).frame(height: 58)
        Text(
          String(
            format: "%.0f yd %@", abs(flight.sideYards), flight.sideYards < 0 ? "left" : "right"))
      } else {
        Text("Spin estimate unavailable. No carry.")
        if monitor.close && shot.spin.rpm == nil {
          Text(shot.spin.reason).font(.caption2).foregroundStyle(caution)
        }
      }
      if let rpm = shot.spin.rpm, let axis = shot.spin.axisDegrees {
        if monitor.close { Text("Estimated spin").font(.caption.bold()) }
        Text(String(format: "%.0f rpm   %+.1f° axis", rpm, axis)).monospacedDigit()
        Text(shot.spin.reason).font(.caption2).foregroundStyle(caution)
      }
    } else if shot.burst.foam == nil {
      Text("No read").font(.serif(24)).foregroundStyle(caution)
      if monitor.close {
        Text("Check the mount, add light and keep early flight visible to the right.")
      } else {
        Text(
          count < 4
            ? "Need four clear positions after departure. Widen the view or add light."
            : "Flight was ambiguous. Check alignment, lighting and the mount.")
      }
    }
    if let head = shot.club {
      Text("Club estimates").font(.caption.bold()).foregroundStyle(clubColor)
      Text(String(format: "%.1f mph   %+.1f° path", head.speedMPS / 0.44704, head.pathDeg))
      if let face = head.faceDeg {
        Text(String(format: monitor.close ? "%+.1f° face angle" : "%+.1f° projected face", face))
        Text(String(format: "%+.1f° face to path", face - head.pathDeg))
      }
      if monitor.close {
        if let loft = head.loftDeg { Text(String(format: "%.1f° dynamic loft", loft)) }
        if let offset = head.lateralMM {
          Text(offsetLabel(offset, positive: "toe", negative: "heel"))
        } else {
          Text("Horizontal contact · No read")
        }
        if let height = head.heightMM {
          Text(offsetLabel(height, positive: "above center", negative: "below center"))
        }
        if let confidence = head.imageConfidence, (0...1).contains(confidence) {
          Text(String(format: "Club image confidence %.0f%%", confidence * 100)).font(.caption)
        }
      } else if let offset = head.lateralMM {
        Text(String(format: "%+.0f mm from edge center", offset))
      }
    } else if shot.burst.foam == nil {
      Text("Clubhead not resolved")
    }
    if monitor.reviewing {
      Button("Back to live") { monitor.resume() }.font(.headline).foregroundStyle(accent)
      if monitor.saveStatus.isEmpty {
        Button("Save burst to Files") { monitor.save() }.foregroundStyle(accent)
      }
      Text(shot.burst.foam != nil ? "Orange marks detected ball positions." : monitor.close
        ? "Orange tracks the ball. Blue tracks the club. Face and contact are estimates."
        : "Orange tracks the ball. Blue marks the club edge. Contact height is unknown.")
    } else {
      Button("Review frames") { monitor.review() }.font(.headline).foregroundStyle(accent)
    }
    if !monitor.saveStatus.isEmpty { Text(monitor.saveStatus).font(.caption) }
  }

  private func offsetLabel(_ value: Double, positive: String, negative: String) -> String {
    String(format: "%.1f mm %@", abs(value), value > 0 ? positive : (value < 0 ? negative : "center"))
  }
}
