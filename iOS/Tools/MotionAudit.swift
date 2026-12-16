import Foundation

// Only the data portion of the replay player is needed on macOS.
struct ClubReplay {
  let samples: [ClubTrack.Sample]
  let reading: ClubLab.Reading?
  let failure: String?
}

/// Replay frozen camera inputs independently of the TrackMan archive. Each
/// input is one automatic portrait attempt. Missing readings remain explicit.
@main enum MotionAudit {
  struct Input: Decodable {
    let clip: FullSwingClip
    let analysis: PortraitAnalysis?
    let motion: SwingMotion?
  }

  struct Output: Encodable {
    let id: String
    let base: [Double]?
    let prediction: SwingPrediction?
  }

  static func main() throws {
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .millisecondsSince1970
    let encoder = JSONEncoder()
    encoder.outputFormatting = .sortedKeys
    var seen = Set<Int>()
    while let line = readLine() {
      let input = try decoder.decode(Input.self, from: Data(line.utf8))
      let clip = input.clip
      guard let sequence = clip.automatic?.sequence, sequence > 0,
        seen.insert(sequence).inserted, clip.foam == nil,
        input.analysis.map({ $0.clipID == clip.id && $0.foam == nil && $0.values.count == 12 }) ?? true
      else { throw Issue("Expected one matching regulation capture per sequence.") }
      var estimate: SwingPrediction?
      if let result = input.analysis, let motion = input.motion, let times = clip.clock?.seconds {
        estimate = try SwingPrediction.estimate(
          result: result, geometry: PortraitGeometry(clip), motion: motion, times: times)
      }
      let row = Output(id: "\(sequence)-0", base: input.analysis?.values, prediction: estimate)
      print(String(decoding: try encoder.encode(row), as: UTF8.self))
    }
    guard !seen.isEmpty else { throw Issue("No camera attempts supplied.") }
  }
}
