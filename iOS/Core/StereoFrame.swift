import simd

/// Packed native sensor coordinates, before any display rotation. Never encoded.
struct StereoFrame {
  let width: Int
  let height: Int
  let luma: [UInt8]
  let fx: Double
  let fy: Double
  let cx: Double
  let cy: Double
  let pts: Double
}

/// Camera axes are right, down, forward. X_ultra = rotation * X_main + translation.
struct StereoPair {
  let main: StereoFrame
  let ultra: StereoFrame
  let rotation: simd_double3x3
  let translation: SIMD3<Double>  // metres
  let up: SIMD3<Double>  // gravity reversed, expressed in Main camera axes
}
