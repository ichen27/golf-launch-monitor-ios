import Foundation
import Vision

/// Only a complete, legible marking can switch clubs. A single number can be
/// a wood, hybrid or iron. Never pick a family or a 6/9 orientation from OCR.
struct ClubMark {
  let choices: [String]
  let box: CGRect

  private static let labels: [String: String] = {
    var result = [
      "DRIVER": "Driver", "DR": "Driver", "1W": "Driver",
      "PITCHINGWEDGE": "PW", "GAPWEDGE": "GW", "SANDWEDGE": "SW", "LOBWEDGE": "LW",
    ]
    for club in ClubBag.groups.flatMap(\.clubs) {
      result[key(club)] = club
      let parts = club.split(separator: " ")
      guard parts.count == 2 else { continue }
      if parts[1].hasSuffix("°") {
        let number = String(parts[1].dropLast())
        result[number] = club
        result[number + "°"] = club
        result[String(parts[0]) + number] = club
      } else if let initial = parts[1].first {
        result[String(parts[0]) + String(initial).uppercased()] = club
      }
    }
    return result
  }()

  private static func key(_ text: String) -> String {
    text.uppercased().filter { !$0.isWhitespace }.replacingOccurrences(of: "º", with: "°")
  }

  static func candidates(_ text: String) -> [String] {
    let mark = key(text)
    if let club = labels[mark] { return [club] }
    guard mark.count == 1, let digit = Int(mark), (2...9).contains(digit) else { return [] }
    let numbers = digit == 6 || digit == 9 ? [6, 9] : [digit]
    return numbers.flatMap { n in
      ["\(n) iron", "\(n) hybrid", "\(n) wood"].filter(ClubBag.valid)
    }
  }

  /// Reject small background text and cropped marks (e.g. the 5 from 56°).
  static func centered(_ box: CGRect) -> Bool {
    (0.055...0.8).contains(box.height)
      && (0.24...0.76).contains(box.midX) && (0.24...0.76).contains(box.midY)
      && CGRect(x: 0.03, y: 0.03, width: 0.94, height: 0.94).contains(box)
  }

  static func read(_ frame: CGImage, orientation: CGImagePropertyOrientation) -> Self? {
    let size = Int(Double(min(frame.width, frame.height)) * 0.72)
    guard size >= 96,
      let crop = frame.cropping(
        to: CGRect(
          x: (frame.width - size) / 2, y: (frame.height - size) / 2, width: size, height: size))
    else { return nil }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    request.recognitionLanguages = ["en-US"]
    request.minimumTextHeight = 0.05
    let handler = VNImageRequestHandler(cgImage: crop, orientation: orientation, options: [:])
    do {
      try handler.perform([request])
    } catch { return nil }
    let marks = request.results?.filter { centered($0.boundingBox) } ?? []
    guard marks.count == 1, let mark = marks.first else { return nil }
    let readings = mark.topCandidates(3)
    guard let best = readings.first, best.confidence >= 0.65 else { return nil }
    let clubs = candidates(best.string)
    guard !clubs.isEmpty else { return nil }
    for alternative in readings.dropFirst() where alternative.confidence >= best.confidence - 0.15 {
      if candidates(alternative.string) != clubs { return nil }
    }
    return ClubMark(choices: clubs, box: mark.boundingBox)
  }
}

/// Three consistent, adequately spaced views of the same mark. After a scan,
/// require the label to leave the frame or a different marking to stabilize.
struct ClubScanEvidence {
  private var first: ClubMark?
  private var began = 0.0
  private var count = 0
  private var last = -Double.infinity
  private var delivered: [String]?

  mutating func observe(_ mark: ClubMark?, at time: Double) -> [String]? {
    guard time.isFinite, time > last else { return nil }
    guard let mark, !mark.choices.isEmpty else {
      first = nil
      if time - last >= 0.8 { delivered = nil }
      return nil
    }
    defer { last = time }
    if let first, first.choices == mark.choices, time - last <= 0.65,
      abs(first.box.midX - mark.box.midX) <= 0.12, abs(first.box.midY - mark.box.midY) <= 0.12,
      (0.65...1.55).contains(mark.box.height / first.box.height)
    {
      count += 1
    } else {
      first = mark
      began = time
      count = 1
    }
    guard count >= 3, time - began >= 0.4, delivered != mark.choices else { return nil }
    delivered = mark.choices
    return mark.choices
  }
}

/// Shares an already-rendered live preview. No additional capture session,
/// sensor buffer or frame queue. Only Vision work runs off the main actor.
@MainActor
final class ClubScanner {
  static let shared = ClubScanner()
  private let worker = DispatchQueue(label: "dimple.club-mark", qos: .utility)
  private var session: UUID?
  private var revision = UUID()
  private var onClub: ((String) -> Void)?
  private var onAmbiguous: (([String]) -> Void)?
  private var evidence = ClubScanEvidence()
  private var nextFrame = 0.0
  private var busy = false

  func start(
    session: UUID, onAmbiguous: (([String]) -> Void)? = nil, onClub: @escaping (String) -> Void
  ) {
    revision = UUID()
    self.session = session
    self.onClub = onClub
    self.onAmbiguous = onAmbiguous
    evidence = ClubScanEvidence()
    nextFrame = ProcessInfo.processInfo.systemUptime
  }

  func stop(session: UUID) {
    guard self.session == session else { return }
    revision = UUID()
    self.session = nil
    onClub = nil
    onAmbiguous = nil
    evidence = ClubScanEvidence()
  }

  func offer(_ frame: CGImage, orientation: CGImagePropertyOrientation, capturedAt time: Double) {
    guard session != nil, !busy, time >= nextFrame else { return }
    nextFrame = time + 0.22
    busy = true
    let token = revision
    worker.async {
      let mark = autoreleasepool { ClubMark.read(frame, orientation: orientation) }
      DispatchQueue.main.async {
        self.busy = false
        guard token == self.revision, ProcessInfo.processInfo.systemUptime - time <= 0.55,
          let choices = self.evidence.observe(mark, at: time)
        else { return }
        if choices.count == 1 {
          self.onClub?(choices[0])
        } else {
          self.onAmbiguous?(choices)
        }
      }
    }
  }
}
