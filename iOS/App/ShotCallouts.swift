import AVFoundation
import Foundation

struct Callout: Equatable {
  let key: String
  let text: String

  init(_ key: String, _ text: String) {
    self.key = key
    self.text = text
  }

  static let ready = Self("state.ready", "Ready.")
  static let noRead = Self("state.no_read", "No read. Try again.")
  static let clarify = Self("state.clarify", "Which club?")
  static let unavailable = Self("state.unsupported", "That club is unavailable.")
  static let error = Self("state.error", "Recording stopped. Check setup.")

  static func club(_ name: String) -> Self? {
    guard !name.isEmpty, ClubBag.valid(name) else { return nil }
    let wedges = ["PW": "Pitching", "GW": "Gap", "SW": "Sand", "LW": "Lob"]
    if let wedge = wedges[name] { return Self("club." + name.lowercased(), wedge + " wedge.") }
    if name == "Driver" { return Self("club.driver", "Driver.") }
    let parts = name.split(separator: " ")
    guard parts.count == 2, let family = parts[1].first else { return nil }
    if parts[1].hasSuffix("°") {
      let degrees = parts[1].dropLast()
      return Self("club.\(degrees)deg", "\(degrees) degree wedge.")
    }
    return Self("club.\(parts[0])\(family)", name + ".")
  }

  /// Round the actual displayed flight once. Never clamp a result to a recorded clip.
  static func distance(carry: Double, side: Double?) -> [Self] {
    guard carry.isFinite, carry >= 0, carry < 400.5 else { return [] }
    let yards = Int(carry.rounded())
    let first =
      yards == 0
      ? Self("state.short", "Under one yard of carry.")
      : Self(String(format: "carry.%03d", yards), "\(yards) yards carry.")
    guard let side, side.isFinite, abs(side) < 100.5, abs(side) >= 0.5 else { return [first] }
    let amount = Int(abs(side).rounded())
    let direction = side < 0 ? "left" : "right"
    return [
      first,
      Self(
        String(format: "\(direction).%03d", amount),
        "\(amount) \(amount == 1 ? "yard" : "yards") \(direction)."),
    ]
  }
}

extension Launch {
  var partialSummary: String {
    String(format: "Unscored · %.0f mph · Start %+.1f° · Carry unavailable", mph, direction)
  }
  var partialCallout: Callout {
    let start = abs(direction) < 0.05 ? "straight" :
      String(format: "%.1f degrees %@", abs(direction), direction > 0 ? "right" : "left")
    // No fixed clip exists for this measurement. Use the local speech fallback.
    return Callout("state.partial_measurement",
      String(format: "%.0f miles per hour. Start %@. Carry unavailable.", mph, start))
  }
}

struct SpokenResult: Equatable {
  let id: UUID
  let phrases: [Callout]

  init?(id: UUID, carry: Double, side: Double?) {
    self.id = id
    phrases = Callout.distance(carry: carry, side: side)
    if phrases.isEmpty { return nil }
  }

  init(id: UUID, miss: Callout) {
    self.id = id
    phrases = [miss]
  }

  init?(_ game: GameStroke) {
    guard game.source == .capture, game.mulligan != true else { return nil }
    self.init(
      id: game.id, carry: game.carry / 0.9144,
      side: game.signedOffline(at: game.first) / 0.9144)
  }
}

/// A single utterance at a time. If any recording in a result is missing,
/// pronounce the entire result locally so the voice never changes mid-sentence.
@MainActor final class CalloutPlayer {
  var onPlaying: ((Bool) -> Void)?
  private var task: Task<Void, Never>?
  private var player: AVAudioPlayer?
  private var synth: AVSpeechSynthesizer?
  var playing: Bool { task != nil }

  func stop() {
    guard let task else { return }
    task.cancel()
    player?.stop()
    synth?.stopSpeaking(at: .immediate)
    finish()
  }

  private func finish() {
    task = nil
    player = nil
    ImpactSound.setPromptPlaying(false)
    onPlaying?(false)
  }

  func say(_ phrases: [Callout]) {
    guard !phrases.isEmpty else { return }
    stop()
    onPlaying?(true)
    ImpactSound.setPromptPlaying(true)
    task = Task { [weak self] in
      guard let self, !Task.isCancelled else { return }
      defer { if !Task.isCancelled { finish() } }
      do {
        let clips = phrases.compactMap { cue -> AVAudioPlayer? in
          guard
            let url = Bundle.main.url(
              forResource: cue.key, withExtension: "mp3",
              subdirectory: "DimpleVoice")
          else { return nil }
          return try? AVAudioPlayer(contentsOf: url)
        }
        if clips.count == phrases.count {
          for (index, clip) in clips.enumerated() {
            if index > 0 { try await Task.sleep(for: .milliseconds(150)) }
            try Task.checkCancellation()
            player = clip
            if !clip.play() {
              try await speakLocally(Array(phrases[index...]))
              return
            }
            while clip.isPlaying { try await Task.sleep(for: .milliseconds(40)) }
          }
        } else {
          try await speakLocally(phrases)
        }
        try await Task.sleep(for: .milliseconds(200))
      } catch { return }
    }
  }

  private func speakLocally(_ phrases: [Callout]) async throws {
    try Task.checkCancellation()
    let voice = synth ?? AVSpeechSynthesizer()
    synth = voice
    let line = AVSpeechUtterance(string: phrases.map(\.text).joined(separator: " "))
    line.voice = AVSpeechSynthesisVoice(language: "en-US")
    voice.speak(line)
    repeat { try await Task.sleep(for: .milliseconds(60)) } while voice.isSpeaking
  }
}
