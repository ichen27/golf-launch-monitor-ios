import AVFoundation

/// Dedicated, disposable diagnostics. The archive has no access to the shot library.
/// Bound queued work as well as disk use so a slow drive cannot stall recording.
final class EvidenceStore {
  static let shared = EvidenceStore(
    root: URL.documentsDirectory.appendingPathComponent(
      "Dimple Diagnostics", isDirectory: true))
  private let queue = DispatchQueue(label: "dimple.evidence", qos: .utility)
  private let sheets = DispatchSemaphore(value: 3)
  private let clips = DispatchSemaphore(value: 1)
  private let writes = DispatchGroup()
  private let root: URL
  private let minimumFree: Int64
  private var timeline: Budget
  private var movies: Budget

  init(
    root: URL, minimumFree: Int64 = 512 * 1024 * 1024,
    sheetLimit: Int = 768 * 1024 * 1024, clipLimit: Int = 512 * 1024 * 1024
  ) {
    self.root = root
    self.minimumFree = minimumFree
    timeline = Budget(directory: root.appendingPathComponent("Zone"), limit: sheetLimit, ext: "jpg")
    movies = Budget(
      directory: root.appendingPathComponent("Possible misses"), limit: clipLimit, ext: "mov")
  }

  private func prepare(bytes: Int) throws {
    var folder = root
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try folder.setResourceValues(values)
    let space =
      try FileManager.default.attributesOfFileSystem(forPath: folder.path)[.systemFreeSize]
      as? NSNumber
    guard let space, space.int64Value - Int64(bytes) >= minimumFree else {
      throw Issue("Low storage")
    }
  }

  func saveSheet(_ sheet: ZoneSheet, log: CaptureLog) {
    guard let start = sheet.times.first else { return }
    guard sheets.wait(timeout: .now()) == .success else {
      log.unavailable("timeline queue busy", frame: start)
      return
    }
    writes.enter()
    queue.async { [self] in
      defer {
        sheets.signal()
        writes.leave()
      }
      do {
        let jpeg = try sheet.jpeg()
        try prepare(bytes: jpeg.count)
        let file = try timeline.allocate(bytes: jpeg.count)
        try jpeg.write(to: file, options: .atomic)
        log.record(
          "zone timeline", frame: start, file: file.lastPathComponent,
          offsets: sheet.times.map { Int((($0 - start) * 1000).rounded()) })
      } catch {
        log.unavailable("timeline write failed", frame: start)
      }
    }
  }

  func saveClip(_ frames: [CMSampleBuffer], signal: MissWindow.Signal, log: CaptureLog) {
    guard let first = frames.first else { return }
    guard clips.wait(timeout: .now()) == .success else {
      log.unavailable("clip queue busy", frame: signal.time)
      return
    }
    writes.enter()
    queue.async { [self] in
      do {
        // The compressed packet bytes plus a provisional allowance for the container.
        let bytes = frames.reduce(256 * 1024) { $0 + CMSampleBufferGetTotalSampleSize($1) }
        try prepare(bytes: bytes)
        let url = try movies.allocate(bytes: bytes)
        Task.detached(priority: .utility) { [self] in
          defer {
            clips.signal()
            writes.leave()
          }
          do {
            try await ImpactBuffer.write(frames, to: url)
            log.record(
              "miss clip", frame: signal.time,
              value: signal.time - first.presentationTimeStamp.seconds, reason: signal.reason,
              file: url.lastPathComponent)
          } catch {
            try? FileManager.default.removeItem(at: url)
            log.unavailable("clip write failed", frame: signal.time)
          }
        }
      } catch {
        clips.signal()
        log.unavailable("clip storage unavailable", frame: signal.time)
        writes.leave()
      }
    }
  }

  func flushed() async {
    await withCheckedContinuation { continuation in
      writes.notify(queue: queue) { continuation.resume() }
    }
  }

  // Only manage files we created. An unrelated file in Files is never evicted.
  private struct Budget {
    let directory: URL
    let limit: Int
    let ext: String
    var loaded = false
    var entries: [(url: URL, bytes: Int)] = []
    var total = 0

    mutating func allocate(bytes: Int) throws -> URL {
      let fm = FileManager.default
      guard bytes <= limit else { throw Issue("Diagnostic too large") }
      if !fm.fileExists(atPath: directory.path) {
        try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        loaded = false
      }
      if !loaded {
        let keys: Set<URLResourceKey> = [.isRegularFileKey, .fileSizeKey, .isSymbolicLinkKey]
        let files = try fm.contentsOfDirectory(
          at: directory, includingPropertiesForKeys: Array(keys))
        entries = try files.compactMap { file -> (URL, Int)? in
          let name = file.deletingPathExtension().lastPathComponent
          guard file.pathExtension == ext, name.hasPrefix("dimple-"),
            UUID(uuidString: String(name.suffix(36))) != nil
          else { return nil }
          let values = try file.resourceValues(forKeys: keys)
          guard values.isRegularFile == true, values.isSymbolicLink != true else { return nil }
          return (file, values.fileSize ?? 0)
        }.sorted { $0.0.lastPathComponent < $1.0.lastPathComponent }
        total = entries.reduce(0) { $0 + $1.bytes }
        loaded = true
      }
      while total + bytes > limit, let old = entries.first {
        if fm.fileExists(atPath: old.url.path) { try fm.removeItem(at: old.url) }
        entries.removeFirst()
        total -= old.bytes
      }
      let millis = Int64(Date().timeIntervalSince1970 * 1000)
      let url = directory.appendingPathComponent("dimple-\(millis)-\(UUID().uuidString).\(ext)")
      entries.append((url, bytes))
      total += bytes
      return url
    }
  }
}
