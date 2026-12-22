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

/// Numeric setup diagnostics only. No images or scene coordinates.
struct StereoPairingStats: Codable {
  var mainFrames = 0, ultraFrames = 0
  var focusWaits = 0, exposureWaits = 0, motionWaits = 0
  var formatRejects = 0, timestampRejects = 0, skewRejects = 0
  var matchedTimes = 0, frameRejects = 0, acceptedPairs = 0
  var minimumSkewSeconds: Double?
  var maximumPairedSkewSeconds: Double?

  var timeoutMessage: String {
    let prefix = "Paired \(acceptedPairs) of 3 views. "
    if mainFrames == 0 || ultraFrames == 0 {
      return prefix + "Missing camera frames. Retry stereo."
    }
    // Count affected frames. A failed conversion consumes one from each lens.
    let adjusting = focusWaits + exposureWaits
    let timing = skewRejects + timestampRejects
    let worst = max(adjusting, timing, motionWaits, formatRejects, 2 * frameRejects)
    if worst == 0 { return prefix + "Both cameras need a steady view. Retry stereo." }
    if worst == adjusting {
      return prefix + "The lenses were still adjusting. Try brighter, even lighting."
    }
    if worst == motionWaits {
      return prefix + "Waiting for motion readings. Steady the stand and retry."
    }
    if worst == timing { return prefix + "Camera timing didn’t match. Retry stereo." }
    if worst == formatRejects { return prefix + "Unexpected camera format. Retry stereo." }
    return prefix + "Couldn’t read both cameras’ lens data. Retry stereo."
  }
}

/// Retain at most two frames per lens so a one-frame delivery lag does
/// not evict the nearest timestamp before its partner arrives.
struct StereoPairMatcher<Frame> {
  private var pending = [[(time: Double, frame: Frame)]](repeating: [], count: 2)
  private var lastTime = [-Double.infinity, -Double.infinity]
  var stats = StereoPairingStats()

  mutating func clearPending() {
    pending[0].removeAll(keepingCapacity: true)
    pending[1].removeAll(keepingCapacity: true)
  }

  mutating func offer(_ frame: Frame, seconds: Double, lens: Int) -> (main: Frame, ultra: Frame)? {
    guard pending.indices.contains(lens), seconds.isFinite, seconds > lastTime[lens] else {
      stats.timestampRejects += 1
      return nil
    }
    lastTime[lens] = seconds
    let other = 1 - lens
    if let nearest = pending[other].indices.min(by: {
      abs(pending[other][$0].time - seconds) < abs(pending[other][$1].time - seconds)
    }) {
      let partner = pending[other][nearest]
      let skew = abs(partner.time - seconds)
      stats.minimumSkewSeconds = min(stats.minimumSkewSeconds ?? skew, skew)
      // Nearest frames at 30 fps may be 16.67 ms apart. Round up for
      // jitter only during stationary setup, never for moving shots.
      if skew <= 0.017 {
        stats.matchedTimes += 1
        stats.maximumPairedSkewSeconds = max(stats.maximumPairedSkewSeconds ?? 0, skew)
        // Consume both timestamps and all predecessors to keep pairs monotonic.
        pending[lens].removeAll(keepingCapacity: true)
        pending[other].removeFirst(nearest + 1)
        return lens == 0 ? (frame, partner.frame) : (partner.frame, frame)
      }
      stats.skewRejects += 1
      // Earlier samples cannot match a future timestamp from this lens.
      pending[other].removeAll { $0.time < seconds }
      guard pending[other].isEmpty else { return nil }
    }
    if pending[lens].count == 2 { pending[lens].removeFirst() }
    pending[lens].append((seconds, frame))
    return nil
  }
}
