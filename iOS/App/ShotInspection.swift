import SwiftUI
import simd

/// A shared, read-only inspector. It never sends a game event or writes a clip.
/// Saved simulation and current camera analysis can be different versions.
struct ShotInspection: View {
  enum Page { case impact, data, replay }
  let shot: Shot
  private let replayReading: ImpactReading?
  @Environment(\.dismiss) private var dismiss
  @State private var page: Page
  @State private var review: ImpactReading?
  @State private var playVideo = false
  @State private var frames = false
  @State private var loading = true

  init(shot: Shot, initial: Page = .impact, replayReading: ImpactReading? = nil) {
    self.shot = shot
    self.replayReading = replayReading
    _page = State(initialValue: initial)
    _review = State(initialValue: replayReading ?? ImpactReading.saved(shot))
  }

  private var title: String {
    let club = shot.game?.club ?? shot.impactClub ?? shot.reference.club
    let order = shot.sequence.map { "Shot \($0)" } ?? "Swing"
    return club.isEmpty ? order : "\(club) · \(order)"
  }

  private var canReplay: Bool { shot.hasMovie || (shot.game != nil && GolfRuntime.available()) }

  var body: some View {
    if page == .replay && shot.impactCamera == .lead && SavedImpact.hasFrames(for: shot) {
      ImpactFrames(shot: shot)
    } else if page == .replay && canReplay {
      ShotReplay(shot: shot)
    } else {
      VStack(spacing: 0) {
        HStack(spacing: 10) {
          if replayReading == nil && canReplay {
            Button {
              playVideo = true
            } label: {
              Image(systemName: "play.circle").font(.title2).frame(width: 48, height: 44)
            }.accessibilityLabel(shot.hasMovie && !shot.virtual ? "Replay swing" : "Replay flight")
              .accessibilityIdentifier("inspectionReplay")
          }
          if SavedImpact.hasFrames(for: shot) {
            Button { frames = true } label: {
              Image(systemName: "film.stack").font(.title2).frame(width: 44, height: 44)
            }.accessibilityLabel(shot.impactCamera == .lead ? "Swing replay" : "Impact frames")
              .accessibilityIdentifier("inspectionFrames")
          }
          Text(title).font(.headline).lineLimit(2).minimumScaleFactor(0.75)
            .frame(maxWidth: .infinity, alignment: .leading)
          Button("Done") { dismiss() }.font(.body.weight(.medium)).frame(minWidth: 52, minHeight: 44)
            .accessibilityIdentifier("closeImpact")
        }.padding(.top, 6)
        Picker("Shot view", selection: $page) {
          Text("Impact").tag(Page.impact)
          Text("Data").tag(Page.data)
          if page == .replay { Text("Replay").tag(Page.replay) }
        }.pickerStyle(.segmented).padding(.top, 4).padding(.bottom, 12)
          .accessibilityIdentifier("inspectionView")
        ScrollView {
          VStack(alignment: .leading, spacing: 12) {
            if shot.game?.mulligan == true {
              Label("Mulligan · excluded from score", systemImage: "arrow.uturn.backward")
                .font(.footnote).foregroundStyle(caution)
            }
            if shot.capture.demo && !shot.virtual {
              Text("Example footage").font(.footnote).foregroundStyle(quiet)
            }
            if let evidence = shot.rtx {
              let source = evidence.method == RTXReading.shared ? "Impact model" : "Position model"
              Text("Omniverse · \(evidence.used ? source : "Camera fallback") · \(evidence.balls.count) ball and \(evidence.heads.count) club observations")
                .font(.footnote).foregroundStyle(quiet)
            }
            switch page {
            case .replay:
              ContentUnavailableView("Replay unavailable", systemImage: "video.slash")
            case .impact:
              if let review {
                ImpactDiagram(data: review)
              } else if !loading {
                ContentUnavailableView("No impact reading", systemImage: "scope",
                  description: Text("This shot has no usable launch or club delivery."))
              }
              if let impact = shot.sharedImpact {
                ImpactComparison(impact: impact).padding(14).surface()
              }
            case .data:
              InspectionData(shot: shot, reading: review)
              SwingReviewButton(mount: shot.capture.stereo, live3D: shot.analysis?.live3D) { try .saved(shot) }
              if let mount = shot.capture.stereo {
                StereoDetails(mount: mount)
              }
            }
            if loading && page != .replay {
              ProgressView("Checking swing analysis…").font(.footnote)
            }
          }.frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 24)
        }.id(page)
      }.frame(maxWidth: 600).padding(.horizontal, 16)
        .frame(maxWidth: .infinity).foregroundStyle(linen).background(backdrop)
        .preferredColorScheme(.dark).tint(accent)
        .sheet(isPresented: $frames) { ImpactFrames(shot: shot) }
        .fullScreenCover(isPresented: $playVideo) { ShotReplay(shot: shot) }
        .task(id: shot.id) {
          defer { loading = false }
          guard replayReading == nil else { return }
          if shot.portraitClipID != nil {
            review = ImpactReading.review(shot)
          } else if shot.impactCamera == nil, shot.analysis?.horizontalDelivery == nil,
            shot.analysis?.clubDelivery == nil,
            let launch = shot.analysis?.launch, shot.supportsClubReplay, ClubLab.available
          {
            // Older recordings may have a launch and a movie but no saved club track.
            let club = await ClubReplay.load(shot, launch: launch)
            guard !Task.isCancelled else { return }
            review = ImpactReading.saved(shot, reading: club.reading)
          }
        }
    }
  }
}

extension GameStroke {
  /// Direction of the endpoint relative to this stroke's aim, not the map axes.
  func deviation(at point: [Double]) -> Double? {
    guard start.count == 2, point.count == 2 else { return nil }
    let x = point[0] - start[0], y = point[1] - start[1]
    let forward = x * cos(aim) + y * sin(aim)
    guard hypot(x, y) > 0.0001 else { return nil }
    return atan2(signedOffline(at: point), forward) * 180 / .pi
  }
}

extension ImpactReading {
  static func review(_ shot: Shot) -> Self? {
    if shot.sharedImpact?.selected != nil { return saved(shot) }
    if let clip = shot.loadPortraitClip(), let analysis = PortraitAnalysis.saved(clip),
      let reading = portrait(analysis, club: clip.club)
    {
      return reading
    }
    return saved(shot)
  }
}

struct InspectionData: View {
  let shot: Shot
  let reading: ImpactReading?
  @Environment(\.dynamicTypeSize) private var textSize

  private func heading(_ title: String) -> some View {
    Text(title).font(.headline).foregroundStyle(linen).padding(.top, 8)
  }

  private func field(_ label: String, _ value: String) -> some View {
    VStack(alignment: .leading, spacing: 6) {
      Text(label).font(.subheadline).foregroundStyle(quiet).fixedSize(horizontal: false, vertical: true)
      Text(value).font(.title2.weight(.semibold).monospacedDigit()).lineLimit(1).minimumScaleFactor(0.7)
      Divider().padding(.top, 5)
    }.frame(maxWidth: .infinity, alignment: .leading)
      .accessibilityElement(children: .combine)
  }

  private var pair: AnyLayout {
    textSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 10))
      : AnyLayout(HStackLayout(alignment: .bottom, spacing: 18))
  }

  @ViewBuilder private func game(_ stroke: GameStroke) -> some View {
    let units = 0.9144
    heading(shot.calibration.foam == nil ? "Simulated flight" : "Simulated regulation flight")
    pair {
      field("Carry", ImpactReading.number(stroke.carry / units, "yd"))
      field("Total", ImpactReading.number(stroke.total / units, "yd"))
    }
    pair {
      field("Carry offline", ImpactReading.number(stroke.signedOffline(at: stroke.first) / units, "yd", lateral: true))
      field("Total offline", ImpactReading.number(stroke.signedOffline(at: stroke.end) / units, "yd", lateral: true))
    }
    pair {
      field("Carry deviation", ImpactReading.angle(stroke.deviation(at: stroke.first), lateral: true))
      field("Total deviation", ImpactReading.angle(stroke.deviation(at: stroke.end), lateral: true))
    }
    pair {
      field("Peak height", ImpactReading.number(stroke.peak / 0.3048, "ft"))
      field("Hang time", ImpactReading.number(stroke.hang, "s", places: 2))
    }
    if let hit = stroke.onGreen {
      pair {
        field("First landing", hit ? "On green" : "Off green")
        field("To pin", stroke.pinDistance)
      }
    } else if stroke.target == nil {
      pair {
        field("Lie", stroke.lie.capitalized)
        field("To pin", ImpactReading.number(stroke.remaining / units, "yd"))
      }
    }
    Text("Offline and deviation are relative to the saved aim. Carry ends at first landing. Total includes roll.")
      .font(.footnote).foregroundStyle(quiet)
    heading("Saved launch · " + stroke.source.rawValue.capitalized)
    pair {
      field("Ball speed", ImpactReading.number(stroke.launch.speed, "mph"))
      field("Launch angle", ImpactReading.angle(stroke.launch.loft))
    }
    pair {
      field("Launch direction", ImpactReading.angle(stroke.launch.direction, lateral: true))
      field("Spin rate", ImpactReading.number(stroke.launch.spin, "rpm", places: 0))
    }
    pair {
      field("Spin axis", ImpactReading.angle(stroke.launch.axis, lateral: true))
      field("Wind", ImpactReading.number(stroke.wind, "mph"))
    }
    if let altitude = stroke.altitude {
      field("Altitude", ImpactReading.number(altitude, "m", places: 0))
    }
  }

  @ViewBuilder private func analysis(_ data: ImpactReading) -> some View {
    heading(shot.calibration.foam == nil ? "Swing analysis" : "Foam ball analysis")
    Text(data.note).font(.footnote).foregroundStyle(quiet)
    pair {
      field("Ball speed", ImpactReading.number(data.ball, "mph"))
      field("Club speed", ImpactReading.number(data.speed, "mph"))
    }
    pair {
      field("Launch angle", ImpactReading.angle(data.launch))
      field("Launch direction", ImpactReading.angle(data.direction, lateral: true))
    }
    pair {
      field(data.projectedFace ? "Projected face" : "Club face", ImpactReading.angle(data.face, lateral: true))
      field("Club path", ImpactReading.angle(data.path, lateral: true))
    }
    pair {
      field("Face to path", ImpactReading.angle(data.relative, lateral: true))
      field("Attack angle", ImpactReading.angle(data.attack))
    }
    pair {
      field("Dynamic loft", ImpactReading.angle(data.loft))
      field("Spin loft · 3D", ImpactReading.angle(data.spinLoft))
    }
    pair {
      field("Smash factor", ImpactReading.number(data.smash, "", places: 2))
      field("Spin axis", ImpactReading.angle(data.axis, lateral: true))
    }
    pair {
      if let offset = data.edgeOffset {
        field("From edge center", ImpactReading.number(offset, "mm", lateral: true))
      } else {
        field("Strike across face", ImpactReading.strike(data.strikeAcross, vertical: false))
      }
      field("Strike height", ImpactReading.strike(data.strikeHeight, vertical: true))
    }
    field(data.spinSource, ImpactReading.number(data.spin, "rpm", places: 0))
    if let components = data.spinComponents {
      pair {
        field("Backspin", ImpactReading.number(components.back, "rpm", places: 0))
        field("Sidespin", ImpactReading.number(components.side, "rpm", places: 0, lateral: true))
      }
      Text("Backspin and sidespin are components of the same spin rate.")
        .font(.footnote).foregroundStyle(quiet)
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: 14) {
      if let stroke = shot.game {
        game(stroke)
      } else if let estimate = shot.rangeFlight ?? shot.analysis?.regulationProjection {
        heading("Still-air regulation estimate")
        pair {
          field("Carry", ImpactReading.number(estimate.carryYards, "yd"))
          field("Total", ImpactReading.number(estimate.totalYards, "yd"))
        }
        pair {
          field("Carry offline", ImpactReading.number(estimate.sideYards, "yd", lateral: true))
          field("Total offline", ImpactReading.number(estimate.totalSideYards, "yd", lateral: true))
        }
        pair {
          field("Carry deviation", ImpactReading.angle(estimate.carryDeviationDegrees, lateral: true))
          field("Total deviation", ImpactReading.angle(estimate.totalDeviationDegrees, lateral: true))
        }
        pair {
          field("Peak height", ImpactReading.number(estimate.peakFeet, "ft"))
          field("Hang time", ImpactReading.number(estimate.seconds, "s", places: 2))
        }
        Text("Carry ends at first landing. Total includes simulated roll on a level fairway.")
          .font(.footnote).foregroundStyle(quiet)
      }
      if let reading, shot.game == nil || reading.speed != nil || shot.analysis?.launch != nil {
        analysis(reading)
        if shot.portraitClipID != nil {
          Text("Swing readings use the latest clip analysis. The saved flight keeps its original result.")
            .font(.footnote).foregroundStyle(quiet)
        }
        Text("A dash means the reading is unavailable.").font(.footnote).foregroundStyle(quiet)
      } else if shot.game != nil {
        Text("No club delivery was saved with this launch.").font(.footnote).foregroundStyle(quiet)
      } else {
        Text(shot.status).foregroundStyle(quiet)
      }
      if let impact = shot.sharedImpact {
        ImpactComparison(impact: impact).padding(14).surface()
      }
    }.accessibilityIdentifier("inspectionData")
  }
}

/// Compare values saved together at capture, even when replay has newer readings.
struct ImpactComparison: View {
  let impact: SharedImpact
  private var compared: SharedImpact.Prediction? {
    impact.selected?.prediction ?? impact.motionReview?.prediction ?? impact.candidate
  }

  private var position: String {
    switch impact.view {
    case .behind: "Behind"
    case .trail: "Trail"
    case .lead: "Lead"
    case .close: "Close Trail"
    }
  }

  private func row(
    _ label: String, source: String?, saved: String, candidate: String? = nil
  ) -> some View {
    let title = [label, source].compactMap { $0 }.joined(separator: " · ")
    let value = saved == "—" ? "Unavailable" : saved
    return VStack(alignment: .leading, spacing: 3) {
      Text(title).font(.caption).foregroundStyle(quiet)
      Text(candidate.map { "\(saved) → \($0)" } ?? saved)
        .font(.body.weight(.medium).monospacedDigit())
    }
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(title)
    .accessibilityValue(candidate.map { "Recorded \(value), \(impact.selected == nil ? "candidate" : "used for flight") \($0)" } ?? value)
  }

  @ViewBuilder private var spin: some View {
    let original = impact.spin
    let prediction = compared
    if prediction != nil || original?.rpm != nil || original?.axisDegrees != nil {
      let source = original?.source.rawValue.capitalized
      row("Spin rate", source: source, saved: ImpactReading.number(original?.rpm, "rpm", places: 0),
        candidate: prediction.map { ImpactReading.number($0.rpm, "rpm", places: 0) })
      row("Spin axis", source: source, saved: ImpactReading.angle(original?.axisDegrees, lateral: true),
        candidate: prediction.map { ImpactReading.angle($0.axis, lateral: true) })
    }
    if let optical = impact.optical, original?.source != .optical,
      optical.source == .optical, let rpm = optical.rpm {
      row("Optical check", source: "For review only",
        saved: ImpactReading.number(rpm, "rpm", places: 0) + " · "
          + ImpactReading.angle(optical.axisDegrees, lateral: true))
    }
  }

  @ViewBuilder private func field(_ key: SharedImpact.Field) -> some View {
    let reading = impact.readings[key]
    let estimate = compared?.delivery[key].map { key.comparisonValue($0) }
    let source = reading?.comparisonSource
    // The visible edge and striking surface have different origins.
    if reading?.source == .projected && (key == .lateralMM || key == .face) {
      if key == .lateralMM {
        row("From edge center", source: source,
          saved: ImpactReading.number(reading?.value, "mm", lateral: true))
      } else {
        row("Visible face", source: source, saved: key.comparisonValue(reading?.value))
      }
      if let estimate {
        row(key.comparisonTitle, source: nil, saved: "—", candidate: estimate)
      }
    } else if reading != nil || estimate != nil {
      row(key.comparisonTitle, source: source,
        saved: key.comparisonValue(reading?.value), candidate: estimate)
    }
    if let error = reading?.errorScale, error.isFinite, error > 0 {
      Text("Expected absolute error · \(key.comparisonValue(error, error: true))")
        .font(.caption).foregroundStyle(quiet)
    }
  }

  @ViewBuilder private var evidenceGuide: some View {
    if impact.readings.values.contains(where: { $0.comparisonWeight != nil }) {
      Text("Confidence ranges from 0 to 1. Higher values indicate stronger camera evidence. The version 2 model uses these weights to limit corrections.")
        .foregroundStyle(quiet)
    }
    if impact.readings.values.contains(where: { $0.source == .inferred }) {
      Text("Inferred values come from other readings for this shot.")
    }
  }

  var body: some View {
    DisclosureGroup {
      VStack(alignment: .leading, spacing: 10) {
        Text([position, impact.club].filter { !$0.isEmpty }.joined(separator: " · "))
          .font(.subheadline.bold())
        if let selection = impact.selected {
          Text("Camera → Used for flight").font(.subheadline.bold()).foregroundStyle(accent)
          if selection.method.hasPrefix("rtx-") {
            Text(selection.method == RTXReading.shared
              ? "Omniverse camera estimates feed the shared impact model. Flight uses measured launch and estimated spin."
              : "The Omniverse position model estimates delivery and spin. Flight uses the measured launch.")
          } else {
            Text("The shared model estimates delivery, strike and spin. The original ball speed and launch angles stay fixed.")
          }
          if let calibration = selection.calibrationID {
            Text("Seven-iron calibration · \(String(calibration.prefix(12)))").font(.caption.monospaced())
          }
        } else if impact.motionReview != nil {
          Text("Camera → Motion estimate").font(.subheadline.bold()).foregroundStyle(accent)
          Text("The short club trace has limited depth information. The camera estimate controls flight.")
        } else if impact.candidate != nil {
          Text("Recorded → Candidate").font(.subheadline.bold()).foregroundStyle(accent)
          Text("This estimate uses simulated training data. It skips recorded spin and inferred readings. Your flight and score stay unchanged.")
        }
        if impact.selected == nil && impact.motionReview == nil && !impact.reason.isEmpty {
          Text(impact.reason)
        }
        Divider()
        spin
        evidenceGuide
        ForEach(SharedImpact.Field.allCases, id: \.self) { key in field(key) }
        if impact.readings.values.contains(where: { ($0.errorScale ?? 0) > 0 }) {
          Text("The error estimates come from a synthetic model and may differ on a phone.")
        }
        if compared != nil {
          Text("Source labels describe the recorded values. A dash means no comparable reading was recorded.")
        }
        if let model = impact.modelID, !model.isEmpty {
          Text("Model · \(String(model.prefix(12)))").font(.caption.monospaced()).textSelection(.enabled)
        }
      }.font(.footnote).foregroundStyle(linen).fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
    } label: {
      VStack(alignment: .leading, spacing: 3) {
        Text(compared == nil ? "Impact evidence" : "Compare impact estimates")
          .font(.headline).foregroundStyle(linen)
        Text(impact.selected?.method == RTXReading.position ? "Position model · Used for flight" :
          impact.selected != nil ? "Shared model · Used for flight" :
          (compared == nil ? "Recorded measurements" : "Model comparison · Review only"))
          .font(.caption).foregroundStyle(quiet)
      }.frame(minHeight: 44)
    }.tint(accent).accessibilityIdentifier("impactComparison")
  }
}

private extension SharedImpact.Reading {
  var comparisonWeight: Double? {
    guard source != .inferred, let confidence, (0...1).contains(confidence) else { return nil }
    return confidence
  }

  // The row uses this label for VoiceOver as well as the visible source.
  var comparisonSource: String {
    let label = source.rawValue.capitalized
    guard let weight = comparisonWeight else { return label }
    return label + " · Confidence " + weight.formatted(.number.precision(.fractionLength(2)))
  }
}

private extension SharedImpact.Field {
  var comparisonTitle: String {
    switch self {
    case .mph: "Ball speed"
    case .elevation: "Launch angle"
    case .direction: "Launch direction"
    case .speed: "Club speed"
    case .path: "Club path"
    case .attack: "Attack angle"
    case .face: "Club face"
    case .loft: "Dynamic loft"
    case .lateralMM: "Strike across face"
    case .heightMM: "Strike height"
    }
  }

  func comparisonValue(_ value: Double?, error: Bool = false) -> String {
    switch self {
    case .mph, .speed: ImpactReading.number(value, "mph")
    case .elevation, .attack, .loft: ImpactReading.angle(value)
    case .direction, .path, .face: ImpactReading.angle(value, lateral: !error)
    case .lateralMM, .heightMM:
      error ? ImpactReading.number(value, "mm") : ImpactReading.strike(value, vertical: self == .heightMM)
    }
  }
}

/// Read the evidence frozen with this swing, even if a later check has replaced it.
struct StereoDetails: View {
  let mount: StereoCalibration

  var body: some View {
    DisclosureGroup {
      VStack(alignment: .leading, spacing: 7) {
        if let h = mount.heightMeters {
          LabeledContent("Lens above surface", value: String(format: "%.1f cm", h * 100))
          if let address = mount.address, let up = mount.groundUp {
            let distance = simd_length(address.groundMeters + up * h)
            LabeledContent("Ball along floor", value: String(format: "%.2f m", distance))
            Text("Estimated at rest from the floor, tee height and ball size.").foregroundStyle(quiet)
          }
        } else {
          Text(mount.setupFailure).foregroundStyle(quiet)
        }
        if let rate = mount.trial.deliveredFPS {
          LabeledContent("Main at setup", value: String(format: "%.1f fps", rate))
        }
        if let ball = mount.trial.ballSetup {
          LabeledContent("Ball samples", value: String(ball.heights.count))
          if let spread = ball.spreadMeters {
            LabeledContent("Height spread", value: String(format: "%.1f mm", 1000 * spread))
          }
          if let lens = mount.trial.highSpeed {
            LabeledContent("Nominal focal length", value: String(format: "%.1f px", lens.fx))
          }
          Text("Height estimated from a regulation ball on the mat. Spread shows repeatability only.")
            .foregroundStyle(quiet)
        }
        if let motion = mount.trial.arMotion, let ar = mount.trial.ar {
          LabeledContent("AR and motion difference",
            value: String(format: "%.2f°", StereoTrial.ARMotion.degrees(ar.up, motion.baseline)))
          if let peak = motion.drifts.max() {
            LabeledContent("Peak tilt change", value: String(format: "%.2f°", peak))
          }
        }
        if let mapping = mount.trial.arMapping, let check = mount.trial.handoff {
          LabeledContent("Main frames checked", value: String(mapping.frameDriftPixels.count))
          if check.texturedTiles > 0 {
            LabeledContent("Landmarks matched", value: "\(check.matchedTiles) of \(check.texturedTiles)")
          }
          if let focal = mount.focalPixels {
            LabeledContent("Main focal length", value: String(format: "%.1f px", focal))
          }
        }
        if let fit = mount.trial.floor, let span = fit.regionSpreadMeters {
          LabeledContent("Regional spread", value: String(format: "%.1f cm", 100 * span))
        }
        LabeledContent("Check", value: String(mount.trial.id.uuidString.prefix(8)))
      }.font(.subheadline).monospacedDigit().padding(.top, 6)
    } label: {
      Label(mount.trial.sourceName + (mount.heightMeters == nil ? " unavailable" : " calibration"),
        systemImage: "viewfinder").font(.headline)
    }.padding(14).surface().accessibilityIdentifier("stereoDetails")
  }
}
