import Foundation

/// The physical Lead lens and the pixel grid used by its tracker. Coordinates
/// are pixel centres on 960 × 540, even for the native colour movie. A format
/// fallback records an assumed principal point, never a measured matrix.
struct LeadOptics: Codable, Equatable {
  enum FocalSource: String, Codable { case frame, correctedFormat, format }
  let isUltraWide: Bool
  let width, height, fps: Int
  let fx, fy, cx, cy: Double
  let focalSource: FocalSource
  let formatFOV: Double
  let distortionCorrection: Bool
  // Per-frame focus telemetry is optional for historical and simulated clips.
  // This is a normalized lens position, never a distance in metres.
  var focusPosition: Double? = nil

  var label: String { isUltraWide ? "0.5× Ultra Wide" : "1× Main" }
  var fieldOfView: Double { 360 / .pi * atan(480 / fx) }
  var validForUltraWide: Bool {
    isUltraWide && width == 1920 && height == 1080 && fps == 240
      && (90...120).contains(formatFOV) && abs(fieldOfView - formatFOV) <= 6
      && (270...500).contains(fx) && abs(fy / fx - 1) < 0.025
      && abs(cx - 479.5) < 48 && abs(cy - 269.5) < 27
      && (focalSource == .frame || (cx == 479.5 && cy == 269.5 && fx == fy
        && abs(fieldOfView - formatFOV) < 0.001
        && (focalSource == .correctedFormat) == distortionCorrection))
  }

  func ray(_ pixel: Pixel) -> V3 {
    V3((pixel.x - cx) / fx, (cy - pixel.y) / fy, 1)
  }

  func sameMount(as next: Self) -> Bool {
    isUltraWide == next.isUltraWide && width == next.width && height == next.height
      && fps == next.fps && distortionCorrection == next.distortionCorrection
      && abs(fx / next.fx - 1) < 0.01 && abs(fy / next.fy - 1) < 0.01
      && abs(cx - next.cx) < 4 && abs(cy - next.cy) < 4
  }
}
