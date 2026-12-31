import Foundation

// Spin.swift declares SpinModels, but the forward solver uses no model files.
enum Assets {
  static func file(_ name: String) -> URL { URL(fileURLWithPath: "/dev/null") }
}

/// Batched interface for rust/ios-tools/src/shared/swift.rs. Arguments are club names.
/// Stdin contains rows of eight native float64 values, starting with a zero-based
/// index into those names. Stdout contains five float64s per row, in launch order.
@main enum SharedContact {
  static func main() throws {
    let clubs = Array(CommandLine.arguments.dropFirst())
    let input = FileHandle.standardInput.readDataToEndOfFile()
    let stride = MemoryLayout<Double>.stride
    guard input.count.isMultiple(of: 8 * stride) else { throw Issue("Incomplete delivery row.") }
    let count = input.count / (8 * stride)
    var output = [Double](repeating: .nan, count: count * 5)
    try input.withUnsafeBytes { (data: UnsafeRawBufferPointer) in
      for row in 0..<count {
        func value(_ column: Int) -> Double {
          data.loadUnaligned(fromByteOffset: (8 * row + column) * stride, as: Double.self)
        }
        guard let index = Int(exactly: value(0)), clubs.indices.contains(index) else {
          throw Issue("Invalid club index.")
        }
        guard let hit = HorizontalDelivery.forward(
          club: clubs[index], speed: value(1), path: value(2), attack: value(3),
          face: value(4), loft: value(5), lateralMM: value(6), heightMM: value(7))
        else { continue }
        output[5 * row] = hit.mph
        output[5 * row + 1] = hit.elevation
        output[5 * row + 2] = hit.direction
        output[5 * row + 3] = hit.rpm
        output[5 * row + 4] = hit.axis
      }
    }
    output.withUnsafeBytes { FileHandle.standardOutput.write(Data($0)) }
  }
}
