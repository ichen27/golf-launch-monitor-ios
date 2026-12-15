import Foundation
import os

/// Optional local diagnostics. No images, audio, club labels or player data.
final class CaptureLog {
  static let url = URL.documentsDirectory.appendingPathComponent("Dimple-capture.jsonl")
  private static let queue = DispatchQueue(label: "dimple.diagnostics", qos: .utility)
  private let watch = UUID().uuidString

  func record(_ event: String, frame: Double? = nil, value: Double? = nil, shot: UUID? = nil) {
    let now = Date().timeIntervalSince1970
    Self.queue.async { [watch] in
      do {
        var row: [String: Any] = ["utc": now, "watch": watch, "event": event]
        if let frame, frame.isFinite { row["cameraSeconds"] = frame }
        if let value, value.isFinite { row["value"] = value }
        if let shot { row["shot"] = shot.uuidString }
        let data = try JSONSerialization.data(withJSONObject: row) + Data([10])
        let url = Self.url
        if (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0 >= 2_000_000 {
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
      }
    }
  }
}
