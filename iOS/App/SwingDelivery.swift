import Foundation
import simd

/// The five observed head centers precede ball departure. Like the Python export,
/// this estimate uses neither a club selection nor any measured launch values.
enum SwingDelivery {
  private static let bundled: Model? = {
    let url = PortraitAnalysis.directory.appending(path: "ClubDelivery.json")
    guard let data = try? Data(contentsOf: url) else { return nil }
    return Model(data)
  }()

  static func predict(approach: PortraitClubTrace.Approach, geometry: PortraitGeometry) -> [Double]? {
    predict(
      points: approach.points, address: geometry.address, eye: geometry.eye, matrix: geometry.matrix,
      focal: geometry.focal, offset: geometry.offset, scan: geometry.scan, teeMM: geometry.teeMM)
  }

  static func predict(
    points: [Pixel], address: [Double], eye: [Double], matrix: [[Double]],
    focal: Double, offset: [Int], scan: Double, teeMM: Int
  ) -> [Double]? {
    guard let bundled,
      let input = features(
        points: points, address: address, eye: eye, matrix: matrix, focal: focal, offset: offset,
        scan: scan, teeMM: teeMM)
    else { return nil }
    return bundled.predict(input)
  }

  /// Match vision.portrait_club_delivery.features. Project onto a plane through
  /// the ball normal to the address ray. The 2D coordinates are in metres on
  /// that plane, not reconstructed 3D clubhead positions.
  static func features(
    points: [Pixel], address: [Double], eye: [Double], matrix: [[Double]],
    focal: Double, offset: [Int], scan: Double, teeMM: Int
  ) -> [Double]? {
    guard points.count == 5, address.count == 2, offset.count == 2,
      eye.count == 3, eye.allSatisfy(\.isFinite),
      matrix.count == 3, matrix.allSatisfy({ $0.count == 3 && $0.allSatisfy(\.isFinite) }),
      focal > 0, focal < 1e5, (0...0.01).contains(scan), Calibration.teeRangeMM.contains(teeMM)
    else { return nil }
    let rotation = simd_double3x3(rows: matrix.map { SIMD3<Double>($0) })
    let gram = rotation.transpose * rotation
    for i in 0..<3 {
      guard abs(gram[i][i] - 1) <= 2e-5 else { return nil }
      for j in 0..<i where abs(gram[i][j]) > 1e-5 { return nil }
    }
    func ray(_ point: Pixel) -> SIMD3<Double>? {
      let x = point.x + Double(offset[0])
      let y = point.y + Double(offset[1])
      guard (0..<464).contains(point.x), (0..<256).contains(point.y),
        (0..<540).contains(x), (0..<960).contains(y)
      else { return nil }
      return rotation.transpose * SIMD3((x - 269.5) / focal, (479.5 - y) / focal, 1)
    }
    guard let origin = ray(Pixel(address[0], address[1])) else { return nil }
    let view = simd_normalize(origin)
    let side = simd_cross(SIMD3(0, 0, 1), view)
    let center = SIMD3(0, 0, Double(teeMM) / 1000 + 0.021335)
    let distance = simd_distance(SIMD3<Double>(eye), center)
    guard simd_length(side) >= 1e-5, distance > 0.1, distance < 10 else { return nil }
    let right = simd_normalize(side)
    let up = simd_cross(view, right)

    // Fit each projected coordinate as a quadratic in frame intervals. Upright
    // image x runs opposite the row scan. Center time on the third sample.
    var xy = [SIMD2<Double>]()
    var design = [SIMD3<Double>]()
    var normal = simd_double3x3(diagonal: .zero)
    var sx = SIMD3<Double>.zero
    var sy = SIMD3<Double>.zero
    for (i, point) in points.enumerated() {
      guard let direction = ray(point) else { return nil }
      let depth = simd_dot(direction, view)
      let t = Double(i - 2) - 240 * scan * (point.x - points[2].x) / 540
      guard depth > 0.2, t > (design.last?.y ?? -.infinity) else { return nil }
      let p = SIMD2(simd_dot(direction, right), simd_dot(direction, up)) * distance / depth
      let row = SIMD3(t * t, t, 1)
      xy.append(p)
      design.append(row)
      for k in 0..<3 { normal[k] += row * row[k] }
      sx += row * p.x
      sy += row * p.y
    }
    guard normal.determinant > 1e-8 else { return nil }
    let inverse = normal.inverse
    let x = inverse * sx
    let y = inverse * sy
    var residual = 0.0
    for (point, row) in zip(xy, design) {
      residual += simd_length_squared(point - SIMD2(simd_dot(row, x), simd_dot(row, y)))
    }
    var input = [distance, view.x, view.y, view.z, Double(teeMM)]
    for i in 0..<3 { input += [x[i], y[i]] }
    for i in 0..<3 { input.append(hypot(x[i], y[i])) }
    input.append(sqrt(residual))
    for point in xy { input += [point.x, point.y] }
    return input.allSatisfy(\.isFinite) ? input : nil
  }

  struct Model {
    private struct Export: Decodable {
      let weights: [[[Double]]]
      let biases: [[Double]]
      let inputMean, inputScale, outputMean, outputScale: [Double]
    }

    private let net: Export

    init?(_ data: Data) {
      let sizes = [25, 48, 32, 7]
      func valid(_ a: [Double], _ size: Int) -> Bool {
        a.count == size && a.allSatisfy(\.isFinite)
      }
      guard let model = try? JSONDecoder().decode(Export.self, from: data),
        valid(model.inputMean, 25), valid(model.inputScale, 25),
        valid(model.outputMean, 7), valid(model.outputScale, 7),
        model.inputScale.allSatisfy({ $0 > 0 }), model.outputScale.allSatisfy({ $0 > 0 }),
        model.weights.count == 3, model.biases.count == 3
      else { return nil }
      for i in 0..<3 {
        guard model.weights[i].count == sizes[i],
          model.weights[i].allSatisfy({ valid($0, sizes[i + 1]) }),
          valid(model.biases[i], sizes[i + 1])
        else { return nil }
      }
      net = model
    }

    /// Club speed (mph), dynamic loft, path, face and attack (degrees), then
    /// lateral and vertical face offset (mm). Each is a learned estimate.
    func predict(_ input: [Double]) -> [Double]? {
      guard input.count == 25, input.allSatisfy(\.isFinite) else { return nil }
      var values = input.indices.map { (input[$0] - net.inputMean[$0]) / net.inputScale[$0] }
      for layer in 0..<3 {
        var output = net.biases[layer]
        for (v, weights) in zip(values, net.weights[layer]) {
          for j in output.indices { output[j] += v * weights[j] }
        }
        guard output.allSatisfy(\.isFinite) else { return nil }
        values = layer == 2 ? output : output.map { max(0, $0) }
      }
      let y = values.indices.map { values[$0] * net.outputScale[$0] + net.outputMean[$0] }
      guard y[0] > 0, y[0] <= 200, y[1...4].allSatisfy({ abs($0) <= 90 }),
        y[5...6].allSatisfy({ abs($0) <= 100 })
      else { return nil }
      return y
    }
  }
}
