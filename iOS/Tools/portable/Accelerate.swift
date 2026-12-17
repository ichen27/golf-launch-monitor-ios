// Scalar reference for the contiguous row-major product in StrikeNetwork.
public typealias vDSP_Length = Int
public func vDSP_mmul(
  _ a: [Float], _ sa: Int, _ b: [Float], _ sb: Int, _ c: inout [Float], _ sc: Int,
  _ rows: Int, _ columns: Int, _ inner: Int
) {
  precondition(sa == 1 && sb == 1 && sc == 1)
  for i in 0..<rows {
    for j in 0..<columns {
      var sum: Float = 0
      for k in 0..<inner { sum += a[i * inner + k] * b[k * columns + j] }
      c[i * columns + j] = sum
    }
  }
}
