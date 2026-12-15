import Foundation
import os

/// A watch spans one period of live monitoring, including time before ball lock.
/// File IO never runs on the camera queue. Use camera time to align delayed saves.
final class CaptureLog {
  static let url = URL.documentsDirectory.appendingPathComponent("Dimple-capture.jsonl")
  private static let queue = DispatchQueue(label: "dimple.diagnostics", qos: .utility)
  let watch = UUID().uuidString
  private let round: UUID
  private let destination: URL
  private let warning: () -> Void
  private var anchor: (utc: Double, camera: Double)?
  private var warned = false  // accessed on queue only

  init(round: UUID, destination: URL = CaptureLog.url, warning: @escaping () -> Void = {}) {
    self.round = round
    self.destination = destination
    self.warning = warning
  }

  func record(
    _ event: String, frame: Double? = nil, value: Double? = nil, shot: UUID? = nil,
    reason: String? = nil, file: String? = nil, offsets: [Int]? = nil
  ) {
    let now = Date().timeIntervalSince1970
    Self.queue.async { [self] in
      do {
        var row: [String: Any] = [
          "utc": now, "round": round.uuidString, "watch": watch, "event": event,
        ]
        if let frame, frame.isFinite {
          row["cameraSeconds"] = frame
          if event == "clock sync" { anchor = (now, frame) }
          if let anchor { row["frameUTC"] = anchor.utc + (frame - anchor.camera) }
        }
        if let value, value.isFinite { row["value"] = value }
        if let shot { row["shot"] = shot.uuidString }
        if let reason { row["reason"] = reason }
        if let file { row["file"] = file }
        if let offsets { row["offsetsMS"] = offsets }
        let data = try JSONSerialization.data(withJSONObject: row) + Data([10])
        let url = destination
        if (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0 >= 8_000_000 {
          let previous = url.deletingLastPathComponent().appendingPathComponent(
            "Dimple-previous.jsonl")
          if FileManager.default.fileExists(atPath: previous.path) {
            try FileManager.default.removeItem(at: previous)
          }
          try FileManager.default.moveItem(at: url, to: previous)
        }
        if !FileManager.default.fileExists(atPath: url.path) {
          try data.write(to: url, options: .atomic)
        } else {
          let handle = try FileHandle(forWritingTo: url)
          defer { try? handle.close() }
          try handle.seekToEnd()
          try handle.write(contentsOf: data)
        }
      } catch {
        Logger().error("Capture diagnostics unavailable")
        notify()
      }
    }
  }

  func unavailable(_ reason: String, frame: Double) {
    record("evidence unavailable", frame: frame, reason: reason)
    Self.queue.async { self.notify() }
  }

  private func notify() {
    guard !warned else { return }
    warned = true
    DispatchQueue.main.async { self.warning() }
  }

  func flushed() async {
    await withCheckedContinuation { continuation in
      Self.queue.async { continuation.resume() }
    }
  }
}
