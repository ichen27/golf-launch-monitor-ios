// Replay only the movie, user-selected club and setup. Labels stay with the evaluator.
import Foundation

@main struct ImpactViews {
  struct Input: Decodable {
    var calibration: Calibration
    var club: String
  }
  struct Reading: Encodable {
    var detector: String?
    var track: [Detection]
    var launch: Launch?
    var spin: SpinReading?
    var club: ClubImpact.Delivery?
    var orientation: [Double]?
    var clubError: String?
    var times: [Double]
  }
  static func main() async throws {
    guard Assets.hasDetector, try TrajectoryDetector() != nil, SpinModels.current != nil,
      ClubLab.available,
      (try? Assets.loadNetwork(at: ClubLab.resource("Delivery.bin"), units: .cpuOnly)) != nil
    else { throw Issue("Install the four detector and delivery networks plus SpinModels.json.") }
    while let path = readLine() {
      let folder = URL(fileURLWithPath: path)
      let setup = try JSONDecoder().decode(
        Input.self, from: Data(contentsOf: folder.appendingPathComponent("setup.json")))
      let c = setup.calibration
      _ = try c.solve()
      let url = folder.appendingPathComponent("swing.mp4")
      let a = try await Analyzer.analyze(url, calibration: c, impactWindow: true, driver: setup.club == "Driver")
      var row = Reading(detector: a.detectorName, track: a.track, launch: a.launch, spin: a.spin, times: a.times)
      if let l = a.launch {
        do {
          let (_, r) = try await ClubLab.measure(url, setup: c, launch: l, club: setup.club)
          let delivery = r.delivery
          row.club = delivery
          if let mass = ClubImpact.headMass(setup.club),
            let o = ClubImpact.orientation(
              head: mass, delivery: delivery, elevation: l.elevation, direction: l.direction,
              foam: false)
          {
            row.orientation = [o.loft, o.faceToPath]
          }
        } catch let error as Issue { row.clubError = error.message }
      }
      let output = try JSONEncoder().encode(row)
      FileHandle.standardOutput.write(output + Data([10]))
    }
  }
}
