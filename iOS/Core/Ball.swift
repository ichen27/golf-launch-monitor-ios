import Foundation

struct PracticeBall: Codable, Equatable {
  enum Material: String, Codable, CaseIterable {
    case sponge = "Soft sponge"
    case eva = "EVA"
    case pu = "Polyurethane"
    case dense = "Compressed foam"
    var typicalMass: Double {
      switch self {
      case .sponge: return 4
      case .eva, .pu: return 9
      case .dense: return 13
      }
    }
  }
  var material = Material.eva
  var grams = 9.0
  var diameterMM = 42.6
  var isValid: Bool { (3...14).contains(grams) && (40...45).contains(diameterMM) }
  var summary: String {
    String(format: "%@ · %.1f g · %.1f mm", material.rawValue, grams, diameterMM)
  }

  // Still air with constant Cd. Material names identify the user's ball,
  // not a calibrated material response. This is a short-burst approximation.
  func travelTime(speed: Double, dt: Double) -> Double {
    let area = Double.pi * pow(diameterMM / 2000, 2)
    let k = 0.5 * 1.184 * 0.35 * area / (grams / 1000)
    let a = k * speed
    return a > 0 ? log1p(a * dt) / a : dt
  }
}
