import AVKit
import SwiftUI

/// Keep points in the upright detector frame and times in movie seconds so
/// landscape and portrait tracks stay aligned through slow motion and seeks.
struct CameraTrace {
  struct Sample {
    let point: Pixel
    let time: Double
  }
  let samples: [Sample]
  let imageSize: CGSize
  let frame: Double
  let speed: Double?

  init?(_ analysis: Analysis?, setup: Calibration, fps: Int, includeUnfitted: Bool = false) {
    guard let analysis, fps > 0, setup.readout.isFinite,
      let first = analysis.track.first, let last = analysis.times.last,
      analysis.track.count >= 2,
      zip(analysis.track, analysis.track.dropFirst()).allSatisfy({ $0.time < $1.time }),
      analysis.track.allSatisfy({
        $0.time.isFinite && $0.time <= last + 1 / Double(fps) && (0..<960).contains($0.pixel.x)
          && (0..<540).contains($0.pixel.y)
      })
    else { return nil }
    frame = 1 / Double(fps)
    imageSize = CGSize(width: 960, height: 540)
    // Analysis offsets each detection by the sensor row readout. Undo that
    // correction so the line advances on the actual frame presentation time.
    let observations = analysis.track.map { detection in
      let row = (detection.pixel.y + 0.5) / 540 - 0.5
      return Sample(point: detection.pixel, time: detection.time - setup.readout * row)
    }
    guard let start = observations.first,
      zip(observations, observations.dropFirst()).allSatisfy({ $0.time < $1.time })
    else { return nil }
    if let launch = analysis.launch {
      guard analysis.track.count >= (analysis.live3D != nil ? 4 : 5), launch.impactSeconds.isFinite,
        launch.impactSeconds >= 0, launch.impactSeconds <= first.time else { return nil }
      speed = launch.mph.isFinite && launch.mph > 0 ? launch.mph : nil
      samples = [Sample(point: setup.ball, time: min(launch.impactSeconds, start.time))] + observations
    } else {
      // A failed fit may still have linked detections. Never add an assumed
      // address point, speed or contact time to a partial track.
      guard includeUnfitted, start.time >= 0,
        observations.allSatisfy({ point in
          analysis.times.contains { abs($0 - point.time) <= 0.0001 }
        }) else { return nil }
      speed = nil
      samples = observations
    }
  }

  /// The portrait solver saves crop coordinates and frame indices. It has
  /// already handled rolling shutter in the launch fit. Replay uses movie PTS.
  init?(portrait result: PortraitAnalysis, setup: PortraitGeometry, times: [Double]) {
    if let reading = result.live3D {
      let samples3D = reading.detections.map {
        Sample(point: Pixel(539 - $0.pixel.y, $0.pixel.x),
          time: $0.time - reading.readout * (($0.pixel.y + 0.5) / 540 - 0.5))
      }
      guard samples3D.count >= 2, zip(samples3D, samples3D.dropFirst()).allSatisfy({ $0.time < $1.time })
      else { return nil }
      speed = reading.launch?.mph
      frame = 1 / 240
      imageSize = CGSize(width: 540, height: 960)
      samples = samples3D
      return
    }
    guard let speedEstimate = result.values.first,
      let window = try? PortraitMovie.window(at: result.frame, times: times, foam: result.foam != nil),
      !result.track.isEmpty
    else { return nil }
    var points = [Sample]()
    for row in result.track {
      guard row.count >= 3, (0..<Double(window.count)).contains(row[0]), row[0].rounded() == row[0],
        (0..<464).contains(row[1]), (0..<192).contains(row[2])
      else { return nil }
      let t = times[window.lowerBound + Int(row[0])]
      guard t >= 0, t > (points.last?.time ?? -1) else { return nil }
      let p = Pixel(row[1] + Double(setup.offset[0]), row[2] + Double(setup.offset[1]))
      points.append(Sample(point: p, time: t))
    }
    let origin = setup.alignment.ballRaw
    let raw = result.foam == nil ? origin : result.refinedFoamBall ?? origin
    guard raw.distance(origin) <= 6 else { return nil }
    let ball = Pixel(539 - raw.y, raw.x)
    let start = min(times[result.frame], points[0].time)
    samples = [Sample(point: ball, time: start)] + points
    imageSize = CGSize(width: 540, height: 960)
    frame = 1 / 240.0
    speed = !result.measurementWithheld && speedEstimate > 0 ? speedEstimate : nil
  }

  func screen(_ p: Pixel, in size: CGSize) -> CGPoint {
    CGPoint(
      x: (p.x + 0.5) * size.width / imageSize.width, y: (p.y + 0.5) * size.height / imageSize.height
    )
  }

  // A no-read may have body and club observations without a ball trace.
  static func portraitPoint(_ p: Pixel, in size: CGSize) -> CGPoint {
    CGPoint(x: (p.x + 0.5) * size.width / 540, y: (p.y + 0.5) * size.height / 960)
  }

  // Project a horizontal tangent to the estimated face through the
  // address point. The setup matrix is in upright camera axes (y up).
  func faceBearing(_ degrees: Double, setup: PortraitGeometry) -> Double? {
    guard portrait, degrees.isFinite else { return nil }
    let a = degrees * .pi / 180
    let tangent = setup.matrix.map { cos(a) * $0[1] - sin(a) * $0[0] }
    let p = samples[0].point
    let dx = setup.focal * tangent[0] - (p.x - 269.5) * tangent[2]
    let dy = -setup.focal * tangent[1] - (p.y - 479.5) * tangent[2]
    guard hypot(dx, dy) > 1 else { return nil }
    return atan2(dy, dx)
  }

  var portrait: Bool { imageSize.height > imageSize.width }
  var impact: Double { samples[0].time }

  func visible(at time: Double) -> ArraySlice<Sample> {
    samples.prefix { $0.time <= time + 0.000001 }
  }

  func path(at time: Double, size: CGSize) -> Path {
    var path = Path()
    var previous: Sample?
    for sample in visible(at: time) {
      let p = screen(sample.point, in: size)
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

/// Screen-space drawing shared by the player, frame inspector and club close-up.
struct TrackingOverlay: View {
  let trace: CameraTrace?
  let club: ClubReplay?
  let time: Double
  var zoom: CGFloat = 1
  var delivery: ImpactReading?
  var faceBearing: Double?
  var zoomAnchor: UnitPoint = .center
  var portrait = false

  static func labelRect(anchor: CGPoint, text: CGSize, size: CGSize, left: Bool) -> CGRect {
    let w = min(text.width + 18, size.width)
    let h = min(text.height + 10, size.height)
    let x = left ? anchor.x - 20 - w : anchor.x + 20
    let y = anchor.y > h + 24 ? anchor.y - h - 16 : anchor.y + 16
    return CGRect(
      x: min(max(0, x), size.width - w), y: min(max(0, y), size.height - h),
      width: w, height: h)
  }

  var body: some View {
    Canvas { ctx, size in
      func screen(_ p: Pixel) -> CGPoint {
        if let trace { return trace.screen(p, in: size) }
        if portrait { return CameraTrace.portraitPoint(p, in: size) }
        return CGPoint(x: (p.x + 0.5) * size.width / 960, y: (p.y + 0.5) * size.height / 540)
      }
      func line(_ path: Path, color: Color, width: CGFloat) {
        for (w, c) in [(width + 2, Color.black.opacity(0.65)), (width, color)] {
          ctx.stroke(
            path, with: .color(c),
            style: StrokeStyle(lineWidth: w / zoom, lineCap: .round, lineJoin: .round))
        }
      }
      func badge(_ title: String, at p: CGPoint, color: Color, left: Bool) {
        // Draw labels in the visible viewport so close-up keeps the same type size.
        let x = (1 - 1 / zoom) * zoomAnchor.x * size.width
        let y = (1 - 1 / zoom) * zoomAnchor.y * size.height
        let anchor = CGPoint(x: (p.x - x) * zoom, y: (p.y - y) * zoom)
        guard CGRect(origin: .zero, size: size).contains(anchor) else { return }
        var canvas = ctx
        canvas.translateBy(x: x, y: y)
        canvas.scaleBy(x: 1 / zoom, y: 1 / zoom)
        let text = canvas.resolve(
          Text(title).font(.caption.bold().monospacedDigit()).foregroundColor(color))
        let rect = Self.labelRect(anchor: anchor, text: text.measure(in: size), size: size, left: left)
        var leader = Path()
        leader.move(to: anchor)
        leader.addLine(to: CGPoint(x: rect.midX, y: rect.midY))
        canvas.stroke(leader, with: .color(color), lineWidth: 1)
        canvas.fill(Path(roundedRect: rect, cornerRadius: 7), with: .color(ink.opacity(0.94)))
        canvas.draw(text, at: CGPoint(x: rect.midX, y: rect.midY))
      }
      if let club {
        let visible = club.samples.prefix { $0.time <= time + 0.000001 }
        var solid = Path()
        var back = Path()
        var filled = Path()
        for (previous, sample) in zip(visible, visible.dropFirst()) {
          guard sample.time - previous.time < 0.005, previous.takeaway == sample.takeaway else {
            continue
          }
          let ends = [screen(previous.point), screen(sample.point)]
          if previous.interpolated || sample.interpolated {
            filled.addLines(ends)
          } else if sample.takeaway {
            back.addLines(ends)
          } else {
            solid.addLines(ends)
          }
        }
        line(back, color: Color(red: 0.77, green: 0.67, blue: 1), width: 2)
        line(solid, color: clubColor, width: 2.5)
        ctx.stroke(filled, with: .color(clubColor), style: StrokeStyle(lineWidth: 2 / zoom, dash: [3 / zoom, 2 / zoom]))
        if let head = visible.last, time - head.time < 1.0 / 240 - 0.000001 {
          let p = screen(head.point)
          let speed = delivery?.speed.map { String(format: "%.1f mph", $0) } ?? club.speed
          var label = speed.map { "Strike ≈ " + $0 } ?? "Clubhead"
          if head.takeaway { label = "Backswing" }
          if head.interpolated { label = "Estimated position" }
          if let face = delivery?.face, let trace, abs(time - trace.impact) < 0.035 {
            label += "\nFace ≈ " + ImpactReading.angle(face, lateral: true)
          }
          badge(label, at: p, color: head.takeaway ? Color(red: 0.77, green: 0.67, blue: 1) : clubColor, left: true)
          if let shaft = head.shaft, !head.interpolated {
            var path = Path()
            path.move(to: screen(shaft.bottom))
            path.addLine(to: screen(shaft.top))
            line(path, color: .white, width: 1.8)
          }
          if let edge = head.edge {
            line(edge.line(center: screen(edge.center), halfWidth: 15 / zoom), color: .white, width: 2)
          } else {
            let r = 8 / zoom
            line(
              Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r)),
              color: clubColor, width: 2)
          }
        }
      }
      if let trace {
        if let faceBearing, time >= trace.impact - 0.000001 {
          // Leave the projected face at contact. The white rim follows
          // image evidence independently as the head moves past the ball.
          let p = screen(trace.samples[0].point)
          let dx = 20 * cos(faceBearing) / zoom
          let dy = 20 * sin(faceBearing) / zoom
          var bar = Path()
          bar.move(to: CGPoint(x: p.x - dx, y: p.y - dy))
          bar.addLine(to: CGPoint(x: p.x + dx, y: p.y + dy))
          line(bar, color: .orange, width: 3)
        }
        guard let head = trace.visible(at: time).last else { return }
        line(trace.path(at: time, size: size), color: accent, width: 3)
        // Keep the trail but remove the marker when the ball leaves the crop.
        guard time - head.time < trace.frame - 0.000001 else { return }
        let p = trace.screen(head.point, in: size)
        if let speed = trace.speed {
          badge(String(format: "Ball ≈ %.1f mph", speed), at: p, color: accent, left: false)
        } else {
          badge("Ball", at: p, color: accent, left: false)
        }
        let r = 7 / zoom
        line(
          Path(ellipseIn: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r)),
          color: accent, width: 2)
      }
    }.allowsHitTesting(false).accessibilityHidden(true)
  }
}

extension ClubTrack.Edge {
  func line(center: CGPoint, halfWidth w: CGFloat) -> Path {
    var path = Path()
    path.move(to: CGPoint(x: center.x - w, y: center.y - slope * w))
    path.addLine(to: CGPoint(x: center.x + w, y: center.y + slope * w))
    return path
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
  @Published private(set) var position = 0.0
  private var observer: Any?
  private var seeking = false

  // A player time observer also fires during ordinary playback, independent
  // of animation cadence, SwiftUI invalidations and slider gestures.
  func observe() {
    guard observer == nil else { return }
    observer = player.addPeriodicTimeObserver(
      forInterval: CMTime(value: 1, timescale: 240),
      queue: .main
    ) { [weak self] _ in
      MainActor.assumeIsolated {
        guard let self, !self.seeking else { return }
        let now = self.player.currentTime().seconds
        if now.isFinite { self.position = now }
      }
    }
  }

  func stop() {
    pause()
    if let observer { player.removeTimeObserver(observer) }
    observer = nil
  }

  func load(_ url: URL, start: Double, autoplay: Bool) async {
    do {
      let asset = AVURLAsset(url: url)
      let length = try await asset.load(.duration).seconds
      guard length.isFinite, length > 0 else { throw Issue("Empty clip") }
      guard !Task.isCancelled else { return }
      duration = length
      player.replaceCurrentItem(with: AVPlayerItem(asset: asset))
      seek(start, play: autoplay)
    } catch { failed = true }
  }

  func resume() {
    request += 1
    seeking = false
    player.playImmediately(atRate: speed)
  }

  func pause() {
    request += 1
    seeking = false
    player.pause()
    let now = player.currentTime().seconds
    if now.isFinite { position = now }
  }

  func seek(_ seconds: Double, play: Bool = false) {
    pause()
    let token = request
    let target = CMTime(seconds: min(duration, max(0, seconds)), preferredTimescale: 60000)
    seeking = true
    position = target.seconds
    player.seek(to: target, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] done in
      Task { @MainActor in
        guard let self, token == self.request else { return }
        self.seeking = false
        guard done, play else { return }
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
  @State private var club: ClubReplay?
  @State private var portraitData: ImpactReading?
  @State private var motionClip: FullSwingClip?
  @State private var motionSource: PortraitAnalysis?
  @State private var needsClubExtension = false
  @State private var motion: SwingMotion?
  @State private var motionPrediction: SwingPrediction?
  @State private var motionEnabled = false
  @State private var inspectionRequest: Int?
  @State private var automaticPlayback: Int?
  @State private var motionFailure: String?
  @State private var showingMotion = false
  @State private var faceBearing: Double?
  @State private var showImpact = false
  @State private var showClub = false
  @State private var closeUp = false
  @State private var choosingSpeed = false
  @State private var launch: Launch?
  private let clubEligible: Bool
  @State private var showFlight = false
  @State private var showCourse = false

  init(shot: Shot) {
    self.shot = shot
    clubEligible = shot.portraitClipID == nil && shot.supportsClubReplay
    _launch = State(initialValue: shot.analysis?.launch)
    _trace = State(
      initialValue: shot.portraitClipID == nil
        ? CameraTrace(shot.analysis, setup: shot.calibration, fps: shot.capture.fps) : nil)
    _projection = State(initialValue: shot.analysis?.regulationProjection ?? shot.rangeFlight)
  }

  // A full-swing archive entry does not necessarily belong to a game.
  // Use the same movie and replay controls without saving a new shot.
  init(clip: FullSwingClip) {
    var setup = Calibration.initial
    setup.foam = clip.foam
    self.init(
      shot: Shot(
        id: clip.id, date: clip.requestedAt, calibration: setup,
        capture: clip.capture, reference: Reference(club: clip.club), portraitClipID: clip.id,
        golferID: clip.golferID))
  }

  private var portrait: Bool { shot.portraitClipID != nil }

  private var impactData: ImpactReading? {
    portraitData ?? ImpactReading.saved(shot, reading: club?.reading)
  }

  private var start: Double { max(0, (trace?.impact ?? 0) - 0.15) }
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
      let time = transport.position
      VStack(spacing: 0) {
        GeometryReader { geometry in
          let tall = geometry.size.height > geometry.size.width
          let layout =
            tall ? AnyLayout(VStackLayout(spacing: 6)) : AnyLayout(HStackLayout(spacing: 4))
          let bar =
            tall ? AnyLayout(HStackLayout(spacing: 8)) : AnyLayout(VStackLayout(spacing: 12))
          layout {
            bar {
              Text(title).multilineTextAlignment(.center).font(.subheadline.bold())
                .lineLimit(3).minimumScaleFactor(0.75)
              Spacer()
              if let trace, showTracer {
                if let speed = trace.speed {
                  VStack(spacing: 3) {
                    Text(
                      shot.calibration.foam != nil
                        ? "Foam launch" : (portrait ? "Ball · est." : "Ball launch")
                    ).font(.caption2)
                    Text(String(format: "%.1f mph", speed)).font(.caption.bold().monospacedDigit())
                  }.foregroundStyle(accent).accessibilityIdentifier("launchSpeed")
                }
                if portrait {
                  VStack(spacing: 3) {
                    Text("Club · strike").font(.caption2)
                    Text(portraitData?.speed.map { String(format: "%.1f mph", $0) }
                      ?? (club?.samples.isEmpty == false ? "Tracked" : "—"))
                      .font(.caption.bold().monospacedDigit())
                  }.foregroundStyle(clubColor).accessibilityIdentifier("portraitClubTrace")
                  if let face = portraitData?.face {
                    Button {
                      transport.seek(trace.impact)
                    } label: {
                      VStack(spacing: 3) {
                        Label("Face", systemImage: "pause.circle").font(.caption2)
                        Text(ImpactReading.angle(face, lateral: true)).font(.caption.bold().monospacedDigit())
                      }.foregroundStyle(.orange)
                    }.accessibilityLabel("Pause at estimated face angle")
                      .accessibilityIdentifier("inspectFace")
                  }
                }
                if !portrait && launch == nil {
                  Text("Detections only").font(.caption.bold()).foregroundStyle(quiet)
                } else if clubEligible {
                  Button {
                    transport.pause()
                    showClub = true
                  } label: {
                    VStack(spacing: 4) {
                      Label("Club", systemImage: "scope")
                      Text(
                        impactData?.speed.map { String(format: "%.1f mph", $0) } ?? club?.speed
                          ?? (club == nil
                            ? "Tracking…"
                            : (club?.samples.isEmpty == true ? "No track" : "View track"))
                      )
                      .font(.caption2.monospacedDigit())
                    }
                  }.foregroundStyle(clubColor).disabled(club == nil)
                    .accessibilityIdentifier("clubZoom")
                }
              }
              if trace != nil || club?.samples.isEmpty == false || motionClip != nil {
                Button {
                  showTracer.toggle()
                  if !showTracer {
                    motionEnabled = false
                    automaticPlayback = nil
                  }
                } label: {
                  VStack(spacing: 6) {
                    Image(
                      systemName: showTracer
                        ? "point.topleft.down.to.point.bottomright.curvepath.fill" : "eye.slash")
                    Text("Tracer")
                  }
                }.foregroundStyle(showTracer ? accent : linen)
                  .accessibilityIdentifier("toggleTracer")
                  .accessibilityValue(showTracer ? "On" : "Off")
              }
            }.frame(width: tall ? nil : 78)
            ZStack(alignment: .bottom) {
              if transport.failed || transport.player.currentItem?.status == .failed {
                Label("Video unavailable", systemImage: "video.slash")
              } else {
                Color.black
                  .aspectRatio(portrait ? 9 / 16.0 : 16 / 9.0, contentMode: .fit)
                  .overlay {
                    GeometryReader { surface in
                      let zoom: CGFloat = closeUp ? 2.5 : 1
                      MovieSurface(player: transport.player)
                        .overlay {
                          if showTracer, let motion {
                            SwingMotionOverlay(motion: motion, trace: trace, time: time, zoom: zoom,
                              inspecting: motionEnabled)
                          }
                          if showTracer, trace != nil || club?.samples.isEmpty == false {
                            let pts = motion?.traceTime(at: time) ?? time
                            TrackingOverlay(trace: trace, club: club, time: pts, zoom: zoom,
                              delivery: impactData, faceBearing: faceBearing, zoomAnchor: zoomAnchor,
                              portrait: portrait)
                          }
                        }
                        .frame(width: surface.size.width, height: surface.size.height)
                        .scaleEffect(zoom, anchor: zoomAnchor)
                        .allowsHitTesting(false)
                    }.clipped()
                  }
                if transport.duration == 0 {
                  ProgressView("Preparing replay…").tint(accent).padding(.bottom, 28)
                } else if trace == nil {
                  Text(checking ? "Checking ball path…" : "No reliable ball path")
                    .font(.caption.bold()).padding(9).background(ink.opacity(0.9), in: Capsule())
                    .padding(.bottom, 8)
                }
              }
            }.frame(maxWidth: .infinity, maxHeight: .infinity)
              .overlay(alignment: .topLeading) {
                if motionClip != nil {
                  motionButton.padding(6)
                }
              }
            bar {
              Button("Done") { dismiss() }.accessibilityIdentifier("closeVideo")
              Spacer()
              if impactData != nil {
                Button {
                  transport.pause()
                  showImpact = true
                } label: {
                  VStack(spacing: 4) {
                    Image(systemName: "chart.bar.xaxis")
                    Text("Analysis")
                  }
                }.accessibilityIdentifier("impactAnalysis")
              }
              if portrait && trace != nil {
                Button {
                  closeUp.toggle()
                } label: {
                  VStack(spacing: 4) {
                    Image(systemName: closeUp ? "minus.magnifyingglass" : "plus.magnifyingglass")
                    Text(closeUp ? "Full view" : "Close-up")
                  }
                }.foregroundStyle(clubColor).accessibilityIdentifier("portraitZoom")
              }
              if shot.game != nil && GolfRuntime.available() {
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
            }.frame(width: tall ? nil : 78)
          }.padding(.horizontal, tall ? 8 : 0)
        }.padding(.vertical, 8).buttonStyle(ReplayButton())
        if motionEnabled, let motion {
          SwingMotionControls(motion: motion, time: time, seek: { transport.seek($0) }) {
            transport.pause()
            showingMotion = true
          }
        }
        controls(time).padding(.horizontal, 8).frame(height: 50).frost()
          .padding(.bottom, 6)
      }
      .foregroundStyle(linen).background(backdrop)
      .statusBarHidden().persistentSystemOverlays(.hidden)
      .task {
        guard transport.duration == 0 else { return }
        if shot.portraitClipID != nil {
          await loadPortrait()
          return
        }
        await loadHorizontal()
      }
      .task(id: showTracer && motionClip != nil && motionFailure == nil, priority: .utility) {
        guard showTracer, let motionClip, motion == nil, motionFailure == nil else { return }
        await analyzeMotion(motionClip)
      }
      .sheet(isPresented: $showingMotion) {
        if let motion {
          SwingMotionDetails(
            motion: motion, time: transport.position, result: motionSource, data: impactData,
            prediction: motionPrediction,
            seek: { transport.seek($0) })
        }
      }
      .onAppear { transport.observe() }
      .onDisappear { transport.stop() }
      .fullScreenCover(isPresented: $showClub) {
        if let club, let launch { ClubZoom(shot: shot, club: club, launch: launch) }
      }
      .fullScreenCover(isPresented: $showCourse) { CourseReplay(shot: shot) }
      .sheet(isPresented: $showImpact) {
        if let data = impactData {
          ShotInspection(shot: shot, initial: .impact, replayReading: data)
        }
      }
      .sheet(isPresented: $showFlight) {
        if let projection {
          FlightView(projection: projection, foam: shot.calibration.foam != nil, autoplay: true,
            cameraRelative: shot.capture.cameraRelative == true)
        }
      }
    }
  }

  private func loadHorizontal() async {
    let partial = launch == nil && shot.error == nil
      ? CameraTrace(shot.analysis, setup: shot.calibration, fps: shot.capture.fps, includeUnfitted: true)
      : nil
    let prepareClub = clubEligible && (trace != nil || partial != nil)
    await transport.load(shot.movie, start: start, autoplay: !prepareClub)
    guard !Task.isCancelled, !transport.failed else { return }
    let initial = transport.request
    var source = shot
    if trace == nil, shot.analysis?.live3D == nil, shot.analysis?.status == "No reliable flight", shot.error == nil,
      !shot.capture.demo, Assets.hasDetector {
      // Recheck misses for viewing only. Pass the recovered detections to
      // club tracking as well, so it avoids the ball on the correct frames.
      checking = true
      if let analysis = try? await Analyzer.analyze(
        shot.movie, calibration: shot.calibration,
        impactWindow: shot.roundID != nil && transport.duration < 2.5),
        let recovered = CameraTrace(analysis, setup: shot.calibration, fps: shot.capture.fps,
                                    includeUnfitted: partial == nil),
        !Task.isCancelled {
        source.analysis = analysis
        trace = recovered
        launch = analysis.launch
        projection = analysis.regulationProjection
      }
      checking = false
    }
    guard !Task.isCancelled else { return }
    if trace == nil { trace = partial }
    if clubEligible, let trace {
      let result = await ClubReplay.load(source, launch: launch, firstDetection: trace.impact)
      guard !Task.isCancelled else { return }
      club = result
    }
    // Never override a user seek or pause during analysis.
    if initial == transport.request, prepareClub || (shot.analysis?.launch == nil && trace != nil) {
      transport.seek(start, play: true)
    }
  }

  private var zoomAnchor: UnitPoint {
    guard let trace, let address = trace.samples.first?.point else { return .center }
    // Anchor the enlarged image so the ball is just below center, leaving
    // room for both the approaching club and the first part of the flight.
    let p = trace.screen(address, in: CGSize(width: 1, height: 1))
    return UnitPoint(
      x: min(1, max(0, (2.5 * p.x - 0.5) / 1.5)),
      y: min(1, max(0, (2.5 * p.y - 0.65) / 1.5)))
  }

  private func loadPortrait() async {
    guard let clip = shot.loadPortraitClip(), let times = clip.clock?.seconds,
      clip.capture.fps == 240, !clip.interrupted, !clip.mountChanged, times.count >= 3
    else {
      await transport.load(shot.movie, start: 0, autoplay: true)
      return
    }
    guard let setup = try? PortraitGeometry(clip), let saved = PortraitAnalysis.saved(clip) else {
      await transport.load(shot.movie, start: 0, autoplay: true)
      guard !transport.failed, !Task.isCancelled else { return }
      automaticPlayback = transport.request
      motionClip = clip
      return
    }
    portraitData = shot.sharedImpact?.selected == nil ? .portrait(saved, club: clip.club) : ImpactReading.saved(shot)
    checking = true
    await transport.load(shot.movie, start: max(0, times[saved.frame] - 0.15), autoplay: false)
    guard !transport.failed, !Task.isCancelled else { return }
    let initial = transport.request
    // Older analyses can follow a club highlight as the ball. Recheck only
    // the saved impact window in memory, leaving the original score intact.
    let result: PortraitAnalysis?
    if saved.model == "trail-arm-v2" && PortraitAnalysis.available {
      result = try? await PortraitAnalysis.analyze(clip, at: saved.frame)
    } else if ["trail-arm-v3", "trail-arm-v4"].contains(saved.model),
      let window = try? PortraitMovie.window(at: saved.frame, times: times),
      let detector = PortraitClubHead.bundled,
      let frames = try? await PortraitMovie.readFrames(
        clip: clip, origin: setup.offset, burst: window.lowerBound..<(window.lowerBound + 5),
        color: false, club: true)
    {
      // Add only the pre-impact overlay. Preserve the original launch, flight,
      // impact and score even when a newer flight model is installed.
      var copy = saved
      let d = 0.04267 * setup.focal / sqrt(setup.eye.reduce(0) { $0 + $1 * $1 })
      if let approach = try? detector.approach(
        frames: frames.club, address: Pixel(setup.address[0], setup.address[1]), diameter: d)
      {
        copy.clubApproach = approach
      }
      result = copy
    } else {
      result = saved
    }
    if let result, !Task.isCancelled,
      let path = CameraTrace(portrait: result, setup: setup, times: times)
    {
      trace = path
      portraitData = shot.sharedImpact?.selected == nil ? .portrait(result, club: clip.club) : ImpactReading.saved(shot)
      faceBearing = portraitData?.face.flatMap { path.faceBearing($0, setup: setup) }
      club = await ClubReplay.portrait(clip, result: result, geometry: setup)
    }
    checking = false
    guard !Task.isCancelled else { return }
    if initial == transport.request {
      transport.seek(start, play: true)
      automaticPlayback = transport.request
    }
    if trace != nil { motionSource = result }
    needsClubExtension = club?.samples.isEmpty == false
    motionClip = clip
  }

  private var motionButton: some View {
    VStack(alignment: .leading, spacing: 4) {
      Button {
        motionFailure = nil
        motionEnabled.toggle()
        if motionEnabled {
          transport.pause()
          inspectionRequest = transport.request
          closeUp = false
          showTracer = true
          if let motion { transport.seek(motion.reviewTime) }
        }
      } label: {
        HStack(spacing: 6) {
          if showTracer && motion == nil && motionFailure == nil {
            ProgressView().controlSize(.small).tint(.mint)
            Text("Tracking swing…")
          } else {
            Label("Motion", systemImage: "figure.golf")
          }
        }.font(.caption.bold()).foregroundStyle(showTracer ? Color.mint : Color.white)
          .padding(.horizontal, 12).padding(.vertical, 8).background(.black.opacity(0.78), in: Capsule())
          .frame(minHeight: 44).contentShape(Rectangle())
      }.buttonStyle(.plain).accessibilityIdentifier("motionToggle")
        .accessibilityValue(motionStatus)
      if let motionFailure {
        Text(motionFailure).font(.caption).padding(6).background(.black.opacity(0.85))
      }
    }
  }

  private var motionStatus: String {
    if motionFailure != nil { return "Unavailable" }
    if !showTracer { return "Off" }
    if motion == nil { return "Tracking" }
    return motionEnabled ? "Inspecting" : "On"
  }

  // Run the extended tracker and serial Vision reader on the utility task only
  // while Tracer is on. Load the two video passes sequentially to bound memory.
  // A missing flight estimate must not hide independently observed motion.
  private func analyzeMotion(_ clip: FullSwingClip) async {
    guard let times = clip.clock?.seconds else { return }
    let result = motionSource
    let index = result?.frame ?? SwingMotion.triggerFrame(
      offset: clip.automatic?.offsetSeconds, times: times)
    let geometry = try? PortraitGeometry(clip)
    let raw = clip.automatic?.ballRaw ?? clip.alignment?.ballRaw
    let address = trace?.samples.first?.point ?? raw.map { Pixel(539 - $0.y, $0.x) }
    if needsClubExtension, let trace, let address, let club {
      let flight = trace.samples.dropFirst().map {
        Detection(pixel: $0.point, diameter: 0, time: $0.time, probability: 1)
      }
      let longer = try? await club.extendedPortrait(clip, address: address, flight: flight)
      guard !Task.isCancelled else { return }
      if let longer { self.club = longer }
      needsClubExtension = false
    }
    var diameter = result?.track.first.flatMap { $0.count >= 4 ? $0[3] : nil }
    if let geometry, diameter == nil {
      let physical = clip.foam.map { $0.diameterMM / 1000 } ?? 0.04267
      diameter = physical * geometry.focal / sqrt(geometry.eye.reduce(0) { $0 + $1 * $1 })
    }
    if trace == nil, club == nil, let geometry, let index, let diameter {
      let approach = await ClubReplay.unscoredPortrait(
        clip, frame: index, geometry: geometry, diameter: diameter)
      guard !Task.isCancelled else { return }
      club = approach
    }
    do {
      let reading = try await SwingMotion.read(
        clip: clip, impact: index, address: address, ballDiameter: diameter,
        ball: trace?.samples.dropFirst().map { ($0.time, $0.point) } ?? [], club: club?.samples ?? [])
      guard !Task.isCancelled, showTracer else { return }
      if let geometry, let result {
        motionPrediction = SwingPrediction.estimate(
          result: result, geometry: geometry, motion: reading, times: times)
      }
      motion = reading
      if motionEnabled, transport.request == inspectionRequest {
        transport.seek(reading.reviewTime)
      } else if !motionEnabled, transport.request == automaticPlayback, !closeUp,
        let first = reading.firstObservation, transport.position > reading.reviewTime {
        // If the first pass played before tracking finished, show the new
        // overlay once. Any explicit seek, pause or speed change takes priority.
        transport.seek(max(first, reading.reviewTime - 0.5), play: true)
      }
    } catch {
      guard !Task.isCancelled else { return }
      motionFailure = "Motion unavailable. Tap to retry."
      motionEnabled = false
    }
  }

  private func controls(_ time: Double) -> some View {
    let running = transport.player.rate > 0
    let end = max(0.001, transport.duration)
    return HStack(spacing: 5) {
      if choosingSpeed {
        ForEach([Float(0.03125), 0.0625, 0.125, 0.25, 0.5, 1], id: \.self) { rate in
          Button {
            automaticPlayback = nil
            transport.speed = rate
            if transport.player.rate > 0 { transport.player.rate = rate }
            choosingSpeed = false
          } label: {
            Text(speedLabel(rate)).frame(maxWidth: .infinity, minHeight: 40)
              .background(
                transport.speed == rate ? accent.opacity(0.20) : .clear, in: Capsule())
          }
        }
        Button {
          choosingSpeed = false
        } label: {
          Image(systemName: "xmark").frame(width: 44, height: 44)
        }.accessibilityLabel("Close playback speeds")
      } else {
        Button {
          if running {
            transport.pause()
          } else if time >= end - 0.002 {
            transport.seek(start, play: true)
          } else {
            transport.resume()
          }
        } label: {
          Image(systemName: running ? "pause.fill" : "play.fill").frame(width: 32, height: 44)
        }
        .accessibilityLabel(running ? "Pause" : "Play").accessibilityIdentifier("replayPlay")
        Button {
          closeUp = false
          let takeaway = club?.samples.first(where: { $0.takeaway })?.time
          transport.seek(portrait ? max(0, (takeaway ?? 0) - 0.08) : 0, play: true)
        } label: {
          VStack(spacing: 2) {
            Image(systemName: "backward.end.fill")
            if portrait { Text("Swing").font(.caption2.bold()) }
          }.frame(width: 36, height: 44)
        }.accessibilityLabel("Full swing").accessibilityIdentifier("replayFullSwing")
        Slider(
          value: Binding(
            get: { min(end, max(0, time)) },
            set: {
              transport.seek($0)
            }), in: 0...end,
          onEditingChanged: { editing in
            if editing { transport.pause() }
          }
        ).tint(accent).accessibilityLabel("Replay time")
        Text(String(format: "%.2f s", time)).font(.caption.monospacedDigit())
          .accessibilityIdentifier("replayClock")
        if trace != nil {
          Button(!portrait && launch == nil ? "Track" : "Impact") {
            transport.seek(start, play: true)
          }.accessibilityIdentifier(
            "impactReplay")
        }
        Button {
          choosingSpeed = true
        } label: {
          Text(speedLabel(transport.speed)).frame(minWidth: 44, minHeight: 44)
        }.accessibilityLabel("Playback speed").accessibilityValue(speedLabel(transport.speed))
          .accessibilityIdentifier("replaySpeed")
      }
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
      .surface(fill: configuration.isPressed ? accent.opacity(0.25) : panel)
  }
}
