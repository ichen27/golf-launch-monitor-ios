import Foundation

/// Read one label-free case per line. The reference monitor is joined only
/// after the predictions have been written. Never open or rewrite shot records.
@main struct StudyReplay {
  struct Input: Decodable {
    let id: String
    let movie: String
    let club: String
    var calibration: Calibration
  }
  struct Landing: Encodable {
    let forward, side, carry: Double
    let version: Int
    init?(_ projection: RegulationProjection?) {
      guard let projection, let last = projection.points.last else { return nil }
      forward = last.x / 0.9144
      side = projection.sideYards
      carry = projection.carryYards
      version = projection.modelVersion
    }
  }
  struct Result: Encodable {
    var detector: String?
    var specialized: Bool?
    var launch: Launch?
    var club: ClubImpact.Delivery?
    var toeMM: Double?
    var originalSpin: SpinReading?
    var alternateSpin: SpinReading?
    var standard: Landing?
    var flightOnly: Landing?
    var spinOnly: Landing?
    var combined: Landing?
    var clubFailure: String?
    var seconds: Double
  }
  struct Output: Encodable {
    let id: String
    let control: Result
    let candidate: Result
  }

  static func evaluate(_ raw: Analysis, item: Input, start: Date) async -> Result {
    var analysis = raw
    var errorMessage: String?
    do {
      analysis = try await StudyPipeline.refine(
        raw, url: URL(fileURLWithPath: item.movie), setup: item.calibration,
        club: item.club, fps: 240, automatic: true)
    } catch { errorMessage = error.localizedDescription }
    func landing(_ spin: SpinReading?, adjusted: Bool) -> Landing? {
      guard let launch = analysis.launch, let spin, let rpm = spin.rpm,
        let axis = spin.axisDegrees, (1...230).contains(launch.mph),
        (0...16000).contains(rpm), abs(axis) <= 180 else { return nil }
      return Landing(StudyPipeline.project(
        .init(mph: launch.mph, elevation: launch.elevation, direction: launch.direction,
          rpm: rpm, axis: axis), optical: spin.source == .optical, study: adjusted))
    }
    return Result(
      detector: raw.detectorName, specialized: raw.specializedTrack, launch: raw.launch,
      club: analysis.clubDelivery, toeMM: analysis.toeEstimateMM,
      originalSpin: raw.spin, alternateSpin: analysis.priorSpin != nil ? analysis.spin : nil,
      standard: landing(raw.spin, adjusted: false), flightOnly: landing(raw.spin, adjusted: true),
      spinOnly: landing(analysis.spin, adjusted: false), combined: landing(analysis.spin, adjusted: true),
      clubFailure: errorMessage, seconds: Date().timeIntervalSince(start))
  }

  static func main() async throws {
    guard Assets.hasDetector, try TrajectoryDetector() != nil, SpinModels.current != nil,
      StudyPipeline.available, RegulationFlight.flightProfile != RegulationFlight.defaults
    else { throw Issue("Missing study assets or calibrated control profile.") }
    _ = try StudyDetector(portrait: false, ball: Pixel(480, 300))
    let decoder = JSONDecoder()
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    while let line = readLine() {
      var input = try decoder.decode(Input.self, from: Data(line.utf8))
      let url = URL(fileURLWithPath: input.movie)
      let driver = input.club == "Driver"
      guard input.calibration.foam == nil else { throw Issue("Regulation clips only.") }
      input.calibration.study = StudyOptions(detector: true, spin: true, flight: true)
      let start = Date()
      let raw = try await Analyzer.analyze(
        url, calibration: input.calibration, impactWindow: true, driver: driver)
      let control = await evaluate(raw, item: input, start: start)
      let next = Date()
      var candidate: Result
      // The fallback is the same complete control pass. Reuse it here.
      if let alt = try await StudyPipeline.specialized(url, setup: input.calibration, driver: driver) {
        candidate = await evaluate(alt, item: input, start: next)
      } else {
        candidate = control
        candidate.specialized = false
        candidate.seconds += Date().timeIntervalSince(next)
      }
      let row = Output(id: input.id, control: control, candidate: candidate)
      FileHandle.standardOutput.write(try encoder.encode(row) + Data([10]))
    }
  }
}
