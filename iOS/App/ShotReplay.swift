import AVKit
import SwiftUI

/// The camera and the detector share a 16:9 image. Keep all time values
/// in movie seconds so pausing, slow motion and backwards seeks agree.
struct CameraTrace {
  struct Sample {
    let point: Pixel
    let time: Double
  }
  let samples: [Sample]
  let frame: Double

  init?(_ analysis: Analysis?, setup: Calibration, fps: Int) {
    guard let analysis, let launch = analysis.launch, fps > 0,
      let first = analysis.track.first, let last = analysis.times.last,
      analysis.track.count >= 5, launch.impactSeconds.isFinite,
      launch.impactSeconds >= 0, launch.impactSeconds <= first.time,
      zip(analysis.track, analysis.track.dropFirst()).allSatisfy({ $0.time < $1.time }),
      analysis.track.allSatisfy({
        $0.time.isFinite && $0.time <= last + 1 / Double(fps) && (0..<960).contains($0.pixel.x)
          && (0..<540).contains($0.pixel.y)
      })
    else { return nil }
    frame = 1 / Double(fps)
    // Analysis offsets each detection by the sensor row readout. Undo that
    // correction so the line advances on the actual frame presentation time.
    let observations = analysis.track.map { detection in
      let row = (detection.pixel.y + 0.5) / 540 - 0.5
      return Sample(point: detection.pixel, time: detection.time - setup.readout * row)
    }
    guard let start = observations.first,
      zip(observations, observations.dropFirst()).allSatisfy({ $0.time < $1.time })
    else { return nil }
    samples =
      [Sample(point: setup.ball, time: min(launch.impactSeconds, start.time))] + observations
  }

  var impact: Double { samples[0].time }

  func visible(at time: Double) -> ArraySlice<Sample> {
    samples.prefix { $0.time <= time + 0.000001 }
  }

  func path(at time: Double, size: CGSize) -> Path {
    var path = Path()
    var previous: Sample?
    for sample in visible(at: time) {
      let p = CGPoint(
        x: (sample.point.x + 0.5) * size.width / 960, y: (sample.point.y + 0.5) * size.height / 540)
      // Leave a break where the camera lost the ball for several frames.
      if let previous, sample.time - previous.time <= frame * 3.5 {
        path.addLine(to: p)
      } else {
        path.move(to: p)
      }
      previous = sample
    }
    return path
  }
}

private struct Tracer: View {
  let trace: CameraTrace
  let time: Double
  var body: some View {
    Canvas { ctx, size in
      guard let head = trace.visible(at: time).last else { return }
      let path = trace.path(at: time, size: size)
      for (width, color) in [
        (6.0, Color.black.opacity(0.50)), (3.6, accent), (1.0, Color.white.opacity(0.8)),
      ] {
        ctx.stroke(
          path, with: .color(color),
          style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round))
      }
      let end = CGPoint(
        x: (head.point.x + 0.5) * size.width / 960, y: (head.point.y + 0.5) * size.height / 540)
      let ring = Path(ellipseIn: CGRect(x: end.x - 7, y: end.y - 7, width: 14, height: 14))
      ctx.stroke(ring, with: .color(.black.opacity(0.7)), lineWidth: 4)
      ctx.stroke(ring, with: .color(.white), lineWidth: 2)
    }.allowsHitTesting(false).accessibilityHidden(true)
  }
}

private struct MovieSurface: UIViewRepresentable {
  final class Surface: UIView {
    override class var layerClass: AnyClass { AVPlayerLayer.self }
  }
  let player: AVPlayer
  func makeUIView(context: Context) -> Surface {
    let view = Surface()
    let layer = view.layer as! AVPlayerLayer
    layer.videoGravity = .resizeAspect
    layer.player = player
    return view
  }
  func updateUIView(_ uiView: Surface, context: Context) {}
  static func dismantleUIView(_ view: Surface, coordinator: ()) {
    (view.layer as? AVPlayerLayer)?.player = nil
  }
}

@MainActor
private final class ReplayTransport: ObservableObject {
  let player = AVPlayer()
  @Published var duration = 0.0
  @Published var speed: Float = 0.125
  @Published var failed = false
  private(set) var request = 0

  func load(_ url: URL, start: Double) async {
    do {
      let asset = AVURLAsset(url: url)
      let length = try await asset.load(.duration).seconds
      guard length.isFinite, length > 0 else { throw Issue("Empty clip") }
      guard !Task.isCancelled else { return }
      duration = length
      player.replaceCurrentItem(with: AVPlayerItem(asset: asset))
      seek(start, play: true)
    } catch { failed = true }
  }

  func pause() {
    request += 1
    player.pause()
  }

  func seek(_ seconds: Double, play: Bool = false) {
    pause()
    let token = request
    let target = CMTime(seconds: min(duration, max(0, seconds)), preferredTimescale: 60000)
    player.seek(to: target, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] done in
      Task { @MainActor in
        guard let self, done, play, token == self.request else { return }
        self.player.playImmediately(atRate: self.speed)
      }
    }
  }
}

struct ShotReplay: View {
  let shot: Shot
  @Environment(\.dismiss) private var dismiss
  @StateObject private var transport = ReplayTransport()
  @State private var trace: CameraTrace?
  @State private var projection: RegulationProjection?
  @State private var checking = false
  @State private var showTracer = true
  @State private var showFlight = false
  @State private var showCourse = false
  @State private var scrub: Double?

  init(shot: Shot) {
    self.shot = shot
    _trace = State(
      initialValue: CameraTrace(shot.analysis, setup: shot.calibration, fps: shot.capture.fps))
    _projection = State(initialValue: shot.analysis?.regulationProjection ?? shot.rangeFlight)
  }

  private var start: Double { max(0, (trace?.impact ?? 0) - 0.30) }
  private var title: String {
    let number = shot.sequence.map { "Shot #\($0)" } ?? "Swing"
    return [number, shot.capture.demo ? "Example" : shot.reference.club].filter { !$0.isEmpty }
      .joined(separator: "\n")
  }

  var body: some View {
    if !shot.hasMovie && shot.game != nil {
      CourseReplay(shot: shot)
    } else if shot.virtual {
      PlayerView(url: shot.movie, rate: 1)
    } else {
      TimelineView(.animation(minimumInterval: 1.0 / 60)) { _ in
        let position = transport.player.currentTime().seconds
        let time = scrub ?? (position.isFinite ? position : 0)
        VStack(spacing: 0) {
          HStack(spacing: 4) {
            VStack(spacing: 16) {
              Text(title).multilineTextAlignment(.center).font(.subheadline.bold())
                .lineLimit(3).minimumScaleFactor(0.75)
              Spacer()
              if trace != nil {
                Button {
                  showTracer.toggle()
                } label: {
                  VStack(spacing: 6) {
                    Image(
                      systemName: showTracer
                        ? "point.topleft.down.to.point.bottomright.curvepath.fill" : "eye.slash")
                    Text("Tracer")
                  }
                }.foregroundStyle(showTracer ? accent : .white)
                  .accessibilityIdentifier("toggleTracer")
                  .accessibilityValue(showTracer ? "On" : "Off")
              }
            }.frame(width: 78)
            ZStack(alignment: .bottom) {
              if transport.failed || transport.player.currentItem?.status == .failed {
                Label("Video unavailable", systemImage: "video.slash")
              } else {
                Color.black.aspectRatio(16 / 9.0, contentMode: .fit)
                  .overlay { MovieSurface(player: transport.player) }
                  .overlay {
                    if showTracer, let trace { Tracer(trace: trace, time: time) }
                  }
                if trace == nil {
                  Text(checking ? "Checking ball path…" : "No reliable ball path · video only")
                    .font(.caption.bold()).padding(9).background(ink.opacity(0.9), in: Capsule())
                    .padding(.bottom, 8)
                }
              }
            }.frame(maxWidth: .infinity, maxHeight: .infinity)
            VStack {
              Button("Done") { dismiss() }.accessibilityIdentifier("closeVideo")
              Spacer()
              if shot.game != nil {
                Button {
                  transport.pause()
                  showCourse = true
                } label: {
                  VStack(spacing: 4) {
                    Image(systemName: "flag.checkered")
                    Text("Course\nreplay").multilineTextAlignment(.center)
                  }
                }.foregroundStyle(accent).accessibilityIdentifier("videoCourseReplay")
              }
              if projection != nil {
                Button {
                  transport.pause()
                  showFlight = true
                } label: {
                  VStack(spacing: 6) {
                    Image(systemName: "chart.xyaxis.line")
                    Text("Simulated\nflight").multilineTextAlignment(.center)
                  }
                }.accessibilityIdentifier("replayFlight")
              }
            }.frame(width: 78)
          }.padding(.vertical, 10).buttonStyle(ReplayButton())
          controls(time).padding(.horizontal, 14).frame(height: 52).background(panel)
        }
      }.foregroundStyle(.white).background(ink.ignoresSafeArea())
        .statusBarHidden().persistentSystemOverlays(.hidden)
        .task {
          guard transport.duration == 0 else { return }
          await transport.load(shot.movie, start: start)
          guard trace == nil, shot.analysis?.status == "No reliable flight", shot.error == nil,
            !shot.capture.demo, Assets.hasDetector, !Task.isCancelled
          else { return }
          // Recover an older miss for viewing only. Scores, metadata and the
          // camera file remain untouched.
          let initialPlayback = transport.request
          checking = true
          defer { checking = false }
          if let analysis = try? await Analyzer.analyze(
            shot.movie, calibration: shot.calibration,
            impactWindow: shot.roundID != nil && transport.duration < 2.5),
            let recovered = CameraTrace(analysis, setup: shot.calibration, fps: shot.capture.fps),
            !Task.isCancelled
          {
            trace = recovered
            projection = analysis.regulationProjection
            if transport.request == initialPlayback {
              transport.seek(max(0, recovered.impact - 0.30), play: true)
            }
          }
        }
        .onDisappear { transport.pause() }
        .fullScreenCover(isPresented: $showCourse) { CourseReplay(shot: shot) }
        .sheet(isPresented: $showFlight) {
          if let projection {
            FlightView(projection: projection, foam: shot.calibration.foam != nil, autoplay: true)
          }
        }
    }
  }

  private func controls(_ time: Double) -> some View {
    let running = transport.player.rate > 0
    let end = max(0.001, transport.duration)
    return HStack(spacing: 12) {
      Button {
        if running {
          transport.pause()
        } else if time >= end - 0.002 {
          transport.seek(start, play: true)
        } else {
          transport.player.playImmediately(atRate: transport.speed)
        }
      } label: {
        Image(systemName: running ? "pause.fill" : "play.fill").frame(width: 32, height: 44)
      }
      .accessibilityLabel(running ? "Pause" : "Play").accessibilityIdentifier("replayPlay")
      Button {
        transport.seek(0, play: true)
      } label: {
        Image(systemName: "backward.end.fill").frame(width: 30, height: 44)
      }.accessibilityLabel("Full swing").accessibilityIdentifier("fullSwing")
      Slider(
        value: Binding(
          get: { min(end, max(0, time)) },
          set: {
            scrub = $0
            transport.seek($0)
          }), in: 0...end,
        onEditingChanged: { editing in
          if editing { transport.pause() } else { scrub = nil }
        }
      ).tint(accent).accessibilityLabel("Replay time")
      Text(String(format: "%.2f s", time)).font(.caption.monospacedDigit())
      if trace != nil {
        Button("Impact") { transport.seek(start, play: true) }.accessibilityIdentifier(
          "impactReplay")
      }
      Menu {
        ForEach([Float(0.125), 0.25, 0.5, 1], id: \.self) { rate in
          Button(speedLabel(rate)) {
            transport.speed = rate
            if transport.player.rate > 0 { transport.player.rate = rate }
          }
        }
      } label: {
        Text(speedLabel(transport.speed)).frame(minWidth: 40)
      }.accessibilityLabel("Playback speed").accessibilityIdentifier("replaySpeed")
    }.font(.subheadline.bold()).tint(accent).disabled(transport.duration <= 0)
  }

  private func speedLabel(_ rate: Float) -> String {
    rate == 1 ? "1×" : "1/\(Int(1/rate))×"
  }
}

private struct ReplayButton: ButtonStyle {
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.font(.footnote.bold()).minimumScaleFactor(0.80)
      .frame(width: 76).frame(minHeight: 44).padding(.vertical, 6)
      .background(
        panel.opacity(configuration.isPressed ? 0.6 : 1), in: RoundedRectangle(cornerRadius: 16))
  }
}
