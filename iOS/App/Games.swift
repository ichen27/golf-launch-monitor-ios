import Foundation
import SwiftUI

enum GameMode: String, Codable {
  case range, course
  case closest = "closest-to-pin"

  var icon: String {
    switch self {
    case .range: return "scope"
    case .course: return "flag.fill"
    case .closest: return "target"
    }
  }

  func acceptsTarget(_ yards: Double?) -> Bool {
    switch self {
    case .range: return yards == nil || yards == 0
    case .course: return yards == nil
    case .closest: return yards.map { $0.isFinite && $0 > 0 } ?? false
    }
  }
}

// Each map owns its rendering. The host owns sessions, shot identity, camera data and media.
struct GameMap: Identifiable {
  let id: String
  let name: String
  let mode: GameMode
  let holes: Int
  let renderer: Renderer

  enum Renderer {
    case practice
    case web(resource: String)
  }
  static let range = GameMap(
    id: "range", name: "Range", mode: .range, holes: 0,
    renderer: Bundle.main.url(forResource: "range", withExtension: "html") != nil
      ? .web(resource: "range") : .practice)
  static let cove = GameMap(
    id: "cove-pins", name: "Closest to the Pin", mode: .closest, holes: 0,
    renderer: .web(resource: "range"))
  static let closest =
    Bundle.main.url(forResource: "closest-to-pin", withExtension: "html") == nil
    ? cove
    : GameMap(
      id: "closest-to-pin", name: cove.name, mode: .closest, holes: 0,
      renderer: .web(resource: "closest-to-pin"))
  static let courses = [
    GameMap(
      id: "pebble", name: "Pebble Beach", mode: .course, holes: 18,
      renderer: .web(resource: "index"))
  ]
  static func find(_ id: String) -> GameMap? {
    ([range, cove, closest] + courses).first { $0.id == id }
  }
}

extension Array where Element == Shot {
  var shotCount: String { count == 1 ? "1 shot" : "\(count) shots" }
  var videoCount: String {
    let videos = filter(\.hasMovie).count
    return videos == 1 ? "1 video" : "\(videos) videos"
  }
}

struct RoundRecord: Codable, Identifiable {
  var id = UUID()
  let mapID: String
  let title: String
  let mode: GameMode
  var started = Date()
  var ended: Date?
  var checkpoint: GameCheckpoint?
  var portrait: Bool?
  var golferID: UUID?
  var map: GameMap? { GameMap.find(mapID) }
  var detail: String {
    guard mode == .course else { return "Range practice" }
    let scores = checkpoint?.scores.compactMap { $0 } ?? []
    return
      "Hole \(checkpoint?.number ?? 1) · \(scores.count) scored · \(scores.reduce(0,+)) strokes on completed holes"
  }
  init(_ map: GameMap, golferID: UUID? = nil) {
    self.golferID = golferID
    mapID = map.id
    title = map.name
    mode = map.mode
  }
  static var directory: URL { directory(for: nil) }
  static func directory(for golferID: UUID?) -> URL {
    Store.root(for: golferID).appendingPathComponent("Sessions", isDirectory: true)
  }
  func save(in directory: URL? = nil) throws {
    let directory = directory ?? Self.directory(for: golferID)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let encoder = JSONEncoder()
    encoder.dateEncodingStrategy = .iso8601
    try encoder.encode(self).write(
      to: directory.appendingPathComponent(id.uuidString + ".json"), options: .atomic)
  }
  static func list(in directory: URL? = nil, for golferID: UUID? = nil) -> [Self] {
    let directory = directory ?? Self.directory(for: golferID)
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .iso8601
    let files =
      (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil))
      ?? []
    return files.compactMap { file -> Self? in
      guard file.pathExtension == "json", let data = try? Data(contentsOf: file),
        let round = try? decoder.decode(Self.self, from: data),
        round.golferID == golferID, round.id.uuidString == file.deletingPathExtension().lastPathComponent
      else { return nil }
      return round
    }.sorted { $0.started > $1.started }
  }
}

struct GameCheckpoint: Codable {
  let number, strokes: Int
  var scores: [Int?]
  let pos: [Double]
  let aim, wind, bearing: Double
  var pending: UUID?
  var target, offset: Double?

  mutating func finish(with last: GameStroke) {
    guard pending == last.id, last.hole == number, scores.indices.contains(number - 1),
      last.mulligan != true, last.picked || last.putts != nil
    else { return }
    scores[number - 1] = last.stroke + (last.penalty ? 1 : 0) + (last.putts ?? 0)
    pending = nil
  }
  func validate(for map: GameMap) throws {
    guard map.mode.acceptsTarget(target), number >= 1, number <= max(map.holes, 1),
      scores.count == map.holes,
      scores.allSatisfy({ $0 == nil || (1...99).contains($0!) }),
      strokes >= 0, strokes < Int.max, map.mode != .course || strokes < 100, pos.count == 2,
      pos.allSatisfy({ $0.isFinite }),
      aim.isFinite, (0...50).contains(wind), bearing.isFinite
    else { throw Issue("Invalid game position.") }
  }
}

struct GameLaunch: Codable, Equatable {
  let speed, loft, direction, spin, axis: Double
  var valid: Bool {
    (1...230).contains(speed) && loft > 0 && loft < 90 && abs(direction) < 90
      && (0...16000).contains(spin) && abs(axis) <= 180
  }
}

struct GameStroke: Codable {
  enum Source: String, Codable { case preset, manual, csv, capture }
  let id: UUID
  let source: Source
  let hole, stroke: Int
  let club: String
  let launch: GameLaunch
  let aim, wind, bearing: Double
  let start, first, end: [Double]
  let lie, land: String
  let penalty: Bool
  let putts: Int?
  let picked: Bool
  let remaining, carry, total, peak, hang, time: Double
  let trace: [[Double]]
  var mulligan: Bool?
  var evening: Bool?
  var target, power: Double?
  var onGreen: Bool?
  var pinDistance: String { String(format: "%.1f ft", remaining / 0.3048) }
  var pinName: String? {
    guard let target, target > 0 else { return nil }
    return String(format: "%g yd", target)
  }
  static func closestByTarget(_ strokes: [GameStroke]) -> [Double: GameStroke] {
    var best = [Double: GameStroke]()
    for stroke in strokes where stroke.onGreen == true && stroke.mulligan != true {
      guard let target = stroke.target, target > 0 else { continue }
      if let prior = best[target], prior.remaining <= stroke.remaining { continue }
      best[target] = stroke
    }
    return best
  }
  func validate(for map: GameMap) throws {
    guard map.mode.acceptsTarget(target), (map.mode == .closest) == (onGreen != nil),
      hole >= 1, hole <= max(1, map.holes), stroke > 0, map.mode != .course || stroke <= 100,
      launch.valid,
      putts.map({ (0...99).contains($0) }) ?? true,
      club.count <= 80, lie.count <= 80, land.count <= 80, (0...50).contains(wind),
      [start, first, end].allSatisfy({ $0.count == 2 && $0.allSatisfy(\.isFinite) }),
      [carry, total, peak, remaining, hang, time].allSatisfy({ $0.isFinite && $0 >= 0 }),
      (2...3000).contains(trace.count),
      trace.allSatisfy({ $0.count == 4 && $0.allSatisfy({ abs($0) < 1e7 }) }),
      trace.first?[0] == 0, time > 0, abs(trace.last![0] - time) < 0.001,
      zip(trace, trace.dropFirst()).allSatisfy({ $0[0] <= $1[0] })
    else { throw Issue("The game returned invalid shot data.") }
  }
}

extension Shot {
  var hasMovie: Bool { FileManager.default.fileExists(atPath: movie.path) }
  var virtual: Bool { portraitClipID == nil && (game.map { $0.source != .capture } ?? false) }
  var launchForPlay: GameLaunch? {
    guard sourceSignal?.reviewOnly != true else { return nil }
    if let portraitClipID {
      guard portraitClipID == id, calibration.foam == nil, let l = rangeFlight?.launch else {
        return nil
      }
      let launch = GameLaunch(
        speed: l.mph, loft: l.elevation, direction: l.direction, spin: l.rpm, axis: l.axis)
      return launch.valid ? launch : nil
    }
    if calibration.foam != nil {
      // Saved legacy projections remain viewable, never playable.
      guard let projection = analysis?.regulationProjection,
        projection.modelVersion == ClubImpact.version else { return nil }
      let l = projection.launch
      return GameLaunch(
        speed: l.mph, loft: l.elevation, direction: l.direction, spin: l.rpm, axis: l.axis)
    }
    guard let l = analysis?.launch, let spin = analysis?.spin, let rpm = spin.rpm,
      let axis = spin.axisDegrees
    else { return nil }
    return GameLaunch(
      speed: l.mph, loft: l.elevation, direction: l.direction, spin: rpm, axis: axis)
  }
  var summaryName: String {
    if virtual, let g = game { return "\(g.club) · \(g.source.rawValue.capitalized)" }
    if portraitClipID != nil {
      return reference.club.isEmpty ? "Portrait" : "Portrait · " + reference.club
    }
    if capture.demo { return "Synthetic replay · " + capture.camera }
    return [calibration.ballName, reference.player, reference.club, reference.environment].filter {
      !$0.isEmpty
    }.joined(separator: " · ")
  }
  var carry: Double? {
    if let game { return game.carry / 0.9144 }
    return analysis?.regulationProjection?.carryYards ?? rangeFlight?.carryYards
  }
}

extension Session {
  var currentShots: [Shot] {
    guard let round else { return [] }
    return shots(in: round.id)
  }
  func shots(in id: UUID?) -> [Shot] {
    saved.filter { $0.roundID == id }.sorted { ($0.sequence ?? 0) > ($1.sequence ?? 0) }
  }
  func begin(_ map: GameMap) {
    let new = RoundRecord(map, golferID: golferID)
    do {
      try new.save()
      rounds.insert(new, at: 0)
      open(new)
    } catch { notice = error.localizedDescription }
  }
  func open(_ item: RoundRecord) {
    guard item.golferID == golferID, item.ended == nil, item.map != nil, !busy else { return }
    reference = Reference(club: ClubBag.current(for: golferID))
    round = item
  }
  func persist(_ item: RoundRecord) throws {
    guard item.golferID == golferID else { throw Issue("This session belongs to another golfer.") }
    try item.save()
    if let i = rounds.firstIndex(where: { $0.id == item.id }) { rounds[i] = item }
    if round?.id == item.id { round = item }
  }
  func closeGame(finish: Bool) {
    guard !busy, var item = round else { return }
    if finish {
      if let pending = item.checkpoint?.pending,
        let last = currentShots.first(where: { $0.id == pending })?.game
      {
        item.checkpoint?.finish(with: last)
      }
      item.ended = Date()
      do { try persist(item) } catch {
        notice = error.localizedDescription
        return
      }
    }
    leave()
    phase = .setup
    round = nil
  }
  func link(_ shot: inout Shot) throws {
    guard let round, round.ended == nil else {
      throw Issue("Start a session before taking a shot.")
    }
    guard round.golferID == golferID, shot.golferID == nil || shot.golferID == golferID else {
      throw Issue("This shot belongs to another golfer.")
    }
    shot.golferID = golferID
    shot.roundID = round.id
    shot.mapID = round.mapID
    shot.sequence = nextSequence(in: round.id)
    shot.hole = round.mode == .course ? round.checkpoint?.number ?? 1 : nil
  }
}
