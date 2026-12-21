import SwiftUI

#if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
  import ARKit
  import AVFoundation
  import simd
#endif

/// This screen owns the camera exclusively. Its two callbacks run only after
/// AR has stopped. The scan stays in memory for one comparison in setup.
struct MatScanView: View {
  let onFinish: (MatScanSnapshot) -> Void
  let onSkip: () -> Void
  @Environment(\.scenePhase) private var scene
  #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
    @StateObject private var scan = MatScanSession()
  #endif

  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Label("Mat scan", systemImage: "viewfinder").font(.headline)
        Spacer()
        Button("Skip scan") {
          #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
            scan.stop()
          #endif
          onSkip()
        }.frame(minHeight: 44).accessibilityIdentifier("matScanSkip")
      }.padding(.horizontal, 20).padding(.vertical, 4)
      #if targetEnvironment(macCatalyst) || targetEnvironment(simulator)
        unavailable("Use an iPhone with world tracking.")
      #else
        liveScan
      #endif
    }
    // Keep ownership on the screen while the permission, preview and retry
    // views replace one another. Only leaving the screen should release it.
    #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
      .onChange(of: scene, initial: true) { _, phase in
        if phase == .active { scan.start() } else { scan.stop() }
      }
      .onDisappear { scan.stop() }
    #endif
    .foregroundStyle(linen).tint(accent).background(ink.ignoresSafeArea())
    .interactiveDismissDisabled().statusBarHidden()
  }

  private func unavailable(_ reason: String) -> some View {
    VStack(spacing: 12) {
      Image(systemName: "camera.viewfinder").font(.largeTitle).foregroundStyle(quiet)
      Text("Scan unavailable").font(.title2.bold()).accessibilityIdentifier("matScanUnavailable")
      Text(reason).foregroundStyle(quiet).multilineTextAlignment(.center)
    }.padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
    @ViewBuilder private var liveScan: some View {
      if let reason = scan.failure {
        unavailable(reason)
        Button("Try again") { scan.start() }.buttonStyle(GoButton()).padding(20)
      } else if let camera = scan.camera {
        MatScanPreview(camera: camera)
          .id(ObjectIdentifier(camera))
          .overlay { scan.guide.overlay.allowsHitTesting(false) }
          .clipped().contentShape(Rectangle())
          .gesture(SpatialTapGesture().onEnded { scan.mark($0.location) })
          .accessibilityElement(children: .ignore)
          .accessibilityLabel("Hitting mat")
          .accessibilityHint("Center the next mark and double tap to select it.")
          .accessibilityAction { scan.mark(CGPoint(x: camera.bounds.midX, y: camera.bounds.midY)) }
        VStack(spacing: 10) {
          HStack {
            Text(scan.guide.title).font(.title3.bold())
            Spacer()
            Button {
              scan.reset()
            } label: {
              Image(systemName: "arrow.counterclockwise").frame(width: 44, height: 44)
            }.accessibilityLabel("Restart scan")
          }
          Text(scan.guide.hint).font(.subheadline).foregroundStyle(quiet)
            .frame(maxWidth: .infinity, alignment: .leading)
          if scan.guide.mountedStep {
            Button("Compare in camera") {
              if let result = scan.finish() { onFinish(result) }
            }.buttonStyle(GoButton(fill: accent)).disabled(!scan.guide.ready)
              .accessibilityIdentifier("matScanCompare")
          }
        }.padding(.horizontal, 20).padding(.bottom, 18)
      } else {
        ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
      }
    }
  #endif
}

#if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
  private struct MatScanPreview: UIViewRepresentable {
    let camera: ARSCNView
    func makeUIView(context: Context) -> ARSCNView { camera }
    func updateUIView(_ uiView: ARSCNView, context: Context) {}
  }

  /// Only projected points leave the frame delegate. Never retain ARFrames.
  private struct MatScanGuide {
    var dots = Path()
    var a: CGPoint?
    var b: CGPoint?
    var marked = 0
    var sweep = 0.0
    var still = 0.0
    var ready = false
    var upright = true
    var issue: String?
    var mountedStep: Bool { marked == 2 }

    var title: String {
      if sweep < 1 { return "Sweep across the mat" }
      if marked == 0 { return "Tap the near mark" }
      if marked == 1 { return "Tap the far mark" }
      return ready ? "Phone steady" : "Mount the phone"
    }

    var hint: String {
      if let issue { return issue }
      if sweep < 1 { return "Move sideways with the mat in view." }
      if mountedStep {
        if !upright { return "Stand the phone upright, with the rear camera at the top." }
        return a == nil || b == nil
          ? "Bring both marks into view." : "Keep both marks visible on the stand."
      }
      if dots.isEmpty { return "Move slowly over the mat until dots appear." }
      return marked == 0
        ? "Choose a distinct spot on the dotted mat."
        : "Choose another spot at least 16 in farther toward the target."
    }

    var overlay: some View {
      ZStack {
        Canvas { context, _ in
          context.fill(dots, with: .color(linen.opacity(0.75)))
          if let a, let b {
            var line = Path()
            line.move(to: a)
            line.addLine(to: b)
            context.stroke(
              line, with: .color(accent), style: StrokeStyle(lineWidth: 3, dash: [6, 5]))
          }
        }
        if sweep < 1 {
          HStack(spacing: 16) {
            Image(systemName: "arrow.left")
            Image(systemName: "iphone")
            Image(systemName: "arrow.right")
          }.font(.title2.bold()).padding(14).frost()
        } else if !mountedStep {
          Image(systemName: "plus").font(.title2).shadow(radius: 2)
        } else if !upright {
          Image(systemName: "iphone.gen3").font(.largeTitle).foregroundStyle(accent).padding(12)
            .frost()
        }
        if let a { marker("A", a) }
        if let b { marker("B", b) }
        if sweep < 1 || mountedStep {
          VStack {
            Spacer()
            ProgressView(value: mountedStep ? still : sweep)
              .tint(ready ? .green : accent).padding(12).frost().frame(maxWidth: 190)
          }.padding(12)
        }
      }
    }

    private func marker(_ name: String, _ point: CGPoint) -> some View {
      Circle().stroke(accent, lineWidth: 3).frame(width: 16, height: 16)
        .overlay {
          Text(name).font(.caption.bold()).foregroundStyle(ink)
            .frame(width: 22, height: 22).background(accent, in: Circle())
            .offset(y: point.y < 36 ? 22 : -22)
        }.position(point)
    }
  }

  @MainActor
  private final class MatScanSession: NSObject, ObservableObject, @preconcurrency ARSessionDelegate
  {
    @Published private(set) var camera: ARSCNView?
    @Published private(set) var guide = MatScanGuide()
    @Published private(set) var failure: String?
    private var permission: Task<Void, Never>?
    private var tracker = MatScanTracker()
    private var planeID: UUID?
    private var marks = [SIMD3<Float>]()
    private var lastUpdate = -Double.infinity
    private var tapIssue: String?

    func start() {
      stop()
      failure = nil
      guard ARWorldTrackingConfiguration.isSupported else {
        failure = "World tracking is unavailable on this iPhone."
        return
      }
      permission = Task { [weak self] in
        let allowed = await AVCaptureDevice.requestAccess(for: .video)
        guard let self, !Task.isCancelled else { return }
        guard allowed else {
          failure = "Allow camera access in Settings or skip the scan."
          return
        }
        let view = ARSCNView(frame: .zero)
        camera = view
        let config = ARWorldTrackingConfiguration()
        config.planeDetection = [.horizontal]
        view.session.delegateQueue = .main
        view.session.delegate = self
        view.session.run(config)
      }
    }

    func stop() {
      permission?.cancel()
      permission = nil
      camera?.session.delegate = nil
      camera?.session.pause()
      camera?.isPlaying = false
      camera = nil
      reset()
    }

    func reset() {
      tracker = MatScanTracker()
      planeID = nil
      marks = []
      tapIssue = nil
      guide = MatScanGuide()
      lastUpdate = -.infinity
    }

    func session(_ session: ARSession, didFailWithError error: Error) {
      guard session === camera?.session else { return }
      stop()
      failure = "Camera tracking failed. Try again in better light."
    }

    func sessionWasInterrupted(_ session: ARSession) {
      guard session === camera?.session else { return }
      stop()
      failure = "Camera interrupted. Start a new scan."
    }

    func session(_ session: ARSession, cameraDidChangeTrackingState camera: ARCamera) {
      guard session === self.camera?.session else { return }
      if case .normal = camera.trackingState { return }
      reset()
    }

    func session(_ session: ARSession, didUpdate frame: ARFrame) {
      guard session === camera?.session, frame.timestamp - lastUpdate >= 1.0 / 15 else { return }
      update(frame)
    }

    func mark(_ point: CGPoint) {
      guard tracker.sweepProgress >= 1, marks.count < 2, let camera,
        let frame = camera.session.currentFrame, case .normal = frame.camera.trackingState,
        (0...0.3).contains(ProcessInfo.processInfo.systemUptime - frame.timestamp)
      else { return }
      guard
        let query = camera.raycastQuery(
          from: point, allowing: .existingPlaneGeometry, alignment: .horizontal),
        let hit = camera.session.raycast(query).first, let plane = hit.anchor as? ARPlaneAnchor,
        planeID == nil || planeID == plane.identifier
      else {
        tapIssue = "Tap a dotted spot on the same surface."
        return
      }
      // Keep local marks so both follow refinements to this plane's transform.
      let p = simd_inverse(plane.transform) * hit.worldTransform.columns.3
      let mark = SIMD3<Float>(p.x, 0, p.z)
      if let a = marks.first, !MatScanSnapshot.validPair(a: a, b: mark) {
        tapIssue = "Choose a point at least 16 in from A."
        return
      }
      tapIssue = nil
      planeID = plane.identifier
      marks.append(mark)
    }

    func finish() -> MatScanSnapshot? {
      guard let frame = camera?.session.currentFrame, frame.timestamp >= lastUpdate,
        case .normal = frame.camera.trackingState
      else {
        reset()
        return nil
      }
      if frame.timestamp > lastUpdate { update(frame) }
      guard guide.ready, let snapshot = tracker.snapshot(now: ProcessInfo.processInfo.systemUptime)
      else {
        guide.ready = false
        return nil
      }
      stop()
      return snapshot
    }

    private func update(_ frame: ARFrame) {
      guard let camera, !camera.bounds.isEmpty else { return }
      guard case .normal = frame.camera.trackingState else {
        reset()
        guide.issue = "Keep the mat and its edges in view. Move slowly."
        return
      }
      let planes = frame.anchors.compactMap { $0 as? ARPlaneAnchor }.filter {
        $0.alignment == .horizontal && (planeID == nil || $0.identifier == planeID)
      }
      if planeID != nil && planes.isEmpty {
        reset()
        guide.issue = "Surface changed. Scan the mat again."
        return
      }
      let pose = frame.camera.transform
      let viewport = camera.bounds
      func project(_ world: SIMD3<Float>) -> CGPoint? {
        let offset = SIMD4<Float>(world, 1) - pose.columns.3
        guard simd_dot(offset, pose.columns.2) < -0.05 else { return nil }
        let p = frame.camera.projectPoint(
          world, orientation: .portrait, viewportSize: viewport.size)
        return viewport.insetBy(dx: 10, dy: 10).contains(p) ? p : nil
      }
      var next = MatScanGuide()
      next.issue = tapIssue
      next.marked = marks.count
      next.upright = pose.columns.0.y < -0.7 && abs(pose.columns.1.y) < 0.35
      var a: SIMD3<Float>?
      var b: SIMD3<Float>?
      for plane in planes {
        var outline = Path()
        outline.addLines(
          plane.geometry.boundaryVertices.map { CGPoint(x: CGFloat($0.x), y: CGFloat($0.z)) })
        outline.closeSubpath()
        guard marks.allSatisfy({ outline.contains(CGPoint(x: CGFloat($0.x), y: CGFloat($0.z))) })
        else {
          reset()
          guide.issue = "Surface changed. Scan the mat again."
          return
        }
        func world(_ point: SIMD3<Float>) -> SIMD3<Float> {
          let p = plane.transform * SIMD4<Float>(point, 1)
          return SIMD3(p.x, p.y, p.z)
        }
        if let first = marks.first {
          a = world(first)
          next.a = a.flatMap(project)
          if marks.count == 2 {
            b = world(marks[1])
            next.b = b.flatMap(project)
          }
        }
        if !next.mountedStep {
          next.dots.addPath(Self.grid(outline, project: { project(world($0)) }))
        }
      }
      guard
        tracker.observe(
          camera: pose, time: frame.timestamp, normal: true,
          a: next.a == nil ? nil : a, b: next.b == nil ? nil : b)
      else {
        reset()
        return
      }
      lastUpdate = frame.timestamp
      next.sweep = tracker.sweepProgress
      next.still = tracker.stillProgress
      next.ready = tracker.snapshot(now: ProcessInfo.processInfo.systemUptime) != nil
      guide = next
    }

    /// 15 cm samples within ARKit's detected boundary, capped per plane.
    private static func grid(_ outline: Path, project: (SIMD3<Float>) -> CGPoint?) -> Path {
      let bounds = outline.boundingRect.intersection(CGRect(x: -3, y: -3, width: 6, height: 6))
      var dots = Path()
      guard !bounds.isEmpty else { return dots }
      for x in stride(from: floor(bounds.minX / 0.15), through: floor(bounds.maxX / 0.15), by: 1) {
        for y in stride(from: floor(bounds.minY / 0.15), through: floor(bounds.maxY / 0.15), by: 1)
        {
          let p = CGPoint(x: x * 0.15, y: y * 0.15)
          if outline.contains(p), let point = project(SIMD3(Float(p.x), 0, Float(p.y))) {
            dots.addEllipse(in: CGRect(x: point.x - 1.6, y: point.y - 1.6, width: 3.2, height: 3.2))
          }
        }
      }
      return dots
    }
  }
#endif
