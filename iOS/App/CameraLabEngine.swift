import AVFoundation
import CoreMotion
import simd

struct LabTake: Codable {
  let date: Date
  let position: String
  let configuration: LabConfiguration
  let primary: LabLens
  let setup: LabReadSetup?
  let initialUp: V3?
  let build: String?
  let detector: String?
  var shutterLimit: ExposureLimit?
  var readings: [LabReading] = []
  var interruption: String?

  static func root(for golfer: UUID?) -> URL {
    Store.library(for: golfer).appendingPathComponent("CameraLab", isDirectory: true)
  }

  func save(in directory: URL) throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    try encoder.encode(self).write(to: directory.appendingPathComponent("take.json"), options: .atomic)
  }
}

struct LabMeter {
  var drops = 0
  private var first: Double?
  private var last: Double?
  private var intervals = 0
  private(set) var fps: Double?

  mutating func add(_ t: Double) {
    guard t.isFinite else { return }
    defer { last = t }
    guard let first, let last, t > last else {
      first = t
      intervals = 0
      fps = nil
      return
    }
    intervals += 1
    if t - first >= 0.48 {
      fps = Double(intervals) / (t - first)
      self.first = t
      intervals = 0
    }
  }
}

/// All mutable capture state, including the writer and the recording boundary,
/// belongs to one serial queue. Live analysis is optional and never starts or stops video.
final class CameraLabEngine {
  enum Event {
    case ready
    case meters([LabLens: LabMeter], [LabStream], V3?)
    case unavailable(String)
    case started(Date)
    case guide(String)
    case reading(LabReading)
    case saving
    case finished(String?, cameraOpen: Bool)
  }

  typealias Sink = (Event) -> Void
  private let queue = DispatchQueue(label: "dimple.lab", qos: .userInitiated)
  private lazy var camera = CameraLabCapture(queue: queue)
  private let motion = CMMotionManager()
  private var streams: [LabStream] = []
  private var meters: [LabLens: LabMeter] = [:]
  private var arrivals: [LabLens: Double] = [:]
  private var previews: [LabLens: AVSampleBufferVideoRenderer] = [:]
  private var previewTimes: [LabLens: Double] = [:]
  private var generation = UUID()
  private var sink: Sink?
  private var writer: CameraLabWriter?
  private var reader: CameraLabReads?
  private var take: LabTake?
  private var directory: URL?
  private var saving = false
  private var limit = ExposureLimit.auto
  private var lastCheck = 0.0
  private var ready = false

  func open(_ config: LabConfiguration, limit: ExposureLimit, previews: [LabLens: AVSampleBufferVideoRenderer], events: @escaping Sink) {
    queue.async { [self] in
      guard self.take == nil else { return }
      self.closeCamera()
      let token = self.generation
      self.sink = { event in DispatchQueue.main.async { events(event) } }
      self.previews = previews
      self.limit = limit
      do {
        self.streams = try self.camera.open(config, limit: limit, sample: { [weak self] lens, buffer in
          guard let self, self.generation == token else { return }
          self.sample(buffer, lens: lens)
        }, dropped: { [weak self] lens in
          guard let self, self.generation == token else { return }
          self.meters[lens, default: LabMeter()].drops += 1
          self.writer?.drop(lens)
        }, failure: { [weak self] message in
          self?.queue.async { [weak self] in
            guard let self, self.generation == token else { return }
            self.interrupt(message)
          }
        })
        guard self.streams.count == config.lenses.count,
          Set(self.streams.map(\.lens)) == Set(config.lenses),
          self.streams.allSatisfy({ $0.width == config.width && $0.height == config.height && $0.fps == config.fps })
        else { throw Issue("The camera format changed. Pick another setting.") }
        if self.motion.isDeviceMotionAvailable {
          self.motion.deviceMotionUpdateInterval = 1.0 / 50
          self.motion.startDeviceMotionUpdates()
        }
        self.watch(token, after: 5)
      } catch {
        self.interrupt(error.localizedDescription)
      }
    }
  }

  private func watch(_ token: UUID, after seconds: Double) {
    queue.asyncAfter(deadline: .now() + seconds) { [weak self] in
      guard let self, self.generation == token else { return }
      let now = ProcessInfo.processInfo.systemUptime
      guard self.streams.allSatisfy({ now - (self.arrivals[$0.lens] ?? -.infinity) < 2 }) else {
        self.interrupt("A camera stopped delivering frames. Try a lower frame rate or a single lens.")
        return
      }
      self.watch(token, after: 1)
    }
  }

  private var up: V3? {
    guard let m = motion.deviceMotion,
      abs(ProcessInfo.processInfo.systemUptime - m.timestamp) < 0.5 else { return nil }
    let g = m.gravity
    let vector = V3(g.y, -g.x, g.z)
    return (0.95...1.05).contains(simd_length(vector)) ? simd_normalize(vector) : nil
  }

  private func sample(_ sample: CMSampleBuffer, lens: LabLens) {
    let now = ProcessInfo.processInfo.systemUptime
    arrivals[lens] = now
    meters[lens, default: LabMeter()].add(sample.presentationTimeStamp.seconds)
    if now - (previewTimes[lens] ?? 0) >= 1.0 / 32, let renderer = previews[lens] {
      previewTimes[lens] = now
      if renderer.status == .failed { renderer.flush() }
      if renderer.isReadyForMoreMediaData { renderer.enqueue(sample) }
    }
    if !ready, streams.allSatisfy({ meters[$0.lens]?.fps != nil }) {
      ready = true
      sink?(.ready)
    }
    if now - lastCheck >= 0.5 {
      lastCheck = now
      sink?(.meters(meters, streams, up))
    }
    guard let writer else { return }
    do {
      try writer.append(sample, lens: lens)
      if lens == take?.primary { reader?.receive(sample, up: up) }
    } catch {
      finish(error.localizedDescription)
    }
  }

  func start(_ config: LabConfiguration, primary: LabLens, setup: LabReadSetup?,
             position: PhonePosition, root: URL) {
    queue.async { [self] in
      guard self.take == nil, self.ready, let stream = self.streams.first(where: { $0.lens == primary })
      else {
        self.sink?(.finished("Camera unavailable. Retry the preview.", cameraOpen: false))
        return
      }
      do {
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let dir = root.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let w = try CameraLabWriter(directory: dir, streams: self.streams,
          portrait: position == .behind, queue: self.queue)
        self.directory = dir
        self.writer = w
        let date = Date()
        self.take = LabTake(date: date, position: position.rawValue, configuration: config,
          primary: primary, setup: setup, initialUp: self.up,
          build: Bundle.main.infoDictionary?["CFBundleVersion"] as? String,
          detector: setup == nil ? nil : FlightDetector.fingerprint, shutterLimit: self.limit)
        if let setup {
          self.reader = CameraLabReads(stream: stream, setup: setup, emit: { [weak self] reading in
            self?.queue.async { [weak self] in
              guard let self, self.directory == dir else { return }
              self.take?.readings.append(reading)
              self.sink?(.reading(reading))
            }
          }, guide: { [weak self] guide in
            self?.queue.async { [weak self] in
              guard let self, self.directory == dir else { return }
              self.sink?(.guide(guide))
            }
          })
        }
        self.sink?(.started(date))
      } catch {
        self.sink?(.finished(error.localizedDescription, cameraOpen: self.ready))
      }
    }
  }

  func stop() { queue.async { self.finish(nil) } }

  func close() {
    queue.async {
      self.finish("Recording ended when Camera Lab left the foreground.")
      self.closeCamera()
    }
  }

  private func closeCamera() {
    generation = UUID()
    camera.close()
    motion.stopDeviceMotionUpdates()
    streams = []
    ready = false
    for renderer in previews.values { renderer.flush() }
    previews = [:]
    meters = [:]
    previewTimes = [:]
    arrivals = [:]
  }

  private func interrupt(_ message: String) {
    if take == nil { sink?(.unavailable(message)) }
    finish(message)
    closeCamera()
  }

  private func finish(_ reason: String?) {
    guard let writer, let directory, !saving else { return }
    saving = true
    self.writer = nil
    take?.interruption = reason
    sink?(.saving)
    let pending = DispatchGroup()
    if let reader {
      pending.enter()
      reader.finish { pending.leave() }
    }
    var error = reason
    pending.enter()
    writer.finish { result in
      if case .failure(let failure) = result { error = failure.localizedDescription }
      pending.leave()
    }
    pending.notify(queue: queue) { [self, writer] in
      // Hold both producers through their final callbacks even after dismissal.
      withExtendedLifetime(writer) {
        do { try self.take?.save(in: directory) }
        catch let failure { error = "Check the saved movies. " + failure.localizedDescription }
      }
      self.reader = nil
      self.take = nil
      self.directory = nil
      self.saving = false
      self.sink?(.finished(error, cameraOpen: self.ready))
    }
  }
}
