import Foundation
import SwiftUI

enum GameMode: String, Codable {
  case range, course
  case closest = "closest-to-pin"
  case shotLab = "shot-lab"

  var icon: String {
    switch self {
    case .range: return "scope"
    case .course: return "flag.fill"
    case .closest: return "target"
    case .shotLab: return "chart.xyaxis.line"
    }
  }

  func acceptsTarget(_ yards: Double?) -> Bool {
    switch self {
    case .range: return yards == nil || yards == 0
    case .course: return yards == nil
    case .shotLab: return false  // No course strokes or game checkpoints.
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
    case practice, analytics
    case web(resource: String)
  }
  static let shotLab = GameMap(
    id: "shot-lab", name: "Shot Lab", mode: .shotLab, holes: 0, renderer: .analytics)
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
    ([range, cove, closest, shotLab] + courses).first { $0.id == id }
  }
}

extension Array where Element == Shot {
  var shotCount: String { count == 1 ? "1 shot" : "\(count) shots" }
  var videoCount: String {
    let videos = filter(\.hasMovie).count
    return videos == 1 ? "1 video" : "\(videos) videos"
  }
}

/// Chosen before a session. Angles are relative to the first tee direction
/// until the course fixes the wind in its own coordinate system.
struct GameOptions: Codable, Equatable {
  enum Holes: String, CaseIterable, Codable {
    case front = "Front 9"
    case back = "Back 9"
    case all = "All 18"

    var numbers: [Int] {
      switch self {
      case .front: return Array(1...9)
      case .back: return Array(10...18)
      case .all: return Array(1...18)
      }
    }
  }

  static let targets = [50, 75, 100, 125, 150, 175, 200, 225, 250, 300]
  var holes: Holes = .all
  var mulligans = true
  var windMPH = 0
  var windDegrees = 0
  var altitudeMeters = 0
  var targetYards = 150

  func validate(for map: GameMap) throws {
    switch map.mode {
    case .course:
      guard holes.numbers.allSatisfy({ (1...map.holes).contains($0) }),
        (0...35).contains(windMPH), (-180...180).contains(windDegrees),
        (-400...4500).contains(altitudeMeters)
      else { throw Issue("Check the holes, wind and altitude before starting.") }
    case .closest:
      guard Self.targets.contains(targetYards) else { throw Issue("Choose an available flag.") }
    case .range, .shotLab: break
    }
  }
}

/// A game camera identifies the capture pipeline, independent of the selected game.
enum GameCamera: String, Codable, CaseIterable {
  case swing, horizontal, lead, closeTrail

  var usesBurst: Bool { self == .lead || self == .closeTrail }
  var label: String { self == .closeTrail ? "Trail side · Impact" : PhonePosition(self).title }

  static let preferenceKey = "Dimple.gameCamera"
  static func preferred(in defaults: UserDefaults = .standard) -> Self {
    defaults.string(forKey: preferenceKey).flatMap(Self.init(rawValue:)) ?? .swing
  }

  func remember(in defaults: UserDefaults = .standard) {
    defaults.set(rawValue, forKey: Self.preferenceKey)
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
  // A checkpoint and its receipt are one atomic file replacement.
  var gameReceipts: [String: UUID]?
  var previewSession: Bool?
  // Missing on legacy rounds. Preserve their original hole numbering and rules.
  var options: GameOptions?
  var holeNumbers: [Int] { (options?.holes ?? .all).numbers }
  var currentHole: Int { checkpoint?.number ?? holeNumbers.first ?? 1 }
  // Previously the angled recorder omitted portrait altogether. Keep writing the
  // flag for earlier readers, but never infer a saved camera from today's settings.
  let cameraModel: GameCamera?
  var camera: GameCamera { cameraModel ?? (portrait == true ? .swing : .horizontal) }
  var portrait: Bool?
  var portraitFoam: PracticeBall?
  // Retain the chosen equipment even before the first successful capture.
  var impactClub: String?
  var golferID: UUID?
  var map: GameMap? { GameMap.find(mapID) }
  var detail: String {
    if mode == .shotLab { return "Shot analysis" }
    guard mode == .course else { return "Range practice" }
    let scores = checkpoint?.scores.compactMap { $0 } ?? []
    return
      "Hole \(currentHole) · \(scores.count) scored · \(scores.reduce(0,+)) strokes on completed holes"
  }
  init(_ map: GameMap, options: GameOptions? = nil, camera: GameCamera? = nil, golferID: UUID? = nil) {
    self.golferID = golferID
    cameraModel = camera
    portrait = camera.map { $0 == .swing }
    self.options = options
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
  var aimDistance, altitude: Double?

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
      aim.isFinite, (0...50).contains(wind), bearing.isFinite,
      aimDistance.map({ $0.isFinite && $0 >= 0 }) ?? true,
      (-400...4500).contains(altitude ?? 0)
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
  // Absent on older records. Never infer a current engine for historical samples.
  var engine: String?
  var aimDistance, altitude: Double?

  /// Signed perpendicular distance in metres. Right of this shot’s aim is positive.
  func signedOffline(at point: [Double]) -> Double {
    guard start.count == 2, point.count == 2 else { return .nan }
    return (point[1] - start[1]) * cos(aim) - (point[0] - start[0]) * sin(aim)
  }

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
      launch.valid, aim.isFinite, bearing.isFinite,
      aimDistance.map({ $0.isFinite && $0 >= 0 }) ?? true,
      (-400...4500).contains(altitude ?? 0),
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
    #if os(iOS)
      if analysis?.live3D?.model == LiveBall3D.mainVersion || analysis?.detectorName == LiveBall3D.mainVersion {
        guard impactCamera == .lead, let lens = capture.leadOptics, !lens.isUltraWide,
          lens.width == 1920, lens.height == 1080, lens.fps == 240,
          capture.width == lens.width, capture.height == lens.height,
          analysis?.live3D?.model == LiveBall3D.mainVersion else { return nil }
      }
      // A 0.5× session needs the original physical lens and temporal result
      // together. A saved projection alone cannot restore a missing result.
      if capture.leadOptics?.isUltraWide == true || analysis?.live3D?.model == LiveBall3D.temporalVersion
        || analysis?.detectorName == LiveBall3D.temporalVersion {
        guard impactCamera == .lead, let lens = capture.leadOptics, lens.validForUltraWide,
          let native = analysis?.live3D, native.model == LiveBall3D.temporalVersion,
          native.leadOptics == lens else { return nil }
      }
      if let reading = analysis?.live3D {
        // A saved no-read cannot acquire a score from a stale projection or
        // a legacy model. Only the original, resolved 3D launch is eligible.
        let expected: StereoCalibration.Position =
          portraitClipID != nil ? .behind : (impactCamera == .lead ? .lead : .trail)
        guard reading.verifiedSpace(for: id, at: expected, mount: capture.stereo,
          camera: calibration) != nil, !capture.demo, calibration.foam == nil,
          error == nil, sharedImpact?.selected == nil, rtx?.used != true,
          portraitClipID == nil || (portraitClipID == id && impactCamera == nil),
          impactCamera == nil || impactCamera == .lead,
          reading.trialID == nil || (capture.stereo?.heightMeters != nil
            && reading.trialID == capture.stereo?.trial.id),
          let native = reading.launch, let measured = analysis?.launch,
          let spin = analysis?.spin, spin.source != .unavailable, let flight = rangeFlight,
          calibration.opticalOnly != true || spin.source == .optical,
          flight.modelVersion == 0, flight.usedOpticalSpin == (spin.source == .optical),
          measured.mph == flight.launch.mph, measured.elevation == flight.launch.elevation,
          measured.direction == flight.launch.direction,
          abs(native.mph - measured.mph) < 1e-7, abs(native.elevation - measured.elevation) < 1e-7,
          abs(native.direction - measured.direction) < 1e-7,
          flight.launch.rpm == spin.rpm, flight.launch.axis == spin.axisDegrees
        else { return nil }
        let l = flight.launch
        let launch = GameLaunch(speed: l.mph, loft: l.elevation, direction: l.direction,
          spin: l.rpm, axis: l.axis)
        return launch.valid ? launch : nil
      }
    #endif
    if let impact = sharedImpact, let selected = impact.selected {
      // The saved estimate is never recalculated using a different model or
      // editable club. Reject a mismatched shot, stale spin or changed trace.
      guard let flight = rangeFlight, !flight.usedOpticalSpin, flight.modelVersion == 0,
        !capture.demo, calibration.foam == nil, calibration.opticalOnly != true,
        (selected.method.hasPrefix("rtx-") ? rtx?.matches(impact, selected) == true
          : impact.club == "7 iron" && rtx?.used != true), impact.spin?.source == .estimated,
        flight.launch.rpm == selected.prediction.rpm, flight.launch.axis == selected.prediction.axis,
        flight.launch.mph == impact.readings[.mph]?.value,
        flight.launch.direction == impact.readings[.direction]?.value,
        flight.launch.elevation == impact.readings[.elevation]?.value else { return nil }
      if impact.view == .behind {
        guard portraitClipID == id, impactCamera == nil else { return nil }
      } else {
        guard portraitClipID == nil, analysis?.spin == impact.spin, let measured = analysis?.launch,
          measured.mph == flight.launch.mph, measured.elevation == flight.launch.elevation,
          measured.direction == flight.launch.direction,
          (impact.view == .trail && impactCamera == nil) ||
            (impact.view == .lead && impactCamera == .lead && impactClub == impact.club)
        else { return nil }
      }
      let l = flight.launch
      let launch = GameLaunch(speed: l.mph, loft: l.elevation, direction: l.direction,
        spin: l.rpm, axis: l.axis)
      return launch.valid ? launch : nil
    }
    if let impactCamera {
      guard impactCamera.usesBurst, portraitClipID == nil, calibration.foam == nil,
        let flight = rangeFlight, flight.modelVersion == 0,
        let launch = analysis?.launch, let spin = analysis?.spin, spin.source != .unavailable,
        flight.usedOpticalSpin == (spin.source == .optical),
        launch.mph == flight.launch.mph, launch.direction == flight.launch.direction,
        launch.elevation == flight.launch.elevation, spin.rpm == flight.launch.rpm,
        spin.axisDegrees == flight.launch.axis else { return nil }
    }
    if let portraitClipID, portraitClipID != id { return nil }
    if (portraitClipID != nil || impactCamera != nil), calibration.foam == nil {
      guard let flight = rangeFlight, flight.modelVersion == 0 else { return nil }
      let l = flight.launch
      let launch = GameLaunch(
        speed: l.mph, loft: l.elevation, direction: l.direction, spin: l.rpm, axis: l.axis)
      return launch.valid ? launch : nil
    }
    if calibration.foam != nil {
      // Saved legacy projections remain viewable, never playable.
      guard let projection = analysis?.regulationProjection,
        projection.modelVersion == ClubImpact.version else { return nil }
      if portraitClipID != nil {
        guard calibration.portraitFoam == true, calibration.foam?.isValid == true,
          capture.fps == 240, analysis?.clubDelivery != nil,
          analysis?.launch != nil, analysis?.projectionClub != nil
        else { return nil }
      }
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
      let name = calibration.foam == nil ? "Portrait" : "Portrait · Foam"
      return reference.club.isEmpty ? name : name + " · " + reference.club
    }
    if let impactCamera {
      return [impactCamera.label, impactClub ?? reference.club].filter { !$0.isEmpty }.joined(separator: " · ")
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
    // The standalone recorder has no separate camera preflight.
    open(RoundRecord(map, camera: .horizontal, golferID: golferID))
    if !startHorizontal() { round = nil }
  }

  func prepareHorizontal(_ map: GameMap, options: GameOptions, scan: MatScanSnapshot? = nil) {
    do {
      try options.validate(for: map)
      let item = RoundRecord(map, options: options, camera: .horizontal, golferID: golferID)
      open(item)
      if round?.id == item.id, scan?.position == .trail { pendingTrailScan = scan }
    } catch { notice = error.localizedDescription }
  }

  /// Only publish a new session once calibration succeeds. A resume or a
  /// second alignment in the same game must keep the original checkpoint.
  func startHorizontal(preview: Bool? = nil) -> Bool {
    guard var item = round, item.camera == .horizontal, item.ended == nil else { return false }
    let persisted = rounds.contains { $0.id == item.id }
    if let preview, let map = item.map {
      // A resumed legacy game is treated as live. Preserve its original history.
      if persisted && (item.previewSession ?? false) != preview {
        item = RoundRecord(map, options: item.options, camera: .horizontal, golferID: golferID)
      }
      item.previewSession = preview
    }
    if item.id == round?.id && persisted { round = item; return true }
    do {
      try item.save()
      publishTrailSetup(item)
      rounds.insert(item, at: 0)
      return true
    } catch {
      notice = error.localizedDescription
      return false
    }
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
    shot.hole = round.mode == .course ? round.currentHole : nil
  }
}
