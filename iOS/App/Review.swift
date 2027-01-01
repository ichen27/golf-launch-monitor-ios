import AVKit
import SwiftUI

struct ExposureControl: View {
  @ObservedObject var state: Session
  let info: CaptureInfo

  var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      Text("Exposure limit").font(.footnote.bold())
      Picker("Exposure limit", selection: $state.exposureLimit) {
        ForEach(ExposureLimit.allCases, id: \.self) { limit in
          Text(limit.label).tag(limit)
        }
      }.pickerStyle(.segmented).disabled(state.phase != .setup)
      Text(info.exposureSummary).monospacedDigit()
      if let applied = info.exposureLimit, applied != state.exposureLimit {
        Text("Limit unavailable. Camera is using \(applied.label).").foregroundStyle(caution)
      } else if info.lightWarning {
        Text(state.exposureLimit == .auto ? "Too dark. Add light around the ball."
          : "Too dark. Add light or switch to Auto.").foregroundStyle(caution)
      } else if info.slowShutter && state.exposureLimit == .auto {
        Text("Try 2 ms to reduce blur, or 1 ms in bright light.").foregroundStyle(caution)
      } else {
        Text("If the ball looks dark, add light or switch to Auto.")
      }
    }.font(.footnote)
  }
}

struct Heights: View {
  @State private var mat: Calibration?
  @State private var outlineStatus = ""
  private var suggested: Double? {
    guard let mat, state.canStartTracking else { return nil }
    return state.calibration.clearance(above: mat)
  }

  @ObservedObject var state: Session
  @Environment(\.dismiss) var dismiss
  private var lensHeight: Binding<Double> {
    Binding(get: { state.calibration.height }, set: applyManualHeight)
  }
  private func applyManualHeight(_ meters: Double) {
    guard !state.demo, state.phase == .setup, !state.trailStereoBlocking else { return }
    state.useTrailManualHeight(meters)
    let feet = max(0.33, meters / PortraitLensHeight.metersPerFoot)
    SideLensHeight(String(format: "%.3f", feet), position: .trail)?.save(.trail)
  }
  var body: some View {
    NavigationStack {
      Form {
        Section("Measured from the mat") {
          if state.trailStereoState == .verified {
            Text("\(state.trailSourceName) height is active. Changing the lens height switches to manual setup.")
              .font(.footnote)
          }
          Stepper(
            String(format: "Lens center   %.0f cm", state.calibration.height * 100),
            value: lensHeight, in: 0.1...1.6, step: 0.01)
          Slider(value: lensHeight, in: 0.1...1.6, step: 0.01)
          Stepper(
            String(format: "Under the ball   %.0f mm", state.calibration.tee * 1000),
            value: Binding(get: { Int((state.calibration.tee * 1000).rounded()) },
              set: { state.applyTee($0, club: state.reference.club) }),
            in: Calibration.teeRangeMM)
          Text(
            "Use zero on the mat. Measure to the bottom of a teed ball. Height errors change the speed estimate."
          ).font(.footnote)
        }.listRowBackground(panel)
        if let info = state.format, !info.demo {
          if state.phase == .setup {
            Section("Automatic capture") {
              Toggle("Sound assist · experimental", isOn: Binding(
                get: { state.soundAssist }, set: { state.setSoundAssist($0) }))
              Text("Use a sharp sound with movement near the ball. No audio is saved.").font(.footnote)
              Text("Automatic miss logging").font(.subheadline.bold())
              Text("While watching, Dimple keeps a local timeline of the ball zone and short silent clips of possible misses. Older diagnostics rotate out. They never count as shots.").font(.footnote)
            }.listRowBackground(panel)
            if state.calibration.foam == nil, info.width == 1920, info.height == 1080 {
              Section("Check height from ball size") {
                Text("Set tee height first. Leave a white regulation ball still in the zone. Confirm the estimate against a ruler before use.").font(.footnote)
                Button("Measure ball outline") {
                  if let height = state.estimateLensHeight(), (0.1...1.6).contains(height) {
                    applyManualHeight(height)
                    outlineStatus = String(format: "Applied %.1f cm from the ball outline.", height * 100)
                  } else {
                    outlineStatus = "No clear outline. Height unchanged."
                  }
                }.disabled(!state.canStartTracking || state.sweeping)
                if !outlineStatus.isEmpty { Text(outlineStatus).font(.footnote) }
              }.listRowBackground(panel)
            }
            Section("Estimate tee height") {
              if mat == nil {
                Text("Place the ball on the mat at the tee spot and wait for detection.")
                Button("Mark ball on mat") {
                  var reference = state.calibration
                  reference.tee = 0
                  mat = reference
                }.disabled(!state.canStartTracking)
              } else {
                Text("Tee up the same ball directly above the mark. Keep the phone fixed. Moving the ball toward or away from the camera changes the estimate.")
                if let lift = suggested {
                  Button(String(format: "Use estimate · %.0f mm", lift * 1000)) {
                    state.applyTee(Int((lift * 1000).rounded()), club: state.reference.club)
                    mat = nil
                  }
                } else {
                  Text("Waiting for a raised ball above the mark…").foregroundStyle(.secondary)
                }
                Button("Clear mat mark") { mat = nil }
              }
              Button("Reset to ground") {
                state.applyTee(0, club: state.reference.club)
                mat = nil
              }
            }.listRowBackground(panel)
          }
          Section("Sensor timing") {
            ExposureControl(state: state, info: info).disabled(state.sweeping)
            if state.phase == .setup {
              Text("Keep the phone still. Slide a rigid upright dark edge across the middle third of a bright plain background, back and forth for six seconds. Keep the angle fixed. A consistent sweep replaces the value below.").font(.footnote)
              Button(state.sweeping ? "Cancel sweep" : "Measure row timing · experimental") {
                if state.sweeping { state.cancelSweep() } else { state.beginSweep() }
              }
              if !state.timingMessage.isEmpty { Text(state.timingMessage) }
            }
            Stepper(
              String(format: "Row readout   %+.2f ms", state.calibration.readout * 1000),
              value: $state.calibration.readout, in: -info.readoutLimit...info.readoutLimit,
              step: 0.00005).disabled(state.sweeping)
            Text(
              "Only enter a measured full-frame scan time for this camera and format. Zero turns correction off. Exposure is a separate setting."
            )
            .font(.footnote)
            Button("Clear timing correction") { state.cancelSweep(); state.calibration.readout = 0 }
          }.listRowBackground(panel)
        }
      }.reviewSurface().onDisappear {
        state.cancelSweep()
        if let info = state.format, !info.demo {
          UserDefaults.standard.set(state.calibration.readout, forKey: info.timingKey)
        }
      }.navigationTitle("Lens and tee").navigationBarTitleDisplayMode(.inline).toolbar {
        Button("Done") { dismiss() }
      }
    }
  }
}

struct Help: View {
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      Form {
        Section("1   Position") {
          Text(
            "Looking downrange for right-handed play, start 1.77 m behind the ball and 57 cm right. The closer position is 1.65 m back and 60 cm right. Keep the stand inside your bay, clear of the swing and shot. Turn the top edge left, frame the mat and early flight, then enter the distance from the mat to the rear lens in decimal feet. Check the saved height whenever the stand moves."
          )
        }.listRowBackground(panel)
        Section("2   Calibrate") {
          Text(
            "Tap the hitting spot or drag the box over it. You can leave it empty. For a tee, open the equipment row and enter the gap under the ball in Lens / tee. Tap Align target. For Mat edge, mark a line parallel to the target, near to far. For Screen edge, mark the level lower hem from left to right. The screen must face squarely down the target line. Drag either point to adjust."
          )
          Text(
            "For steadier aim, spread the points farther apart. The manual recorder can still save a clip. Check both markers after every move. Tilt sensing cannot detect every rotation or translation."
          )
        }.listRowBackground(panel)
        Section("3   Capture") {
          Text(
            "Tap Start. Place one ball in the box, clear of yellow stripes. Wait for Ready, then swing. Keep the phone fixed. Use Shot delay in setup or the round menu to allow time to walk back. Play now skips the countdown once. When the camera reappears, place the next ball inside the box. Use the camera button to check placement while ready. In course play, accept the result or take a mulligan first."
          )
          Text(
            "On Mac or in replay mode, choose Play example swing. Preview controls opens the manual recorder for an eight-second clip. Videos stay on the device without audio. Dotted replays show optical spin. Try Outdoor iron for a spin estimate. Camera results need validation against a reference device."
          )
        }.listRowBackground(panel)
        Section("4   Ball and spin") {
          Text(
            "Choose Regulation or Foam on the camera setup screen. In the manual recorder, tap the ball profile next to Align shot. The replay menu includes a plain and a dotted foam iron shot. For live spin, use bright light, a white ball with bold dark dots and 1080p at 240 fps. For regulation balls, Dimple uses optical rotation when supported. Otherwise it can estimate spin from similar launches and adjust for strike location when both contact estimates are reliable."
          )
        }.listRowBackground(panel)
      }.reviewSurface().navigationTitle("Quick guide").navigationBarTitleDisplayMode(.inline)
        .toolbar {
          Button("Done") { dismiss() }
        }
    }
  }
}

struct ShotEditor: View {
  @ObservedObject var state: Session
  @State var shot: Shot
  private func refreshImpact() {
    guard let portrait, let result = PortraitAnalysis.saved(portrait) else { return }
    portraitImpact = shot.sharedImpact?.selected == nil
      ? .portrait(result, club: portrait.club) : ImpactReading.saved(shot)
  }

  private func frameSummary(_ analysis: Analysis) -> String {
    // Burst tracking lives in the frame archive. Its fps comes from the sample times.
    let burst = shot.impactCamera != nil
    var fields = ["\(analysis.times.count) frames"]
    if !burst { fields.append("\(analysis.track.count) tracked") }
    let fps = shot.capture.fps
    if fps > 0 {
      let gaps = zip(analysis.times, analysis.times.dropFirst()).filter {
        $1 - $0 > 1.5 / Double(fps)
      }.count
      fields.append(gaps == 1 ? "1 timing gap" : "\(gaps) timing gaps")
      fields.append(burst ? "\(fps) fps" : "\(fps) fps requested")
    }
    return fields.joined(separator: " · ")
  }

  @State private var portrait: FullSwingClip?
  @State private var portraitImpact: ImpactReading?
  @State private var showPortrait = false
  var onSave: ((Shot) -> Void)? = nil
  @State var error: String?
  @State var replay = false
  @State private var courseReplay = false
  @State var share = false
  @State var inspect = false
  @State var flight = false
  @Environment(\.dismiss) var dismiss
  var body: some View {
    NavigationStack {
      Form {
        Section {
          HStack(spacing: 10) {
            if let camera = shot.impactCamera {
              if camera.usesBurst && shot.portraitClipID == nil {
                NavigationLink {
                  ImpactHistory(golferID: state.golferID)
                } label: {
                  Label("Saved impacts", systemImage: "photo.stack")
                }
              }
            } else {
              Button {
                replay = true
              } label: {
                Label(shot.virtual ? "Watch flight" : "Replay swing", systemImage: "play.fill")
              }.disabled(!shot.hasMovie).accessibilityIdentifier("watchVideo")
            }
            if shot.game != nil && GolfRuntime.available() {
              Button {
                courseReplay = true
              } label: {
                Label("Course replay", systemImage: "flag.checkered")
              }.accessibilityIdentifier("detailCourseReplay")
            }
            if shot.impactCamera == nil, shot.portraitClipID == nil, shot.hasMovie,
              let a = shot.analysis, a.times.count > 1
            {
              Button {
                inspect = true
              } label: {
                Label("Frames", systemImage: "film")
              }.accessibilityIdentifier("frames")
            }
            Spacer(minLength: 0)
            Button {
              do {
                try state.update(shot)
                share = true
              } catch { self.error = error.localizedDescription }
            } label: {
              Label("Export shot", systemImage: "square.and.arrow.up").labelStyle(.iconOnly)
            }
          }.buttonStyle(ToolButton()).lineLimit(1).minimumScaleFactor(0.68)
          SwingReviewButton(mount: shot.capture.stereo, live3D: shot.analysis?.live3D) { try .saved(shot) }
          if shot.virtual {
            Text("Simulated flight video · no camera footage").font(.caption).foregroundStyle(quiet)
          }
          if shot.impactCamera == nil && !shot.hasMovie {
            Text("Video unavailable").foregroundStyle(caution)
          }
        }.listRowBackground(panel)
        if shot.impactCamera == nil && shot.portraitClipID != nil {
          if let data = portraitImpact ?? ImpactReading.saved(shot) {
            ImpactDiagram(data: data).listRowInsets(EdgeInsets()).listRowBackground(panel)
          }
          Section("Behind · Swing estimates") {
            if let portrait {
              Button {
                showPortrait = true
              } label: {
                Label("Review portrait estimates", systemImage: "person.fill.viewfinder")
              }.accessibilityIdentifier("reviewPortraitEstimates")
              Text(portrait.summary).font(.footnote)
              Text(
                "Review and replay use the latest analysis. The saved game keeps its original launch."
              )
              .font(.footnote).foregroundStyle(quiet)
            } else {
              Text("Portrait capture details unavailable.").foregroundStyle(quiet)
            }
          }.listRowBackground(panel)
        } else if shot.supportsClubReplay, let launch = shot.analysis?.launch {
          ClubReview(shot: shot, launch: launch).id(shot.id)
        } else if let data = ImpactReading.saved(shot) {
          ImpactDiagram(data: data).listRowInsets(EdgeInsets()).listRowBackground(panel)
        }
        if let impact = shot.sharedImpact {
          Section { ImpactComparison(impact: impact) }.listRowBackground(panel)
        }
        if let game = shot.game { GameMetrics(stroke: game) }
        if let projected = shot.rangeFlight, shot.game == nil {
          Section("Still-air estimate") {
            ProjectionCard(projection: projected) { flight = true }
          }.listRowBackground(panel)
        }
        if let projected = shot.analysis?.regulationProjection {
          Section("Foam at Home · Simulated regulation ball") {
            ProjectionCard(projection: projected) { flight = true }
            if projected.usesLegacyTranslation {
              Text("Archived foam conversion · excluded from new scores.")
                .font(.caption).foregroundStyle(.secondary)
            } else {
              Text("Experimental · \(shot.analysis?.projectionClub ?? shot.reference.club) · Tracked angles and simulated impact. Assumes centered contact.")
                .font(.caption).foregroundStyle(.secondary)
            }
          }.listRowBackground(panel)
        }
        if !shot.virtual && shot.portraitClipID == nil {
          Section(
            (shot.capture.demo ? "Simulated · " : "") + shot.calibration.ballName + " · "
              + shot.status
          ) {
            if let result = shot.analysis?.launch {
              HStack {
                Reading(
                  label: "Ball speed", value: String(format: "%.1f", result.mph), unit: "mph",
                  highlight: true)
                Reading(label: "Launch", value: String(format: "%.1f", result.elevation), unit: "°")
                Reading(
                  label: "Direction", value: String(format: "%+.1f", result.direction), unit: "°")
              }
            }
            if let selected = shot.sharedImpact?.selected, shot.analysis?.launch != nil {
              SpinSummary(reading: SpinReading(source: .estimated, rpm: selected.prediction.rpm,
                axisDegrees: selected.prediction.axis, reason: "Shared impact estimate used for flight."))
            } else if let spin = shot.analysis?.spin, shot.analysis?.launch != nil {
              SpinSummary(reading: spin)
            }
            if let a = shot.analysis {
              if let name = a.detectorName {
                Text("Analysis · \(name)").font(.footnote)
              }
              if a.specializedTrack == false {
                Text("Angled network requested · standard tracking or driver recovery used.").font(.footnote)
              }
              if shot.impactCamera == nil && a.priorSpin != nil && a.horizontalDelivery == nil {
                Text("Experimental club-based spin estimate").font(.footnote)
              }
              if shot.rangeFlight?.modelVersion == StudyFlight.version {
                Text("Experimental virtual range flight profile").font(.footnote)
              }
              if a.driverRecovery == true, a.launch != nil {
                if let first = a.originalDriverLaunch {
                  Text(String(format: "Initial fit · %.1f mph · replaced after tracking the ball streak",
                    first.mph)).font(.footnote)
                } else {
                  Text("Recovered from the ball streak after a missed read.").font(.footnote)
                }
              }
              if a.departureConfirmedAt != nil, a.launch != nil {
                if let late = a.replacedTrailLaunch {
                  Text(String(format: "Tracked the ball leaving the mat. Replaced a later %.1f mph reading.",
                    late.mph)).font(.footnote)
                } else {
                  Text("Recovered the launch by matching the early ball track to motion in the video.")
                    .font(.footnote)
                }
              }
              if let count = a.rotationWindows, let strong = a.strongRotationWindows {
                Text("Rotation · \(strong) of \(count) windows had strong texture matches")
                  .font(.footnote)
              }
              if let check = a.contrastCheck {
                Text(String(format: "Contrast check · %.1f mph · %.1f° up · %+.1f° right",
                  check.mph, check.elevation, check.direction)).font(.footnote)
                Text(a.contrastAssessment).font(.footnote).foregroundStyle(.secondary)
              }
              Text(frameSummary(a)).font(.footnote)
            }

          }.listRowBackground(panel)
        }
        if let foam = shot.calibration.foam {
          Section("Foam practice") {
            Text(foam.summary)
            if shot.analysis?.regulationProjection == nil {
              Text("Launch only. No regulation carry or score for this shot.").font(
                .footnote)
            }
          }.listRowBackground(panel)
        }
        if !shot.capture.demo {
          Section("Capture conditions") {
            if let source = shot.sourceSignal { Text(source.rawValue) }
            if shot.impactCamera != nil && shot.capture.iso <= 0 {
              if shot.capture.exposure > 0 {
                Text(String(format: "Exposure · %.3f ms", shot.capture.exposure * 1000))
              }
            } else {
              Text(shot.capture.exposureSummary)
            }
            if let limit = shot.capture.exposureLimit {
              Text("Exposure limit · \(limit.label)")
            }
            if let camera = shot.impactCamera {
              Text(camera.label)
            } else if shot.portraitClipID == nil {
              Text(String(format: "%+.2f ms row readout", shot.calibration.readout * 1000))
            } else if let seconds = portrait?.configuredReadoutSeconds {
              Text(String(format: "%+.2f ms portrait readout", seconds * 1000))
            } else {
              Text("Portrait timing unmeasured").foregroundStyle(caution)
            }
            if shot.capture.lightWarning {
              Text("Low light. Check that the ball is visible.").foregroundStyle(caution)
            }
            if shot.capture.slowShutter {
              Text("Long exposure. Review the ball streak before relying on this shot.")
                .foregroundStyle(caution)
            }
          }.listRowBackground(panel)
          Section("Shot details") {
            TextField("Player code", text: $shot.reference.player)
            TextField("Verified club", text: $shot.reference.club)
            TextField("Ball type", text: $shot.reference.ballType)
            picker("Location", $shot.reference.environment, ["Indoor", "Outdoor"])
            picker("Outcome", $shot.reference.outcome, ["Strike", "Miss", "No read", "Practice"])
          }.listRowBackground(panel)
          Section("TrackMan reference · optional") {
            TextField("Matching shot ID", text: $shot.reference.monitorID)
            picker("Normalized", $shot.reference.normalization, ["Unknown", "Yes", "No"])
            TextField("Ball speed (mph)", text: $shot.reference.speed)
            TextField("Launch angle (°)", text: $shot.reference.elevation)
            TextField("Direction (° right positive)", text: $shot.reference.direction)
            picker("Spin source", $shot.reference.spinSource, ["Unknown", "Measured", "Estimated"])
            TextField("Spin (rpm)", text: $shot.reference.rpm)
            TextField("Spin axis (°)", text: $shot.reference.axis)
          }.listRowBackground(panel).autocorrectionDisabled()
        }
      }.reviewSurface().navigationTitle(
        shot.virtual ? "Simulated shot" : shot.capture.demo ? "Replay results" : "Shot review"
      )
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .confirmationAction) {
          Button("Save") {
            do {
              try state.update(shot)
              onSave?(shot)
              dismiss()
            } catch { self.error = error.localizedDescription }
          }.accessibilityIdentifier("save")
        }
      }.interactiveDismissDisabled()
      .alert(
        "Check shot", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })
      ) {
        Button("OK") {}
      } message: {
        Text(error ?? "")
      }
      .task {
        guard shot.impactCamera == nil else { return }
        if shot.portraitClipID != nil {
          portrait = shot.loadPortraitClip()
          refreshImpact()
          return
        }
        // An interrupted export can be reconstructed from the archived trace.
        guard shot.virtual, !shot.hasMovie, let game = shot.game,
          let map = state.rounds.first(where: { $0.id == shot.roundID })?.map
        else { return }
        do {
          try game.validate(for: map)
          try await FlightMovie.write(game, to: shot.movie)
          shot.error = nil
          try state.update(shot)
        } catch { self.error = error.localizedDescription }
      }
      .sheet(isPresented: $showPortrait, onDismiss: refreshImpact) {
        if let portrait { PortraitReview(clip: portrait) }
      }
      .sheet(isPresented: $share) {
        let extra = portrait.map { [$0.sidecar, PortraitAnalysis.savedURL($0)] } ?? []
        let files = shot.impactCamera == nil ? [shot.metadata, shot.movie] + extra : [shot.metadata]
        Share(
          urls: files.filter {
            FileManager.default.fileExists(atPath: $0.path)
          })
      }
      .sheet(isPresented: $flight) {
        if let p = shot.analysis?.regulationProjection ?? shot.rangeFlight {
          FlightView(projection: p, foam: shot.calibration.foam != nil,
            cameraRelative: shot.capture.cameraRelative == true)
        }
      }
      .sheet(isPresented: $inspect) {
        if let a = shot.analysis { Inspection(shot: shot, analysis: a) }
      }
      .fullScreenCover(isPresented: $courseReplay) { CourseReplay(shot: shot) }
      .fullScreenCover(isPresented: $replay) { ShotReplay(shot: shot) }
    }
  }
  func picker(_ title: String, _ value: Binding<String>, _ choices: [String]) -> some View {
    Picker(title, selection: value) { ForEach(choices, id: \.self) { Text($0) } }
  }
}

struct PlayerView: View {
  @Environment(\.dismiss) private var dismiss
  @State private var player: AVPlayer
  let rate: Float
  init(url: URL, rate: Float) {
    self.rate = rate
    _player = State(initialValue: AVPlayer(url: url))
  }
  var body: some View {
    NavigationStack {
      VideoPlayer(player: player).onAppear { player.playImmediately(atRate: rate) }.onDisappear {
        player.pause()
      }.navigationTitle(rate == 1 ? "Simulated flight" : "Swing replay")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { dismiss() }.accessibilityIdentifier("closeVideo") }
    }
  }
}
struct Share: UIViewControllerRepresentable {
  let urls: [URL]
  func makeUIViewController(context: Context) -> UIActivityViewController {
    UIActivityViewController(activityItems: urls, applicationActivities: nil)
  }
  func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}

struct Inspection: View {
  let shot: Shot
  let analysis: Analysis
  @State var index = 0.0
  @State private var club: ClubReplay?
  @State private var displayedTime: Double?
  @State var frame: CGImage?
  @State var failed = false
  @Environment(\.dismiss) var dismiss
  var body: some View {
    let i = Int(index)
    let time = analysis.times[i]
    VStack(spacing: 6) {
      HStack {
        Text("Frame \(i+1) of \(analysis.times.count)").bold()
        Spacer()
        Text(String(format: "%.1f ms", time * 1000)).monospacedDigit().foregroundStyle(quiet)
        Spacer()
        Button("Done") { dismiss() }.tint(accent)
      }
      GeometryReader { geo in
        let scale = min(geo.size.width / 960, geo.size.height / 540)
        ZStack {
          if let frame {
            Image(decorative: frame, scale: 1).resizable()
            if let trace = CameraTrace(analysis, setup: shot.calibration, fps: shot.capture.fps,
                                       includeUnfitted: true) {
              TrackingOverlay(trace: trace, club: club, time: displayedTime ?? time)
            } else {
              Canvas { ctx, _ in
                for d in analysis.track where d.time <= time + 0.5 / Double(shot.capture.fps) {
                  let current = abs(d.time - time) < 0.5 / Double(shot.capture.fps)
                  let r = current ? max(6, (d.diameter / 2 + 4) * scale) : 2.0
                  let rect = CGRect(
                    x: (d.pixel.x + 0.5) * scale - r, y: (d.pixel.y + 0.5) * scale - r,
                    width: 2 * r,
                    height: 2 * r)
                  ctx.stroke(Path(ellipseIn: rect), with: .color(.black), lineWidth: 4)
                  ctx.stroke(Path(ellipseIn: rect), with: .color(accent), lineWidth: 2)
                }
              }
            }
          } else if failed {
            Text("Frame unavailable")
          } else {
            ProgressView()
          }
        }.frame(width: 960 * scale, height: 540 * scale).position(
          x: geo.size.width / 2, y: geo.size.height / 2)
      }
      HStack {
        Button {
          index = max(0, index - 1)
        } label: {
          Image(systemName: "backward.frame.fill")
        }.accessibilityLabel("Previous frame")
        Slider(value: $index, in: 0...Double(analysis.times.count - 1), step: 1)
        Button {
          index = min(Double(analysis.times.count - 1), index + 1)
        } label: {
          Image(systemName: "forward.frame.fill")
        }.accessibilityLabel("Next frame")
      }.tint(accent).padding(.horizontal, 12).frame(height: 46).surface()
    }.padding().background(backdrop)
      .onAppear {
        if let t = analysis.track.first?.time,
          let start = analysis.times.firstIndex(where: { $0 >= t - 0.001 })
        {
          index = Double(min(start + 4, analysis.times.count - 1))
        }
      }
      .task {
        guard shot.supportsClubReplay,
          let trace = CameraTrace(analysis, setup: shot.calibration, fps: shot.capture.fps,
                                  includeUnfitted: true) else { return }
        let result = await ClubReplay.load(shot, launch: analysis.launch, firstDetection: trace.impact)
        if !Task.isCancelled { club = result }
      }
      .task(id: i) {
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: shot.movie))
        generator.requestedTimeToleranceAfter = .zero
        generator.requestedTimeToleranceBefore = .zero
        generator.maximumSize = CGSize(width: 960, height: 540)
        do {
          let output = try await generator.image(
            at: CMTime(seconds: time, preferredTimescale: 60000))
          if !Task.isCancelled {
            displayedTime = output.actualTime.seconds
            frame = output.image
            failed = false
          }
        } catch {
          if !Task.isCancelled {
            frame = nil
            failed = true
          }
        }
      }
  }
}

struct BallSettings: View {
  @ObservedObject var state: Session
  @State private var useFoam: Bool
  @State private var opticalOnly: Bool
  @State private var study: StudyOptions
  @State private var profile: PracticeBall
  @Environment(\.dismiss) var dismiss

  init(state: Session) {
    self.state = state
    _useFoam = State(initialValue: state.calibration.foam != nil)
    _study = State(initialValue: state.calibration.study ?? StudyOptions())
    _opticalOnly = State(initialValue: state.calibration.opticalOnly == true)
    _profile = State(initialValue: state.calibration.foam ?? (state.demo ? PracticeBall() : SetupBallPreference.foamProfile()))
  }
  var body: some View {
    NavigationStack {
      Form {
        Section {
          SetupBallPicker(useFoam: $useFoam)
          if useFoam {
            if state.demo {
              Text("Foam at Home · 9 g EVA · 42.6 mm").font(.headline)
              Text(
                "The replay matches this fixed ball. In camera mode, set the material, weight and diameter of your own ball."
              )
            } else {
              PracticeBallControls(profile: $profile)
            }
          } else {
            Text("Regulation · 45.93 g · 42.67 mm")
          }
        }.listRowBackground(panel)
        Section(useFoam ? "Foam at Home" : "Automatic spin") {
          Text(
            useFoam
              ? "Select Foam for colored or white foam practice balls. Try dark dots for optical spin. Select your club and record at 240 fps for game scoring."
              : "The camera looks for surface rotation first. If rotation is unclear, similar launches can provide an estimate. At 240 fps a good club track can also support a correction for strike location. Estimated spin may miss the shot shape."
          )
          if !state.demo && !useFoam {
            if !ClubLab.available && state.format?.fps == 240 && !opticalOnly {
              Text("The club model is unavailable. Spin can still come from rotation or similar launches.")
                .font(.footnote).foregroundStyle(caution)
            }
            Toggle("Marked ball · optical spin only", isOn: $opticalOnly)
            Text("Use bold, irregular dark dots on a white ball in bright light at 240 fps. When enabled, launches without a consistent rotation stay in history and leave your score unchanged.").font(.footnote)
          }
          if useFoam {
            Text(
              "Tracked angles and club motion drive the simulation. Centered contact is assumed. Uncertain shots are saved without a score."
            ).font(.footnote)
          }
        }.listRowBackground(panel)
        if !state.demo && !useFoam && StudyPipeline.available {
          Section("Experimental · Automatic capture") {
            Toggle("Angled camera networks", isOn: $study.detector)
            Toggle("Alternate spin model · right-handed", isOn: $study.spin).disabled(opticalOnly)
            Toggle("Virtual range flight profile", isOn: $study.flight)
            Text("For regulation shots at 240 fps in landscape. Any active study switch uses the study comparison pipeline and can change scores. Optical-only restrictions still apply.").font(.footnote)
          }.listRowBackground(panel)
        }
      }
      .reviewSurface().navigationTitle(state.demo ? "Replay ball" : "Practice ball")
      .navigationBarTitleDisplayMode(
        .inline
      )
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
        ToolbarItem(placement: .confirmationAction) {
          Button("Apply") {
            state.selectBall(useFoam ? profile : nil)
            state.setOpticalOnly(!useFoam && opticalOnly)
            if opticalOnly { study.spin = false }
            state.setStudy(study)
            dismiss()
          }.accessibilityIdentifier("applyProfile")
        }
      }
    }
  }
}

struct SpinSummary: View {
  let reading: SpinReading
  var body: some View {
    let color =
      reading.source == .optical ? accent : reading.source == .estimated ? caution : quiet
    VStack(alignment: .leading, spacing: 5) {
      HStack {
        Label(
          reading.source == .optical
            ? "Optical spin" : reading.source == .estimated ? "Estimated spin" : "Spin unavailable",
          systemImage: reading.source == .optical
            ? "scope" : reading.source == .estimated ? "function" : "minus.circle"
        )
        .font(.subheadline.bold()).foregroundStyle(color)
        Spacer()
        if let rpm = reading.rpm, let axis = reading.axisDegrees {
          Text(String(format: "%.0f rpm", rpm)).fontWeight(.semibold)
          Text(String(format: "Axis %+.1f°", axis)).fontWeight(.semibold)
        }
      }.monospacedDigit().lineLimit(1).minimumScaleFactor(0.72)
      Text(reading.reason).font(.caption).foregroundStyle(.secondary)
    }
  }
}

struct PracticeBallControls: View {
  @Binding var profile: PracticeBall
  var body: some View {
    Picker("Material", selection: $profile.material) {
      ForEach(PracticeBall.Material.allCases, id: \.self) { m in Text(m.rawValue).tag(m) }
    }.onChange(of: profile.material) { _, material in profile.grams = material.typicalMass
    }
    Stepper(
      String(format: "Mass   %.1f g", profile.grams), value: $profile.grams, in: 3...14,
      step: 0.5)
    Slider(value: $profile.grams, in: 3...14, step: 0.5).accessibilityLabel("Ball mass")
    Stepper(
      String(format: "Diameter   %.1f mm", profile.diameterMM),
      value: $profile.diameterMM, in: 40...45, step: 0.1)
    Text(
      "Use the listed weight or weigh one ball. Material selects a starting weight. Diameter sets the scale."
    ).font(.footnote)
  }
}
