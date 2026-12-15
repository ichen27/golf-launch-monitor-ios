import AVFoundation

/// The tap reduces each block to a peak and a timestamp. No samples leave it.
final class ImpactSound {
  private let engine = AVAudioEngine()
  private var restore: (() -> Void)?
  private var tapped = false

  func start(_ report: @escaping (CMTime) -> Void) throws {
    guard AVCaptureDevice.authorizationStatus(for: .audio) == .authorized else {
      throw Issue("Microphone access unavailable.")
    }
    let session = AVAudioSession.sharedInstance()
    let category = session.category
    let mode = session.mode
    let options = session.categoryOptions
    try session.setCategory(
      .playAndRecord, mode: .default, options: [.defaultToSpeaker, .mixWithOthers])
    restore = { try? session.setCategory(category, mode: mode, options: options) }
    try session.setActive(true)
    let node = engine.inputNode
    let format = node.outputFormat(forBus: 0)
    guard format.channelCount > 0, format.sampleRate > 0, format.commonFormat == .pcmFormatFloat32
    else { throw Issue("Microphone unavailable.") }
    var floor: Float = 0.025
    var previous = -Double.infinity
    node.installTap(onBus: 0, bufferSize: 512, format: nil) { buffer, stamp in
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
    tapped = true
    try engine.start()
  }

  deinit {
    if tapped { engine.inputNode.removeTap(onBus: 0) }
    engine.stop()
    restore?()
  }
}
