import SwiftUI

extension Shot {
  /// A flight is required for carry statistics. A reliable launch alone can
  /// still populate the live numbers, including the sides of a partial read.
  func labReading(in round: RoundRecord?) -> Shot? {
    guard let round, round.mode == .shotLab, roundID == round.id, mapID == round.mapID,
      game == nil, error == nil, sourceSignal?.reviewOnly != true else { return nil }
    if SessionSummary.standalone(self, in: round) { return self }
    // Never revive a rejected projection or present it as a measured launch.
    guard rangeFlight == nil, analysis?.regulationProjection == nil,
      let launch = analysis?.launch, launch.mph.isFinite, launch.mph > 0,
      launch.elevation.isFinite, launch.direction.isFinite else { return nil }
    return self
  }
}

/// The camera belongs to the session. Switching panels never starts or stops capture.
struct LabDashboard<Camera: View>: View {
  let shot: Shot?
  let noRead: String?
  @ViewBuilder var camera: () -> Camera

  private enum Panel: String, CaseIterable {
    case live = "Live", numbers = "Numbers", impact = "Impact"
  }

  @State private var panel = Panel.live
  @State private var expanded = false
  @State private var result: LabResult?

  // Don't display the preceding swing while a different sidecar is loading.
  private var current: LabResult? {
    guard noRead == nil, result?.shot.id == shot?.id else { return nil }
    return result
  }

  var body: some View {
    GeometryReader { bounds in
      let wide = bounds.size.width > bounds.size.height
      VStack(spacing: 8) {
        if expanded || current == nil {
          preview(expandable: current != nil)
            .overlay(alignment: .bottom) {
              if let noRead {
                Text(noRead.isEmpty ? "No read · Try another swing" : noRead)
                  .font(.subheadline.bold()).foregroundStyle(caution).multilineTextAlignment(.center)
                  .padding(.horizontal, 14).padding(.vertical, 10)
                  .background(.black.opacity(0.8), in: RoundedRectangle(cornerRadius: 12)).padding(12)
              }
            }
        } else if let current {
          if wide {
            HStack(spacing: 16) {
              preview(expandable: true).frame(width: bounds.size.width * 0.46)
              VStack(spacing: 8) {
                pages
                content(current, wide: true)
              }
            }
          } else {
            pages
            Divider()
            content(current, wide: false)
          }
        }
      }
      .padding(.horizontal, wide ? 12 : 16).padding(.bottom, wide ? 8 : 0)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    .task(id: shot?.id) { result = shot.map(LabResult.init) }
  }

  private var pages: some View {
    HStack(spacing: 0) {
      ForEach(Panel.allCases, id: \.self) { tab in
        Button { panel = tab } label: {
          PlayTab(title: tab.rawValue, selected: tab == panel)
        }.buttonStyle(.plain).accessibilityAddTraits(tab == panel ? .isSelected : [])
      }
    }.accessibilityElement(children: .contain).accessibilityIdentifier("labPanels")
  }

  private func preview(expandable: Bool) -> some View {
    Color.black.overlay { camera() }
      .clipShape(RoundedRectangle(cornerRadius: 15, style: .continuous))
      .overlay(alignment: .bottomTrailing) {
        if expandable {
          Button { expanded.toggle() } label: {
            Image(systemName: expanded ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
              .font(.body.bold()).frame(width: 44, height: 44).foregroundStyle(.white)
              .background(.black.opacity(0.65), in: Circle())
          }.buttonStyle(.plain).padding(6)
            .accessibilityLabel(expanded ? "Show shot data" : "Expand camera")
            .accessibilityIdentifier("labExpandCamera")
        }
      }
  }

  @ViewBuilder private func content(_ result: LabResult, wide: Bool) -> some View {
    if panel == .live {
      GeometryReader { area in
        ScrollView {
          VStack(alignment: .leading, spacing: wide ? 4 : 12) {
            if wide {
              HStack(alignment: .center) {
                speed(result, size: 43)
                Spacer(minLength: 8)
                shotLabel(result)
              }
              if result.flight == nil {
                launchNotice(result)
              } else {
                pair(result.carry, result.total, compact: true)
              }
            } else {
              HStack(spacing: 16) {
                let width = min(area.size.width * 0.45, max(126, area.size.height * 0.31))
                preview(expandable: true).frame(width: width, height: width * 16 / 9)
                VStack(alignment: .leading, spacing: 10) {
                  shotLabel(result)
                  speed(result, size: 49)
                  Divider()
                  if result.flight == nil {
                    launchNotice(result)
                  } else {
                    value(result.carry, size: 32)
                    value(result.total, size: 32)
                  }
                }
              }
            }
            pair(result.launch, result.direction, compact: wide)
            pair(result.apex, result.spin, compact: wide)
            pair(result.clubSpeed, result.smash, compact: wide)
            if result.flight != nil {
              Text(result.flightNote).font(.caption).foregroundStyle(quiet)
            }
          }.frame(maxWidth: .infinity, minHeight: area.size.height, alignment: .center)
        }.scrollBounceBehavior(.basedOnSize)
      }.accessibilityIdentifier("labLive")
    } else {
      ScrollView {
        VStack(alignment: .leading, spacing: 10) {
          shotLabel(result)
          if result.flight == nil { launchNotice(result) }
          if panel == .numbers {
            InspectionData(shot: result.shot, reading: result.reading)
          } else if let reading = result.reading {
            ImpactDiagram(data: reading)
          } else {
            ContentUnavailableView("Impact unavailable", systemImage: "scope")
          }
        }.padding(.vertical, 8)
      }.id(panel)
    }
  }

  private func launchNotice(_ result: LabResult) -> some View {
    Text(result.flightNote).font(.subheadline.weight(.semibold)).foregroundStyle(caution)
      .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("labLaunchOnly")
  }

  private func shotLabel(_ result: LabResult) -> some View {
    Text(result.title).font(.subheadline.weight(.semibold)).foregroundStyle(quiet)
      .accessibilityIdentifier("labShot")
  }

  private func speed(_ result: LabResult, size: CGFloat) -> some View {
    value(result.ballSpeed, size: size, primary: true).accessibilityIdentifier("labBallSpeed")
  }

  private func pair(_ first: LabMetric, _ second: LabMetric, compact: Bool) -> some View {
    VStack(spacing: compact ? 3 : 10) {
      Divider()
      HStack(alignment: .bottom, spacing: 14) {
        value(first, size: compact ? 24 : 32)
        value(second, size: compact ? 24 : 32)
      }
    }
  }

  private func value(_ metric: LabMetric, size: CGFloat, primary: Bool = false) -> some View {
    VStack(alignment: .leading, spacing: 0) {
      Text(primary ? metric.label + " · " + metric.unit : metric.label)
        .font(.caption.weight(.medium)).foregroundStyle(primary ? accent : quiet)
      HStack(alignment: .firstTextBaseline, spacing: 4) {
        Text(metric.value).font(.system(size: size, weight: .semibold).monospacedDigit())
          .foregroundStyle(primary ? accent : linen)
        if !primary && !metric.unit.isEmpty && metric.value != "—" {
          Text(metric.unit).font(.subheadline.weight(.medium)).foregroundStyle(quiet)
        }
      }.lineLimit(1).minimumScaleFactor(0.58)
    }.frame(maxWidth: .infinity, alignment: .leading).accessibilityElement(children: .combine)
  }
}

private struct LabMetric {
  let label, value, unit: String
  init(_ label: String, _ value: String, _ unit: String = "") {
    self.label = label
    self.value = value
    self.unit = unit
  }
}

/// Load the optional club observations once per shot, never at preview frame rate.
/// Flight comes from the saved projection, even when a later clip analysis exists.
private struct LabResult {
  let shot: Shot
  let reading: ImpactReading?
  let flight: RegulationProjection?

  init(_ shot: Shot) {
    self.shot = shot
    flight = shot.rangeFlight ?? shot.analysis?.regulationProjection
    reading = ImpactReading.review(shot)
  }

  private var foam: Bool { shot.calibration.foam != nil }
  var title: String {
    let sample = shot.capture.demo || shot.capture.camera == "Synthetic preview"
    return [shot.sequence.map { "Shot \($0)" }, shot.reference.club, sample ? "Example" : nil]
      .compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ")
  }
  var flightNote: String {
    if flight == nil {
      if foam { return "Foam launch saved · Regulation carry unavailable" }
      if reading?.spin == nil || reading?.axis == nil { return "Launch saved · Spin unavailable" }
      return "Launch saved · Carry unavailable"
    }
    return foam ? "Foam launch · Simulated regulation distances and apex"
      : "Simulated flight · Still air, level fairway"
  }
  var ballSpeed: LabMetric {
    LabMetric(foam ? "Foam ball speed" : "Ball speed", ImpactReading.number(reading?.ball, ""), "mph")
  }
  var carry: LabMetric { LabMetric("Carry", ImpactReading.number(flight?.carryYards, ""), "yd") }
  var total: LabMetric { LabMetric("Total", ImpactReading.number(flight?.totalYards, ""), "yd") }
  var apex: LabMetric { LabMetric("Apex", ImpactReading.number(flight?.peakFeet, ""), "ft") }
  var launch: LabMetric { LabMetric("Launch angle", ImpactReading.angle(reading?.launch)) }
  var direction: LabMetric {
    LabMetric("Launch direction", ImpactReading.angle(reading?.direction, lateral: true))
  }
  var spin: LabMetric {
    LabMetric(reading?.spinSource ?? "Spin", ImpactReading.number(reading?.spin, "", places: 0), "rpm")
  }
  var clubSpeed: LabMetric { LabMetric("Club speed", ImpactReading.number(reading?.speed, ""), "mph") }
  var smash: LabMetric { LabMetric("Smash factor", ImpactReading.number(reading?.smash, "", places: 2)) }
}
