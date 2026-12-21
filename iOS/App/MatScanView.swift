import SwiftUI

#if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
  import ARKit
  import AVFoundation
  import simd
#endif

/// This screen owns the camera until skip or handoff. Only geometry leaves it.
struct MatScanView: View {
  let onFinish: (MatScanSnapshot) -> Void
  let onSkip: () -> Void
  @Environment(\.scenePhase) private var scene
  @StateObject private var scan: MatScanSession

  init(
    position: MatScanPosition = .behind, closeTrail: Bool = false,
    onFinish: @escaping (MatScanSnapshot) -> Void,
    onSkip: @escaping () -> Void
  ) {
    self.onFinish = onFinish
    self.onSkip = onSkip
    _scan = StateObject(wrappedValue: MatScanSession(position: position, closeTrail: closeTrail))
  }

  var body: some View {
    GeometryReader { geo in
      let side = scan.guide.sideways
      ZStack {
        preview
        if scan.failure == nil {
          scan.guide.overlay.allowsHitTesting(false)
        }
        // The presentation stays portrait. Rotate the controls, never the AR
        // viewport, when a golfer places the phone with its top to the left.
        controls
          .frame(
            width: side ? geo.size.height : geo.size.width,
            height: side ? geo.size.width : geo.size.height
          )
          .rotationEffect(.degrees(side ? 90 : 0))
      }.frame(width: geo.size.width, height: geo.size.height)
    }
    .onChange(of: scene, initial: true) { _, phase in
      if phase == .active { scan.start() } else { scan.stop() }
    }
    .onDisappear { scan.stop() }
    .foregroundStyle(linen).tint(accent).background(ink.ignoresSafeArea())
    .interactiveDismissDisabled().statusBarHidden()
  }

  @ViewBuilder private var preview: some View {
    #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
      if let camera = scan.camera {
        MatScanPreview(camera: camera).id(ObjectIdentifier(camera))
          .clipped().contentShape(Rectangle())
          .gesture(SpatialTapGesture().onEnded { scan.mark($0.location) })
          .accessibilityElement(children: .ignore)
          .accessibilityLabel("Hitting surface")
          .accessibilityHint("Double tap to select the surface under the crosshair.")
          .accessibilityAction { scan.mark(nil) }
      }
    #else
      panel
    #endif
  }

  private var controls: some View {
    VStack(spacing: 0) {
      HStack {
        Label(
          scan.position == .behind ? "Behind" : scan.position == .lead ? "Lead" : "Trail",
          systemImage: "viewfinder"
        ).font(.headline)
        Spacer()
        if scan.failure == nil {
          Button {
            scan.start()
          } label: {
            Image(systemName: "arrow.counterclockwise").frame(width: 44, height: 44)
          }.accessibilityLabel("Restart scan").accessibilityIdentifier("matScanRestart")
        }
        Button("Skip scan") {
          scan.stop()
          onSkip()
        }
        .frame(minHeight: 44).accessibilityIdentifier("matScanSkip")
      }.padding(.horizontal, 16).background(ink.opacity(0.9))
      Spacer(minLength: 0)
      if let reason = scan.failure {
        VStack(spacing: 12) {
          Image(systemName: "camera.viewfinder").font(.largeTitle).foregroundStyle(quiet)
          Text("Scan unavailable").font(.title2.bold()).accessibilityIdentifier(
            "matScanUnavailable")
          Text(reason).foregroundStyle(quiet).multilineTextAlignment(.center)
          #if !targetEnvironment(macCatalyst) && !targetEnvironment(simulator)
            Button("Try again") { scan.start() }.buttonStyle(GoButton())
          #endif
        }.padding(24)
        Spacer()
      } else {
        footer(scan.guide)
      }
    }
  }

  private func footer(_ g: MatScanGuide) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack {
        Text(g.title).font(.headline).accessibilityIdentifier("matScanStep")
        Spacer()
        if let h = g.height {
          Text(String(format: "%.2f ft", h / 0.3048)).font(.headline.monospacedDigit())
            .accessibilityLabel(String(format: "Estimated lens height %.2f feet", h / 0.3048))
            .accessibilityIdentifier("matScanLiveHeight")
        } else if !g.meshes.isEmpty {
          Label("Detected", systemImage: "square.grid.3x3.fill")
            .font(.caption.bold()).foregroundStyle(clubColor)
        }
      }
      Text(g.hint).font(.subheadline).foregroundStyle(g.issue == nil ? linen : caution)
        .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("matScanHint")
      HStack(spacing: 10) {
        ProgressView(value: g.progress).tint(g.ready ? .green : accent)
          .accessibilityLabel(g.showHold ? "Mount stability" : "Scan movement")
        if g.sweep < 1 {
          Text("\(Int(g.sweep * 25)) / 25 cm").font(.caption.monospacedDigit())
        } else {
          Image(systemName: g.ready || !g.showHold ? "checkmark.circle.fill" : "timer")
            .foregroundStyle(g.ready ? Color.green : accent)
        }
      }
      if g.selected && scan.position == .behind {
        Button {
          scan.choosePair(!g.pair)
        } label: {
          Label(
            g.pair ? "Use height only" : "Add point B for comparison",
            systemImage: g.pair ? "minus.circle" : "plus.circle"
          )
          .font(.subheadline.weight(.medium)).frame(minHeight: 44)
        }.accessibilityIdentifier("matScanAddMark")
      }
      if g.mounted {
        Button(g.pair ? "Compare in camera" : "Continue to camera") {
          if let result = scan.finish() { onFinish(result) }
        }.buttonStyle(GoButton(fill: accent)).disabled(!g.ready)
          .accessibilityIdentifier("matScanCompare")
      } else {
        Button(g.selected ? "Set point B" : "Use this surface") { scan.mark(nil) }
          .buttonStyle(GoButton(fill: accent)).accessibilityIdentifier("matScanSurface")
      }
    }.padding(.horizontal, 18).padding(.vertical, 12).background(ink.opacity(0.93))
  }
}

private struct MatScanMesh {
  var outline = Path()
  var lines = Path()
}

private struct MatScanGuide {
  var meshes = [MatScanMesh]()
  var a: CGPoint?
  var b: CGPoint?
  var height: Double?
  var sweep = 0.0
  var still = 0.0
  var ready = false
  var sideways = false
  var turnLeft = false
  var roll: Double?
  var selected = false
  var pair = false
  var second = false
  var issue: String?
  var centered = false
  var mounted: Bool { selected && (!pair || second) }
  var showHold: Bool { mounted && sweep == 1 }
  var progress: Double { showHold ? still : sweep }
  var title: String {
    if !selected { return sweep < 1 ? "1 / 3   Scan the ground" : "2 / 3   Find the mat" }
    if pair && !second { return "2 / 3   Choose point B" }
    if sweep < 1 { return "2 / 3   Move the phone" }
    return ready ? "3 / 3   Phone steady" : "3 / 3   Mount the phone"
  }
  var hint: String {
    if let issue { return issue }
    if !selected {
      if meshes.isEmpty {
        return sweep < 1
          ? "Reach forward and back. Slowly sweep across the mat."
          : "Turn toward a bright mat edge. A blue grid shows detected ground."
      }
      return centered
        ? "Check the crosshair is on the mat, clear of the surrounding floor."
        : "Tap the blue grid on the mat or move it under the crosshair."
    }
    if !mounted { return "Pick a distinct spot on the same mat at least 16 in from A." }
    if sweep < 1 {
      return "Move the phone forward and back or sideways. Turning alone won’t fill the bar."
    }
    if ready { return "Check the selected surface and lens height before continuing." }
    return "Keep the phone still on its stand until the bar fills."
  }

  var overlay: some View {
    ZStack {
      Canvas { context, _ in
        let tint = selected ? accent : clubColor
        for mesh in meshes {
          context.fill(mesh.outline, with: .color(tint.opacity(0.23)))
          context.stroke(mesh.outline, with: .color(tint), lineWidth: 2)
          var clipped = context
          clipped.clip(to: mesh.outline)
          clipped.stroke(mesh.lines, with: .color(tint.opacity(0.86)), lineWidth: 1.3)
        }
        if let a, let b {
          var line = Path()
          line.move(to: a)
          line.addLine(to: b)
          context.stroke(line, with: .color(linen), style: StrokeStyle(lineWidth: 3, dash: [6, 5]))
        }
      }
      if !mounted {
        ZStack {
          Circle().strokeBorder(centered ? accent : linen, lineWidth: 3).frame(
            width: 40, height: 40)
          Image(systemName: "plus").font(.headline)
        }.shadow(color: .black, radius: 2)
      }
      if let a { marker(pair ? "A" : "✓", a) }
      if let b { marker("B", b) }
      if sweep < 1 || mounted || meshes.isEmpty {
        cue.font(.title2.bold()).padding(12).frost()
          .rotationEffect(.degrees(sideways ? 90 : 0))
          .offset(x: sideways ? 50 : 0, y: sideways ? 0 : -86)
      }
    }
  }

  @ViewBuilder private var cue: some View {
    if sweep < 1 {
      HStack(spacing: 16) {
        Image(systemName: "arrow.up.and.down")
        Image(systemName: "iphone")
          .phaseAnimator([-1.0, 1.0]) { image, phase in
            image.scaleEffect(1 + phase * 0.12).offset(y: phase * 4)
          } animation: { _ in
            .easeInOut(duration: 1)
          }
        Image(systemName: "arrow.left.and.right")
      }
    } else if !mounted {
      HStack {
        Image(systemName: "arrow.uturn.left")
        Image(systemName: "iphone")
        Image(systemName: "arrow.uturn.right")
      }
    } else if ready {
      Label("Steady", systemImage: "checkmark.circle.fill").font(.headline).foregroundStyle(.green)
    } else if turnLeft {
      HStack {
        Image(systemName: "iphone")
        Image(systemName: "arrow.turn.up.left").foregroundStyle(accent)
        Image(systemName: "iphone.gen3.landscape")
      }
    } else if let roll {
      ZStack {
        Capsule().fill(linen.opacity(0.65)).frame(width: 118, height: 2)
        Capsule().fill(accent).frame(width: 86, height: 4).rotationEffect(.radians(roll))
        Circle().fill(accent).frame(width: 10, height: 10)
      }.frame(height: 38)
    }
  }

  private func marker(_ name: String, _ point: CGPoint) -> some View {
    Circle().stroke(accent, lineWidth: 3).frame(width: 16, height: 16)
      .overlay {
        Text(name).font(.caption.bold()).foregroundStyle(ink)
          .frame(width: 22, height: 22).background(accent, in: Circle())
          .offset(y: point.y < 36 ? 22 : -22)
      }.rotationEffect(.degrees(sideways ? 90 : 0)).position(point)
  }
}

#if targetEnvironment(macCatalyst) || targetEnvironment(simulator)
  @MainActor private final class MatScanSession: ObservableObject {
    let position: MatScanPosition
    @Published var guide = MatScanGuide()
    @Published var failure: String?
    init(position: MatScanPosition, closeTrail: Bool) { self.position = position }
    func start() {
      #if targetEnvironment(simulator)
        if CommandLine.arguments.contains("-matScanGuideFixture") {
          reset()
          return
        }
      #endif
      failure = "Use an iPhone with world tracking."
    }
    func stop() {}
    func reset() {
      guide = MatScanGuide()
      var mesh = MatScanMesh()
      mesh.outline.addLines([
        CGPoint(x: 8, y: 590), CGPoint(x: 135, y: 218),
        CGPoint(x: 268, y: 218), CGPoint(x: 380, y: 590),
      ])
      mesh.outline.closeSubpath()
      for i in 0...8 {
        let x = CGFloat(i)
        mesh.lines.move(to: CGPoint(x: 135 + x * 17, y: 218))
        mesh.lines.addLine(to: CGPoint(x: 8 + x * 47, y: 590))
        mesh.lines.move(to: CGPoint(x: 0, y: 218 + x * 46))
        mesh.lines.addLine(to: CGPoint(x: 400, y: 218 + x * 46))
      }
      guide.meshes = [mesh]
      guide.sweep = 1
      guide.centered = true
      guide.issue = "Simulated surface"
    }
    func mark(_ point: CGPoint?) {
      if guide.pair {
        guide.second = true
        guide.b = CGPoint(x: 217, y: 285)
      } else {
        guide.selected = true
        guide.a = CGPoint(x: 195, y: 425)
        guide.height = 0.9144
      }
      guide.sideways = position != .behind
      guide.still = 1
      guide.ready = true
    }
    func choosePair(_ pair: Bool) {
      guide.pair = pair
      guide.second = false
      guide.b = nil
      guide.ready = !pair
    }
    func finish() -> MatScanSnapshot? {
      #if targetEnvironment(simulator)
        return guide.pair ? .example : .example(position: position)
      #else
        return nil
      #endif
    }
  }
#else
  private struct MatScanPreview: UIViewRepresentable {
    let camera: ARSCNView
    func makeUIView(context: Context) -> ARSCNView { camera }
    func updateUIView(_ uiView: ARSCNView, context: Context) {}
  }

  @MainActor
  private final class MatScanSession: NSObject, ObservableObject, @preconcurrency ARSessionDelegate
  {
    let position: MatScanPosition
    @Published private(set) var camera: ARSCNView?
    @Published private(set) var guide = MatScanGuide()
    @Published private(set) var failure: String?
    private var permission: Task<Void, Never>?
    private var watchdog: Task<Void, Never>?
    private var tracker = MatScanTracker()
    private var planeID: UUID?
    private var marks = [SIMD3<Float>]()
    private var lastUpdate = -Double.infinity
    private var notice: (text: String, until: Double)?
    private var now: Double { ProcessInfo.processInfo.systemUptime }

    private let closeTrail: Bool
    init(position: MatScanPosition, closeTrail: Bool) {
      self.position = position
      self.closeTrail = closeTrail
    }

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
        let started = now
        watchdog = Task { [weak self] in
          while !Task.isCancelled {
            do { try await Task.sleep(for: .seconds(1)) } catch { return }
            guard let self else { return }
            let stalled = camera?.session.currentFrame.map { self.now - $0.timestamp > 1 }
            if stalled ?? (now - started > 6) {
              stop()
              failure = "Camera stopped updating. Start a new scan."
              return
            }
          }
        }
      }
    }

    func stop() {
      permission?.cancel()
      permission = nil
      watchdog?.cancel()
      watchdog = nil
      camera?.session.delegate = nil
      camera?.session.pause()
      camera?.isPlaying = false
      camera = nil
      reset()
    }

    func reset() {
      tracker = MatScanTracker()
      clearSurface()
      notice = nil
      lastUpdate = -.infinity
    }

    private func clearSurface() {
      planeID = nil
      marks = []
      guide = MatScanGuide()
    }

    private func warn(_ message: String) {
      notice = (message, now + 2)
      guide.issue = message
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
      trackingLost()
    }

    private func trackingLost() {
      let side = guide.sideways
      reset()
      guide.sideways = side
      warn("Move the phone forward and back over a well-lit edge to start tracking.")
    }

    func session(_ session: ARSession, didUpdate frame: ARFrame) {
      guard session === camera?.session, frame.timestamp - lastUpdate >= 1.0 / 15,
        (0...0.3).contains(now - frame.timestamp)
      else { return }
      update(frame)
    }

    private func surface(at point: CGPoint) -> ARRaycastResult? {
      guard let camera,
        let query = camera.raycastQuery(
          from: point, allowing: .existingPlaneGeometry, alignment: .horizontal),
        let hit = camera.session.raycast(query).first, let plane = hit.anchor as? ARPlaneAnchor,
        let frame = camera.session.currentFrame,
        frame.camera.transform.columns.3.y - plane.transform.columns.3.y > 0.05,
        planeID == nil || planeID == plane.identifier
      else { return nil }
      return hit
    }

    func mark(_ point: CGPoint?) {
      guard !guide.mounted else { return }
      guard let camera, let frame = camera.session.currentFrame,
        case .normal = frame.camera.trackingState,
        (0...0.3).contains(now - frame.timestamp)
      else {
        warn("Wait for tracking. Keep a bright mat edge in view.")
        return
      }
      let center = CGPoint(x: camera.bounds.midX, y: camera.bounds.midY)
      guard let hit = surface(at: point ?? center), let plane = hit.anchor as? ARPlaneAnchor else {
        warn(
          guide.selected
            ? "Choose B on the same highlighted surface."
            : "Tap the blue grid or move it under the crosshair.")
        return
      }
      let p = simd_inverse(plane.transform) * hit.worldTransform.columns.3
      let mark = SIMD3<Float>(p.x, 0, p.z)
      if let a = marks.first, !MatScanSnapshot.validPair(a: a, b: mark) {
        warn("Choose a point at least 16 in from A.")
        return
      }
      notice = nil
      planeID = plane.identifier
      marks.append(mark)
      guide.selected = true
      guide.second = marks.count == 2
      guide.ready = false
    }

    func choosePair(_ pair: Bool) {
      marks = Array(marks.prefix(1))
      guide.pair = pair
      guide.second = false
      guide.ready = false
      notice = nil
    }

    func finish() -> MatScanSnapshot? {
      guard let frame = camera?.session.currentFrame, frame.timestamp >= lastUpdate,
        case .normal = frame.camera.trackingState
      else {
        trackingLost()
        return nil
      }
      if frame.timestamp > lastUpdate { update(frame) }
      guard guide.ready, let snapshot = tracker.snapshot(now: now),
        snapshot.hasPair == guide.pair
      else {
        guide.ready = false
        warn("Hold the phone still until the bar fills.")
        return nil
      }
      stop()
      return snapshot
    }

    private func update(_ frame: ARFrame) {
      guard let camera, !camera.bounds.isEmpty else { return }
      guard case .normal = frame.camera.trackingState else {
        trackingLost()
        return
      }
      let pose = frame.camera.transform
      let planes = frame.anchors.compactMap { $0 as? ARPlaneAnchor }.filter {
        $0.alignment == .horizontal
          && (planeID == nil
            ? pose.columns.3.y - $0.transform.columns.3.y > 0.05 : $0.identifier == planeID)
      }
      if planeID != nil && planes.isEmpty {
        clearSurface()
        warn("Surface changed. Choose the mat again.")
      }
      let viewport = camera.bounds
      let lens = frame.camera
      let projector = MatScanProjector(lens: lens, viewport: viewport)
      var next = MatScanGuide()
      next.sideways =
        position != .behind && pose.columns.1.y > (guide.sideways ? 0.1 : 0.18)
        && pose.columns.1.y > -pose.columns.0.y
      next.turnLeft = position != .behind && !next.sideways
      next.roll =
        position == .behind
        ? atan2(Double(pose.columns.1.y), -Double(pose.columns.0.y))
        : atan2(Double(pose.columns.0.y), Double(pose.columns.1.y))
      next.pair = guide.pair
      next.selected = planeID != nil
      next.second = marks.count == 2
      if let notice, notice.until > now { next.issue = notice.text }
      var a: SIMD3<Float>?
      var b: SIMD3<Float>?
      for plane in planes.prefix(8) {
        let outline = plane.geometry.boundaryVertices
        if let first = marks.first {
          func world(_ point: SIMD3<Float>) -> SIMD3<Float> {
            let p = plane.transform * SIMD4<Float>(point, 1)
            return SIMD3(p.x, p.y, p.z)
          }
          let firstWorld = world(first)
          a = firstWorld
          next.a = projector.visible(firstWorld)
          next.height = Double(pose.columns.3.y - firstWorld.y)
          if marks.count == 2 {
            let second = world(marks[1])
            b = second
            next.b = projector.visible(second)
          }
          if next.issue == nil && next.mounted && tracker.sweepProgress >= 1 {
            next.issue = position.mountIssue(camera: pose, a: firstWorld, closeTrail: closeTrail)
            if next.pair && (next.a == nil || next.b == nil) {
              next.issue = "Bring both marks into view or use height only."
            }
          }
        }
        if let mesh = projector.mesh(plane: plane, outline: outline) { next.meshes.append(mesh) }
      }
      if !next.mounted {
        next.centered = surface(at: CGPoint(x: viewport.midX, y: viewport.midY)) != nil
      }
      let visible = !next.pair || (next.a != nil && next.b != nil)
      guard
        tracker.observe(
          camera: pose, time: frame.timestamp, normal: true,
          a: next.mounted && visible ? a : nil, b: next.pair && visible ? b : nil,
          position: position)
      else {
        reset()
        warn("Tracking restarted. Move over the mat again.")
        return
      }
      lastUpdate = frame.timestamp
      next.sweep = tracker.sweepProgress
      next.still = tracker.stillProgress
      next.ready = next.mounted && next.issue == nil && tracker.snapshot(now: now) != nil
      guide = next
    }
  }

  /// Project a bounded number of grid lines in plane coordinates. Clip at
  /// the camera before dividing, then clip to the observed polygon in Canvas.
  private struct MatScanProjector {
    let lens: ARCamera
    let viewport: CGRect

    private func depth(_ p: SIMD3<Float>) -> Float {
      -simd_dot(SIMD4<Float>(p, 1) - lens.transform.columns.3, lens.transform.columns.2)
    }

    private func project(_ p: SIMD3<Float>) -> CGPoint {
      lens.projectPoint(p, orientation: .portrait, viewportSize: viewport.size)
    }

    func visible(_ point: SIMD3<Float>) -> CGPoint? {
      guard depth(point) > 0.08 else { return nil }
      let p = project(point)
      return viewport.insetBy(dx: 10, dy: 10).contains(p) ? p : nil
    }

    private func clip(_ points: [SIMD3<Float>], closed: Bool) -> [CGPoint] {
      guard let last = points.last else { return [] }
      var start = closed ? last : points[0]
      var result = [CGPoint]()
      for end in points {
        let a = depth(start)
        let b = depth(end)
        if (a > 0.08) != (b > 0.08) {
          result.append(project(start + ((0.08 - a) / (b - a)) * (end - start)))
        }
        if b > 0.08 { result.append(project(end)) }
        start = end
      }
      return result
    }

    func mesh(plane: ARPlaneAnchor, outline: [SIMD3<Float>]) -> MatScanMesh? {
      guard outline.count >= 3 else { return nil }
      func world(_ p: SIMD3<Float>) -> SIMD3<Float> {
        let w = plane.transform * SIMD4<Float>(p, 1)
        return SIMD3(w.x, w.y, w.z)
      }
      var mesh = MatScanMesh()
      let shape = clip(outline.map(world), closed: true)
      guard shape.count >= 3 else { return nil }
      mesh.outline.addLines(shape)
      mesh.outline.closeSubpath()
      guard mesh.outline.boundingRect.intersects(viewport) else { return nil }
      let lower = outline.reduce(outline[0], simd_min)
      let upper = outline.reduce(outline[0], simd_max)
      // Keep the same world grid as the boundary grows. For a very large
      // plane, retain every other line rather than stretching the spacing.
      var spacing: Float = 0.18
      while spacing * 30 < max(upper.x - lower.x, upper.z - lower.z) { spacing *= 2 }
      func line(_ start: SIMD3<Float>, _ end: SIMD3<Float>) {
        let points = clip([world(start), world(end)], closed: false)
        if points.count == 2 {
          mesh.lines.move(to: points[0])
          mesh.lines.addLine(to: points[1])
        }
      }
      for i in 0...30 {
        let x = (ceil(lower.x / spacing) + Float(i)) * spacing
        let z = (ceil(lower.z / spacing) + Float(i)) * spacing
        if x < upper.x { line(SIMD3(x, 0, lower.z), SIMD3(x, 0, upper.z)) }
        if z < upper.z { line(SIMD3(lower.x, 0, z), SIMD3(upper.x, 0, z)) }
      }
      return mesh
    }
  }
#endif
