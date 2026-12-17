import AVFoundation
import SwiftUI

/// The selected surface never owns the recorder or asks the game for a stroke.
enum PortraitSurface: String, CaseIterable {
  case automatic = "Auto"
  case camera = "Camera"
  case game = "Game"

  func showsGame(followingBall: Bool, inspectingMap: Bool, finished: Bool) -> Bool {
    if inspectingMap || finished { return true }
    return self == .game || (self == .automatic && followingBall)
  }
}

enum PortraitFocus: Equatable {
  case camera, game, waitForBall

  static func resolve(
    available: Bool, ready: Bool, inFlight: Bool, result: Bool, awaitingChoice: Bool
  ) -> Self {
    guard available else { return .camera }
    return ready || inFlight || result || awaitingChoice ? .game : .waitForBall
  }
}

/// Translate the square in the upright, unscaled preview. The zone is stored
/// in sensor pixels. Moving or resizing must never rotate the physical axis.
extension PortraitZone {
  static func suggested(low: Bool) -> Self {
    let point = Pixel(0.718, low ? PortraitGeometry.zoneStanceRow : PortraitGeometry.stanceRow)
    return drawing(from: point, to: point)
  }

  func adjusted(from start: CGPoint, to finish: CGPoint, in size: CGSize) -> Self {
    guard size.width > 0, size.height > 0 else { return self }
    let rect = displayed.applying(CGAffineTransform(scaleX: size.width, y: size.height))
    let dx = finish.x - start.x
    let dy = finish.y - start.y
    let left = start.x < rect.midX
    let top = start.y < rect.midY
    let projected = footprint?.corners.map { p in
      CGPoint(x: (539.5 - p.y) / 540 * size.width, y: (p.x + 0.5) / 960 * size.height)
    }
    let corner = projected?.min {
      hypot($0.x - start.x, $0.y - start.y) < hypot($1.x - start.x, $1.y - start.y)
    } ?? CGPoint(x: left ? rect.minX : rect.maxX, y: top ? rect.minY : rect.maxY)
    var width = maxY - minY + 1
    var center = CGPoint(x: rect.midX + dx, y: rect.midY + dy)

    if hypot(dx, dy) < 4 {
      center = finish
    } else if hypot(corner.x - start.x, corner.y - start.y) <= min(24, rect.width * 0.36) {
      let horizontal = (left ? -dx : dx) * 540 / size.width
      let vertical = (top ? -dy : dy) * 960 / size.height
      let delta = abs(horizontal) > abs(vertical) ? horizontal : vertical
      width = min(320, max(80, width + Int(delta.rounded())))
      let half = Double(width) / 2
      center.x = (left ? rect.maxX : rect.minX) + (left ? -half : half) * size.width / 540
      center.y = (top ? rect.maxY : rect.minY) + (top ? -half : half) * size.height / 960
    } else if !rect.contains(start) {
      let from = Pixel(start.x / size.width, start.y / size.height)
      let to = Pixel(finish.x / size.width, finish.y / size.height)
      var drawn = Self.drawing(from: from, to: to)
      drawn.targetLine = targetLine
      return drawn
    }
    let u = Int((center.y / size.height * 960 - Double(width) / 2).rounded())
    let v = Int(((1 - center.x / size.width) * 540 - Double(width) / 2).rounded())
    let x = min(940 - width, max(20, u))
    let y = min(520 - width, max(20, v))
    return Self(minX: x, maxX: x + width - 1, minY: y, maxY: y + width - 1, targetLine: targetLine)
  }
}

/// Speech is optional and never takes ownership of the camera's audio session.
@MainActor final class PortraitCallouts: ObservableObject {
  private lazy var voice: AVSpeechSynthesizer = {
    let synth = AVSpeechSynthesizer()
    synth.usesApplicationAudioSession = false
    return synth
  }()
  private var announcedReady = false
  private var speaking = false

  func stop() {
    if speaking { voice.stopSpeaking(at: .immediate) }
    speaking = false
  }

  func ready() {
    guard !announcedReady else { return }
    announcedReady = true
    say("Ready to swing.")
  }

  func say(_ words: String) {
    stop()
    let cue = AVSpeechUtterance(string: words)
    cue.voice = AVSpeechSynthesisVoice(language: "en-US")
    voice.speak(cue)
    speaking = true
  }
}
