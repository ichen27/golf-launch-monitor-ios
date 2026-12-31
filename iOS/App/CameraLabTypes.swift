import Foundation

enum LabLens: String, Codable, CaseIterable, Hashable {
  case main, ultraWide, telephoto

  var label: String {
    switch self {
    case .main: "1× Main"
    case .ultraWide: "0.5× Ultra Wide"
    case .telephoto: "Telephoto"
    }
  }
}

struct LabConfiguration: Codable, Hashable {
  /// New Lead recordings have one physical lens and one measurement format.
  /// Decoding a historical take must preserve its original configuration.
  static let lead = Self(lenses: [.main], width: 1920, height: 1080, fps: 240)

  let lenses: [LabLens]
  let width, height, fps: Int

  var label: String { lenses.map(\.label).joined(separator: " + ") }

  func accepts(position: PhonePosition, primary: LabLens, liveReads: Bool = false) -> Bool {
    // The generic Lab diagnostic uses a reduced image. Lead measurements
    // belong to Shot Lab, where the native frames are available to the fit.
    lenses.contains(primary) && (position != .lead || (self == .lead && !liveReads))
  }

  func matches(_ streams: [LabStream]) -> Bool {
    streams.map(\.lens) == lenses && streams.allSatisfy {
      $0.width == width && $0.height == height && $0.fps == fps
    }
  }

  // A change of lens can remove a rate or resolution. Only select a complete
  // option reported by the device, showing the new values before recording.
  static func preferred(_ choices: [Self], like previous: Self? = nil) -> Self? {
    func cost(_ item: Self) -> Int {
      let fps = previous?.fps ?? 240
      let height = previous?.height ?? 1080
      return (item.lenses == (previous?.lenses ?? [.main]) ? 0 : 10000)
        + (item.height == height ? 0 : 1000) + abs(item.fps - fps)
    }
    return choices.min { cost($0) < cost($1) }
  }
}

struct LabStream: Codable, Equatable {
  let lens: LabLens
  let width, height, fps: Int
  let fieldOfView: Double
  // Capture settings at preview startup. Autofocus can move during a take.
  var distortionCorrection: Bool?
  var focusPositionAtOpen: Double?
  var zoomFactor: Double?
  var frameDurationAtOpen: Double?
}

struct LabReadSetup: Codable, Equatable {
  let ball, target: Pixel
  let height: Double
}

struct LabReading: Codable, Equatable {
  let time: Double
  let mph, elevation, direction: Double?
  let issue: String?
  let centers: Int
}

/// The preview uses a quarter turn in Behind, with no crop or mirror.
enum LabPreviewGeometry {
  static func pixel(_ point: CGPoint, size: CGSize, portrait: Bool) -> Pixel? {
    guard size.width > 0, size.height > 0 else { return nil }
    let x = point.x / size.width, y = point.y / size.height
    guard (0...1).contains(x), (0...1).contains(y) else { return nil }
    return Pixel((portrait ? y : x) * 960 - 0.5, (portrait ? 1 - x : y) * 540 - 0.5)
  }

  static func point(_ p: Pixel, size: CGSize, portrait: Bool) -> CGPoint {
    let x = (p.x + 0.5) / 960, y = (p.y + 0.5) / 540
    return CGPoint(x: (portrait ? 1 - y : x) * size.width, y: (portrait ? x : y) * size.height)
  }
}
