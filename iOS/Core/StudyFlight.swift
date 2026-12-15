import Foundation

/// Optional profile from the primary virtual-range study. Selecting it is a
/// capture decision. Replays keep the projection saved with each shot.
struct StudyFlight {
  static let version = 4
  static let bundled: StudyFlight? = {
    guard let data = try? Data(contentsOf: Assets.file("../Experimental/StudyFlight.json"))
    else { return nil }
    return StudyFlight(data: data)
  }()

  private struct Profile: Decodable {
    let kind: String
    let coefficients: [Double]
  }
  let coefficients: [Double]

  init?(data: Data) {
    guard let profile = try? JSONDecoder().decode(Profile.self, from: data),
      profile.kind == "primary-flight-v1",
      RegulationFlight.validProfile(profile.coefficients)
    else { return nil }
    coefficients = profile.coefficients
  }

  func project(_ launch: RegulationProjection.LaunchState, optical: Bool) -> RegulationProjection? {
    guard (1...230).contains(launch.mph), launch.elevation > 0, launch.elevation < 90,
      abs(launch.direction) < 90, (0...16000).contains(launch.rpm), abs(launch.axis) <= 180
    else { return nil }
    return RegulationFlight.flight(
      launch, optical: optical, coefficients: coefficients, version: Self.version)
  }

  // A setting can change while a capture is being processed. Deliver the
  // profile used for this projection, never the current value of the switch.
  static func gameCoefficients(
    for projection: RegulationProjection?, profile: StudyFlight? = bundled
  ) -> [Double]? {
    if projection?.modelVersion == version { return profile?.coefficients }
    return RegulationFlight.flightProfile
  }
}
