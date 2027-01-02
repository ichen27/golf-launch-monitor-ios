import Foundation

/// One short, unmirrored luma sequence. Keep the original sample timestamps, including gaps.
struct StrikeCapture {
  struct Frame {
    let time: Double
    let pixels: Data
    var exposure = 0.0
    var iso = 0.0
    var exposureOffset: Double?
    var optics: LeadOptics?
    // Packed sensor luma, before the trigger image is scaled or range-expanded.
    var nativeLuma: Data?
  }

  let id = UUID()
  private(set) var frames: [Frame]
  mutating func releaseSavedSensorPlanes() {
    for i in frames.indices { frames[i].nativeLuma = nil }
  }
  var samples: [StrikeSample]
  let width, height: Int
  let fov, tilt, roll, direction: Double
  var close = false
  var closeDriver = false
  var foam: PracticeBall?
  var club: String?
  var sessionID: UUID?
  var placement: StrikeProcessor.Placement?
  var groundScan: [String: Double]?
  #if os(iOS)
    var stereo: StereoCalibration?
  #endif
  // Raw frames stay untouched. Native detection normalizes only its copy.
  var videoRangeLuma: Bool?
  #if os(iOS)
    var live3D: LiveBall3D?
  #endif

  // Sensor time of a Lead model candidate, never a replacement for measured departure.
  var leadTriggerTime: Double?
  var leadOptics: LeadOptics?
  var requestedLeadVideo = false
  var extendedLead = false
  var isUltraWideLead: Bool { !close && foam == nil && leadOptics?.isUltraWide == true }
  var hasNativeLead: Bool {
    !close && foam == nil && leadOptics?.isUltraWide == false && !frames.isEmpty
      && frames.allSatisfy { $0.nativeLuma?.count == 1920 * 1080 }
  }

  // Horizontal Close uses one fixed, right-moving setup. Gravity measures
  // tilt and roll only. Yaw depends on following the placement instructions.
  static let closeYaw = 19.12
  static let closeTilt = 52.38

  var closeGeometryIsValid: Bool {
    guard close, direction == 1, width == 960, height == 540,
      assumedReadoutSeconds > 0, let rest = samples.first,
      StrikeProcessor.alignment(tilt: tilt, roll: roll, close: true) == nil
    else { return false }
    return StrikeTracker.closePlacement(rest, fov: fov) == nil
  }

  // Pilot prior, not a measured sensor calibration. Do not extrapolate it
  // to a different camera mode or a stream with substantial frame loss.
  var assumedReadoutSeconds: Double {
    guard frames.count >= 5, let first = frames.first, let last = frames.last else { return 0 }
    let seconds = (last.time - first.time) / Double(frames.count - 1)
    return (0.0039...0.0046).contains(seconds) ? 0.003 : 0
  }

  var launch: StrikeLaunch? {
    // Wide detections trigger the temporal window only. A legacy optical fit
    // must never supply the launch when that model abstains or is missing.
    guard foam == nil, !isUltraWideLead, !close || closeGeometryIsValid else { return nil }
    // Keep original PTS and pixel coordinates for optical matching and replay.
    // Only the fit uses row time and a level camera basis.
    let midX = Double(width - 1) / 2
    let midY = Double(height - 1) / 2
    let angle = roll * .pi / 180
    let secondsPerRow = assumedReadoutSeconds / Double(height)
    let corrected = samples.map { p in
      let x = p.x - midX
      let y = p.y - midY
      return StrikeSample(
        x: midX + x * cos(angle) + y * sin(angle), y: midY + y * cos(angle) - x * sin(angle),
        diameter: p.diameter, time: p.time + y * secondsPerRow)
    }
    return StrikeLaunch.solve(
      samples: corrected, width: width, height: height, horizontalFOVDegrees: fov,
      downTiltDegrees: tilt, direction: direction, yaw: close ? Self.closeYaw : 0)
  }

  var departure: Int {
    guard let rest = samples.first else { return 0 }
    return frames.firstIndex { $0.time > rest.time } ?? max(0, frames.count - 1)
  }

  // Explicit export only. A failed write cannot leave a partial shot in the user's collection.
  func save(in root: URL, readings: [String: Any] = [:]) throws {
    let files = FileManager.default
    try files.createDirectory(at: root, withIntermediateDirectories: true)
    let staging = root.appendingPathComponent(".\(id.uuidString)", isDirectory: true)
    try files.createDirectory(at: staging, withIntermediateDirectories: false)
    defer { try? files.removeItem(at: staging) }
    var metadata: [String: Any] = [
      "version": 1, "width": width, "height": height, "horizontalFOVDegrees": fov,
      "downTiltDegrees": tilt, "rollDegrees": roll, "direction": direction,
      "assumedReadoutSeconds": assumedReadoutSeconds,
      "timesSeconds": frames.map(\.time),
      "recordedAt": ISO8601DateFormatter().string(from: recordedAt),
      "deviceExposureSeconds": frames.map(\.exposure),
      "estimates": readings,
      "detections": samples.map {
        ["x": $0.x, "y": $0.y, "diameter": $0.diameter, "time": $0.time]
      },
    ]
    #if os(iOS)
      if let live3D {
        metadata["live3D"] = try JSONSerialization.jsonObject(with: JSONEncoder().encode(live3D))
      }
    #endif
    if let videoRangeLuma { metadata["videoRangeLuma"] = videoRangeLuma }
    if frames.contains(where: { $0.nativeLuma != nil }) {
      guard hasNativeLead else { throw CocoaError(.fileWriteUnknown) }
      // Keep frames.gray and every legacy coordinate on the trigger grid.
      // Both streams use the same PTS and row order, sensor pixel = 2p + 0.5.
      let name = "frames-1080.gray"
      metadata["nativeLuma"] = ["file": name, "width": 1920, "height": 1080,
        "rowBytes": 1920, "pixelScale": 2, "pixelOffset": 0.5] as [String: Any]
      let url = staging.appendingPathComponent(name)
      try Data().write(to: url)
      let output = try FileHandle(forWritingTo: url)
      do {
        for frame in frames {
          guard let data = frame.nativeLuma else { throw CocoaError(.fileWriteUnknown) }
          try output.write(contentsOf: data)
        }
        try output.close()
      } catch {
        try? output.close()
        throw error
      }
    }
    if let leadOptics {
      let encoder = JSONEncoder()
      metadata["leadOptics"] = try JSONSerialization.jsonObject(with: encoder.encode(leadOptics))
      metadata["frameOptics"] = try JSONSerialization.jsonObject(with: encoder.encode(frames.map(\.optics)))
      metadata["deviceISO"] = frames.map(\.iso)
      metadata["exposureOffsetEV"] = try JSONSerialization.jsonObject(
        with: encoder.encode(frames.map(\.exposureOffset)))
      metadata["readoutSource"] = assumedReadoutSeconds == 0 ? "unavailable" : "estimated"
      if requestedLeadVideo { metadata["requestedClipID"] = id.uuidString }
    }
    if let leadTriggerTime { metadata["leadTriggerSeconds"] = leadTriggerTime }
    if let sessionID { metadata["sessionID"] = sessionID.uuidString }
    if let groundScan { metadata["groundScan"] = groundScan }
    if let placement {
      metadata["lensCM"] = placement.lensCM
      metadata["teeMM"] = placement.teeMM
      if placement.cameraRelative { metadata["cameraRelative"] = true }
      if let a = placement.first, let b = placement.second {
        metadata["matAimPixels"] = [[a.x, a.y], [b.x, b.y]]
      }
    }
    #if os(iOS)
      if let stereo {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        metadata["stereo"] = try JSONSerialization.jsonObject(with: encoder.encode(stereo))
        if placement != nil, let height = stereo.heightMeters {
          metadata["lensCM"] = Int((height * 100).rounded())
        }
      }
    #endif
    if let club, !club.isEmpty { metadata["club"] = club }
    if let foam {
      metadata["practiceBall"] = [
        "material": foam.material.rawValue, "grams": foam.grams, "diameterMM": foam.diameterMM
      ] as [String: Any]
    }
    if close {
      metadata["cameraModel"] = "horizontalClose"
      metadata["assumedYawDegrees"] = Self.closeYaw
      metadata["close"] = true
      metadata["closeDriver"] = closeDriver
      metadata["club"] = closeDriver ? "Driver" : "7 iron"
    }
    let json = try JSONSerialization.data(
      withJSONObject: metadata, options: [.prettyPrinted, .sortedKeys])
    try json.write(to: staging.appendingPathComponent("capture.json"))
    let stream = staging.appendingPathComponent("frames.gray")
    try Data().write(to: stream)
    let file = try FileHandle(forWritingTo: stream)
    do {
      for frame in frames { try file.write(contentsOf: frame.pixels) }
      try file.close()
    } catch {
      try? file.close()
      throw error
    }
    try files.moveItem(
      at: staging, to: root.appendingPathComponent(id.uuidString, isDirectory: true))
  }
  let recordedAt = Date()
}

/// Confined to the camera's serial output queue. A review hint requests a copy
/// of the compressed video and never enters burst processing or scoring.
final class StrikeProcessor {
  struct Placement {
    let lensCM, teeMM: Int
    let first, second: Pixel?
    // True when the points follow level camera right without a measured target line.
    var cameraRelative: Bool = false

    func supportsField(_ optics: LeadOptics?, direction: Double) -> Bool {
      guard direction == 1, let optics, !optics.isUltraWide,
        optics.width == 1920, optics.height == 1080, optics.fps == 240,
        (50...250).contains(lensCM), let first, let second else { return false }
      let dx = second.x - first.x
      return dx >= 90 && abs(second.y - first.y) <= 0.6 * dx
    }
  }

  struct Aim {
    let x, y, direction: Double
    var zoneRadius = 32
    var foam: PracticeBall?
    var editing = false
    var club: String?
    var sessionID: UUID?
    var placement: Placement?
    // Never arm with a measurement from a different camera session.
    var stereoID: UUID?
    var nativeFlight = false
    var archiveVideo = false
    // Only the field UI or its matching replay can certify the build and
    // calibration source. Recheck the actual camera and aim on the sensor queue.
    var flexibleLead = false
    var markedPose: SIMD2<Double>? = nil
    // True during initial setup too, before a camera-relative line exists.
    var searchBox = false

    func allowsFlexibleLead(_ optics: LeadOptics?) -> Bool {
      flexibleLead && nativeFlight && foam == nil && placement?.supportsField(optics, direction: direction) == true
    }
  }

  /// Borrowed bi-planar 4:2:0 CbCr. The 1080p camera has one chroma pair
  /// per tracker pixel. The 720p fallback has two pairs per three pixels.
  struct Chroma {
    let bytes: UnsafePointer<UInt8>
    let width, height, pitch: Int
    // Borrowed from the same locked buffer. Copy only when a Main ball is armed.
    var sensorLuma: UnsafePointer<UInt8>?
    var sensorPitch = 0

    func copyMainLuma(into packed: inout Data) -> Bool {
      guard width == 960, height == 540, sensorPitch >= 1920, let sensorLuma else { return false }
      if packed.count != 1920 * 1080 { packed = Data(count: 1920 * 1080) }
      packed.withUnsafeMutableBytes { (bytes: UnsafeMutableRawBufferPointer) in
        let dest = bytes.baseAddress!
        if sensorPitch == 1920 {
          dest.copyMemory(from: sensorLuma, byteCount: 1920 * 1080)
        } else {
          for y in 0..<1080 {
            (dest + y * 1920).copyMemory(from: sensorLuma + y * sensorPitch, byteCount: 1920)
          }
        }
      }
      return true
    }

    /// Project toward red for orange foam against green turf. White retains
    /// its luminance. Keep this plane separate from exported sensor luma.
    func project(luma: UnsafePointer<UInt8>, stride: Int, into output: UnsafeMutablePointer<UInt8>) {
      let native = width == 960
      for y in 0..<540 {
        let row = bytes + (y * height / 540) * pitch
        let source = luma + y * stride
        let dest = output + y * 960
        for x in 0..<960 {
          let cr = Int(row[2 * (native ? x : (2 * x + 1) / 3) + 1])
          dest[x] = UInt8(clamping: Int(source[x]) + 2 * (cr - 128))
        }
      }
    }

    /// Bring warm and sky-blue balls out of similarly bright turf. Keep the
    /// neutral band around 128 to avoid amplifying chroma noise on white.
    /// The temporal fit still receives the original luma.
    func leadAddress(luma: UnsafePointer<UInt8>, stride: Int, aim: Aim, gain: Int,
      into output: UnsafeMutablePointer<UInt8>) {
      if stride == 960 { output.update(from: luma, count: 960 * 540) }
      else {
        for y in 0..<540 { (output + y * 960).update(from: luma + y * stride, count: 960) }
      }
      guard (0..<960).contains(aim.x), (0..<540).contains(aim.y) else { return }
      let reach = min(270, max(1, aim.zoneRadius)) + 32
      let left = max(0, Int(aim.x) - reach), right = min(959, Int(aim.x) + reach)
      for y in max(0, Int(aim.y) - reach)...min(539, Int(aim.y) + reach) {
        let row = bytes + y * pitch
        let dest = output + y * 960
        for x in left...right {
          var cr = Int(row[2 * x + 1])
          var cb = Int(row[2 * x])
          var shade = Int(dest[x])
          if gain > 1, x > 0, x < 959, y > 0, y < 539 {
            // Smooth before lifting shadows. This symmetric filter leaves
            // the center on the sensor grid and avoids amplifying ISO noise.
            func smooth(_ p: UnsafePointer<UInt8>, step: Int, row: Int) -> Int {
              let a = Int(p[-step]) + Int(p[step]), b = Int(p[-row]) + Int(p[row])
              return (4 * Int(p[0]) + a + b + 4) / 8
            }
            let c = row + 2 * x
            cr = smooth(c + 1, step: 2, row: pitch)
            cb = smooth(c, step: 2, row: pitch)
            shade = smooth(luma + y * stride + x, step: 1, row: stride)
          }
          let color: Int
          if cb < 80 && cr >= 120 { color = max(80 - cb, cr - 136) }
          else if cr >= 132 { color = max(0, cr - 136) }
          else { color = min(24, max(-22, cb - 126)) }
          // Keep chroma gain bounded in low light. Amplifying color noise
          // along with luma can make a fixed mat look as though it moved.
          dest[x] = UInt8(clamping: shade * gain + (gain == 1 ? 2 : 3) * color)
        }
      }
    }
  }
  struct Update {
    let tilt, roll: Double
    let ball: StrikeSample?
    let detected: StrikeSample?
    let clubEdge: StrikeSample?
    let placementError: String?
    let burst: StrikeCapture?
    let exposure: Double
    var reviewTime: Double?
    var reviewBall: StrikeSample?
    var exposureOffset: Double?
  }
  // Keep the camera processor and its portable optical audit independent of model loading.
  struct LeadTrigger {
    let update: ([UInt8]) -> Bool
    let reset: () -> Void
  }

  let close, closeDriver: Bool
  private let leadTrigger: LeadTrigger?
  private var leadFrames = 0
  private var tracker: StrikeTracker?
  private var addressGain = 1
  private var projection = [UInt8]()
  private var wasAligned = false
  private var frames: [StrikeCapture.Frame] = []
  private var lastUpdate = -Double.infinity
  private var pose: (tilt: Double, roll: Double, fov: Double)?
  private var cooldown = -Double.infinity
  private var lastReview = -Double.infinity
  private var revision: Int?
  private var lastTime = -Double.infinity

  init(close: Bool = false, closeDriver: Bool = false, leadTrigger: LeadTrigger? = nil) {
    self.leadTrigger = close ? nil : leadTrigger
    self.close = close
    self.closeDriver = close && closeDriver
  }

  #if DEBUG && targetEnvironment(simulator) && DIMPLE_LEAD_MOVIE
    // Optional archive diagnostic. Scope consent to one manual Main registration.
    // The live initializer never sets this, even in the instrumented simulator.
    private var archive: (session: UUID, pose: SIMD2<Double>)?

    convenience init(archivedLead session: UUID, at pose: SIMD2<Double>, leadTrigger: LeadTrigger?) {
      self.init(leadTrigger: leadTrigger)
      archive = (session, pose)
    }

    private func acknowledgesArchive(_ aim: Aim?, pose: SIMD2<Double>, wide: Bool) -> Bool {
      guard let archive, let aim, !close, !wide, aim.nativeFlight, aim.foam == nil,
        aim.stereoID == nil, aim.placement != nil, !aim.editing else { return false }
      return archive.session == aim.sessionID && archive.pose == pose
    }
  #endif

  // The preview is throttled to 12.5 Hz. A normal 75 ms departure can
  // happen between updates, so guard club changes from the sensor frames.
  var collectingFlight: Bool {
    guard pose != nil, let rest = tracker?.locked else { return false }
    return rest.time < lastTime
  }

  static let leadTilt = LeadMount.standardTilt
  static let ultraWideTilt = 33.0...75.0
  static let rollLimit = LeadMount.standardRoll

  static func alignment(tilt: Double, roll: Double, close: Bool = false, ultraWide: Bool = false,
    flexibleLead: Bool = false) -> String? {
    guard tilt.isFinite, roll.isFinite else { return "Waiting for motion sensors" }
    if abs(roll) > 90 { return "Turn the phone so the top edge points left" }
    if close, abs(tilt - StrikeCapture.closeTilt) > 3 { return "Tilt the camera down to 52°" }
    if ultraWide && !close {
      if !ultraWideTilt.contains(tilt) { return "Aim 33°–75° down" }
      return abs(roll) > rollLimit ? "Level the long edge to within ±1.5°" : nil
    }
    if flexibleLead && !close {
      guard LeadMount.tiltRange(flexible: true).contains(tilt) else { return "Aim the camera about 47° down" }
      return abs(roll) > LeadMount.rollLimit(tilt: tilt, flexible: true) ? "Level the long edge" : nil
    }
    if tilt < leadTilt.lowerBound { return "Tilt the camera down 45°–75°" }
    if tilt > leadTilt.upperBound { return "Reduce downward tilt to 45°–75°" }
    if abs(roll) > rollLimit { return "Level the long edge to within ±1.5°" }
    return nil
  }

  private func resetLead() {
    if leadFrames > 0 { leadTrigger?.reset() }
    leadFrames = 0
  }

  // Use the measured lock, not the setup mark. Normalize the direction of travel
  // before repeating camera luma into the three channels used by the Lead fit.
  private func leadCandidate(
    _ luma: UnsafePointer<UInt8>, stride: Int, direction: Double, elapsed: Double,
    eligible: Bool
  ) -> Bool {
    guard let leadTrigger, eligible, let rest = tracker?.locked,
      (0.0039...0.0046).contains(elapsed)
    else {
      resetLead()
      return false
    }
    guard let pixels = Self.leadCrop(luma, stride: stride, x: rest.x, y: rest.y,
      direction: direction) else {
      resetLead()
      return false
    }
    leadFrames += 1
    return leadTrigger.update(pixels) && leadFrames >= 17
  }

  // Live planes may have row padding. Saved planes are packed but use the
  // same unmirrored sensor coordinates and must share the live crop convention.
  static func leadCrop(
    _ luma: UnsafePointer<UInt8>, stride: Int, x: Double, y: Double, direction: Double = 1
  ) -> [UInt8]? {
    guard stride >= 960, (0..<960).contains(x), (0..<540).contains(y),
      direction == 1 || direction == -1 else { return nil }
    let center = Int(x.rounded(.toNearestOrEven))
    let top = Int(y.rounded(.toNearestOrEven)) - 96
    let step = direction < 0 ? -1 : 1
    let left = center - step * 96
    guard top >= 0, top + 192 <= 540, (0..<960).contains(left),
      (0..<960).contains(left + step * 191) else { return nil }
    return [UInt8](unsafeUninitializedCapacity: 192 * 192 * 3) { out, n in
      var k = 0
      for y in 0..<192 {
        let base = luma + (top + y) * stride + left
        for x in 0..<192 {
          let intensity = base[x * step]
          out[k] = intensity
          out[k + 1] = intensity
          out[k + 2] = intensity
          k += 3
        }
      }
      n = k
    }
  }

  private func clear() {
    resetLead()
    tracker = nil
    frames.removeAll(keepingCapacity: true)
    pose = nil
  }

  func observe(
    luma: UnsafePointer<UInt8>, width: Int, height: Int, stride: Int, time: Double,
    fov: Double, tilt: Double, roll: Double, aim: Aim?, revision: Int, exposure: Double = 0,
    chroma: Chroma? = nil, leadOptics: LeadOptics? = nil, iso: Double = 0, exposureOffset: Double? = nil,
    inZone: ((StrikeSample) -> Bool)? = nil
  ) -> Update? {
    guard width == 960, height == 540, stride >= width, time.isFinite else { return nil }
    if self.revision != revision || time <= lastTime || time - lastTime > 0.025 {
      clear()
      // A new club, an edit or a completed save invalidates the lock but
      // must not re-arm on the same departure in the 650 ms cooldown.
      if time <= lastTime {
        cooldown = -Double.infinity
        lastReview = -Double.infinity
      }
      lastUpdate = -Double.infinity
      self.revision = revision
    }
    let elapsed = time - lastTime
    lastTime = time
    if let pose, abs(tilt - pose.tilt) > 1 || abs(roll - pose.roll) > 1 || abs(fov - pose.fov) > 0.2
    {
      clear()
    }
    var burst: StrikeCapture?
    var reviewTime: Double?
    var reviewBall: StrikeSample?
    var clubEdge: StrikeSample?
    // Show stable detections even during alignment. Never carry a lock or
    // pre-impact frames across a change in capture eligibility.
    let wide = !close && leadOptics?.validForUltraWide == true
    let flexible = !close && aim?.allowsFlexibleLead(leadOptics) == true
    let extended = flexible && LeadMount.extended(tilt: tilt, roll: roll)
    let moved = flexible && LeadMount.staleAim(from: aim?.markedPose, tilt: tilt, roll: roll)
    let eligible = !moved && Self.alignment(tilt: tilt, roll: roll, close: close, ultraWide: wide,
      flexibleLead: flexible) == nil
    #if DEBUG && targetEnvironment(simulator) && DIMPLE_LEAD_MOVIE
      let acknowledged = acknowledgesArchive(aim, pose: SIMD2(tilt, roll), wide: wide)
      let aligned = (eligible || acknowledged) && aim?.editing == false
    #else
      let aligned = eligible && aim?.editing == false
    #endif
    let boxed = aim?.placement?.cameraRelative == true
    if aligned != wasAligned || (tracker != nil && (tracker?.extendedLead != extended || tracker?.boxed != boxed)) {
      clear()
    }
    wasAligned = aligned
    if let aim, time >= cooldown, !close || aim.direction == 1, (30...(wide ? 120.0 : 110.0)).contains(fov) {
      if let locked = tracker?.locked, inZone?(locked) == false { clear() }
      if tracker == nil {
        tracker = StrikeTracker(seedX: aim.x, seedY: aim.y, direction: aim.direction,
          zoneRadius: aim.zoneRadius, foam: aim.foam != nil, ultraWide: wide, extendedLead: extended,
          boxed: boxed, searchBox: aim.searchBox)
      }
      if wide, tracker?.locked == nil, (0..<960).contains(aim.x), (0..<540).contains(aim.y) {
        // Freeze gain at lock. Exposure shifts during a swing must never
        // create a false foreground against the resting reference.
        var sum = 0
        for dy in -3...3 {
          let y = min(539, max(0, Int(aim.y) + dy * 13))
          for dx in -3...3 {
            let x = min(959, max(0, Int(aim.x) + dx * 13))
            sum += Int(luma[y * stride + x])
          }
        }
        addressGain = sum < 49 * 30 ? 3 : (sum < 49 * 54 ? 2 : 1)
      }
      let samples: [StrikeSample]?
      // Preview a current leading edge only on display frames. Older edges
      // must disappear immediately and must never become a launch estimate.
      func preview(_ image: UnsafePointer<UInt8>, pitch: Int) -> StrikeSample? {
        guard inZone != nil, time - lastUpdate >= 0.08, pitch == width,
          let tracker, let rest = tracker.locked, rest.time == time,
          eligible else { return nil }
        let plane = StrikeClub.Plane(width: width, height: height, fov: fov, tilt: tilt,
          roll: roll, direction: aim.direction, rest: rest,
          ballMeters: (aim.foam?.diameterMM ?? 42.67) / 1000)
        return StrikeClub.preview(reference: tracker.restingLuma,
          current: UnsafeBufferPointer(start: image, count: width * height), rest: rest, plane: plane)
      }
      if let chroma, (aim.foam != nil || (wide && chroma.width == 960)), [640, 960].contains(chroma.width),
        chroma.height * 16 == chroma.width * 9, chroma.pitch >= chroma.width * 2
      {
        if projection.isEmpty { projection = [UInt8](repeating: 0, count: width * height) }
        samples = projection.withUnsafeMutableBufferPointer { pixels in
          guard let base = pixels.baseAddress else { return nil }
          if aim.foam != nil { chroma.project(luma: luma, stride: stride, into: base) }
          else { chroma.leadAddress(luma: luma, stride: stride, aim: aim, gain: addressGain, into: base) }
          let result = tracker?.process(luma: base, width: width, height: height, stride: width,
            time: time, closeFOV: close ? fov : nil, inZone: inZone)
          clubEdge = preview(UnsafePointer(base), pitch: width)
          return result
        }
      } else {
        let cue = leadCandidate(luma, stride: stride, direction: aim.direction, elapsed: elapsed,
          eligible: aligned && aim.foam == nil && !wide)
        samples = tracker?.process(luma: luma, width: width, height: height, stride: stride,
          time: time, closeFOV: close ? fov : nil, inZone: inZone, leadCue: cue)
        clubEdge = preview(luma, pitch: stride)
      }
      // The tracker can release its lock on this very frame. Keep the original
      // address time before clearing it, even between preview updates.
      if aligned, !close, aim.foam == nil, pose != nil, let rest = tracker?.reviewRest,
        rest.time - lastReview > 1.3 {
        reviewTime = rest.time
        reviewBall = rest
      }
      if pose != nil && tracker?.locked == nil && samples == nil {
        // A rejected obstruction ends this address without a saved attempt.
        // Do not carry earlier pixels into the next ball's reference frame.
        clear()
        lastUpdate = -Double.infinity
      }
      if aligned && (tracker?.locked != nil || samples != nil) {
        if pose == nil { pose = (tilt, roll, fov) }
        var pixels = Data(capacity: width * height)
        if stride == width {
          pixels.append(luma, count: width * height)
        } else {
          for row in 0..<height { pixels.append(luma.advanced(by: row * stride), count: width) }
        }
        let main = aim.nativeFlight && !close && aim.foam == nil && leadOptics?.isUltraWide == false
        // While the ball is at rest only the pre-roll is needed. Recycle
        // packed buffers so a long address does not allocate 2 MB every tick.
        let limit = main ? (tracker?.locked?.time == time ? 13 : 42) : 52
        var plane = Data()
        while frames.count >= limit || (!frames.isEmpty && time - frames[0].time > 0.21) {
          plane = frames.removeFirst().nativeLuma ?? Data()
        }
        let copied = main && chroma?.copyMainLuma(into: &plane) == true
        frames.append(.init(time: time, pixels: pixels, exposure: exposure.isFinite ? exposure : 0,
          iso: iso.isFinite ? iso : 0, exposureOffset: exposureOffset?.isFinite == true ? exposureOffset : nil,
          optics: leadOptics, nativeLuma: copied ? plane : nil))
      }
      if let samples, let pose {
        let candidate = StrikeCapture(
          frames: frames, samples: samples, width: width, height: height, fov: pose.fov,
          tilt: pose.tilt, roll: pose.roll, direction: aim.direction, close: close,
          closeDriver: close && (aim.club.map { $0 == "Driver" } ?? closeDriver),
          foam: aim.foam, club: aim.club, sessionID: aim.sessionID,
          placement: aim.placement, leadTriggerTime: tracker?.confirmedLeadCue,
          leadOptics: frames.last(where: { $0.time <= (samples.first?.time ?? time) })?.optics ?? leadOptics,
          requestedLeadVideo: !close && aim.foam == nil && (wide || aim.nativeFlight)
            && aim.archiveVideo && aim.sessionID != nil, extendedLead: extended)
        // Preserve covered departures for the native 3D fit and no-read
        // archive. Legacy review still needs its independent qualification.
        if aim.nativeFlight || tracker?.recoveredCover != true || candidate.launch != nil {
          burst = candidate
          reviewTime = nil
          reviewBall = nil
          cooldown = time + 0.65
        }
        clear()
      }
    } else {
      clear()
    }
    if let reviewTime { lastReview = reviewTime }
    guard burst != nil || reviewTime != nil || time - lastUpdate >= 0.08 else { return nil }
    lastUpdate = time
    return Update(
      tilt: tilt, roll: roll, ball: aligned ? tracker?.locked : nil, detected: tracker?.detected,
      clubEdge: clubEdge, placementError: tracker?.placementError,
      burst: burst, exposure: exposure, reviewTime: reviewTime, reviewBall: reviewBall,
      exposureOffset: exposureOffset)
  }
}
