// Apple runtime oracle for archived vector models. The Rust exporter supplies
// the complete batch and checks every result against the original JSON layers.
import CoreML
import Foundation

let args = CommandLine.arguments
let url = URL(fileURLWithPath: args[1])
let folder = try MLModel.compileModel(at: url)
defer { try? FileManager.default.removeItem(at: folder) }
let config = MLModelConfiguration()
config.computeUnits = .cpuOnly
let model = try MLModel(contentsOf: folder, configuration: config)
let description = model.modelDescription
guard let input = description.inputDescriptionsByName["features"]?.multiArrayConstraint,
      let output = description.outputDescriptionsByName["result"]?.multiArrayConstraint,
      input.dataType == .float32, output.dataType == .float32,
      input.shape.count == 1, output.shape.count == 1,
      input.shape[0].intValue == Int(args[2]), output.shape[0].intValue == Int(args[3]),
      let meta = description.metadata[.creatorDefinedKey] as? [String: String],
      meta["network"] == args[4], meta["modelID"] == args[5], meta["impactVersion"] == args[6]
else { throw CocoaError(.fileReadCorruptFile) }

let values = try MLMultiArray(shape: input.shape, dataType: .float32)
let data = FileHandle.standardInput.readDataToEndOfFile()
let probes = try JSONDecoder().decode([[Float]].self, from: data)
var outputs: [[Float]] = []
for row in probes {
    guard row.count == values.count else { throw CocoaError(.fileReadCorruptFile) }
    for (i, v) in row.enumerated() { values[i] = NSNumber(value: v) }
    let features = try MLDictionaryFeatureProvider(dictionary: ["features": values])
    let result = try model.prediction(from: features)
    guard let y = result.featureValue(for: "result")?.multiArrayValue else {
        throw CocoaError(.fileReadCorruptFile)
    }
    outputs.append((0..<y.count).map { y[$0].floatValue })
}
FileHandle.standardOutput.write(try JSONEncoder().encode(outputs))
