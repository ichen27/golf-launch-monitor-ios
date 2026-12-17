import SwiftUI

/// Unscored cameras stay outside GameCamera and round history.
enum ImpactPilot: String, Identifiable {
  case strike, closeDriver, closeIron
  var id: String { rawValue }
}

/// The app stays portrait-locked. Only this camera surface rotates to match the
/// sensor so it can use the full width of the hitting area without a crop.
struct StrikeView: View {
  let lab: Bool
  let back: () -> Void
  @State private var equipment = false
  @State private var leaving = false
  @State private var returningToSetup = false
  let done: () -> Void
  @StateObject private var monitor: StrikeMonitor
  @StateObject private var assist = HandsFree()
  @Environment(\.scenePhase) private var scene

  init(pilot: ImpactPilot = .strike, lab: Bool = false, back: @escaping () -> Void, done: @escaping () -> Void) {
    self.lab = lab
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
              leave(returning: true)
            } label: {
              Label(lab ? "Shot Lab" : "Range", systemImage: "chevron.left")
            }.accessibilityIdentifier(monitor.close ? "returnToHorizontal" : "returnToSwing")
              .disabled(monitor.processing || monitor.keeping)
            Spacer()
            Text(monitor.watching ? (monitor.close ? "Trail impact" : "Lead side") : "Camera setup").font(.serif(20))
              .lineLimit(1).minimumScaleFactor(0.75)
            HandsFreeButton(assist: assist)
            Text("UNSCORED").foregroundStyle(accent).font(.caption2.bold())
            Spacer()
            Button("Done") {
              leave(returning: false)
            }.disabled(monitor.processing || monitor.keeping)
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
        VStack(spacing: 8) {
          ScrollView {
            VStack(alignment: .leading, spacing: 8) {
              if !monitor.reviewing {
                if monitor.watching { liveTools } else { setup }
              }
              if monitor.close && !monitor.useFoam && TrailFit.current == nil {
                Text("Impact calibration missing. Launch only.").foregroundStyle(caution)
              }
              if monitor.reviewing || monitor.watching, let attempt = monitor.attempt {
                result(attempt)
              }
            }.frame(maxWidth: .infinity, alignment: .leading)
              .font(.footnote).foregroundStyle(quiet)
          }.scrollBounceBehavior(.basedOnSize)
          if !monitor.reviewing {
            if monitor.status != nil {
              Button("Retry camera") { monitor.start() }.buttonStyle(GoButton())
            } else if monitor.saveFailed {
              Button("Retry save") { monitor.save() }.buttonStyle(GoButton())
            } else if monitor.watching {
              Button("Camera setup") { monitor.setWatching(false) }
                .frame(minHeight: 44).disabled(monitor.processing)
            } else {
              Button(lab ? "Start Shot Lab" : "Start Range") {
                equipment = false
                monitor.setWatching(true)
              }.buttonStyle(GoButton()).disabled(!monitor.canStart)
                .accessibilityIdentifier("startImpact")
            }
          }
        }.padding(14).frame(width: min(278, geometry.size.height * 0.37)).surface()
      }
      .padding(12).frame(width: geometry.size.height, height: geometry.size.width)
      .handsFree(assist, active: !monitor.reviewing && !leaving && monitor.status == nil,
        canSelect: monitor.canSelectClub, club: monitor.club, ready: monitor.ready) { name in
          monitor.selectClub(name)
        }
      .rotationEffect(.degrees(90))
      .position(x: geometry.size.width / 2, y: geometry.size.height / 2)
    }.background(backdrop).foregroundStyle(linen).tint(accent)
      .confirmationDialog("Leave without saving the last burst?", isPresented: $leaving,
        titleVisibility: .visible) {
          Button("Save burst") { monitor.save() }
          Button("Discard and leave", role: .destructive) { exitCamera() }
          Button("Cancel", role: .cancel) {}
        }
      .onChange(of: monitor.attempt?.burst.id) { _, id in
        guard let id, scene == .active, monitor.watching, !monitor.reviewing, !leaving,
          monitor.status == nil, let shot = monitor.attempt else { return }
        if let flight = shot.flight {
          assist.result(id: id, carry: flight.carryYards, side: flight.sideYards)
        } else if shot.burst.foam == nil && shot.launch == nil {
          assist.noRead(id)
        }
      }
      .onChange(of: scene, initial: true) { _, phase in
        if phase == .active { monitor.start() } else { monitor.stop() }
      }
      .onChange(of: scene == .active && !monitor.reviewing && monitor.status == nil, initial: true) {
        _, active in UIApplication.shared.isIdleTimerDisabled = active
      }
      .onDisappear {
        UIApplication.shared.isIdleTimerDisabled = false
        monitor.stop()
      }
  }

  private func leave(returning: Bool) {
    returningToSetup = returning
    if monitor.unsaved {
      monitor.setWatching(false)
      leaving = true
    } else {
      exitCamera()
    }
  }

  private func exitCamera() {
    monitor.stop()
    if returningToSetup { back() } else { done() }
  }

  private var clubLabel: String { monitor.club.isEmpty ? "Choose club" : monitor.club }

  @ViewBuilder private var club: some View {
    if monitor.close {
      HStack(spacing: 4) {
        Text(monitor.club).accessibilityIdentifier("closeClub")
        Menu {
          ForEach(StrikeMonitor.closeClubs, id: \.self) { name in
            Button(name) { monitor.selectClub(name) }
          }
        } label: {
          Image(systemName: "chevron.up.chevron.down").frame(width: 36, height: 40)
        }.accessibilityLabel("Change impact club").accessibilityIdentifier("impactClub")
          .disabled(!monitor.canSelectClub)
      }
    } else {
      Menu {
        ForEach(ClubBag.groups.reversed(), id: \.title) { group in
          Menu(group.title) {
            ForEach(group.clubs, id: \.self) { name in
              Button(name) { monitor.selectClub(name) }
            }
          }
        }
        Button("Clear club") { monitor.selectClub("") }
      } label: {
        Label(clubLabel, systemImage: "figure.golf").lineLimit(1).minimumScaleFactor(0.7)
      }.accessibilityIdentifier("impactClub")
        .disabled(!monitor.canSelectClub)
    }
  }

  private var setup: some View {
    VStack(alignment: .leading, spacing: 6) {
      SetupBallPicker(useFoam: $monitor.useFoam)
        .accessibilityIdentifier("strikeBall")
      HStack {
        if monitor.close {
          club
        } else {
          Button { monitor.turn() } label: {
            Label("Target", systemImage: monitor.direction > 0 ? "arrow.right" : "arrow.left")
          }.accessibilityIdentifier("strikeDirection")
        }
        Spacer()
        Button(monitor.marking ? "Cancel" : monitor.target == nil ? "Mark aim" : "Clear aim") {
          monitor.toggleAim()
        }.frame(minHeight: 42).accessibilityIdentifier("strikeAim")
      }.font(.subheadline.bold()).foregroundStyle(accent)
      HStack {
        if !monitor.close { club }
        Spacer()
        Button { equipment.toggle() } label: {
          Label("Setup", systemImage: "slider.horizontal.3")
        }.accessibilityLabel("Equipment and help").accessibilityIdentifier("impactEquipment")
      }.font(.subheadline.bold()).frame(minHeight: 36)
      if equipment {
        if monitor.close {
          Text("Lens 120 cm · Fixed mount").foregroundStyle(linen)
        } else {
          Stepper("Lens \(monitor.lensCM) cm", value: $monitor.lensCM, in: 50...250)
            .accessibilityIdentifier("impactLensHeight")
        }
        Stepper("Tee \(monitor.teeMM) mm", value: $monitor.teeMM, in: 0...60)
          .accessibilityIdentifier("impactTeeHeight")
        Text("Measure the lens above the mat. Enter 0 mm when the ball rests on the mat.")
      }
      cameraReadout
      Toggle("Save every burst", isOn: $monitor.autoSave).font(.caption.bold())
        .foregroundStyle(linen).accessibilityIdentifier("impactAutosave")
      Text(monitor.autoSave ? "Includes no-reads · Up to 27 MB each"
        : "Only the latest burst stays in memory. Save before the next swing.")
        .font(.caption2).foregroundStyle(monitor.autoSave ? quiet : caution)
      if monitor.useFoam {
        Text("Foam · Detection and replay only").foregroundStyle(accent).fontWeight(.semibold)
      }
      if equipment {
        Divider()
        Text("Drag the box onto the mat. Mark two floor points toward the target. You can start on an empty mat.")
        if monitor.close {
          Text("Target right. Lens 10 cm back, 75 cm right and 1.20 m high. Turn the top edge left.")
          Text("Aim 16 cm past the ball and 17 cm up. Set 19.12° forward from square and 52.38° down.")
        } else {
          Text("Mount across from the golfer, clear of the swing and shot. Turn the top edge left and tilt down about 58° in bright light.")
          Text("Keep the long edge parallel to the target. Leave two thirds of the view for flight.")
          if !monitor.useFoam {
            Toggle("Asymmetric dots", isOn: $monitor.opticalEnabled).font(.caption.bold())
            if monitor.opticalEnabled {
              Text("Use irregular dots only. Lines and repeating marks can give false spin.")
                .foregroundStyle(caution)
            }
          }
        }
      }
    }
  }

  @ViewBuilder private var cameraReadout: some View {
    if let state = monitor.update {
      if !equipment || monitor.watching {
        Text("Lens \(monitor.lensCM) cm · Tee \(monitor.teeMM) mm").font(.caption)
      }
      if let ball = state.detected, let estimate = monitor.ground?.lensEstimateCM(ball),
        abs(estimate - Double(monitor.lensCM)) > Double(monitor.lensCM) * 0.18 {
        Text("Ball size suggests a different height. Check the lens and tee.")
          .foregroundStyle(caution).font(.caption)
      }
      Text(String(format: "%d fps · %.0f° down · %+.1f° roll", monitor.rate, state.tilt, state.roll))
        .font(.caption.monospacedDigit()).minimumScaleFactor(0.75).lineLimit(1)
      if state.exposure > 0 {
        Text(String(format: "Shutter 1/%.0f s", 1 / state.exposure))
          .font(.caption.monospacedDigit())
          .foregroundStyle(!monitor.useFoam && state.exposure > 1.0 / 4000 ? caution : quiet)
      }
    }
  }

  @ViewBuilder private var liveTools: some View {
    HStack {
      club
      Spacer()
      Text(monitor.useFoam ? "Foam" : "Regulation").font(.caption)
    }.font(.subheadline.bold()).foregroundStyle(linen)
    Button { monitor.keepHistory() } label: {
      Label("Keep last 6s", systemImage: "gobackward").frame(minHeight: 40)
    }.disabled(monitor.keeping || monitor.historyError != nil)
      .accessibilityIdentifier("impactKeepRecent")
    if let error = monitor.historyError {
      Text(error).foregroundStyle(caution)
    } else if !monitor.historyStatus.isEmpty {
      Text(monitor.historyStatus).foregroundStyle(linen)
    }
    if !monitor.saveStatus.isEmpty {
      Text(monitor.saveStatus).foregroundStyle(monitor.saveFailed ? caution : accent)
    } else if !monitor.autoSave, monitor.attempt != nil {
      Button("Save burst before next swing") { monitor.save() }
        .disabled(monitor.processing).foregroundStyle(caution)
    } else {
      Text(monitor.autoSave ? "Saving every burst" : "Automatic saving off")
    }
    cameraReadout
  }

  private var preview: some View {
    Color.black.aspectRatio(16.0 / 9, contentMode: .fit).overlay {
      GeometryReader { box in
        let w = box.size.width
        let h = box.size.height
        if monitor.reviewing, let attempt = monitor.attempt {
          if let image = attempt.image(at: monitor.index) {
            Image(decorative: image, scale: 1).resizable()
            ImpactTracer(attempt: attempt, index: monitor.index)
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
              guard !monitor.watching, monitor.preview != nil, w > 0, h > 0 else { return }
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
    let start = monitor.firstMark.map(project)
    let end = monitor.target.map(project)
    let detected = monitor.update?.detected
    return ZStack {
      if let ground = monitor.ground {
        GroundOverlay(guide: ground.following(detected), portrait: false,
          locked: detected != nil && monitor.update?.placementError == nil,
          surface: monitor.surface)
        if !monitor.marking {
          SurfaceLabel(found: monitor.surface.visible).padding(10)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
      }
      if let start {
        if let end {
          Path { line in line.move(to: start); line.addLine(to: end) }
            .stroke(accent, lineWidth: 2)
          Text("2").font(.caption.bold()).foregroundStyle(ink)
            .frame(width: 22, height: 22).background(accent, in: Circle()).position(end)
        }
        Text("1").font(.caption.bold()).foregroundStyle(ink)
          .frame(width: 22, height: 22).background(accent, in: Circle()).position(start)
      }
      if let ball = detected { ring(ball, in: size) }
      if let head = monitor.update?.clubEdge {
        Circle().stroke(clubColor, lineWidth: 2).frame(width: 14, height: 14)
          .position(project(CGPoint(x: head.x, y: head.y)))
      }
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
    if let club = shot.burst.club, !club.isEmpty, club != monitor.club {
      Text("Captured with \(club)")
    }
    if !monitor.reviewing { ImpactThumbnail(attempt: shot) }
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
      if monitor.saveStatus.isEmpty || monitor.saveFailed {
        Button("Save burst to Files") { monitor.save() }.foregroundStyle(accent)
      }
      Text("Orange tracks the ball. Blue marks the clubhead. White shows the shaft when visible.")
    } else {
      Button("Review frames") { monitor.review() }.font(.headline).foregroundStyle(accent)
        .disabled(monitor.processing)
    }
    if monitor.reviewing && !monitor.saveStatus.isEmpty { Text(monitor.saveStatus).font(.caption) }
  }

  private func offsetLabel(_ value: Double, positive: String, negative: String) -> String {
    String(format: "%.1f mm %@", abs(value), value > 0 ? positive : (value < 0 ? negative : "center"))
  }
}
