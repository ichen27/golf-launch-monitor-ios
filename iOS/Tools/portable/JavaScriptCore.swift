// Run the same bundled NativePhysics.js in Node on Linux. This exercises
// Swift's serialization boundary. Apple JavaScriptCore still needs a Mac.
import Foundation

public final class JSContext {
  private var script = ""
  public var exception: JSValue?
  public init?() {}
  public func evaluateScript(_ source: String) { script = source }
  public func objectForKeyedSubscript(_ key: String) -> JSValue? {
    key == "NativePhysics" ? JSValue(source: script) : nil
  }
}

public struct JSValue {
  fileprivate var source: String?
  fileprivate var result: String?
  public var isObject: Bool { source != nil }
  public var isString: Bool { result != nil }
  public func toString() -> String? { result }
  public func invokeMethod(_ method: String, withArguments arguments: [Any]) -> JSValue? {
    guard let source, let data = try? JSONSerialization.data(withJSONObject: arguments) else {
      return nil
    }
    let process = Process()
    let output = Pipe()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
    let call =
      "process.stdout.write(NativePhysics[process.argv[1]](...JSON.parse(process.argv[2])))"
    process.arguments = [
      "node", "-e", source + "\n;" + call, method, String(decoding: data, as: UTF8.self),
    ]
    process.standardOutput = output
    do { try process.run() } catch { return nil }
    let answer = output.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    guard process.terminationStatus == 0 else { return nil }
    return JSValue(result: String(decoding: answer, as: UTF8.self))
  }
}
