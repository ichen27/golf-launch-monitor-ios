import AVFoundation
import Foundation

/// All calls come from Camera's serial sample queue. Multiple swings can reuse
/// the same compressed packets, including during a previous movie export.
final class PortraitBuffer {
  private struct Request {
    let url: URL
    let impact: Double
    let prepare: () throws -> Void
    let done: (Result<Double, Error>) -> Void
    var end: Double { impact + 1.3 }
  }

  private let fps: Int
  private let failure: (String) -> Void
  private var buffer: ImpactBuffer?
  private var last: Double?
  private var pending = [Request]()
  private var stopped = false
  // Bound references to compressed snapshots if the filesystem stalls.
  private let slots = DispatchSemaphore(value: 4)

  init(fps: Int, failure: @escaping (String) -> Void) throws {
    guard (1...240).contains(fps) else { throw Issue("Invalid camera frame rate.") }
    self.fps = fps
    self.failure = failure
  }

  func append(_ sample: CMSampleBuffer) {
    guard !stopped else { return }
    do {
      let pts = sample.presentationTimeStamp
      guard let image = sample.imageBuffer, pts.isNumeric, pts.seconds > (last ?? -.infinity)
      else { throw Issue("Invalid portrait video or camera clock.") }
      if buffer == nil {
        buffer = try ImpactBuffer(
          width: CVPixelBufferGetWidth(image), height: CVPixelBufferGetHeight(image), fps: fps)
      }
      try buffer?.append(image, time: pts)
      last = pts.seconds
      exportReady()
    } catch {
      stop()
      failure(error.localizedDescription)
    }
  }

  /// The result is the event's time in the saved movie, relative to its first
  /// keyframe. It remains valid even when the camera has dropped some frames.
  func save(
    to url: URL, impact: Double, prepare: @escaping () throws -> Void = {},
    done: @escaping (Result<Double, Error>) -> Void
  ) {
    guard !stopped, impact.isFinite, let last, impact <= last else {
      done(.failure(Issue("Impact outside the active video session.")))
      return
    }
    guard slots.wait(timeout: .now()) == .success else {
      done(.failure(Issue("Video storage is busy. This swing could not be saved.")))
      return
    }
    pending.append(Request(url: url, impact: impact, prepare: prepare, done: done))
    pending.sort { $0.end < $1.end }
    exportReady()
  }

  private func exportReady() {
    while let next = pending.first, let last, last >= next.end,
      let frames = buffer?.history(through: next.end)
    {
      pending.removeFirst()
      export(next, frames: frames)
    }
  }

  /// Stop only flushes on disarm. Keep any final swing even if the user stopped
  /// the session before the normal follow-through window elapsed.
  func stop() {
    guard !stopped else { return }
    stopped = true
    defer { buffer = nil }
    guard !pending.isEmpty else { return }
    let requests = pending
    pending.removeAll()
    do {
      guard let buffer else { throw Issue("No video history.") }
      let frames = try buffer.drain(fullHistory: true)
      for request in requests { export(request, frames: frames) }
    } catch {
      for request in requests {
        slots.signal()
        request.done(.failure(error))
      }
    }
  }

  private func export(_ request: Request, frames: [CMSampleBuffer]) {
    Task.detached(priority: .userInitiated) { [slots] in
      defer { slots.signal() }
      // Write a sibling first. The archive must not expose partially written
      // clips or replace an existing recording after a failed save.
      let partial = request.url.deletingLastPathComponent()
        .appendingPathComponent(".\(UUID().uuidString).mov")
      defer { try? FileManager.default.removeItem(at: partial) }
      do {
        // Keep folder and sidecar I/O off the 240 fps sample queue, including
        // when stop() flushes a swing before the full follow-through arrives.
        try request.prepare()
        let packets = try Self.window(frames, impact: request.impact, end: request.end)
        let offset = request.impact - packets[0].presentationTimeStamp.seconds
        try await ImpactBuffer.write(packets, to: partial, mount: .portrait)
        try FileManager.default.moveItem(at: partial, to: request.url)
        request.done(.success(offset))
      } catch {
        request.done(.failure(error))
      }
    }
  }

  private static func window(_ frames: [CMSampleBuffer], impact: Double, end: Double) throws
    -> [CMSampleBuffer]
  {
    guard let first = frames.first, let last = frames.last,
      first.presentationTimeStamp.seconds <= impact, last.presentationTimeStamp.seconds >= impact,
      let stop = frames.lastIndex(where: { $0.presentationTimeStamp.seconds <= end + 0.0001 })
    else { throw Issue("Impact is missing from the recorded history.") }
    let target = max(first.presentationTimeStamp.seconds, impact - 2)
    guard
      let start = frames.lastIndex(where: {
        $0.presentationTimeStamp.seconds <= target && ImpactBuffer.keyframe($0)
      }), start < stop
    else { throw Issue("No decodable video around this impact.") }
    return Array(frames[start...stop])
  }
}
