// Offline bridge to the same impact solver as the phone. No private profile.
import Foundation

enum Assets {
  static func file(_ name: String) -> URL {
    // The documented audit runs from the repository root, without private fits.
    guard name == "NativePhysics.js" else { return URL(fileURLWithPath: "/dev/null") }
    return URL(fileURLWithPath: "iOS/Fixtures/NativePhysics.js")
  }
}

@main struct DeliveryAudit {
  static func main() throws {
    guard FileManager.default.isReadableFile(atPath: Assets.file("NativePhysics.js").path) else {
      throw Issue("Run the audit from the repository root with iOS/Fixtures/NativePhysics.js.")
    }
    while let line = readLine() {
      let fields = line.split(separator: "|")
      let values = fields.dropFirst().compactMap { Double($0) }
      guard fields.count == 8, values.count == 7, let count = Int(fields[5]) else {
        throw Issue("Expected club, speed, path, attack, error, count and two angles.")
      }
      let delivery = ClubImpact.Delivery(
        speed: values[0], path: values[1], attack: values[2], speedError: values[3], count: count)
      if let l = ClubImpact.launch(
        club: String(fields[0]), delivery: delivery, elevation: values[5], direction: values[6])
      {
        print(l.mph, l.elevation, l.direction, l.rpm, l.axis)
      } else {
        print("nan nan nan nan nan")
      }
    }
  }
}
