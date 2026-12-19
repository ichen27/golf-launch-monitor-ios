#if targetEnvironment(simulator)
import XCTest

@testable import SwingScope

/// Optional private replay. The only inputs are movie locations and camera
/// metadata. Reference measurements can be joined after the snapshot is saved.
final class IronMovieReplayTests: XCTestCase {
  private struct Row: Decodable {
    let id, file: String
    let view: SharedImpact.View
    let capture: CaptureInfo
    let calibration: Calibration?
  }

  private struct Replay: Encodable {
    let id: String
    let impact: SharedImpact?
    let before, after: GameLaunch?
    let carry: Double?
    let speedCue, lateralCue, heightCue: Double?
    let issue: String?
  }

  private func portrait(_ source: URL, shot: inout Shot) async throws -> GameLaunch? {
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .millisecondsSince1970
    let sidecar = source.deletingLastPathComponent().appending(path: "capture.json")
    var json = try XCTUnwrap(
      JSONSerialization.jsonObject(with: Data(contentsOf: sidecar)) as? [String: Any])
    json["id"] = shot.id.uuidString
    let clip = try decoder.decode(FullSwingClip.self, from: JSONSerialization.data(withJSONObject: json))
    let fm = FileManager.default
    guard clip.club == "7 iron", clip.foam == nil, clip.automatic != nil,
      !clip.interrupted, !clip.mountChanged, clip.automatic?.reviewOnly != true,
      !fm.fileExists(atPath: clip.folder.path) else { throw Issue("Invalid Behind clip") }
    try fm.createDirectory(at: clip.folder, withIntermediateDirectories: true)
    defer { try? fm.removeItem(at: clip.folder) }
    try fm.copyItem(at: source, to: clip.movie)
    let result = try await PortraitAnalysis.analyze(clip)
    shot.portraitClipID = shot.id
    shot.rangeFlight = result.flight
    let before = shot.launchForPlay
    shot.freezePortraitImpact(result, clip: clip)
    return before
  }

  func testRecorded() async throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .deletingLastPathComponent().deletingLastPathComponent().appending(path: "private/iron-flight")
    let inputs = root.appending(path: "streams.json")
    guard FileManager.default.fileExists(atPath: inputs.path) else {
      throw XCTSkip("No private camera replay requested")
    }
    let rows = try JSONDecoder().decode([Row].self, from: Data(contentsOf: inputs))
    XCTAssertFalse(rows.isEmpty)
    XCTAssertEqual(Set(rows.map(\.id)).count, rows.count)
    XCTAssertNotNil(SharedImpact.Model.bundled)
    XCTAssertNotNil(IronCalibration.bundled)
    var results = [Replay]()
    for row in rows {
      let url = URL(fileURLWithPath: row.file)
      guard [.trail, .behind].contains(row.view), row.capture.fps == 240, !row.capture.demo,
        row.view == .behind || row.calibration != nil,
        row.calibration?.foam == nil, FileManager.default.fileExists(atPath: url.path)
      else { throw Issue("Expected regulation seven-iron video and camera setup") }
      var shot = Shot(calibration: row.calibration ?? .initial, capture: row.capture,
        reference: Reference(club: "7 iron"))
      var previous: GameLaunch?
      var issue: String?
      if row.view == .behind {
        do { previous = try await portrait(url, shot: &shot) }
        catch { issue = error.localizedDescription }
      } else {
        do {
          let raw = try await StudyPipeline.detect(url, setup: shot.calibration, fps: 240,
            automatic: true, driver: false)
          shot.analysis = raw
          shot.analysis = try await StudyPipeline.refine(raw, url: url, setup: shot.calibration,
            club: "7 iron", fps: 240, automatic: true, slowShutter: row.capture.slowShutter)
        } catch { issue = error.localizedDescription }
        previous = shot.launchForPlay
        shot.freezeTrailImpact(study: StudyPipeline.options(shot.calibration, fps: 240, automatic: true))
      }
      let saved = try JSONDecoder().decode(Shot.self, from: JSONEncoder().encode(shot))
      XCTAssertEqual(previous?.speed, saved.launchForPlay?.speed)
      XCTAssertEqual(previous?.direction, saved.launchForPlay?.direction)
      XCTAssertEqual(previous?.loft, saved.launchForPlay?.loft)
      XCTAssertEqual(saved.launchForPlay, shot.launchForPlay)
      if saved.sharedImpact?.selected != nil {
        XCTAssertEqual(ImpactReading.review(saved)?.spin, saved.launchForPlay?.spin)
        XCTAssertEqual(saved.rangeFlight?.launch.axis, saved.launchForPlay?.axis)
      } else {
        XCTAssertEqual(previous, saved.launchForPlay)
      }
      results.append(Replay(id: row.id, impact: shot.sharedImpact, before: previous,
        after: shot.launchForPlay, carry: shot.rangeFlight?.carryYards,
        speedCue: shot.analysis?.ironSpeedMPH, lateralCue: shot.analysis?.ironLateralMM,
        heightCue: shot.analysis?.ironHeightMM, issue: issue))
    }
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    try encoder.encode(results).write(to: root.appending(path: "results.json"), options: .withoutOverwriting)
  }
}
#endif
