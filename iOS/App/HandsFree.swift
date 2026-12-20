import AVFoundation
import Combine
import SwiftUI

@MainActor final class HandsFreeOptions: ObservableObject {
  static let shared = HandsFreeOptions()
  private let defaults: UserDefaults
  @Published var speak: Bool { didSet { defaults.set(speak, forKey: "Dimple.speakShots") } }
  @Published var scan: Bool { didSet { defaults.set(scan, forKey: "Dimple.clubScan") } }
  @Published var commands: Bool { didSet { defaults.set(commands, forKey: "Dimple.commands") } }
  @Published var side: Bool { didSet { defaults.set(side, forKey: "Dimple.speakSide") } }
  @Published var irons: Bool { didSet { defaults.set(irons, forKey: "Dimple.numberIrons") } }

  init(defaults: UserDefaults = .standard) {
    self.defaults = defaults
    speak = defaults.bool(forKey: "Dimple.speakShots")
    scan = defaults.bool(forKey: "Dimple.clubScan")
    commands = defaults.bool(forKey: "Dimple.commands")
    side = defaults.object(forKey: "Dimple.speakSide") as? Bool ?? true
    irons = defaults.bool(forKey: "Dimple.numberIrons")
  }
}

struct HandsFreeState: Equatable {
  let active, canSelect, ready, speak, scan, commands: Bool
  var accepting: Bool { active && canSelect }
  var scanning: Bool { accepting && scan }
  var listening: Bool { accepting && commands }
}

struct ResultHistory {
  private(set) var last: SpokenResult?
  private var seen = Set<UUID>()

  mutating func accept(_ result: SpokenResult, repeatable: Bool) -> Bool {
    guard seen.insert(result.id).inserted else { return false }
    if repeatable { last = result }
    return true
  }
}

/// One owner per camera surface. Only preferences follow the user across sessions.
@MainActor final class HandsFree: ObservableObject {
  let requests = PassthroughSubject<String, Never>()
  @Published private(set) var choices: [String] = []
  @Published private(set) var notice = ""
  @Published private(set) var mic = ""
  @Published private(set) var history = ResultHistory()
  private var state: HandsFreeState?
  private let options = HandsFreeOptions.shared
  private let player = CalloutPlayer()
  private let commands = ClubCommands()
  private var dismissal: Task<Void, Never>?
  private let session = UUID()
  private var announcedReady = false

  init() {
    commands.onCommand = { [weak self] command in self?.handle(command) }
    commands.onStatus = { [weak self] status in
      guard let self else { return }
      mic = status
      if status.contains("unavailable") || status.hasPrefix("Allow") { show(status) }
    }
    player.onPlaying = { [weak self] playing in
      guard let self else { return }
      commands.setSuspended(playing || state?.accepting != true)
    }
  }

  func update(_ next: HandsFreeState) {
    let old = state
    state = next
    guard next.active else {
      stop()
      return
    }
    if !next.speak { silence() }
    if !next.scanning && !choices.isEmpty { dismiss() }
    if old?.scanning != next.scanning {
      if next.scanning {
        ClubScanner.shared.start(
          session: session,
          onAmbiguous: { [weak self] labels in
            self?.ambiguous(labels)
          },
          onClub: { [weak self] club in
            guard let self, state?.scanning == true, options.scan else { return }
            requests.send(club)
          })
      } else {
        ClubScanner.shared.stop(session: session)
      }
    }
    commands.setSuspended(!next.accepting || player.playing)
    commands.setEnabled(next.commands)
    if next.accepting && next.ready && next.speak && !announcedReady && !player.playing {
      announcedReady = true
      say([.ready])
    }
  }

  func stop() {
    state = nil
    ClubScanner.shared.stop(session: session)
    commands.stop()
    silence()
    dismiss()
  }

  func silence() { player.stop() }

  private func say(_ phrases: [Callout]) {
    guard state?.active == true, options.speak else { return }
    player.say(phrases)
  }

  private func handle(_ command: ClubCommands.Command) {
    guard state?.listening == true, options.commands, !player.playing else { return }
    switch command {
    case .club(let label): requests.send(label)
    case .repeatLast: repeatLast()
    case .mute:
      options.speak = false
      silence()
      show("Spoken results off")
    }
  }

  static func inferredIron(_ labels: [String], enabled: Bool) -> String? {
    let irons = labels.filter { $0.hasSuffix(" iron") }
    return enabled && irons.count == 1 ? irons.first : nil
  }

  private func ambiguous(_ labels: [String]) {
    guard state?.scanning == true, options.scan else { return }
    if let iron = Self.inferredIron(labels, enabled: options.irons) {
      requests.send(iron)
    } else {
      show("Which club?", choices: labels)
      if !player.playing { say([.clarify]) }
    }
  }

  func choose(_ club: String) {
    guard choices.contains(club), state?.scanning == true, options.scan else { return }
    dismiss()
    requests.send(club)
  }

  func selected(_ name: String) {
    guard state?.active == true, let cue = Callout.club(name) else { return }
    if options.commands || options.scan { show(name + " selected") }
    say([cue])
  }

  func unavailable(_ name: String) {
    show("\(name) unavailable here · Club unchanged")
    say([.unavailable])
  }

  private func show(_ message: String, choices: [String] = []) {
    dismissal?.cancel()
    self.choices = choices
    notice = message
    dismissal = Task { [weak self] in
      do { try await Task.sleep(for: .seconds(choices.isEmpty ? 3 : 9)) } catch { return }
      self?.dismiss()
    }
  }

  func dismiss() {
    dismissal?.cancel()
    dismissal = nil
    choices = []
    notice = ""
  }

  private func read(_ value: SpokenResult?, repeatable: Bool = true) {
    guard state?.active == true, let value, history.accept(value, repeatable: repeatable) else {
      return
    }
    say(options.side ? value.phrases : Array(value.phrases.prefix(1)))
  }

  func repeatLast() {
    guard let value = history.last else {
      show("No result yet")
      return
    }
    say(options.side ? value.phrases : Array(value.phrases.prefix(1)))
  }

  func game(_ stroke: GameStroke) { read(SpokenResult(stroke)) }
  func result(id: UUID, carry: Double, side: Double?) {
    read(SpokenResult(id: id, carry: carry, side: side))
  }

  func shot(_ shot: Shot) {
    guard shot.sourceSignal?.reviewOnly != true, shot.error == nil else { return }
    guard let flight = shot.rangeFlight ?? shot.analysis?.regulationProjection
    else {
      if let ball = shot.analysis?.launch { launchOnly(shot.id, ball) }
      else { noRead(shot.id) }
      return
    }
    result(id: shot.id, carry: flight.carryYards, side: flight.sideYards)
  }

  func launchOnly(_ id: UUID, _ launch: Launch?) {
    let cue = launch?.partialCallout ?? Callout("state.launch_only", "Launch saved. Carry unavailable.")
    read(SpokenResult(id: id, miss: cue), repeatable: false)
  }

  func noRead(_ id: UUID) {
    // A rejected foam read must never fall back to a translated distance.
    read(SpokenResult(id: id, miss: .noRead), repeatable: false)
  }
  func error() { say([.error]) }
}

private struct LiveHandsFree: ViewModifier {
  @ObservedObject var assist: HandsFree
  @ObservedObject private var options = HandsFreeOptions.shared
  @Environment(\.scenePhase) private var scene
  @State private var visible = false
  @State private var picker: ClubChoices?
  let active, canSelect: Bool
  let club: String
  let ready: Bool
  let select: (String) -> Bool
  private var state: HandsFreeState {
    HandsFreeState(
      active: visible && scene == .active && active, canSelect: canSelect && picker == nil,
      ready: ready, speak: options.speak, scan: options.scan, commands: options.commands)
  }

  func body(content: Content) -> some View {
    content
      .onAppear {
        visible = true
        assist.update(state)
      }
      .onChange(of: state) { _, next in assist.update(next) }
      .onDisappear {
        visible = false
        picker = nil
        assist.stop()
      }
      .onReceive(assist.requests) { name in
        guard picker == nil, state.accepting, !name.isEmpty, ClubBag.valid(name) else { return }
        if name == club { assist.selected(name) } else if !select(name) { assist.unavailable(name) }
      }
      .onChange(of: scene) { _, next in if next != .active { picker = nil } }
      .onChange(of: club) { _, name in
        picker = nil
        if state.active { assist.selected(name) }
      }
      .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)) { _ in
        assist.silence()
      }
      .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification)) { event in
        if event.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
          == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
          assist.silence()
        }
      }
      .overlay(alignment: .top) {
        if !assist.notice.isEmpty {
          HStack(spacing: 8) {
            Text(assist.notice).lineLimit(2).minimumScaleFactor(0.8)
            if !assist.choices.isEmpty {
              ScrollView(.horizontal, showsIndicators: false) {
                HStack {
                  ForEach(assist.choices, id: \.self) { name in
                    Button(name) { assist.choose(name) }
                      .padding(.horizontal, 10).frame(minHeight: 44)
                      .background(.white.opacity(0.14), in: Capsule())
                  }
                }
              }
              Button {
                assist.dismiss()
              } label: {
                Image(systemName: "xmark").frame(width: 38, height: 44)
              }.accessibilityLabel("Keep current club")
            }
          }
          .buttonStyle(.plain).font(.subheadline.weight(.semibold)).foregroundStyle(.white)
          .padding(.horizontal, 14).padding(.vertical, 8)
          .background(.black.opacity(0.86), in: RoundedRectangle(cornerRadius: 18))
          .padding(.horizontal, 14).padding(.top, 56)
          .allowsHitTesting(!assist.choices.isEmpty)
        }
      }
      .clubPicker($picker)
  }
}

extension View {
  @MainActor func handsFree(
    _ assist: HandsFree, active: Bool, canSelect: Bool, club: String,
    ready: Bool = false, select: @escaping (String) -> Bool
  ) -> some View {
    modifier(
      LiveHandsFree(
        assist: assist, active: active, canSelect: canSelect,
        club: club, ready: ready, select: select))
  }
}
