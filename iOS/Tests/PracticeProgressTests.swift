import XCTest
@testable import SwingScope

final class PracticeProgressTests: XCTestCase {
  private let calendar = Calendar(identifier: .gregorian)
  private let iron = PracticeShot.Club(name: "7 iron", foam: false)
  private var monday: Date { calendar.date(from: DateComponents(year: 2026, month: 12, day: 14, hour: 12))! }
  private func shot(_ day: Int, _ yards: Double = 150, foam: Bool = false, range: Bool = true) -> PracticeShot {
    PracticeShot(date: calendar.date(byAdding: .day, value: day, to: monday)!,
      club: .init(name: iron.name, foam: foam), yards: yards, range: range, path: [])
  }

  func testDispersionUsesTheSameInclusiveCarryWindowAsPlay() throws {
    XCTAssertNil(CarrySummary([]))
    XCTAssertNil(CarrySummary([100, .nan]))
    XCTAssertNil(CarrySummary([.infinity]))
    let yards = [145.25, 155.25, 140.25, 160.25, 150.25]
    let stats = try XCTUnwrap(CarrySummary(yards))
    XCTAssertEqual(stats.average, 150.25)
    XCTAssertEqual(stats.withinFive, 3)
    let club = ClubCarry(id: iron, shots: yards.map { shot(0, $0) })
    XCTAssertEqual(club.average, stats.average)
    XCTAssertEqual(club.withinFive, stats.withinFive)
  }

  func testRecentTensUseOneUnroundedWindowAverage() throws {
    // All twenty recent carries average 150.25. The older carry shifts the
    // full-window mean to 151.25, making only the latest ten in range.
    let newest = (0..<10).map { shot(-$0, 155.25) }
    let previous = (10..<20).map { shot(-$0, 145.25) }
    let shots = newest + previous
    let partial = ClubCarry(id: iron, shots: Array(shots.prefix(19)))
    XCTAssertNil(partial.comparison)
    XCTAssertEqual(partial.recentCarries.map(\.date), partial.shots.reversed().map(\.date))
    let exact = ClubCarry(id: iron, shots: shots)
    XCTAssertEqual(exact.comparison?.previous, 10)
    XCTAssertEqual(exact.comparison?.latest, 10)
    let result = PracticeProgress(shots + [shot(-20, 171.25), shot(0, 100, foam: true)],
      weeks: 4, now: monday, calendar: calendar)
    let club = try XCTUnwrap(result.clubs.first)
    XCTAssertEqual(club.average, 151.25)
    XCTAssertEqual(club.recentCarries.map(\.date), shots.reversed().map(\.date))
    XCTAssertEqual(club.comparison?.previous, 0)
    XCTAssertEqual(club.comparison?.latest, 10)
  }

  func testMissingLatestTraceNeverHighlightsAnOlderShot() {
    func traced(_ day: Int, _ end: CGPoint) -> PracticeShot {
      PracticeShot(date: shot(day).date, club: iron, yards: 150, range: true,
        path: [.zero, CGPoint(x: 60, y: 12), end])
    }
    let valid = traced(-1, CGPoint(x: 135, y: -2))
    let broken = traced(-2, CGPoint(x: CGFloat.nan, y: 0))
    let history = [shot(0), valid, broken] + (3...19).map { shot(-$0) } + [traced(-20, .zero)]
    let club = ClubCarry(id: iron, shots: history)
    XCTAssertFalse(club.latestHasFlight)
    XCTAssertEqual(club.recentFlights.map(\.date), [valid.date])
    XCTAssertEqual(club.recentCarries.count, 20)
    XCTAssertTrue(ClubCarry(id: iron, shots: [valid]).latestHasFlight)
    XCTAssertEqual(club.withinFive, 21)
  }

  func testConsecutiveWeeksGraceAndDistinctLocalDays() {
    let prior = [-28, -14, -7, -7, -1].map { shot($0) }
    let before = PracticeProgress(prior, weeks: 4, now: monday, calendar: calendar)
    XCTAssertEqual(before.streak, 2)
    XCTAssertEqual(before.played.count, 3)
    XCTAssertEqual(before.weeklyCount, 0)
    let after = PracticeProgress(prior + [shot(0), shot(0), shot(1)], weeks: 4, now: monday, calendar: calendar)
    XCTAssertEqual(after.streak, 3)
    XCTAssertEqual(after.days.count, 28)
    XCTAssertEqual(after.weeklyCount, 1)
    XCTAssertEqual(after.played.count, 4)
    XCTAssertEqual(after.clubs.first?.shots.count, 6)
    XCTAssertEqual(PracticeProgress([shot(-8)], weeks: 4, now: monday, calendar: calendar).streak, 0)
  }

  func testCarryGroupsAndExactBoundaries() throws {
    let result = PracticeProgress([shot(0, 145), shot(-1, 155), shot(-2, 100, foam: true)],
      weeks: 4, now: monday, calendar: calendar)
    XCTAssertEqual(result.clubs.count, 2)
    let club = try XCTUnwrap(result.clubs.first)
    XCTAssertEqual(club.average, 150)
    XCTAssertEqual(club.withinFive, 2)
    XCTAssertEqual(club.id, iron)
  }

  func testChallengeFreezesBaselineAndStopsAtTen() {
    let goal = CarryChallenge(club: iron, target: 150, started: monday)
    let other = [shot(0), shot(-1), shot(2, foam: true), shot(4, range: false)]
    XCTAssertEqual(goal.score(other).attempts, 0)
    let score = goal.score(other + (1...12).map { shot($0, $0 <= 2 ? 144 : 155) }.reversed())
    XCTAssertEqual(score.attempts, 10)
    XCTAssertEqual(score.hits, 8)
    XCTAssertNotEqual(CarryChallenge.key(nil), CarryChallenge.key(UUID()))
  }

  func testOnlyQualifyingCapturesOwnedByGolfer() {
    let owner = UUID()
    var round = RoundRecord(.shotLab, camera: .swing, golferID: owner)
    func record(demo: Bool = false, camera: String = "Test") -> Shot {
      let capture = CaptureInfo(fps: 240, width: 1920, height: 1080, exposure: 0.001,
        iso: 100, camera: camera, demo: demo)
      let flight = RegulationProjection(launch: .init(mph: 110, elevation: 18, direction: 1, rpm: 5100, axis: -3),
        usedOpticalSpin: false, carryYards: 158, sideYards: 0, peakFeet: 90, seconds: 5,
        landingAngle: 45, points: [], stepSeconds: 0.1, modelVersion: 0)
      var item = Shot(calibration: .initial, capture: capture, reference: Reference(club: iron.name),
        roundID: round.id, mapID: round.mapID, rangeFlight: flight, golferID: owner)
      item.portraitClipID = item.id
      return item
    }
    let valid = record()
    var missed = valid
    missed.rangeFlight = nil
    var other = valid
    other.golferID = UUID()
    var failed = valid
    failed.error = "Save failed"
    let shots = [valid, missed, failed, other, record(demo: true), record(camera: "Synthetic preview")]
    XCTAssertEqual(PracticeShot.collect(shots, rounds: [round], owner: owner).map(\.yards), [158])
    XCTAssertTrue(PracticeShot.collect(shots, rounds: [round], owner: nil).isEmpty)
    round.previewSession = true
    XCTAssertTrue(PracticeShot.collect(shots, rounds: [round], owner: owner).isEmpty)
  }
}
