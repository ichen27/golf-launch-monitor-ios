import SwiftUI

struct HandsFreeControls: View {
  @ObservedObject private var options = HandsFreeOptions.shared

  var body: some View {
    Toggle("Speak shot results", systemImage: "speaker.wave.2", isOn: $options.speak)
      .accessibilityIdentifier("speakShots")
    Toggle("Detect club markings", systemImage: "viewfinder", isOn: $options.scan)
      .accessibilityIdentifier("scanClubs")
    Toggle("Voice commands", systemImage: "mic", isOn: $options.commands)
      .accessibilityIdentifier("voiceCommands")
  }
}

struct HandsFreeDetails: View {
  @ObservedObject private var options = HandsFreeOptions.shared

  var body: some View {
    Toggle("Include left and right", isOn: $options.side)
      .accessibilityIdentifier("speakSide")
    Toggle("Bare numbers are irons", isOn: $options.irons)
      .accessibilityIdentifier("numberIrons")
  }
}

struct HandsFreeButton: View {
  @ObservedObject var assist: HandsFree
  @ObservedObject private var options = HandsFreeOptions.shared

  var body: some View {
    Menu {
      Section("Voice and club detection") { HandsFreeControls() }
      if options.commands {
        Section(assist.mic.isEmpty ? "Commands" : assist.mic) {
          Text("Say “Dimple, seven iron”, “Dimple, repeat” or “Dimple, mute”.")
        }
      }
      if options.scan {
        Text("Hold the club marking upright near the center of the camera.")
      }
      Button("Repeat last result", systemImage: "arrow.counterclockwise") {
        assist.repeatLast()
      }.disabled(!options.speak || assist.history.last == nil)
      Menu("Options") { HandsFreeDetails() }
    } label: {
      Image(systemName: "waveform")
        .font(.system(size: 19, weight: .semibold))
        .foregroundStyle(options.speak || options.commands || options.scan ? accent : linen)
        .overlay(alignment: .topTrailing) {
          if assist.mic == "Listening on device" {
            Image(systemName: "mic.fill").font(.system(size: 11))
              .foregroundStyle(.orange).offset(x: 8, y: -6)
          }
        }
        .frame(width: 44, height: 44).contentShape(Rectangle())
    }
    .buttonStyle(.plain)
    .accessibilityLabel("Voice and club detection")
    .accessibilityValue(
      [
        options.speak ? "Spoken results" : nil,
        options.scan ? "Club detection" : nil,
        options.commands ? assist.mic : nil,
      ].compactMap { $0 }.joined(separator: ", ")
    )
    .accessibilityIdentifier("handsFree")
  }
}
