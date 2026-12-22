import AVFoundation
import Foundation

/// One silent movie per device. Raw PTS are on the shared capture clock. Each
/// track has its own movie origin, so matching frame numbers can be misleading.
/// All entry points and the finish callback run on the capture queue.
final class CameraLabWriter {
  struct StreamReport: Codable {
    let stream: LabStream
    let movie: String?
    let timestamps: String
    let frames: Int
    let fps: Double?
    let cameraDrops, writerDrops: Int
    let bytes: Int64
    let sessionStartPTS, firstPTS, lastPTS, offsetSeconds: Double?
    let failure: String?
  }

  struct Report: Codable {
    let streams: [StreamReport]
    let portrait: Bool
    let failure: String?
  }

  private let directory: URL
  private let portrait: Bool
  private let queue: DispatchQueue
  private let tracks: [Track]
  private var finishing = false
  private var failure: Error?
  private var nextStorageCheck = 0.0

  init(directory: URL, streams: [LabStream], portrait: Bool, queue: DispatchQueue) throws {
    guard (1...2).contains(streams.count), Set(streams.map(\.lens)).count == streams.count,
      streams.allSatisfy({ (1...240).contains($0.fps) && $0.width > 0 && $0.height > 0
        && $0.fieldOfView.isFinite })
    else { throw Issue("Choose one or two different cameras and valid formats.") }
    self.directory = directory
    self.portrait = portrait
    self.queue = queue
    let files = FileManager.default
    try files.createDirectory(at: directory, withIntermediateDirectories: true)
    guard try files.contentsOfDirectory(atPath: directory.path).isEmpty else {
      throw Issue("This recording folder is already in use.")
    }
    try Self.checkStorage(directory)
    var opened = [Track]()
    do {
      for stream in streams {
        opened.append(try Track(directory: directory, stream: stream, portrait: portrait))
      }
    } catch {
      for track in opened { track.writer.cancelWriting() }
      throw error
    }
    tracks = opened
  }

  private static func checkStorage(_ location: URL) throws {
    if let free = try location.resourceValues(forKeys: [.volumeAvailableCapacityKey]).volumeAvailableCapacity,
      Int64(free) < CaptureReadiness.minimumBytes {
      throw Issue("Storage is low. Free at least 256 MB before recording again.")
    }
  }

  func append(_ sample: CMSampleBuffer, lens: LabLens) throws {
    guard !finishing else { throw Issue("This take has ended.") }
    if let failure { throw failure }
    do {
      guard let track = tracks.first(where: { $0.stream.lens == lens }) else {
        throw Issue("The active lens changed during recording.")
      }
      let now = ProcessInfo.processInfo.systemUptime
      if now >= nextStorageCheck {
        nextStorageCheck = now + 3
        try Self.checkStorage(directory)
      }
      try track.append(sample)
    } catch {
      failure = error
      throw error
    }
  }

  func drop(_ lens: LabLens) {
    guard !finishing else { return }
    tracks.first(where: { $0.stream.lens == lens })?.cameraDrops += 1
  }

  /// Attempt to finalize every lens, including after another lens failed. A
  /// missing stream fails the take without erasing the usable recording.
  func finish(_ done: @escaping (Result<Void, Error>) -> Void) {
    guard !finishing else { done(.failure(Issue("This take has already ended."))); return }
    finishing = true
    let group = DispatchGroup()
    for track in tracks {
      if track.writer.status == .writing && track.frames > 0 {
        group.enter()
        track.input.markAsFinished()
        track.writer.finishWriting { group.leave() }
      } else if track.writer.status == .writing {
        track.writer.cancelWriting()
      }
    }
    group.notify(queue: queue) { [self] in
      let origin = tracks.compactMap { $0.first?.seconds }.min()
      let streams = tracks.map { $0.report(origin: origin) }
      let message = failure?.localizedDescription ?? streams.compactMap(\.failure).first
      let report = Report(streams: streams, portrait: portrait, failure: message)
      do {
        let data = try JSONEncoder().encode(report)
        let stage = directory.appendingPathComponent("capture.partial")
        try data.write(to: stage, options: .withoutOverwriting)
        try FileManager.default.moveItem(at: stage, to: directory.appendingPathComponent("capture.json"))
        if let message { throw Issue(message) }
        done(.success(()))
      } catch { done(.failure(error)) }
    }
  }

  private final class Track {
    let stream: LabStream
    let writer: AVAssetWriter
    let input: AVAssetWriterInput
    let movie, timestamps: URL
    let log: FileHandle
    var first, last, start: CMTime?
    var cameraDrops = 0, writerDrops = 0, frames = 0
    private var previous: CMTime?
    private var pending = Data()

    init(directory: URL, stream: LabStream, portrait: Bool) throws {
      self.stream = stream
      movie = directory.appendingPathComponent(stream.lens.rawValue + ".mov")
      timestamps = directory.appendingPathComponent(stream.lens.rawValue + ".csv")
      let header = "frame,pts_value,pts_timescale,duration_value,duration_timescale,status\n"
      try Data(header.utf8).write(to: timestamps, options: .withoutOverwriting)
      log = try FileHandle(forWritingTo: timestamps)
      try log.seekToEnd()
      let stage = directory.appendingPathComponent(stream.lens.rawValue + ".partial.mov")
      writer = try AVAssetWriter(outputURL: stage, fileType: .mov)
      writer.movieFragmentInterval = CMTime(value: 5, timescale: 1)
      let compression: [String: Any] = [
        AVVideoExpectedSourceFrameRateKey: stream.fps,
        AVVideoAllowFrameReorderingKey: false,
        AVVideoAverageBitRateKey: stream.fps * (stream.height >= 1080 ? 300_000 : 160_000),
      ]
      input = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: stream.width,
        AVVideoHeightKey: stream.height, AVVideoCompressionPropertiesKey: compression,
      ])
      input.expectsMediaDataInRealTime = true
      input.mediaTimeScale = 60_000
      input.transform = (portrait ? FullSwingMount.portrait : .landscape).transform(height: stream.height)
      guard writer.canAdd(input) else { throw Issue("Cannot encode \(stream.lens.label).") }
      writer.add(input)
      guard writer.startWriting() else { throw writer.error ?? Issue("Could not start \(stream.lens.label).") }
    }

    func append(_ sample: CMSampleBuffer) throws {
      guard writer.status == .writing else { throw writer.error ?? Issue("Video encoder stopped.") }
      let pts = sample.presentationTimeStamp
      guard pts.isNumeric, pts.epoch == 0, previous.map({ pts > $0 }) ?? true,
        let image = sample.imageBuffer, CVPixelBufferGetWidth(image) == stream.width,
        CVPixelBufferGetHeight(image) == stream.height else {
        throw Issue("The recording clock or frame size changed on \(stream.lens.label).")
      }
      previous = pts
      if start == nil {
        start = pts
        writer.startSession(atSourceTime: pts)
      }
      let duration = sample.duration
      let accepted = input.isReadyForMoreMediaData
      if accepted {
        guard input.append(sample) else { throw writer.error ?? Issue("Could not write \(stream.lens.label).") }
        if first == nil { first = pts }
        last = pts
        frames += 1
      } else {
        writerDrops += 1
      }
      // Keep an exact per-frame clock without growing RAM with take length.
      let index = accepted ? String(frames - 1) : ""
      let status = accepted ? "written" : "busy"
      let line = "\(index),\(pts.value),\(pts.timescale),\(duration.value),\(duration.timescale),\(status)\n"
      pending.append(contentsOf: line.utf8)
      if pending.count >= 4096 { try flush() }
      if let recent = last ?? start, (pts - recent).seconds > 2 {
        throw Issue("The \(stream.lens.label) encoder stalled. Try a lower rate.")
      }
    }

    private func flush() throws {
      try log.write(contentsOf: pending)
      pending.removeAll(keepingCapacity: true)
    }

    func report(origin: Double?) -> StreamReport {
      var failure: String?, name: String?
      var bytes: Int64 = 0
      do {
        guard writer.status == .completed, frames > 0 else {
          throw writer.error ?? Issue("No complete movie from \(stream.lens.label).")
        }
        try FileManager.default.moveItem(at: writer.outputURL, to: movie)
        name = movie.lastPathComponent
        bytes = Int64(try movie.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
        guard bytes > 0 else { throw Issue("Empty \(stream.lens.label) movie.") }
      } catch { failure = error.localizedDescription }
      do {
        try flush()
        try log.close()
      } catch { failure = failure ?? error.localizedDescription }
      var fps: Double?, offset: Double?
      if let first, let last, last > first { fps = Double(frames - 1) / (last - first).seconds }
      if let first, let origin { offset = first.seconds - origin }
      return StreamReport(stream: stream, movie: name, timestamps: timestamps.lastPathComponent,
        frames: frames, fps: fps, cameraDrops: cameraDrops, writerDrops: writerDrops,
        bytes: bytes, sessionStartPTS: start?.seconds, firstPTS: first?.seconds, lastPTS: last?.seconds,
        offsetSeconds: offset, failure: failure)
    }
  }
}
