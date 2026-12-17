// Swift's SIMD vectors are portable. These are the extra operations used by Core.
public func simd_length_squared<V: SIMD>(_ v: V) -> Double where V.Scalar == Double {
  (v * v).sum()
}
public func simd_length<V: SIMD>(_ v: V) -> Double where V.Scalar == Double {
  simd_length_squared(v).squareRoot()
}
public func simd_normalize(_ v: SIMD3<Double>) -> SIMD3<Double> { v / simd_length(v) }
public func simd_dot(_ a: SIMD3<Double>, _ b: SIMD3<Double>) -> Double { (a * b).sum() }
public func simd_cross(_ a: SIMD3<Double>, _ b: SIMD3<Double>) -> SIMD3<Double> {
  .init(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

// Only the separate rear-view Estimator.fit uses 4x4 matrices. Fail loudly
// if these smoke tests ever reach it. StrikeLaunch.solve uses its own solver.
public struct Matrix {
  public subscript(_ i: Int) -> SIMD4<Double> {
    get { fatalError("Rear-view estimator outside this audit") }
    set { fatalError("Rear-view estimator outside this audit") }
  }
  public var inverse: Matrix { fatalError("Rear-view estimator outside this audit") }
  public static func * (a: Matrix, b: SIMD4<Double>) -> SIMD4<Double> { fatalError() }
  public static func * (a: Matrix, b: Double) -> Matrix { fatalError() }
}
public let matrix_identity_double4x4 = Matrix()
