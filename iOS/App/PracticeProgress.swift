import Foundation

struct PracticeShot {
  struct Club: Hashable, Codable {
    let name: String
    let foam: Bool
    var label: String { name.replacingOccurrences(of: " iron", with: "-iron") + (foam ? " · Foam" : "") }
  }
  let date: Date
  let club: Club
  let yards: Double
  let range: Bool
  let path: [CGPoint]

  // Keep a carry even when the saved flight is missing or malformed. A trace
  // must have finite metre coordinates and some horizontal extent to draw.
  var hasFlight: Bool {
    path.count > 1 && path.allSatisfy { (0...1000).contains($0.x) && abs($0.y) <= 1000 }
      && path.contains { $0.x > 0 }
  }

  // A round can include demo, imported or review-only records. Never use a
  // club selected after the shot to fill in a missing capture label.
  static func collect(_ shots: [Shot], rounds: [RoundRecord], owner: UUID?) -> [Self] {
    let eligible = rounds.filter { $0.golferID == owner && $0.previewSession != true }
    let sessions = Dictionary(eligible.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
    return shots.compactMap { shot -> Self? in
      guard shot.golferID == owner, let id = shot.roundID, let room = sessions[id],
        !shot.capture.demo, shot.capture.camera != "Synthetic preview",
        !shot.virtual, shot.error == nil, shot.sourceSignal?.reviewOnly != true,
        let carry = shot.carry, carry.isFinite, carry > 0, carry < 1000,
        shot.launchForPlay?.valid == true else { return nil }
      if let stroke = shot.game {
        guard stroke.source == .capture, stroke.id == shot.id, stroke.mulligan != true,
          room.checkpoint?.pending != shot.id else { return nil }
      } else if !SessionSummary.standalone(shot, in: room) { return nil }
      let name = shot.game?.club ?? shot.impactClub ?? shot.reference.club
      guard !name.isEmpty, ClubBag.valid(name) else { return nil }
      var path: [CGPoint] = []
      if let game = shot.game, let start = game.trace.first, start.count == 4 {
        for p in game.trace where p.count == 4 && p[0] <= game.hang {
          path.append(CGPoint(x: hypot(p[1] - start[1], p[2] - start[2]), y: p[3] - start[3]))
        }
      } else if let flight = shot.analysis?.regulationProjection ?? shot.rangeFlight {
        path = flight.points.map { CGPoint(x: hypot($0.x, $0.y), y: $0.z) }
      }
      return Self(date: shot.date, club: Club(name: name, foam: shot.calibration.foam != nil),
        yards: carry, range: room.mode == .range, path: path)
    }.sorted { $0.date > $1.date }
  }
}

struct CarrySummary {
  let average: Double
  let withinFive: Int

  static func inBand(_ yards: Double, around mean: Double) -> Bool {
    abs(yards - mean) <= 5
  }

  init?(_ yards: [Double]) {
    guard !yards.isEmpty, yards.allSatisfy({ $0.isFinite && $0 >= 0 }) else { return nil }
    let mean = yards.reduce(0, +) / Double(yards.count)
    average = mean
    withinFive = yards.filter { Self.inBand($0, around: mean) }.count
  }
}

struct ClubCarry: Identifiable {
  let id: PracticeShot.Club
  let shots: [PracticeShot]
  private var summary: CarrySummary? { CarrySummary(shots.map(\.yards)) }
  var average: Double { summary?.average ?? 0 }
  var withinFive: Int { summary?.withinFive ?? 0 }

  // The library is newest first. Both charts read left to right, oldest first.
  var recentCarries: [PracticeShot] { Array(shots.prefix(20).reversed()) }
  var recentFlights: [PracticeShot] { recentCarries.filter(\.hasFlight) }
  var latestHasFlight: Bool { shots.first?.hasFlight == true }

  // Compare adjacent tens against the same unrounded mean as the headline,
  // even when more than twenty shots contributed to that mean.
  var comparison: (previous: Int, latest: Int)? {
    guard shots.count >= 20 else { return nil }
    let mean = average
    let recent = recentCarries
    func hits(_ group: ArraySlice<PracticeShot>) -> Int {
      group.filter { CarrySummary.inBand($0.yards, around: mean) }.count
    }
    return (hits(recent.prefix(10)), hits(recent.suffix(10)))
  }
}

struct PracticeProgress {
  let days: [Date]
  let played: Set<Date>
  let streak: Int
  let clubs: [ClubCarry]
  var week: [Date] { Array(days.suffix(7)) }
  var weeklyCount: Int { week.filter(played.contains).count }

  init(_ shots: [PracticeShot], weeks: Int, now: Date, calendar: Calendar = .current) {
    let today = calendar.startOfDay(for: now)
    let weekday = (calendar.component(.weekday, from: today) + 5) % 7
    func offset(_ n: Int) -> Date {
      calendar.date(byAdding: .day, value: n - weekday, to: today) ?? today
    }
    let dates = (7 - 7 * weeks..<7).map(offset)
    let valid = shots.filter { $0.date <= now }
    let active = Set(valid.map { calendar.startOfDay(for: $0.date) })
    days = dates
    played = active.intersection(dates)
    // The current week stays open until Sunday night. Rest days are fine.
    func playedWeek(_ i: Int) -> Bool {
      (0..<7).contains { active.contains(offset($0 - i * 7)) }
    }
    let start = playedWeek(0) ? 0 : 1
    var index = start
    while index - start < active.count && playedWeek(index) { index += 1 }
    streak = index - start
    let recent = valid.filter { $0.date >= dates[0] }
    clubs = Dictionary(grouping: recent, by: \.club).map {
      ClubCarry(id: $0.key, shots: $0.value.sorted { $0.date > $1.date })
    }.sorted { $0.average == $1.average ? $0.id.label < $1.id.label : $0.average > $1.average }
  }
}

struct CarryChallenge: Codable {
  let club: PracticeShot.Club
  let target: Int
  let started: Date
  var goal: String { "Carry 8 of 10 shots between \(target - 5) and \(target + 5) yd." }
  func score(_ shots: [PracticeShot]) -> (hits: Int, attempts: Int) {
    let counted = shots.filter { $0.range && $0.date > started && $0.club == club }
      .sorted { $0.date < $1.date }.prefix(10)
    return (counted.filter { abs($0.yards - Double(target)) <= 5 }.count, counted.count)
  }
  static func key(_ id: UUID?) -> String { "Dimple.carryChallenge." + (id?.uuidString ?? "guest") }
}
