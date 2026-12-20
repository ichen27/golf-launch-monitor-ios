import Foundation

/// Replay consecutive 192² RGB frames from stdin. The --register mode instead
/// accepts one or more 16-frame aligned passes. No labels enter either path.
@main
enum RTXTriggerReplay {
  enum Failure: Error { case invalidInvocation, truncatedFrame, emptyStream }

  static func main() throws {
    let args = CommandLine.arguments
    guard args.count == 3 || (args.count == 4 && ["--single", "--register"].contains(args[3]))
    else {
      throw Failure.invalidInvocation
    }
    let directory = URL(fileURLWithPath: args[1])
    let register = args.count == 4 && args[3] == "--register"
    let aligned = register ? try RTXRegistration(directory: directory, view: args[2]) : nil
    let trigger =
      register ? nil : try RTXTrigger(directory: directory, view: args[2], single: args.count == 4)
    let bytes = 192 * 192 * 3
    var frames = 0
    var pass: [[UInt8]] = []
    let input = FileHandle.standardInput
    while true {
      var data = Data()
      while data.count < bytes {
        guard let part = try input.read(upToCount: bytes - data.count), !part.isEmpty else { break }
        data.append(part)
      }
      if data.isEmpty { break }
      guard data.count == bytes else { throw Failure.truncatedFrame }
      if let aligned {
        pass.append([UInt8](data))
        if pass.count < 16 { continue }
        guard let p = aligned.probability(pass: pass) else { throw Failure.truncatedFrame }
        print(frames, p, p >= aligned.threshold ? 1 : 0)
        pass.removeAll(keepingCapacity: true)
      } else if let trigger {
        let fired = trigger.update(rgb: [UInt8](data))
        print(frames, trigger.probability, fired ? 1 : 0)
      }
      frames += 1
    }
    if !pass.isEmpty { throw Failure.truncatedFrame }
    if frames == 0 { throw Failure.emptyStream }
  }
}
