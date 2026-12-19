import Foundation
import SwiftUI

/// Review can update this estimate without changing the movie, sidecar or a scored launch.
struct PortraitAnalysis: Codable {
  let clipID: UUID
  let model: String
  let frame: Int
  let manual: Bool
  let addressRefined: Bool
  let values: [Double]
  let track: [[Double]]
  let optical: [Double]?
  let flight: RegulationProjection?
  var clubFromLaunch: Bool?
  // Foam values contain just the three fitted ball quantities. Club and
  // simulated regulation outputs stay separate from the recorded launch.
  var foam: Analysis?
  var refinedFoamBall: Pixel?
  var launchOnly: Bool { model == Self.launchVersion || model == "trail-arm-ball-v1" }
  var projection: RegulationProjection? {
    if launchOnly { return nil }
    if let foam { return foam.regulationProjection }
    return flight
  }

  static let foamVersion = "trail-arm-foam-v1"
  static let launchVersion = "trail-arm-ball-v2"
  static func version(for clip: FullSwingClip) -> String {
    if clip.foam != nil { return foamVersion }
    return PortraitGeometry.clubKey(clip.club) == nil ? launchVersion : version
  }

  var clubApproach: PortraitClubTrace.Approach?
  var fitErrorPixels: Double?
  var ballPixelErrors: SIMD3<Double>?
  var visibleClubFrames: Int?
  var centersOnly: Bool?
  // Historical correction v1 is never consumed by projection or gameplay.
  var historyV1: [Double]?

  static let version = "trail-arm-v6"
  static var directory: URL {
    (Bundle.main.resourceURL ?? Bundle.main.bundleURL).appending(path: "Portrait")
  }
  static var available: Bool {
    FileManager.default.fileExists(atPath: directory.appending(path: "PortraitSolver.bin").path)
  }

  static func url(_ clip: FullSwingClip) -> URL {
    clip.folder.appending(path: version(for: clip) + ".json")
  }

  static func savedURL(_ clip: FullSwingClip) -> URL {
    // Keep archived estimates readable. Never rewrite the old sidecar.
    archived(clip)?.0 ?? url(clip)
  }

  static func saved(_ clip: FullSwingClip) -> Self? {
    archived(clip)?.1
  }

  private static func archived(_ clip: FullSwingClip) -> (URL, Self)? {
    var files = [url(clip)]
    if version(for: clip) == version {
      files += (2...5).reversed().map { clip.folder.appending(path: "trail-arm-v\($0).json") }
    } else if version(for: clip) == launchVersion {
      files.append(clip.folder.appending(path: "trail-arm-ball-v1.json"))
    }
    for source in files {
      guard let data = try? Data(contentsOf: source),
        let r = try? JSONDecoder().decode(Self.self, from: data),
        r.clipID == clip.id, r.model == source.deletingPathExtension().lastPathComponent,
        (clip.foam != nil) == (r.foam != nil),
        r.values.count == (r.foam == nil && !r.launchOnly ? 12 : 3),
        !r.launchOnly || (r.flight == nil && r.optical == nil && r.historyV1 == nil
          && r.values.allSatisfy(\.isFinite) && r.values[0] > 0 && !r.track.isEmpty),
        clip.clock?.seconds.indices.contains(r.frame) == true,
        r.optical.map({ $0.count == 3 }) ?? true
      else { continue }
      return (source, r)
    }
    return nil
  }

  // Supply the same still-air calibration to native review and gameplay.
  // Keep the measured launch and estimated spin independent of flight settings.
  static func project(_ values: [Double]) throws -> RegulationProjection? {
    guard values.count == 12, values.allSatisfy(\.isFinite), values[1] > 0, values[1] < 90,
      abs(values[2]) < 90, values[0] > 0, values[0] <= 300, (0...30000).contains(values[10])
    else { return nil }
    let coefficients = try flightCoefficients()
    return RegulationFlight.flight(
      .init(
        mph: values[0], elevation: values[1], direction: values[2], rpm: values[10],
        axis: values[11]),
      optical: false, coefficients: coefficients)
  }

  static func flightCoefficients() throws -> [Double] {
    let data = try Data(contentsOf: directory.appending(path: "Flight.json"))
    let profile = try JSONDecoder().decode([String: Double].self, from: data)
    guard let drag = profile["drag"], let lift = profile["lift"],
      (75...125).contains(drag), (75...125).contains(lift)
    else { throw Issue("Portrait flight calibration is missing.") }
    var coefficients = RegulationFlight.defaults
    for i in 0...2 { coefficients[i] *= drag / 100 }
    coefficients[3] *= lift / 100
    return coefficients
  }

  static func searchFrames(times: [Double], at hint: Double, coverSeconds: Double?) -> Set<Int> {
    // Discard malformed or stale metadata. No current trigger can retain
    // a local cover beyond 350 ms. A nil value is an ordinary point hint.
    let cover = coverSeconds.flatMap { (0...0.35).contains($0) ? $0 : nil } ?? 0
    return Set(times.indices.filter { i in
      let dt = times[i] - hint
      return dt > -cover - 0.05 && dt < 0.05
    })
  }

  static func confirmedAddress(_ rows: [[[Double]]], near origin: SIMD2<Double>) -> [Double]? {
    let rest = PortraitSolver.restingBall(rows, near: origin)
    return rest.stable ? [rest.center.x, rest.center.y] : nil
  }

  static func analyze(_ clip: FullSwingClip, at manual: Int? = nil) async throws -> Self {
    let geometry = try PortraitGeometry(clip)
    guard available else { throw Issue("Portrait weights are absent from this build.") }
    guard let times = clip.clock?.seconds else { throw Issue("Missing movie clock.") }
    let detector = try PortraitDetector()
    let launchOnly = version(for: clip) == launchVersion
    let locked = clip.foam == nil && clip.automatic?.ballRaw != nil
      && clip.automatic?.detectedAt != nil && manual == nil
    var centers: [Int]
    if let manual {
      centers = [manual]
    } else {
      let start = (0..<2).map { geometry.offset[$0] + Int(geometry.address[$0].rounded()) - 6 }
      let patches = try await PortraitMovie.readFrames(
        clip: clip, origin: start, color: clip.foam != nil)
      let nearby = clip.automatic?.offsetSeconds.map { hint in
        searchFrames(times: times, at: hint, coverSeconds: locked ? clip.automatic?.coverSeconds : nil)
      }
      centers = PortraitMovie.departures(
        patches.luma, cb: patches.cb, cr: patches.cr, near: locked ? nearby : nil)
      // Keep the original post-ranking filter on foam and older unlocked clips.
      if !locked, let nearby { centers = centers.filter(nearby.contains) }
    }
    var gap = false
    for center in centers {
      guard let range = try? PortraitMovie.window(at: center, times: times, foam: clip.foam != nil)
      else {
        gap = true
        continue
      }
      let burst = try await PortraitMovie.readFrames(
        clip: clip, origin: geometry.offset, burst: range, color: clip.foam != nil,
        club: clip.foam == nil && !launchOnly && PortraitClubHead.bundled != nil)
      if clip.foam != nil {
        let setup = try geometry.foamSetup(clip)
        let pose = try setup.solve()
        let diameter = 2 * setup.ballRadius * setup.focal / pose.center.z
        // Use one consistent image representation for a whole path. Both
        // passes must independently satisfy the same timing and fit checks.
        let contrast = burst.foamContrast(address: geometry.address, diameter: diameter)
        for frames in [contrast, burst.luma].compactMap({ $0 }) {
          let mark = try detector.setup(frames[0], x: geometry.address[0], y: geometry.address[1])
          let address = mark.map { Array($0.prefix(2)) } ?? geometry.address
          let rows = try detector.candidates(frames)
          guard
            let track = PortraitSolver.ballTrack(
              frames: frames, candidates: rows, address: address, diameter: diameter,
              times: times[range])
          else { continue }
          let detections = try geometry.foamDetections(track, times: times[range])
          guard var launch = Estimator.stableFoamFit(detections, setup),
            abs(launch.impactSeconds - times[center]) <= 2.0 / 240
          else { continue }
          // Match the club and launch origins to the resting ball used by
          // the tracker. Keep the trigger calibration for subpixel jitter.
          var calibration = setup
          let rest = PortraitSolver.restingBall(rows, near: SIMD2<Double>(address))
          let ball = Pixel(
            Double(geometry.offset[1]) + rest.center.y,
            539 - Double(geometry.offset[0]) - rest.center.x)
          let shift = ball.distance(setup.ball)
          if rest.stable, shift > 2, shift <= diameter / 2,
            let corrected = try? geometry.foamSetup(clip, refinedBall: ball),
            let fit = Estimator.stableFoamFit(detections, corrected),
            abs(fit.impactSeconds - times[center]) <= 2.0 / 240,
            fit.medianPixelError < launch.medianPixelError
          {
            calibration = corrected
            launch = fit
          }
          let analysis = Analysis(
            times: Array(times[range]), track: detections, launch: launch, status: "Foam launch")
          let foam = await ClubLab.projectFoam(
            analysis, url: clip.movie, setup: calibration, club: clip.club, fps: clip.capture.fps)
          return Self(
            clipID: clip.id, model: foamVersion, frame: center, manual: manual != nil,
            addressRefined: calibration.ball != setup.ball,
            values: [launch.mph, launch.elevation, launch.direction],
            track: track, optical: nil, flight: nil, foam: foam,
            refinedFoamBall: calibration.ball == setup.ball ? nil : calibration.ball)
        }
        continue
      }
      let frames = burst.luma
      let rows = try detector.candidates(frames)
      // The first burst image can already show the head instead of the
      // ball. Preserve the live lock unless multiple sightings agree.
      let mark: [Double]?
      if locked {
        mark = confirmedAddress(rows, near: SIMD2<Double>(geometry.address))
      } else {
        mark = try detector.setup(frames[0], x: geometry.address[0], y: geometry.address[1])
      }
      let address = mark.map { Array($0.prefix(2)) } ?? geometry.address
      guard
        let result = try PortraitSolver.solve(
          frames: frames, candidates: rows, address: address, eye: geometry.eye,
          matrix: geometry.matrix, focal: geometry.focal, offset: geometry.offset,
          scan: geometry.scan, exposure: clip.capture.exposure, club: geometry.club,
          teeMM: geometry.teeMM, launchOnly: launchOnly, locked: locked)
      else { continue }
      if launchOnly {
        return Self(clipID: clip.id, model: launchVersion, frame: center, manual: manual != nil,
          addressRefined: mark != nil, values: result.values, track: result.track,
          optical: nil, flight: nil, centersOnly: result.centersOnly)
      }
      // Optical rotation is supplemental. A no-read never changes contact spin.
      let optical = try? PortraitOptical.estimate(
        frames: frames, track: result.track, launch: Array(result.values.prefix(3)),
        scan: geometry.scan)
      let diameter = 0.04267 * geometry.focal / sqrt(geometry.eye.reduce(0) { $0 + $1 * $1 })
      let markPixel = Pixel(geometry.address[0], geometry.address[1])
      let detected = try? PortraitClubHead.bundled?.approach(
        frames: burst.club, address: markPixel, diameter: diameter)
      let approach = detected ?? PortraitClubTrace.approach(
        frames: frames, address: markPixel, diameter: diameter)
      return Self(
        clipID: clip.id, model: version, frame: center, manual: manual != nil,
        addressRefined: mark != nil, values: result.values, track: result.track,
        optical: optical, flight: try project(result.values), clubFromLaunch: result.clubFromLaunch,
        clubApproach: approach, fitErrorPixels: result.station[16],
        ballPixelErrors: result.pixelErrors, visibleClubFrames: result.visibleClubFrames,
        centersOnly: result.centersOnly, historyV1: PortraitSolver.comparison(result.station))
    }
    if gap { throw Issue("Missing or irregular frames near impact. Check the selected frame.") }
    if clip.foam != nil {
      throw Issue("No stable foam flight. Check the profile, lighting and visible ball travel.")
    }
    throw Issue("No clear flight in Regulation. For a foam ball, start a new session in Foam.")
  }
}

@MainActor final class PortraitLibrary: ObservableObject {
  static let shared = PortraitLibrary()
  @Published private(set) var running = Set<UUID>()
  @Published private(set) var errors = [UUID: String]()
  @Published private(set) var results = [UUID: PortraitAnalysis]()

  func load(_ clip: FullSwingClip) {
    if results[clip.id] == nil { results[clip.id] = PortraitAnalysis.saved(clip) }
  }

  func run(
    _ clip: FullSwingClip, frame: Int? = nil,
    completion: ((Result<PortraitAnalysis, Error>) -> Void)? = nil
  ) {
    guard clip.viewpoint == .trailArm, running.insert(clip.id).inserted else { return }
    errors[clip.id] = nil
    Task {
      defer { running.remove(clip.id) }
      do {
        let result = try await Task.detached(priority: .utility) {
          let result = try await PortraitAnalysis.analyze(clip, at: frame)
          try JSONEncoder().encode(result).write(to: PortraitAnalysis.url(clip), options: .atomic)
          return result
        }.value
        results[clip.id] = result
        completion?(.success(result))
      } catch {
        errors[clip.id] = error.localizedDescription
        completion?(.failure(error))
      }
    }
  }
}
