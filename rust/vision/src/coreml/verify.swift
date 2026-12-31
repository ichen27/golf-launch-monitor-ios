// Verification uses the same CPU runtime and tensor layout as the iOS recorder.
import CoreML
import Foundation

let url = URL(fileURLWithPath: CommandLine.arguments[1])
let folder = try MLModel.compileModel(at: url)
defer { try? FileManager.default.removeItem(at: folder) }
let config = MLModelConfiguration()
config.computeUnits = .cpuOnly
let model = try MLModel(contentsOf: folder, configuration: config)
let key = CommandLine.arguments[2]
guard let constraint = model.modelDescription.inputDescriptionsByName[key]?.multiArrayConstraint else {
    throw CocoaError(.fileReadCorruptFile)
}
let input = try MLMultiArray(shape: constraint.shape, dataType: .float32)
let bytes = FileHandle.standardInput.readDataToEndOfFile()
if key == "track" {
    guard bytes.count == input.count * 4 else { throw CocoaError(.fileReadCorruptFile) }
    bytes.withUnsafeBytes { raw in
        for i in 0..<input.count {
            let bits = raw.loadUnaligned(fromByteOffset: i * 4, as: UInt32.self)
            input[i] = NSNumber(value: Float(bitPattern: UInt32(littleEndian: bits)))
        }
    }
} else {
    guard bytes.count == input.count else { throw CocoaError(.fileReadCorruptFile) }
    for (i, value) in bytes.enumerated() { input[i] = NSNumber(value: value) }
}
let features = try MLDictionaryFeatureProvider(dictionary: [key: input])
let output = try model.prediction(from: features)
guard let result = output.featureValue(for: key == "track" ? "delivery" : "result")?.multiArrayValue else {
    throw CocoaError(.fileReadCorruptFile)
}
let data = try JSONEncoder().encode((0..<result.count).map { result[$0].floatValue })
FileHandle.standardOutput.write(data)
