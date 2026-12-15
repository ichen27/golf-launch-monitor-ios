import Foundation
import simd

/// Optional motion-rate forest and signed delivery-plane estimate. The caller
/// retains its original reading when this experiment declines a swing.
enum StudySpin {
  struct Model: Decodable {
    struct Node: Decodable {
      let feature, left, right: Int
      let threshold, rpm: Double
    }
    let version: Int
    let degreesPerMM: Double
    let trees: [[Node]]

    var valid: Bool {
      guard version == 1, degreesPerMM.isFinite, abs(degreesPerMM) <= 2,
        trees.count == 70
      else { return false }
      for tree in trees {
        guard !tree.isEmpty else { return false }
        for (i, node) in tree.enumerated() {
          guard node.threshold.isFinite, (0...16000).contains(node.rpm) else { return false }
          if node.feature == -2 {
            guard node.left == -1, node.right == -1 else { return false }
          } else {
            guard (0..<8).contains(node.feature), node.left > i, node.right > i,
              node.left != node.right, tree.indices.contains(node.left),
              tree.indices.contains(node.right)
            else { return false }
          }
        }
      }
      return true
    }

    func rate(_ launch: Launch, path: Double, plane: Double) -> Double? {
      // Match the eight inputs and float32 tree traversal of burst_spin.features.
      let delta = launch.direction - path
      let values = [
        launch.mph, launch.elevation, launch.direction, abs(launch.direction),
        delta, abs(delta), plane, abs(plane),
      ]
      guard values.allSatisfy({ $0.isFinite }) else { return nil }
      var sum = 0.0
      for tree in trees {
        var i = 0
        while true {
          guard tree.indices.contains(i) else { return nil }
          let node = tree[i]
          if node.feature == -2 {
            sum += node.rpm
            break
          }
          guard values.indices.contains(node.feature), node.left > i, node.right > i else {
            return nil
          }
          i = Double(Float(values[node.feature])) <= node.threshold ? node.left : node.right
        }
      }
      let rpm = sum / Double(trees.count)
      return rpm > 0 && rpm <= 16000 ? rpm : nil
    }
  }

  static let current: Model? = {
    let path = Assets.file("../Experimental/StudySpin.json").standardizedFileURL
    guard let data = try? Data(contentsOf: path),
      let model = try? JSONDecoder().decode(Model.self, from: data), model.valid
    else { return nil }
    return model
  }()
  static var available: Bool { current != nil }

  static func plane(launch: Launch, attack: Double, path: Double) -> Double? {
    let rad = Double.pi / 180
    func vector(_ yaw: Double, _ pitch: Double) -> V3 {
      V3(
        cos(yaw * rad) * cos(pitch * rad), sin(yaw * rad) * cos(pitch * rad),
        sin(pitch * rad))
    }
    let ball = vector(launch.direction, launch.elevation)
    let right = vector(launch.direction + 90, 0)
    let normal = simd_cross(vector(path, attack), ball)
    guard simd_length(normal) > 1e-6 else { return nil }
    return atan2(simd_dot(normal, simd_cross(ball, right)), -simd_dot(normal, right)) / rad
  }

  static func reliable(_ delivery: ClubImpact.Delivery) -> Bool {
    (5...12).contains(delivery.count) && (3...117).contains(delivery.speed)
      && (delivery.speed >= 18 || (delivery.count >= 8 && delivery.speedError <= 3))
      && delivery.speedError > 0 && delivery.speedError <= min(8, delivery.speed / 4)
      && abs(delivery.path) <= 19 && (-10...7).contains(delivery.attack)
  }

  static func resolve(
    launch: Launch?, setup: Calibration, baseline: SpinReading?,
    delivery: ClubImpact.Delivery?, toeMM: Double? = nil, model: Model? = current
  ) -> SpinReading? {
    // Require the existing estimator to accept this launch. Never rescue a
    // spinless shot, override optical evidence or change the foam projection.
    guard let model, setup.foam == nil, setup.opticalOnly != true,
      let baseline, baseline.source == .estimated, let originalRate = baseline.rpm,
      originalRate > 0, originalRate.isFinite, baseline.axisDegrees?.isFinite == true,
      let launch, (1...230).contains(launch.mph), (0.1...60).contains(launch.elevation),
      abs(launch.direction) < 30, let delivery, reliable(delivery),
      let tilt = plane(launch: launch, attack: delivery.attack, path: delivery.path),
      let rpm = model.rate(launch, path: delivery.path, plane: tilt)
    else { return nil }
    var axis = tilt
    if let toeMM {
      guard abs(toeMM) <= 50 else { return nil }
      axis += toeMM * model.degreesPerMM
    }
    guard abs(axis) <= 90 else { return nil }
    return SpinReading(
      source: .estimated, rpm: rpm, axisDegrees: axis,
      reason: toeMM == nil
        ? "Experimental spin from launch and club motion. Strike location unavailable."
        : "Experimental spin from launch, club motion and estimated strike location.")
  }
}
