import AVFoundation

/// A microphone lease. Camera impact detection and optional local commands use
/// the same input tap. Releasing either one leaves the other consumer running.
final class ImpactSound {
  private static let microphone = Microphone()
  private let id = UUID()

  static func setPromptPlaying(_ playing: Bool) {
    microphone.setPromptPlaying(playing)
  }

  func start(_ report: @escaping (CMTime) -> Void) throws {
    var floor: Float = 0.025
    var previous = -Double.infinity
    try Self.microphone.attach(id) { buffer, stamp in
      guard stamp.isHostTimeValid, let samples = buffer.floatChannelData?[0] else { return }
      var peak: Float = 0
      var index = 0
      for i in 0..<Int(buffer.frameLength) where abs(samples[i]) > peak {
        peak = abs(samples[i])
        index = i
      }
      defer { floor += (min(peak, 0.5) - floor) * 0.08 }
      guard peak > max(0.12, floor * 4) else { return }
      let seconds =
        AVAudioTime.seconds(forHostTime: stamp.hostTime) + Double(index) / buffer.format.sampleRate
      guard seconds - previous >= 0.20 else { return }
      previous = seconds
      report(CMTime(seconds: seconds, preferredTimescale: 1_000_000))
    }
  }

  func listen(_ receive: @escaping @Sendable (AVAudioPCMBuffer) -> Void) throws {
    try Self.microphone.attach(id) { buffer, _ in receive(buffer) }
  }

  func stop() { Self.microphone.detach(id) }

  deinit { stop() }
}

struct PromptSilence {
  static let tail = 0.35
  private var until = -Double.infinity

  mutating func update(playing: Bool, now: TimeInterval) {
    if playing { until = .infinity } else if until == .infinity { until = now + Self.tail }
  }

  func allowsInput(at now: TimeInterval) -> Bool { now >= until }
}

private final class Microphone: @unchecked Sendable {
  typealias Listener = (AVAudioPCMBuffer, AVAudioTime) -> Void

  // The capture queue and main actor can acquire leases concurrently. Never
  // wait for AVAudioEngine or the session while holding the audio tap's lock.
  private let graphLock = NSLock()
  private var engine: AVAudioEngine?
  private var restore: (() -> Void)?
  private let tapLock = NSLock()
  private var listeners = [UUID: Listener]()
  private var silence = PromptSilence()

  func setPromptPlaying(_ playing: Bool) {
    tapLock.withLock {
      silence.update(playing: playing, now: ProcessInfo.processInfo.systemUptime)
    }
    // Play audible prompts even when the ringer is off. Never take the input
    // route away from a running impact detector or request a microphone here.
    if playing {
      graphLock.withLock {
        guard engine == nil else { return }
        let session = AVAudioSession.sharedInstance()
        if session.category == .soloAmbient || session.category == .ambient {
          try? session.setCategory(.playback, mode: .spokenAudio, options: [.mixWithOthers])
        }
      }
    }
  }

  func attach(_ id: UUID, _ listener: @escaping Listener) throws {
    guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else {
      throw Issue("Microphone access unavailable.")
    }
    try graphLock.withLock {
      if engine?.isRunning != true {
        close()
        do { try open() } catch {
          close()
          throw error
        }
      }
      tapLock.withLock { listeners[id] = listener }
    }
  }

  func detach(_ id: UUID) {
    graphLock.withLock {
      let last = tapLock.withLock {
        listeners.removeValue(forKey: id) != nil && listeners.isEmpty
      }
      if last { close() }
    }
  }

  private func open() throws {
    let session = AVAudioSession.sharedInstance()
    let category = session.category
    let mode = session.mode
    let options = session.categoryOptions
    try session.setCategory(
      .playAndRecord, mode: .default, options: [.defaultToSpeaker, .mixWithOthers])
    restore = { try? session.setCategory(category, mode: mode, options: options) }
    try session.setActive(true)
    let input = AVAudioEngine()
    let node = input.inputNode
    let format = node.outputFormat(forBus: 0)
    guard format.channelCount > 0, format.sampleRate > 0, format.commonFormat == .pcmFormatFloat32
    else { throw Issue("Microphone unavailable.") }
    node.installTap(onBus: 0, bufferSize: 512, format: nil) { [weak self] buffer, stamp in
      guard let self else { return }
      let snapshot = self.tapLock.withLock { () -> [UUID: Listener] in
        guard self.silence.allowsInput(at: ProcessInfo.processInfo.systemUptime) else { return [:] }
        return self.listeners
      }
      for callback in snapshot.values { callback(buffer, stamp) }
    }
    engine = input
    try input.start()
  }

  private func close() {
    engine?.inputNode.removeTap(onBus: 0)
    engine?.stop()
    engine = nil
    restore?()
    restore = nil
  }
}
