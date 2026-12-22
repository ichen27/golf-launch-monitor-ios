import AVFoundation
import SwiftUI

// The trigger can timestamp the return of clear ground after a long cover.
// Start review at the last visible ball. This is never an impact label.
struct PortraitReviewStart {
  let frame: Int
  var coverMilliseconds: Int?

  init(times: [Double], automatic: FullSwingClip.Automatic?, resultFrame: Int?) {
    guard times.count >= 16 else { frame = 0; return }
    let window = 6...(times.count - 10)
    if let resultFrame, window.contains(resultFrame) {
      frame = resultFrame
      return
    }
    let fallback = min(times.count / 2, window.upperBound)
    guard let automatic, automatic.detectedAt != nil, let time = automatic.offsetSeconds,
      let first = times.first, let last = times.last, time >= first, time <= last
    else {
      frame = fallback
      return
    }
    let cover = automatic.coverSeconds.flatMap { $0 > 0.040 && $0 <= 0.35 ? $0 : nil } ?? 0
    let start = time - cover
    guard start >= first else { frame = fallback; return }
    frame = window.min { abs(times[$0] - start) < abs(times[$1] - start) } ?? fallback
    if cover > 0 { coverMilliseconds = Int((cover * 1000).rounded()) }
  }
}

struct PortraitReview: View {
  let clip: FullSwingClip
  @ObservedObject private var library = PortraitLibrary.shared
  @Environment(\.dismiss) private var dismiss
  @State private var index: Int = 0
  @State private var choosing = false
  @State private var replay = false
  @State private var preview: CGImage?
  @State private var videoCheck: BehindStrike?

  private var result: PortraitAnalysis? { library.results[clip.id] }
  private var running: Bool { library.running.contains(clip.id) }
  private var times: [Double] { clip.clock?.seconds ?? [] }

  private var reviewStart: PortraitReviewStart {
    PortraitReviewStart(times: times, automatic: clip.automatic, resultFrame: result?.frame)
  }

  var body: some View {
    VStack(spacing: 14) {
      HStack {
        VStack(alignment: .leading, spacing: 3) {
          Text("Behind · \(clip.club)").font(.title.bold())
          Text(
            clip.capture.camera == "Synthetic preview"
              ? "Simulated video" : clip.requestedAt.formatted(date: .abbreviated, time: .shortened)
          )
          .font(.caption).foregroundStyle(quiet)
        }
        Spacer()
        Button("Done") { dismiss() }.buttonStyle(ToolButton())
      }
      ScrollView {
        VStack(alignment: .leading, spacing: 14) {
          if running {
            HStack {
              ProgressView().tint(accent)
              Text("Finding impact and tracking the ball…")
            }.padding(.vertical)
          }
          if let error = library.errors[clip.id] {
            Label(error, systemImage: "exclamationmark.triangle")
              .foregroundStyle(caution).font(.subheadline)
            if result != nil { Text("Previous result retained").font(.caption.bold()) }
          }
          if !running, clip.continuous == nil {
            SwingReviewButton(mount: clip.capture.stereo, live3D: result?.live3D) { .clip(clip) }
          }
          if let mount = clip.capture.stereo {
            StereoDetails(mount: mount)
          }
          if let zone = clip.automatic?.zone {
            Label(
              zone.targetLine == nil
                ? "Hitting zone · Direction and offline estimates assume the camera faces down the target line."
                : "Hitting zone · Direction and offline estimates use the marked floor line.",
              systemImage: "viewfinder"
            ).font(.footnote).foregroundStyle(quiet)
          }
          if let estimated = clip.automatic?.estimatedTee, let tee = clip.teeMM, let lens = clip.lensCM {
            let position = tee == 0 ? "On mat" : "Tee \(tee) mm"
            let meters = clip.automatic?.lensReferenceMeters ?? Double(lens) / 100
            let feet = (meters / PortraitLensHeight.metersPerFoot).formatted(.number.precision(.fractionLength(0...3)))
            Text("Camera \(feet) ft · " + position + (estimated ? " (estimated)" : " (assumed)"))
              .font(.footnote).foregroundStyle(quiet)
          }
          if !running, result == nil, clip.foam == nil, let ms = reviewStart.coverMilliseconds {
            Text("Dimple lost sight of the ball area for about \(ms) ms. Replay the swing before choosing a frame. If the tee estimate looks off, recheck the height from the mat to the rear lens.")
              .font(.footnote).foregroundStyle(caution)
          }
          if result != nil || (!running && !times.isEmpty) {
            Button {
              replay = true
            } label: {
              Label("Replay swing", systemImage: "play.fill")
            }.buttonStyle(ToolButton()).accessibilityIdentifier("portraitReplay")
            Text("Tracer shows the ball, clubhead, shaft and body points where visible. Tap Motion to inspect a frame.")
              .font(.footnote).foregroundStyle(quiet)
          }
          if let strike = result?.strike ?? videoCheck {
            evidence(strike)
            if result != nil && result?.strike == nil {
              Text("This check is for review. The original reading is unchanged.")
                .font(.footnote).foregroundStyle(quiet)
            }
          }
          if let result {
            if result.timingUncertain == true {
              if result.ballSizeMismatch(clip) {
                Text("The ball size differs from the setup. Impact timing is uncertain, so the original swing has no flight or score.")
                  .font(.footnote).foregroundStyle(caution)
                if !running && result.canRecheckScale(clip) {
                  PortraitScaleReview(clip: clip, original: result)
                }
              } else {
                Text("Ball track saved. Impact timing is uncertain, so flight and scoring are unavailable.")
                  .font(.footnote).foregroundStyle(quiet)
              }
            } else if !result.measurementWithheld {
              readings(result)
            }
            if let contact = result.contact { timing(contact) }
          }
          if !running {
            Button(result == nil ? "Analyze swing" : "Find impact again") {
              choosing = false
              library.run(clip)
            }.buttonStyle(GoButton())
            if times.count >= 16 {
              DisclosureGroup("Choose impact frame", isExpanded: $choosing) {
                if choosing { correction }
              }.padding(14).surface()
            }
          }
          Text(
            "The original video stays on this phone. Reanalysis does not change a saved game score."
          )
          .font(.footnote).foregroundStyle(quiet)
        }.frame(maxWidth: 540, alignment: .leading)
      }
    }
    .foregroundStyle(linen).tint(accent).padding(18).background(backdrop)
    .fullScreenCover(isPresented: $replay) { ShotReplay(clip: clip) }
    .onAppear {
      library.load(clip)
      index = reviewStart.frame
    }
    .onChange(of: result?.frame) { index = reviewStart.frame }
    // Check older estimates and video-only clips on demand, without
    // fitting a launch, replacing a saved estimate or starting a game watch.
    .task(id: running) {
      videoCheck = nil
      guard !running else { return }
      library.load(clip)
      let needsPrediction = result?.strike?.video == nil && BehindVideoModel.bundled != nil
      guard result?.strike == nil || needsPrediction, result?.manual != true,
        BehindStrike.applies(to: clip),
        let pack = RTXPack.directory else { return }
      let check = await BehindStrike.check(clip, fit: result, directory: pack)
      if !Task.isCancelled { videoCheck = check }
    }
  }

  private func evidence(_ strike: BehindStrike) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      Text(strike.summary).font(.headline)
      LabeledContent("Swing motion", value: strike.motion == .swing ? "Detected"
        : strike.motion == .noSwing ? "Not detected" : "Unclear")
      if let departure = strike.observedDeparture {
        LabeledContent("Ball left address", value: departure ? "Confirmed" : "Unconfirmed")
      } else {
        LabeledContent("Contact", value: strike.contact.map { $0.supported ? "Likely" : "Unconfirmed" }
          ?? "Unavailable")
      }
      LabeledContent("Outgoing ball", value: strike.outgoing ? "Tracked" : "Unconfirmed")
      if let video = strike.video ?? videoCheck?.video {
        Divider()
        LabeledContent("Video model", value: video == .likelyHit ? "Likely hit"
          : video == .unlikelyHit ? "Unlikely hit" : "Unclear")
          .accessibilityIdentifier("behindVideoPrediction")
        Text("Experimental prediction. Your score stays the same.")
          .font(.footnote).foregroundStyle(quiet)
      }
      if !strike.supported {
        Text("Video saved for review. No score from this check.")
          .foregroundStyle(quiet)
      }
    }.font(.subheadline).padding(14).surface()
      .accessibilityIdentifier("behindStrikeEvidence")
  }

  private func timing(_ contact: PortraitContact) -> some View {
    DisclosureGroup("Contact timing") {
      VStack(alignment: .leading, spacing: 6) {
        if let seconds = contact.seconds {
          Text(String(format: "Estimated impact %.4f s into the clip", seconds))
          Text(String(format: "Timing uncertainty about %.1f ms", 1000 * contact.uncertainty))
            .foregroundStyle(quiet)
        } else {
          Text("Timing signals disagree. No combined estimate.").foregroundStyle(caution)
        }
        Text(String(format: "Ball motion %.4f s · %d observations",
          contact.ball.seconds, contact.ball.observations))
        if let club = contact.clubSeconds {
          Text(String(format: "Projected club approach %.4f s", club))
        }
        if let sound = contact.soundSeconds {
          Text(String(format: "Sound after travel correction %.4f s", sound))
        }
        Text("These times are inferred from the recording. Actual timing error can be larger.")
          .foregroundStyle(quiet)
      }.font(.footnote).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
    }.padding(14).surface()
  }

  @ViewBuilder private func readings(_ result: PortraitAnalysis) -> some View {
    let v = result.values
    if let profile = clip.foam {
      Text("Foam · " + profile.summary).font(.subheadline.bold())
      if result.projection != nil {
        Text("Simulated regulation flight · Assumes centered contact").foregroundStyle(quiet)
      }
    }
    if let flight = result.rtxPracticeFlight ?? result.projection {
      HStack(alignment: .firstTextBaseline) {
        Text(String(format: "%.1f", flight.carryYards)).font(.largeTitle.bold()).foregroundStyle(accent)
        Text("yd carry")
        Spacer()
        Text(
          String(
            format: "%.1f yd %@", abs(flight.sideYards), flight.sideYards < 0 ? "left" : "right"))
      }.font(.subheadline.weight(.medium))
      Text(
        String(
          format: "Still air · %.1f ft peak · %.2f s to landing", flight.peakFeet, flight.seconds)
      )
      .font(.caption).foregroundStyle(quiet)
    }
    if let practice = result.rtxPracticeFlight {
      Text(String(format: "Omniverse practice · Estimated spin %.0f rpm", practice.launch.rpm))
        .font(.subheadline.bold())
      Text("Original camera estimate").font(.headline)
    }
    if let data = ImpactReading.portrait(result, club: clip.club) {
      ImpactDiagram(data: data)
    }
    if let live = result.live3D {
      Label("3D ball track · " + live.calibration, systemImage: "view.3d").font(.headline)
      if let issue = live.issue {
        Text(issue).foregroundStyle(caution)
      } else if let launch = live.launch {
        group("Ball launch", [
          ("Speed", mph(launch.mph)), ("Elevation", degrees(launch.elevation)),
          ("Direction", direction(launch.direction)),
        ])
      }
      Text("\(live.observations.count) ball observations").font(.caption).foregroundStyle(quiet)
    } else if result.launchOnly && v.count == 3 {
      group("Ball launch", [
        ("Speed", mph(v[0])), ("Elevation", degrees(v[1])), ("Direction", direction(v[2])),
      ])
      if let rpm = result.reviewSpin(clip) {
        group("Omniverse · Review only", [("Estimated spin", String(format: "%.0f rpm", rpm))])
      }
    } else if let foam = result.foam {
      if let launch = foam.regulationProjection?.launch {
        group(
          "Simulated regulation launch",
          [
            ("Speed", mph(launch.mph)), ("Elevation", degrees(launch.elevation)),
            ("Direction", direction(launch.direction)),
            ("Estimated spin", String(format: "%.0f rpm", launch.rpm)),
            ("Spin axis", direction(launch.axis)),
          ])
      } else {
        Text(foam.status).foregroundStyle(caution)
      }
      if let club = foam.clubDelivery {
        Text("Tracked club positions · \(club.count)").font(.caption).foregroundStyle(quiet)
      }
    } else if v.count == 12 {
      group(
        "Estimated strike location",
        [
          ("Strike across face", String(format: "%+.1f mm", v[8])),
          ("Strike height", String(format: "%+.1f mm", v[9])),
        ])
      if let alt = result.historyV1, alt.count == 12 {
        DisclosureGroup("Compare experimental estimates") {
          Text(
            "These use earlier range data and this ball launch. They do not affect the shot or score."
          )
          .font(.footnote).foregroundStyle(quiet)
          group(
            "Inferred from launch",
            [
              ("Club speed", mph(alt[3])), ("Dynamic loft", degrees(alt[4])),
              ("Path", direction(alt[5])), ("Face", direction(alt[6])),
              ("Attack", degrees(alt[7])),
              ("Strike across face", String(format: "%+.1f mm", alt[8])),
              ("Strike height", String(format: "%+.1f mm", alt[9])),
              ("Spin", String(format: "%.0f rpm", alt[10])), ("Spin axis", direction(alt[11])),
            ])
        }.tint(accent)
      }
    }
    VStack(alignment: .leading, spacing: 7) {
      Text("Measurement details").font(.headline)
      if result.live3D != nil {
        Text("The 3D fit uses the saved ball positions, lens height and target line. Depth and spin are estimates.")
      } else if result.launchOnly {
        if result.reviewSpin(clip) != nil {
          Text("Spin is estimated from video. Carry and scoring are unavailable for this club.")
        } else {
          Text("Estimated from the camera and ball path. Club delivery, spin, carry and scoring are unavailable for this club.")
        }
      } else if result.foam != nil {
        Text(
          "The simulation uses club motion and both launch angles. Foam speed and spin are excluded from the impact calculation."
        )
      } else if result.clubFromLaunch == true {
        Text(
          "Delivery and strike are inferred from ball launch and the selected club."
        )
        .foregroundStyle(caution)
      } else {
        Text("Club delivery, strike and spin axis are model estimates.")
      }
      Text(
        String(
          format: "Selected frame %.4f s · %@ · %d tracked frames",
          times[result.frame], result.manual ? "Manual" : "Auto", result.track.count))
      Text(result.addressRefined ? "Ball center refined from video" : "Using tapped ball center")
      if let error = result.fitErrorPixels {
        Text(String(format: "Ball projection error · %.2f px", error))
        if let trace = result.clubApproach {
          Text(
            String(
              format: "%@ · %d frames · %.2f px fit error",
              trace.detector == "PortraitClub-v1" ? "Clubhead model" : "Motion trace",
              trace.points.count, trace.rmsPixels))
          Text("This 2D trace can help check impact timing. It does not measure club speed or face angle.")
        } else {
          Text("No reliable pre-impact trace.").foregroundStyle(caution)
        }
      }
      if let readout = clip.configuredReadoutSeconds {
        Text(String(format: "Sensor sweep %.2f ms", readout * 1000))
      } else {
        Text("Sensor sweep unmeasured. Assumed 0 ms. Use Timing before your next take.").foregroundStyle(
          caution)
      }
      if let spin = result.optical {
        Text(
          String(
            format:
              "Optical check · %.0f rpm · %@. Shown separately from the spin used for flight.",
            spin[0], direction(spin[1])))
      } else if result.foam == nil && !result.launchOnly {
        Text("Optical spin unavailable. Spin is estimated from launch and impact.")
      }
      ShareLink(item: PortraitAnalysis.savedURL(clip)) {
        Label("Share estimates and ball track", systemImage: "square.and.arrow.up")
      }.foregroundStyle(accent).padding(.top, 4)
    }.font(.footnote).foregroundStyle(quiet)
  }

  private func group(_ title: String, _ items: [(String, String)]) -> some View {
    VStack(alignment: .leading, spacing: 9) {
      Text(title).font(.headline)
      ForEach(items.indices, id: \.self) { i in
        HStack {
          Text(items[i].0).foregroundStyle(quiet)
          Spacer()
          Text(items[i].1).monospacedDigit().fontWeight(.medium)
        }.font(.subheadline)
      }
    }.padding(16).surface()
  }

  private func mph(_ value: Double) -> String { String(format: "%.1f mph", value) }
  private func degrees(_ value: Double) -> String { String(format: "%.1f°", value) }
  private func direction(_ value: Double) -> String {
    abs(value) < 0.05 ? "0.0°" : degrees(abs(value)) + (value < 0 ? " L" : " R")
  }

  private var correction: some View {
    VStack(spacing: 10) {
      Text("Select the last frame with the ball at rest.").font(.footnote)
      if let preview {
        Image(decorative: preview, scale: 1).resizable().scaledToFit().frame(height: 235)
      } else {
        Color.black.frame(height: 235)
      }
      HStack {
        Button {
          index -= 1
        } label: {
          Image(systemName: "backward.frame.fill")
        }
        .disabled(index <= 6).accessibilityLabel("Previous frame")
        Spacer()
        Text(String(format: "%.4f s · Frame %d", times[index], index + 1))
          .font(.footnote.monospacedDigit())
        Spacer()
        Button {
          index += 1
        } label: {
          Image(systemName: "forward.frame.fill")
        }
        .disabled(index >= times.count - 10).accessibilityLabel("Next frame")
      }.buttonStyle(ToolButton())
      if times.count > 16 {
        Slider(
          value: Binding(get: { Double(index) }, set: { index = Int($0.rounded()) }),
          in: 6...Double(times.count - 10), step: 1)
      }
      Button("Analyze this frame") {
        choosing = false
        library.run(clip, frame: index)
      }.buttonStyle(GoButton())
    }
    .task(id: index) {
      let generator = AVAssetImageGenerator(asset: AVURLAsset(url: clip.movie))
      generator.appliesPreferredTrackTransform = true
      generator.requestedTimeToleranceBefore = .zero
      generator.requestedTimeToleranceAfter = .zero
      generator.maximumSize = CGSize(width: 540, height: 960)
      let t = CMTime(seconds: times[index], preferredTimescale: 60000)
      let image = try? await generator.image(at: t)
      if !Task.isCancelled { preview = image?.image }
    }
  }
}

/// One-off review. No game, recording, stored analysis or camera preference
/// consumes this temporary estimate.
private struct PortraitScaleReview: View {
  let clip: FullSwingClip
  let original: PortraitAnalysis
  @State private var height = ""
  @State private var tee = ""
  @State private var checking = false
  @State private var flight: RegulationProjection?
  @State private var error: String?

  private var clearance: Int? {
    guard let mm = Int(tee), PortraitGeometry.teeRange.contains(mm) else { return nil }
    return mm
  }

  var body: some View {
    DisclosureGroup("Recheck with measured heights") {
      VStack(alignment: .leading, spacing: 10) {
        Text("Use the measurements from this swing. Measure from the mat to the rear lens and from the mat to the bottom of the ball. The saved club and aim stay the same.")
          .font(.footnote).foregroundStyle(quiet)
        HStack {
          TextField("Lens · ft", text: $height)
            .keyboardType(.decimalPad).accessibilityLabel("Lens height in feet")
            .accessibilityIdentifier("reviewLensFeet")
          TextField("Tee · mm", text: $tee)
            .keyboardType(.numberPad).accessibilityLabel("Tee clearance in millimeters")
            .accessibilityIdentifier("reviewTeeMM")
          Button("On mat") { tee = "0" }.buttonStyle(ToolButton())
        }.textFieldStyle(.roundedBorder).disabled(checking)
        Text("Lens 0.98–5.25 ft · Tee 0–102 mm").font(.caption).foregroundStyle(quiet)
        Button(checking ? "Checking…" : "Recheck this clip") { checking = true }
          .buttonStyle(GoButton())
          .disabled(checking || PortraitLensHeight(height) == nil || clearance == nil)
          .accessibilityIdentifier("recheckPortraitScale")
        if let flight {
          Text(String(format: "%.1f mph · %.1f° launch · %.1f° %@",
            flight.launch.mph, flight.launch.elevation, abs(flight.launch.direction),
            flight.launch.direction < 0 ? "left" : "right"))
          Text(String(format: "Estimated carry %.1f yd · %.1f yd %@",
            flight.carryYards, abs(flight.sideYards), flight.sideYards < 0 ? "left" : "right"))
        }
        if let error { Text(error).foregroundStyle(caution) }
        Text("Temporary estimate only. Your camera settings, original analysis and score stay unchanged.")
          .font(.footnote).foregroundStyle(quiet)
      }.font(.subheadline).padding(.top, 8)
    }
    .padding(14).surface()
    .onChange(of: height) { flight = nil; error = nil }
    .onChange(of: tee) { flight = nil; error = nil }
    .task(id: checking) {
      guard checking else { return }
      defer { checking = false }
      flight = nil
      error = nil
      guard let lens = PortraitLensHeight(height), let clearance else { return }
      do {
        flight = try await original.reviewProjection(
          clip, lensMeters: lens.meters, teeMM: clearance, rtx: RTXPack.directory != nil)
        if flight == nil { error = "This setup still does not give a reliable flight." }
      } catch {
        if !Task.isCancelled { self.error = error.localizedDescription }
      }
    }
  }
}
