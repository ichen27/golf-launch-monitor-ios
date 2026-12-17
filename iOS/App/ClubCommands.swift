import AVFoundation
import Speech

/// Match the entire utterance. Never fill in the club family for a bare number.
enum SpokenCommand: Equatable {
  case club(String)
  case repeatLast
  case mute

  private static func words(_ text: String) -> String {
    text.lowercased().replacingOccurrences(of: "°", with: " degree ")
      .split { !$0.isLetter && !$0.isNumber }.joined(separator: " ")
  }

  private static let clubs: [String: String] = {
    let numbers = NumberFormatter()
    numbers.locale = Locale(identifier: "en_US")
    numbers.numberStyle = .spellOut
    let wedges = ["PW": "pitching", "GW": "gap", "SW": "sand", "LW": "lob"]
    var names = [String: String]()
    for club in ClubBag.groups.flatMap(\.clubs) {
      if club == "Driver" {
        names["driver"] = club
      } else if let wedge = wedges[club] {
        names[wedge + " wedge"] = club
        names[club.lowercased()] = club
        names[club.lowercased().map(String.init).joined(separator: " ")] = club
      } else {
        let parts = words(club).split(separator: " ")
        guard let index = parts.firstIndex(where: { Int($0) != nil }),
          let number = Int(parts[index]),
          let name = numbers.string(from: NSNumber(value: number))
        else { continue }
        for n in [String(number), words(name)] {
          if club.hasSuffix("°") {
            names[n + " degree wedge"] = club
            names[n + " degree"] = club
            names[n + " wedge"] = club
          } else if parts.count == 2 {
            names[n + " " + parts[1]] = club
          }
        }
      }
    }
    return names
  }()

  static func parse(_ text: String) -> SpokenCommand? {
    let phrase = words(text)
    guard phrase.hasPrefix("dimple ") else { return nil }
    let command = String(phrase.dropFirst("dimple ".count))
    switch command {
    case "repeat": return .repeatLast
    case "mute": return .mute
    default: return clubs[command].map { .club($0) }
    }
  }
}

/// Every suspension, permission change and completed phrase retires the previous
/// window. A delayed callback must never be applied to the next ball.
struct CommandWindow {
  private(set) var revision = 0
  mutating func reset() { revision &+= 1 }

  func resolve(
    _ text: String, alternatives: [String], confidence: Float, final: Bool, from source: Int
  ) -> SpokenCommand? {
    guard source == revision, final, confidence >= 0.6,
      let best = SpokenCommand.parse(text),
      alternatives.compactMap(SpokenCommand.parse).allSatisfy({ $0 == best })
    else { return nil }
    return best
  }
}

/// A queued tap may outlive its speech task. Serialize the last append with
/// endAudio without keeping a recording or retaining buffers between calls.
private final class CommandAudio: @unchecked Sendable {
  private let lock = NSLock()
  private var sink: SFSpeechAudioBufferRecognitionRequest?

  init(_ request: SFSpeechAudioBufferRecognitionRequest) { sink = request }

  func append(_ buffer: AVAudioPCMBuffer) {
    lock.withLock { sink?.append(buffer) }
  }

  func finish() {
    let request = lock.withLock {
      defer { sink = nil }
      return sink
    }
    request?.endAudio()
  }
}

@MainActor
final class ClubCommands {
  typealias Command = SpokenCommand
  var onCommand: ((Command) -> Void)?
  var onStatus: ((String) -> Void)?

  private let microphone = ImpactSound()
  private var recognizer: SFSpeechRecognizer?
  private var audio: CommandAudio?
  private var recognition: SFSpeechRecognitionTask?
  private var timer: Task<Void, Never>?
  private var window = CommandWindow()
  private var enabled = false
  private var suspended = false
  private var interrupted = false
  private var interruption: NSObjectProtocol?
  private var failures = 0

  init() {
    interruption = NotificationCenter.default.addObserver(
      forName: AVAudioSession.interruptionNotification, object: nil, queue: .main
    ) { [weak self] note in
      guard let value = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
        let type = AVAudioSession.InterruptionType(rawValue: value)
      else { return }
      MainActor.assumeIsolated {
        self?.interrupted = type == .began
        self?.refresh()
      }
    }
  }

  deinit {
    if let interruption { NotificationCenter.default.removeObserver(interruption) }
    timer?.cancel()
    recognition?.cancel()
  }

  func setEnabled(_ enabled: Bool) {
    guard self.enabled != enabled else { return }
    self.enabled = enabled
    failures = 0
    refresh()
  }

  func setSuspended(_ suspended: Bool) {
    guard self.suspended != suspended else { return }
    self.suspended = suspended
    refresh()
  }

  func stop() {
    enabled = false
    suspended = false
    refresh()
  }

  private func refresh() {
    retire()
    guard enabled else {
      onStatus?("")
      return
    }
    guard !suspended && !interrupted else {
      onStatus?("Commands paused")
      return
    }
    schedule(after: PromptSilence.tail) { $0.authorize() }
  }

  private func retire(keepMicrophone: Bool = false) {
    window.reset()
    timer?.cancel()
    timer = nil
    audio?.finish()
    audio = nil
    recognition?.cancel()
    recognition = nil
    if !keepMicrophone { microphone.stop() }
  }

  private func schedule(after seconds: TimeInterval, _ action: @escaping (ClubCommands) -> Void) {
    let id = window.revision
    timer?.cancel()
    timer = Task { [weak self] in
      try? await Task.sleep(for: .seconds(seconds))
      guard !Task.isCancelled, let self, self.window.revision == id, self.enabled,
        !self.suspended, !self.interrupted
      else { return }
      action(self)
    }
  }

  private func authorize() {
    let id = window.revision
    switch SFSpeechRecognizer.authorizationStatus() {
    case .notDetermined:
      SFSpeechRecognizer.requestAuthorization { @Sendable [weak self] _ in
        Task { @MainActor in
          guard let self, self.window.revision == id else { return }
          self.authorize()
        }
      }
      return
    case .authorized: break
    default:
      onStatus?("Allow speech recognition in Settings")
      return
    }
    if recognizer == nil { recognizer = SFSpeechRecognizer(locale: Locale(identifier: "en-US")) }
    guard let recognizer, recognizer.supportsOnDeviceRecognition, recognizer.isAvailable else {
      onStatus?("On-device English unavailable")
      return
    }
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .notDetermined:
      AVCaptureDevice.requestAccess(for: .audio) { @Sendable [weak self] _ in
        Task { @MainActor in
          guard let self, self.window.revision == id else { return }
          self.authorize()
        }
      }
    case .authorized: listen()
    default: onStatus?("Allow microphone in Settings")
    }
  }

  private func listen() {
    guard let recognizer, recognizer.supportsOnDeviceRecognition, recognizer.isAvailable,
      SFSpeechRecognizer.authorizationStatus() == .authorized
    else {
      retire()
      onStatus?("On-device speech unavailable")
      return
    }
    let request = SFSpeechAudioBufferRecognitionRequest()
    request.requiresOnDeviceRecognition = true
    request.shouldReportPartialResults = true
    request.taskHint = .search
    request.contextualStrings =
      [
        "Dimple", "Dimple mute", "Dimple repeat", "driver", "pitching wedge", "gap wedge",
        "sand wedge", "lob wedge", "degree wedge",
      ] + ClubBag.groups.flatMap(\.clubs).filter { $0.first?.isNumber == true }

    let input = CommandAudio(request)
    do { try microphone.listen { buffer in input.append(buffer) } } catch {
      retire()
      onStatus?("Microphone unavailable")
      return
    }
    audio = input
    let id = window.revision
    recognizer.queue = .main
    recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
      MainActor.assumeIsolated {
        guard let self, self.window.revision == id else { return }
        if let result, result.isFinal, error == nil {
          let best = result.bestTranscription
          let command = self.window.resolve(
            best.formattedString,
            alternatives: result.transcriptions.dropFirst().map(\.formattedString),
            confidence: best.segments.map(\.confidence).min() ?? 0, final: result.isFinal, from: id)
          self.next(command)
        } else if let error {
          let failure = error as NSError
          let silence = failure.domain == "kAFAssistantErrorDomain" && failure.code == 1110
          self.next(nil, failed: !silence)
        } else if self.audio != nil {
          // End the phrase after a pause. A partial transcript never changes clubs.
          self.schedule(after: 0.85) { $0.finishPhrase() }
        }
      }
    }
    schedule(after: 40) { $0.finishPhrase() }
    onStatus?("Listening on device")
  }

  private func finishPhrase() {
    audio?.finish()
    audio = nil
    schedule(after: 3) { $0.next(nil, failed: true) }
  }

  private func next(_ command: Command?, failed: Bool = false) {
    failures = failed ? failures + 1 : 0
    retire(keepMicrophone: !failed)
    guard failures < 3 else {
      onStatus?("Commands unavailable · toggle to retry")
      return
    }
    schedule(after: failed ? 1.0 : 0.2) { $0.listen() }
    if failed { onStatus?("Retrying commands") }
    if let command { onCommand?(command) }
  }
}
