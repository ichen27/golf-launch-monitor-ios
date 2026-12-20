import Accelerate
import Foundation

/// Inference on small, fixed-size patches after departure. Only data is decoded
/// from the optional model files. The network runs once the camera has collected a burst.
struct StrikeNetwork: Decodable {
  struct Layer: Decodable {
    let op: String
    let weights, bias: [Float]?
    let kernel, stride, pad: Int?
  }
  let version, inputs, side, outputs: Int
  let layers: [Layer]
  var encoding: String? = nil

  static func load(_ name: String) -> StrikeNetwork? {
    guard let data = try? Data(contentsOf: Assets.file("../Experimental/Strike/\(name).json")),
      data.count < 32_000_000,
      let net = try? JSONDecoder().decode(StrikeNetwork.self, from: data),
      net.version == 1
    else { return nil }
    return net
  }

  // Row-major matrix product. Each output channel is contiguous, as in
  // PyTorch's unbatched CHW format. A linear layer is the one-column case.
  private static func multiply(_ layer: Layer, _ input: [Float], columns: Int) -> [Float]? {
    guard let weights = layer.weights, let bias = layer.bias, !bias.isEmpty,
      columns > 0, !input.isEmpty, input.count % columns == 0,
      bias.count * columns <= 1_048_576,
      weights.count == bias.count * (input.count / columns)
    else { return nil }
    var values = [Float](repeating: 0, count: columns * bias.count)
    vDSP_mmul(
      weights, 1, input, 1, &values, 1, vDSP_Length(bias.count),
      vDSP_Length(columns), vDSP_Length(input.count / columns))
    for c in bias.indices {
      for i in (c * columns)..<((c + 1) * columns) { values[i] += bias[c] }
    }
    return values
  }

  func predict(_ input: [Float]) -> [Float]? {
    guard version == 1, (1...32).contains(layers.count), (0...128).contains(side),
      (1...1_048_576).contains(inputs), input.count == inputs, input.allSatisfy(\.isFinite)
    else { return nil }
    var data = input
    var width = side
    for layer in layers {
      switch layer.op {
      case "dense":
        guard let output = Self.multiply(layer, data, columns: 1) else { return nil }
        data = output
        width = 0
      case "conv":
        guard width > 0, data.count % (width * width) == 0, let k = layer.kernel,
          [1, 3, 5].contains(k), let step = layer.stride, (1...2).contains(step),
          let pad = layer.pad, pad == 0 || pad == k / 2, width + 2 * pad >= k
        else { return nil }
        let n = (width + 2 * pad - k) / step + 1
        let count = data.count / (width * width)
        let spatial = n * n
        let elements = count * k * k * spatial
        guard elements <= 4_194_304 else { return nil }
        var patches = [Float](repeating: 0, count: elements)
        for row in 0..<(count * k * k) {
          let off = row / (k * k) * width * width
          let x0 = row % k - pad
          let y0 = (row / k) % k - pad
          for y in 0..<n {
            let yy = y0 + y * step
            if yy < 0 || yy >= width { continue }
            let a = row * spatial + y * n
            let b = off + yy * width
            for x in 0..<n {
              let xx = x0 + x * step
              if xx >= 0 && xx < width { patches[a + x] = data[b + xx] }
            }
          }
        }
        guard let output = Self.multiply(layer, patches, columns: spatial) else { return nil }
        data = output
        width = n
      case "max", "avg":
        guard width >= 2, data.count % (width * width) == 0 else { return nil }
        let n = width / 2
        let channels = data.count / (width * width)
        var pooled = [Float]()
        pooled.reserveCapacity(channels * n * n)
        for c in 0..<channels {
          for y in 0..<n {
            for x in 0..<n {
              let i = (c * width + 2 * y) * width + 2 * x
              let a = data[i]
              let b = data[i + 1]
              let d = data[i + width]
              let e = data[i + width + 1]
              pooled.append(layer.op == "max" ? max(a, b, d, e) : (a + b + d + e) * 0.25)
            }
          }
        }
        width = n
        data = pooled
      case "relu": for i in data.indices { data[i] = max(0, data[i]) }
      case "tanh": for i in data.indices { data[i] = tanh(data[i]) }
      case "sigmoid": for i in data.indices { data[i] = 1 / (1 + exp(-data[i])) }
      default: return nil
      }
    }
    return data.count == outputs && data.allSatisfy(\.isFinite) ? data : nil
  }
}
