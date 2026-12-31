import AVFoundation
import SwiftUI

/// View-only analysis. A good track remains useful even without a delivery model.
struct ClubReplay {
  let samples: [ClubTrack.Sample]
  let reading: ClubLab.Reading?
  let failure: String?
  var savedDelivery: HorizontalDelivery?

  static func load(_ shot: Shot, launch: Launch?, firstDetection: Double? = nil) async -> Self {
    guard shot.impactCamera == nil, shot.portraitClipID == nil else {
      return Self(samples: [], reading: nil, failure: "Use the original capture for replay.")
    }
    let flight = shot.analysis?.track ?? []
    let diameter = flight.first?.diameter ?? 0
    func expanded(_ window: ClubTrack.Window) async -> [ClubTrack.Sample] {
      (try? await ClubTrack.expanded(
        window, url: shot.movie, ball: shot.calibration.ball, flight: flight,
        shaft: { head, luma in
          guard let line = SwingShaft.detect(
            luma: luma, head: head, grip: nil, ballDiameter: diameter, width: 960, height: 540)
          else { return nil }
          return (line.top, line.bottom)
        })) ?? window.delivery
    }
    #if os(iOS)
      if let live = shot.analysis?.live3D {
        guard let space = live.verifiedSpace(for: shot.id, at: .trail, mount: shot.capture.stereo),
          let address = space.project(space.rest) else {
          return Self(samples: [], reading: nil, failure: "No calibrated club origin.")
        }
        let impact = live.launch?.impactSeconds ?? live.event
        guard let window = try? await ClubTrack.decode(shot.movie, ball: address, impact: impact) else {
          return Self(samples: [], reading: nil, failure: "No supported club approach.")
        }
        return Self(samples: await expanded(window), reading: nil, failure: nil)
      }
    #endif
    guard let launch else {
      // A partial ball track can bound a visual search, but cannot establish
      // the time of contact for a delivery estimate.
      guard let firstDetection, let first = flight.first,
        first.pixel.distance(shot.calibration.ball) < 100,
        let window = try? await ClubTrack.decode(
          shot.movie, ball: shot.calibration.ball, impact: firstDetection)
      else { return Self(samples: [], reading: nil, failure: "No timed club approach.") }
      return Self(samples: await expanded(window), reading: nil, failure: nil)
    }
    if let saved = shot.analysis?.horizontalDelivery {
      // Replay may be opened on another build. Use the saved metrics and
      // decode the visual path only, independent of the installed models.
      var window = try? await ClubTrack.decode(
        shot.movie, ball: shot.calibration.ball, impact: launch.impactSeconds)
      if window == nil && !Task.isCancelled && shot.reference.club == "Driver" {
        window = try? await ClubTrack.decode(
          shot.movie, ball: shot.calibration.ball, impact: launch.impactSeconds, includeLastFrame: true)
      }
      if let window {
        return Self(samples: await expanded(window), reading: nil, failure: nil, savedDelivery: saved)
      }
      return Self(samples: [], reading: nil, failure: "No reliable club track.", savedDelivery: saved)
    }
    do {
      guard ClubLab.available else { throw Issue("Club speed model unavailable.") }
      let (window, reading) = try await ClubLab.measure(
        shot.movie, setup: shot.calibration, launch: launch, club: shot.reference.club,
        spin: shot.analysis?.spin, track: shot.analysis?.track ?? [])
      return Self(samples: await expanded(window), reading: reading, failure: nil)
    } catch {
      guard !Task.isCancelled, let window = try? await ClubTrack.decode(
        shot.movie, ball: shot.calibration.ball, impact: launch.impactSeconds)
      else { return Self(samples: [], reading: nil, failure: error.localizedDescription) }
      return Self(samples: await expanded(window), reading: nil, failure: error.localizedDescription)
    }
  }

  var speed: String? {
    (savedDelivery?.speed ?? reading?.speed).map { String(format: "%.1f mph", $0) }
  }
}

extension Shot {
  var supportsClubReplay: Bool {
    impactCamera == nil && portraitClipID == nil && !virtual && !capture.demo
      && capture.fps == 240 && hasMovie
  }
}

struct ClubReview: View {
  let shot: Shot
  let launch: Launch
  @State private var result: ClubReplay?

  var body: some View {
    Section("Club delivery") {
      if shot.analysis?.horizontalDelivery != nil, let data = ImpactReading.saved(shot) {
        ImpactDiagram(data: data).listRowInsets(EdgeInsets())
        if let measured = shot.analysis?.clubDelivery {
          Text(String(format: "%d pre-impact frames · Original camera speed error estimate %.1f mph",
            measured.count, measured.speedError)).font(.footnote)
        }
        Text("Club estimates use simulated training data. Open Replay swing and tap Club for a close-up.")
          .font(.caption).foregroundStyle(.secondary)
      } else if let result {
        if let data = ImpactReading.saved(shot, reading: result.reading) {
          ImpactDiagram(data: data).listRowInsets(EdgeInsets())
        }
        if let reading = result.reading {
          HStack {
            Reading(label: "Club speed", value: String(format: "%.1f", reading.speed), unit: "mph")
            Reading(label: "Club path", value: String(format: "%+.1f", reading.path), unit: "°")
            Reading(label: "Attack", value: String(format: "%+.1f", reading.attack), unit: "°")
          }
          Text(
            String(
              format: "%d pre-impact model frames · Estimated speed error %.1f mph",
              reading.count, reading.speedError)
          ).font(.footnote)
          if shot.calibration.foam == nil,
            let head = ClubImpact.headMass(shot.reference.club),
            let angles = ClubImpact.orientation(head: head, delivery: reading.delivery,
              elevation: launch.elevation, direction: launch.direction, foam: false) {
            LabeledContent("Estimated face", value: String(format: "%+.1f°", angles.face))
            LabeledContent("Estimated face to path", value: String(format: "%+.1f°", angles.faceToPath))
            LabeledContent("Estimated dynamic loft", value: String(format: "%.1f°", angles.loft))
            Text("Assumes centered contact. Toe, heel and high or low strikes can bias all three estimates. Impact location is unknown.").font(.footnote)
          }
          if let refit = reading.refit {
            LabeledContent(
              "Refitted foam speed", value: String(format: "%.1f mph", refit.launch.mph))
            Text(
              refit.optical
                ? "Uses optical spin and assumes still air."
                : "Assumes 4,000 rpm backspin and still air."
            )
            .font(.caption).foregroundStyle(.secondary)
          } else if shot.calibration.foam != nil {
            Text(
              "No reliable refit. Spin assumptions, launch timing or club uncertainty can change the estimate too much."
            )
            .font(.caption).foregroundStyle(.secondary)
          }
        } else if let failure = result.failure {
          Text(failure).foregroundStyle(.secondary)
        }
        if !result.samples.isEmpty {
          Text(
            "\(result.samples.filter { !$0.interpolated }.count) tracked frames · \(result.samples.filter(\.interpolated).count) interpolated"
          ).font(.footnote)
          Text(
            "Open Replay swing and tap Club for a close-up. The line marks a visible edge in the image. This edge alone cannot give face angle."
          )
          .font(.footnote)
        }
        Text("Club estimates use simulated training data.")
          .font(.caption).foregroundStyle(.secondary)
      } else {
        ProgressView("Tracking the clubhead…")
      }
    }.listRowBackground(panel).task {
      guard result == nil, shot.analysis?.horizontalDelivery == nil else { return }
      let replay = await ClubReplay.load(shot, launch: launch)
      if !Task.isCancelled { result = replay }
    }
  }
}

/// Scrub the tracked swing frames, with a fixed scale and the head centered.
struct ClubZoom: View {
  let shot: Shot
  let club: ClubReplay
  let launch: Launch
  @Environment(\.dismiss) private var dismiss
  @State private var index: Int
  @State private var frame: CGImage?
  @State private var failed = false
  @State private var showEdge = true

  init(shot: Shot, club: ClubReplay, launch: Launch) {
    self.shot = shot
    self.club = club
    self.launch = launch
    _index = State(
      initialValue: club.samples.firstIndex { $0.time >= launch.impactSeconds && $0.edge != nil }
        ?? club.samples.lastIndex { $0.time <= launch.impactSeconds } ?? 0)
  }

  var body: some View {
    VStack(spacing: 4) {
      HStack {
        Text("Club delivery").bold()
        Text("Video track").font(.caption.bold()).foregroundStyle(clubColor)
        Spacer()
        Button {
          dismiss()
        } label: {
          Text("Done").frame(minWidth: 60, minHeight: 44)
        }
        .accessibilityIdentifier("closeClub")
      }
      if club.samples.isEmpty {
        ContentUnavailableView(
          "No reliable club track", systemImage: "scope",
          description: Text(club.failure ?? "Clubhead unavailable"))
      } else {
        let sample = club.samples[index]
        VStack(spacing: 12) {
          VStack {
            GeometryReader { geo in
              if let frame {
                let scale = min(geo.size.width / 108, geo.size.height / 72)
                let center = CGPoint(x: geo.size.width / 2, y: geo.size.height / 2)
                Image(decorative: frame, scale: 1).resizable()
                  .frame(width: 960 * scale, height: 540 * scale)
                  .position(
                    x: center.x + (479.5 - sample.point.x) * scale,
                    y: center.y + (269.5 - sample.point.y) * scale)
                if let shaft = sample.shaft {
                  let line = Path { path in
                    func screen(_ p: Pixel) -> CGPoint {
                      CGPoint(x: center.x + (p.x - sample.point.x) * scale,
                              y: center.y + (p.y - sample.point.y) * scale)
                    }
                    path.move(to: screen(shaft.bottom))
                    path.addLine(to: screen(shaft.top))
                  }
                  line.stroke(.black.opacity(0.8), lineWidth: 4)
                  line.stroke(.white, lineWidth: 1.5)
                }
                if let edge = sample.edge, showEdge {
                  let p = CGPoint(
                    x: center.x + (edge.center.x - sample.point.x) * scale,
                    y: center.y + (edge.center.y - sample.point.y) * scale)
                  let line = edge.line(center: p, halfWidth: 17 * scale)
                  line.stroke(.black.opacity(0.8), lineWidth: 5)
                  line.stroke(clubColor, lineWidth: 2)
                }
              } else if failed {
                Text("Frame unavailable")
              } else {
                ProgressView()
              }
            }.background(.black).clipShape(RoundedRectangle(cornerRadius: 14)).allowsHitTesting(
              false)
            HStack {
              Button {
                index -= 1
              } label: {
                Image(systemName: "backward.frame.fill")
              }
              .disabled(index == 0).accessibilityLabel("Previous club frame")
              Slider(
                value: Binding(get: { Double(index) }, set: { index = Int($0) }),
                in: 0...Double(club.samples.count - 1), step: 1)
              Button {
                index += 1
              } label: {
                Image(systemName: "forward.frame.fill")
              }
              .disabled(index == club.samples.count - 1).accessibilityLabel("Next club frame")
            }.padding(.horizontal, 10).frame(height: 44).surface()
          }
          ScrollView {
            VStack(alignment: .leading, spacing: 10) {
              Text(
                String(
                  format: "Frame %d/%d · %.1f ms %@", index + 1,
                  club.samples.count, 1000 * abs(launch.impactSeconds - sample.time),
                  sample.time < launch.impactSeconds ? "before impact" : "after impact")
              )
              .font(.caption).foregroundStyle(quiet)
              HStack {
                Button("Takeaway") { index = 0 }.disabled(club.samples.first?.takeaway != true)
                Spacer()
                Button("Impact") {
                  index = club.samples.lastIndex { $0.time <= launch.impactSeconds } ?? 0
                }
                Spacer()
                Button("Finish") { index = club.samples.count - 1 }
              }.font(.caption.bold()).buttonStyle(.bordered)
              if sample.interpolated {
                Text("Interpolated position · edge unavailable").foregroundStyle(clubColor)
              }
              let selected = shot.sharedImpact?.selected?.prediction.delivery
              if let speed = selected?[.speed].map({ String(format: "%.1f mph", $0) }) ?? club.speed,
                let path = selected?[.path] ?? club.savedDelivery?.path ?? club.reading?.path {
                LabeledContent("Club speed", value: speed)
                LabeledContent("Club path", value: String(format: "%+.1f°", path))
                if let attack = selected?[.attack] ?? club.savedDelivery?.attack ?? club.reading?.attack {
                  LabeledContent("Attack angle", value: String(format: "%+.1f°", attack))
                }
                Text("Estimates for the strike, shared across frames.").font(.caption)
                  .foregroundStyle(quiet)
              } else if let failure = club.failure {
                Text(failure).font(.footnote)
              }
              Divider()
              Toggle("Edge line", isOn: $showEdge).disabled(sample.edge == nil)
              Text(
                sample.edge.map {
                  $0.tilt.rounded() == 0
                    ? "Image tilt 0°" : String(format: "Image tilt %+.0f°", $0.tilt)
                }
                  ?? "No clear edge in this frame"
              ).foregroundStyle(clubColor)
              Text(
                "Blue marks the clubhead edge. White shows the shaft when visible. Edge tilt is relative to screen horizontal and cannot give face angle on its own."
              )
              .font(.caption).foregroundStyle(quiet)
            }.font(.subheadline.bold()).monospacedDigit()
          }.frame(maxWidth: .infinity, maxHeight: 265)
        }
        .task(id: index) {
          frame = nil
          failed = false
          let generator = AVAssetImageGenerator(asset: AVURLAsset(url: shot.movie))
          generator.requestedTimeToleranceBefore = .zero
          generator.requestedTimeToleranceAfter = .zero
          do {
            let output = try await generator.image(
              at: CMTime(seconds: sample.time, preferredTimescale: 60000))
            if !Task.isCancelled { frame = output.image }
          } catch {
            if !Task.isCancelled { failed = true }
          }
        }
      }
    }.padding(.horizontal).padding(.vertical, 6).foregroundStyle(linen).tint(clubColor).background(
      backdrop)
  }
}
