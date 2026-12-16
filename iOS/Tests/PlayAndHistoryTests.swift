import SwiftUI
import XCTest

@testable import SwingScope

final class PlayAndHistoryTests: XCTestCase {
  private func shot(in round: RoundRecord, aim: Double = 0, first: [Double] = [125, 3],
                    end: [Double] = [132, -3]) -> Shot {
    var shot = Shot(calibration: .initial, capture: FlightMovie.format, reference: Reference())
    shot.roundID = round.id
    shot.game = GameStroke(
      id: shot.id, source: .capture, hole: 1, stroke: 1, club: "7 iron",
      launch: GameLaunch(speed: 95, loft: 20, direction: 1, spin: 5800, axis: 0),
      aim: aim, wind: 0, bearing: 0, start: [0, 0], first: first, end: end,
      lie: "fairway", land: "fairway", penalty: false, putts: nil, picked: false,
      remaining: 3, carry: 125, total: 132, peak: 22, hang: 4, time: 5, trace: [])
    return shot
  }

  func testResumeSkipsFinishedAndUnavailableRounds() throws {
    let prior = RoundRecord(.range)
    var finished = RoundRecord(.closest)
    finished.ended = Date()
    let missing = RoundRecord(GameMap(id: "old", name: "Old course", mode: .course,
                                      holes: 18, renderer: .practice))
    XCTAssertEqual([finished, missing, prior].firstResumable?.id, prior.id)
    XCTAssertNil([finished, missing].firstResumable)
  }

  func testOptionsAreValidatedAndSeparateForEachMode() throws {
    let suite = UUID().uuidString
    let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    var pin = GameOptions()
    pin.targetYards = 75
    pin.remember(for: .closest, defaults: defaults)
    pin.targetYards = 81
    pin.remember(for: .closest, defaults: defaults)
    XCTAssertEqual(GameOptions.saved(for: .closest, defaults: defaults).targetYards, 75)
    XCTAssertEqual(GameOptions.saved(for: .range, defaults: defaults), GameOptions())
    XCTAssertEqual(GameOptions.saved(for: GameMap.courses[0], defaults: defaults), GameOptions())
  }

  func testUnscoredAndDuplicateMediaStaySeparate() {
    var round = RoundRecord(.range)
    round.portrait = true
    var scored = shot(in: round)
    scored.portraitClipID = scored.id
    var discarded = shot(in: round)
    discarded.game?.mulligan = true
    let pending = shot(in: round)
    round.checkpoint = GameCheckpoint(number: 1, strokes: 1, scores: [], pos: [0,0],
      aim: 0, wind: 0, bearing: 0, pending: pending.id)
    var review = shot(in: round)
    review.game = nil
    func clip(_ id: UUID, _ number: Int) -> FullSwingClip {
      FullSwingClip(id: id, requestedAt: Date(), club: "7 iron", mount: .portrait,
        capture: FlightMovie.format, viewpoint: .trailArm, lensCM: 90, teeMM: 0,
        alignment: nil, focalPixels: 500, upRaw: [-1,0,0], configuredReadoutSeconds: nil,
        automatic: .init(session: round.id, sequence: number, detectedAt: Date()))
    }
    let unscored = clip(UUID(), 2)
    let summary = SessionSummary(round, shots: [scored, discarded, pending, review, shot(in: RoundRecord(.range))],
                                 clips: [clip(scored.id, 1), unscored])
    XCTAssertEqual(summary.accepted.map(\.id), [scored.id])
    XCTAssertEqual(summary.recordings, Set([scored.id, unscored.id]))
    XCTAssertEqual(summary.unlinked.map(\.id), [unscored.id])
  }

  func testDispersionUsesEndpointAndAimWithOneScale() throws {
    let round = RoundRecord(.range)
    let a = shot(in: round, aim: .pi / 2, first: [0, 100], end: [-10, 110])
    let carry = try XCTUnwrap(RangeMark(a, endpoint: .carry))
    let total = try XCTUnwrap(RangeMark(a, endpoint: .total))
    XCTAssertEqual(carry.side, 0, accuracy: 0.001)
    XCTAssertEqual(total.side, 10 / 0.9144, accuracy: 0.001)
    let map = RangeProjection(marks: [carry, total], size: CGSize(width: 320, height: 260))
    let p = map.point(carry), q = map.point(total)
    XCTAssertEqual(q.x - p.x, p.y - q.y, accuracy: 0.001)
    XCTAssertNil(RangeMark(shot(in: round, first: []), endpoint: .carry))
    XCTAssertNil(RangeMark.median([]))
    XCTAssertEqual(RangeMark.median([90, 150, 145, 170]), 147.5)
  }

  func testAllBundledHolePreviewsMatchPlayableLayout() throws {
    let course = try XCTUnwrap(HoleLayout.pebble)
    XCTAssertEqual(course.paths.count, 18)
    XCTAssertFalse(course.layers["green"]?.isEmpty ?? true)
    for hole in 1...18 {
      let route = course.route(hole)
      let map = try XCTUnwrap(HoleProjection(route: route, size: CGSize(width: 320, height: 460)))
      let tee = map(try XCTUnwrap(route.first)), pin = map(try XCTUnwrap(route.last))
      XCTAssertEqual(pin.x, tee.x, accuracy: 0.001)
      XCTAssertLessThan(pin.y, tee.y)
      for point in route {
        XCTAssertTrue(CGRect(x: 0, y: 0, width: 320, height: 460).contains(map(point)))
      }
    }
    XCTAssertTrue(course.route(19).isEmpty)
  }
}
