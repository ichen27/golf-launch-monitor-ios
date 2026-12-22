import Foundation

/// Evidence for a single automatic Behind marker. A supported hit and a
/// trustworthy launch are separate decisions. This never supplies a launch.
struct BehindStrike: Codable, Equatable, Sendable {
  let motion: BehindSwingMotion.Evidence
  let contact: BehindContact.Evidence?
  let outgoing: Bool

  // Keep the development prediction out of the launch and scoring gates.
  var video: BehindVideoModel.Verdict?

  // Native captures carry a physical departure check instead of an
  // archived contact probability. Never combine evidence across versions.
  var observedDeparture: Bool?

  var supported: Bool {
    let confirmed = observedDeparture.map { $0 && contact == nil } ?? (contact?.supported == true)
    return motion == .swing && confirmed && outgoing
  }

  var summary: String {
    if supported { return "Ball strike detected" }
    switch motion {
    case .noSwing: return "No swing detected"
    case .unknown: return "Swing unclear"
    case .swing:
      if observedDeparture == nil && contact?.supported != true { return "Swing detected · Contact unclear" }
      return "Swing detected · Ball departure unclear"
    }
  }

  /// PortraitSolver already checks trajectory coherence, appearance and
  /// displacement from address. Keep the track tied to this same event. A
  /// neighboring swing or a stationary highlight must not corroborate it.
  static func outgoingTrack(_ rows: [[Double]], center: Double?, marker: Double) -> Bool {
    guard let center, center > 0, marker > 0, abs(center - marker) * 240 <= 1.5,
      (3...11).contains(rows.count)
    else { return false }
    var previous = 4
    for row in rows {
      guard row.count == 5, row.allSatisfy(\.isFinite),
        let i = Int(exactly: row[0]), i > previous, i < 16,
        (0..<464).contains(row[1]), (0..<192).contains(row[2]),
        row[3] > 0, (0.18...1).contains(row[4])
      else { return false }
      previous = i
    }
    let first = rows[0], last = rows[rows.count - 1]
    let travel = hypot(last[1] - first[1], last[2] - first[2])
    return first[0] <= 9 && travel >= max(3, 0.8 * first[3])
  }

  static func assess(
    movie: URL, anchor: Pixel, marker: Double, directory: URL,
    track: [[Double]], trackCenter: Double?
  ) async -> Self {
    let poses = await BehindSwingMotion.samples(movie: movie, impact: marker)
    let frames = await RTXInference.shared.burst(
      movie, view: "behind", anchor: anchor, impact: marker) ?? []
    let contact = BehindContact.assess(frames: frames, impact: marker, directory: directory)
    let video = BehindVideoModel.bundled?.predict(
      poses: poses, frames: BehindVideoModel.pass(frames, impact: marker))
    return Self(motion: BehindSwingMotion.classify(poses), contact: contact,
      outgoing: outgoingTrack(track, center: trackCenter, marker: marker), video: video)
  }
}

#if os(iOS)
  extension BehindStrike {
    static func applies(to clip: FullSwingClip) -> Bool {
      PortraitAnalysis.supportsRTX(clip) && !clip.capture.demo && clip.continuous == nil
        && clip.automatic?.detectedAt != nil
    }

    /// Independent swing motion, a cleared address and an outgoing 3D track
    /// must all belong to the same automatic event. Never infer a contact
    /// probability from the trigger or use it to shift the measured launch.
    static func native(
      motion: BehindSwingMotion.Evidence, departure: Bool, address: Bool,
      marker: Double, impact: Double?, inliers: Int
    ) -> Self {
      let timed = impact.map { $0 > 0 && abs($0 - marker) <= 2.5 / 240 } == true
      return Self(motion: motion, contact: nil, outgoing: marker > 0 && timed && inliers >= 4,
        observedDeparture: departure && address)
    }

    static func checkNative(_ clip: FullSwingClip, fit: PortraitAnalysis) async -> Self {
      guard applies(to: clip), let auto = clip.automatic, auto.reviewOnly != true,
        let marker = auto.offsetSeconds, let times = clip.clock?.seconds,
        times.indices.contains(fit.frame), marker > 0, marker < (times.last ?? 0),
        abs(times[fit.frame] - marker) <= 1.5 / 240, (auto.coverSeconds ?? 0) <= 0.040,
        !clip.interrupted, !clip.mountChanged, !fit.manual, fit.timingUncertain != true,
        fit.matches(clip), let flight = fit.live3D,
        let fingerprint = FlightDetector.fingerprint, flight.weightsSHA256 == fingerprint
      else {
        return Self(motion: .unknown, contact: nil, outgoing: false, observedDeparture: false)
      }
      let motion = await BehindSwingMotion.assess(movie: clip.movie, impact: marker)
      return native(motion: motion, departure: auto.observedDeparture == true,
        address: flight.addressCheck != nil && flight.issue == nil,
        marker: marker, impact: flight.launch?.impactSeconds, inliers: flight.airborne?.points.count ?? 0)
    }

    static func check(_ clip: FullSwingClip, fit: PortraitAnalysis?, directory: URL) async -> Self {
      guard let marker = clip.automatic?.offsetSeconds, let anchor = clip.automatic?.ballRaw,
        let times = clip.clock?.seconds, let end = times.last, marker > 0, marker < end,
        !clip.interrupted, !clip.mountChanged
      else { return Self(motion: .unknown, contact: nil, outgoing: false) }
      let usable = fit.flatMap { reading -> PortraitAnalysis? in
        guard clip.automatic?.reviewOnly != true, !reading.manual, clip.id == reading.clipID,
          reading.matches(clip), times.indices.contains(reading.frame)
        else { return nil }
        return reading
      }
      let evidence = await assess(movie: clip.movie, anchor: anchor, marker: marker, directory: directory,
        track: usable?.track ?? [], trackCenter: usable.map { times[$0.frame] })
      guard let flight = usable?.live3D else { return evidence }
      let outgoing = flight.launch.map { abs($0.impactSeconds - marker) <= 2.5 / 240 } == true
        && (flight.airborne?.points.count ?? 0) >= 4
      return Self(motion: evidence.motion, contact: evidence.contact, outgoing: outgoing, video: evidence.video)
    }
  }

  extension PortraitAnalysis {
    // Require a fresh decision on the active experimental path. A missing
    // model or pose during a check must not promote a candidate into a shot.
    func permitsStrike(for clip: FullSwingClip) -> Bool {
      if let live3D {
        guard let fingerprint = FlightDetector.fingerprint, live3D.weightsSHA256 == fingerprint,
          matches(clip), !manual, timingUncertain != true, live3D.launch != nil,
          clip.automatic?.observedDeparture == true, strike?.observedDeparture == true
        else { return false }
        return strike?.supported == true
      }
      if let strike { return strike.supported }
      return !BehindStrike.applies(to: clip) || RTXPack.directory == nil
    }
  }
#endif
