import AVFoundation
import Foundation
import UIKit

/// Replay immutable, saved evidence. There is no callback to the live game.
/// Jobs never create missing shot directories or overwrite any source files.
enum SwingSource {
  case clip(FullSwingClip)
  case trail(Shot)
  case burst(SavedImpact)

  static func saved(_ shot: Shot) throws -> Self {
    let source: Self
    if shot.portraitClipID != nil {
      guard let clip = shot.loadPortraitClip() else { throw Issue("The original clip is unavailable.") }
      source = .clip(clip)
    } else if shot.impactCamera != nil {
      source = .burst(try SavedImpact.linked(to: shot))
    } else { source = .trail(shot) }
    guard source.id == shot.id, source.mount?.trial.id == shot.capture.stereo?.trial.id else {
      throw Issue("This recording has a different calibration.")
    }
    return source
  }

  var id: UUID? {
    switch self {
    case .clip(let c): return c.id
    case .trail(let s): return s.id
    case .burst(let b): return UUID(uuidString: b.id.lastPathComponent)
    }
  }

  var mount: StereoCalibration? {
    switch self {
    case .clip(let c): return c.capture.stereo
    case .trail(let s): return s.capture.stereo
    case .burst(let b): return b.metadata.stereo
    }
  }

  private var view: StereoCalibration.Position {
    switch self {
    case .clip: return .behind
    case .trail: return .trail
    case .burst(let item): return item.metadata.close == true ? .closeTrail : .lead
    }
  }

  private var live3D: LiveBall3D? {
    switch self {
    case .clip(let c): return PortraitAnalysis.saved(c)?.live3D
    case .trail(let s): return s.analysis?.live3D
    case .burst(let b): return b.metadata.live3D
    }
  }

  fileprivate var hasSpace: Bool { space(for: live3D) != nil }

  // Do not fall through to the setup-only estimate on a rejected native result.
  private func space(for live: LiveBall3D?) -> SwingSpace? {
    guard let id else { return nil }
    if let live {
      if case .trail(let shot) = self {
        return live.verifiedSpace(for: id, at: view, mount: mount, camera: shot.calibration)
      }
      return live.verifiedSpace(for: id, at: view, mount: mount)
    }
    if case .clip(let clip) = self,
      FileManager.default.fileExists(atPath: PortraitAnalysis.nativeURL(clip).path) { return nil }
    return effectiveMount.flatMap(SwingSpace.verified)
  }

  private var club: String {
    switch self {
    case .clip(let c): return c.club
    case .trail(let s): return s.reference.club
    case .burst(let b): return b.metadata.club ?? ""
    }
  }

  // Apply only the zone-validated resting center from the saved foam fit.
  // The mount measurements and independent aim remain unchanged.
  private var effectiveMount: StereoCalibration? {
    guard let mount else { return nil }
    guard case .clip(let c) = self, c.foam != nil,
      let refined = PortraitAnalysis.saved(c)?.refinedFoamBall else { return mount }
    guard let address = mount.address,
      let setup = try? PortraitGeometry(c).foamSetup(c, refinedBall: refined) else { return nil }
    return mount.withBall(pixel: setup.ball, teeMeters: address.teeMeters,
      radiusMeters: address.radiusMeters, forward: address.forward)
  }

  var directory: URL {
    switch self {
    case .clip(let c): return c.folder
    case .trail(let s): return s.folder
    case .burst(let b): return b.id
    }
  }
  var output: URL { directory.appendingPathComponent("swing-3d-v1.json") }

  private var inputs: [URL] {
    switch self {
    case .clip(let c):
      let analysis = PortraitAnalysis.savedURL(c)
      return [c.movie, c.sidecar] + (FileManager.default.fileExists(atPath: analysis.path) ? [analysis] : [])
    case .trail(let s): return [s.movie, s.metadata]
    case .burst(let b): return ["capture.json", "frames.gray"].map { b.id.appendingPathComponent($0) }
    }
  }

  func revision() throws -> [Date] {
    try inputs.map { url in
      let properties = try url.resourceValues(forKeys: [.contentModificationDateKey, .isRegularFileKey,
        .isSymbolicLinkKey, .fileSizeKey])
      guard let date = properties.contentModificationDate, properties.isRegularFile == true,
        properties.isSymbolicLink != true, (properties.fileSize ?? 0) > 0
      else { throw Issue("Missing swing evidence.") }
      return date
    }
  }

  func read() -> SwingReconstruction? {
    let live = live3D
    guard let space = space(for: live),
      let attrs = try? output.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey,
        .isSymbolicLinkKey, .contentModificationDateKey]),
      attrs.isRegularFile == true, attrs.isSymbolicLink != true, let date = attrs.contentModificationDate,
      let count = attrs.fileSize, (1...2_000_000).contains(count),
      let times = try? revision(), times.allSatisfy({ $0 <= date }),
      let data = try? Data(contentsOf: output),
      let r = try? JSONDecoder().decode(SwingReconstruction.self, from: data),
      r.version == SwingReconstruction.current, r.shotID == id,
      r.trialID == (live == nil ? mount?.trial.id : live?.trialID),
      r.flightModel == live?.model, r.weightsSHA256 == live?.weightsSHA256,
      r.flightIssue == live?.issue, live == nil || r.eventSeconds == live?.event,
      r.position == view, r.space == space, r.club == club,
      r.skeleton.count <= 48, (r.shaft?.heads.count ?? 0) == (r.shaft?.grips.count ?? 0)
    else { return nil }
    return r
  }

  // A queued shot may outlive edits or reanalysis. Read the current saved
  // evidence before checking the cached report or choosing a club length.
  func resolve() async throws -> SwingReconstruction {
    let stamp = try revision()
    let source: Self
    let decoder = JSONDecoder()
    switch self {
    case .trail(let s):
      decoder.dateDecodingStrategy = .iso8601
      let current = try decoder.decode(Shot.self, from: Data(contentsOf: s.metadata))
      guard current.portraitClipID == nil, current.impactCamera == nil else {
        throw Issue("This recording has a different view.")
      }
      source = .trail(current)
    case .clip(let c):
      decoder.dateDecodingStrategy = .millisecondsSince1970
      source = .clip(try decoder.decode(FullSwingClip.self, from: Data(contentsOf: c.sidecar)))
    case .burst(let b):
      source = .burst(try SavedImpact.load(b.id, name: b.id.deletingLastPathComponent().lastPathComponent))
    }
    guard source.id == id, source.directory.standardizedFileURL == directory.standardizedFileURL,
      source.mount?.trial.id == mount?.trial.id, try source.revision() == stamp else {
      throw Issue("The original recording changed. Reopen the shot.")
    }
    if let existing = source.read() { return existing }
    return try await source.reconstruct(stamp)
  }

  private func reconstruct(_ stamp: [Date]) async throws -> SwingReconstruction {
    let live = live3D
    guard let id, let space = space(for: live) else {
      throw Issue(live?.issue ?? "3D review requires a matching camera setup and resting ball.")
    }
    let mount = effectiveMount
    let frames = SwingFrames()
    let input: SwingInputs
    switch self {
    case .clip(let c):
      input = try await .behind(c, mount: mount)
      try Task.checkCancellation()
      try await frames.movie(c.movie, portrait: true, event: input.event, space: space)
    case .trail(let s):
      input = try await .trail(s, mount: mount)
      try Task.checkCancellation()
      try await frames.movie(s.movie, portrait: false, event: input.event, space: space)
    case .burst(let b):
      let data = try b.frames()
      input = try .impact(b, data: data, mount: mount)
      try frames.impact(data, times: b.metadata.timesSeconds, event: input.event, space: space)
    }
    try Task.checkCancellation()
    guard input.live3D?.model == live?.model, input.live3D?.space == live?.space,
      input.position == view else { throw Issue("The 3D reading changed. Reopen the shot.") }
    let result = SwingReconstruction.combine(input, frames: frames, space: space)
    try Task.checkCancellation()
    guard result.shotID == id, try revision() == stamp else {
      throw Issue("The original recording changed. Reopen the shot.")
    }
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    try encoder.encode(result).write(to: output, options: .atomic)
    return result
  }
}

/// Keep Vision and decoding off the recorder. Process one saved attempt at a
/// time when the camera is released. In-flight processing is cancellable and
/// every report can be regenerated from Review after a restart.
@MainActor final class SwingArchive: NSObject {
  static let shared = SwingArchive()
  private var sessions = Set<ObjectIdentifier>()
  private var pending = [SwingSource]()
  private var running: Task<SwingReconstruction, Error>?
  private var activeID: UUID?
  private var paused = false
  private var manual = false

  override init() {
    super.init()
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(camera(_:)), name: AVCaptureSession.didStartRunningNotification, object: nil)
    center.addObserver(self, selector: #selector(camera(_:)), name: AVCaptureSession.didStopRunningNotification, object: nil)
    center.addObserver(self, selector: #selector(suspend), name: UIApplication.willResignActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(resume), name: UIApplication.didBecomeActiveNotification, object: nil)
  }

  @objc nonisolated private func camera(_ n: Notification) {
    guard let camera = n.object as? AVCaptureSession else { return }
    let identity = ObjectIdentifier(camera)
    let started = n.name == AVCaptureSession.didStartRunningNotification
    DispatchQueue.main.async {
      if started {
        self.sessions.insert(identity)
        self.running?.cancel()
      } else {
        self.sessions.remove(identity)
        self.drain()
      }
    }
  }
  @objc private func suspend() { paused = true; running?.cancel() }
  @objc private func resume() { paused = false; drain() }

  func enqueue(_ source: SwingSource) {
    guard let id = source.id, source.hasSpace else { return }
    pending.removeAll { $0.id == id }
    pending.append(source)
    drain()
  }

  private func drain() {
    guard !manual, running == nil, !paused, sessions.isEmpty, !pending.isEmpty else { return }
    let next = pending.removeFirst()
    activeID = next.id
    let work = Task.detached(priority: .utility) {
      try await Task.sleep(for: .milliseconds(350))
      return try await next.resolve()
    }
    running = work
    Task {
      do { _ = try await work.value }
      catch {
        if work.isCancelled {
          if !pending.contains(where: { $0.id == next.id }) { pending.insert(next, at: 0) }
        } else {
          NSLog("3D swing deferred. %@", error.localizedDescription)
        }
      }
      activeID = nil
      running = nil
      drain()
    }
  }

  // A player can explicitly open Review from a paused game. The same job is
  // used for both paths. Never let a background task race an explicit read.
  func review(_ source: SwingSource) async throws -> SwingReconstruction {
    guard !manual, !paused else { throw Issue("Finish the current review first.") }
    if let task = running, activeID == source.id, !task.isCancelled {
      // The shared job can finish even if this sheet is dismissed.
      return try await task.value
    }
    manual = true
    defer { manual = false; drain() }
    if let task = running {
      task.cancel()
      _ = await task.result
      while running != nil { await Task.yield() }
    }
    try Task.checkCancellation()
    guard !paused else { throw CancellationError() }
    pending.removeAll { $0.id == source.id }
    let task = Task.detached(priority: .userInitiated) {
      return try await source.resolve()
    }
    running = task
    defer { running = nil }
    return try await withTaskCancellationHandler { try await task.value } onCancel: { task.cancel() }
  }
}
