import Foundation

/// Evidence for a single automatic Behind marker. A supported hit and a
/// trustworthy launch are separate decisions. This never supplies a launch.
struct BehindStrike: Codable, Equatable, Sendable {
  let motion: BehindSwingMotion.Evidence
  let contact: BehindContact.Evidence?
  let outgoing: Bool

  // Keep the development prediction out of the launch and scoring gates.
  var video: BehindVideoModel.Verdict?

  var supported: Bool { motion == .swing && contact?.supported == true && outgoing }

  var summary: String {
    if supported { return "Ball strike detected" }
    switch motion {
    case .noSwing: return "No swing detected"
    case .unknown: return "Swing unclear"
    case .swing:
      if contact?.supported != true { return "Swing detected · Contact unclear" }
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
      if let strike { return strike.supported }
      if live3D != nil { return false }
      return !BehindStrike.applies(to: clip) || RTXPack.directory == nil
    }
  }
#endif
