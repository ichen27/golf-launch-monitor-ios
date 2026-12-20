// macOS capture adapter for synthetic sensor frames. No camera or audio input.
// xcrun swiftc -O iOS/Tools/PhoneMovie.swift -o PhoneMovie
// PhoneMovie behind clock.json shot.mov < sensor.rgb
// The clock is a JSON array of integer timestamps in 1/60000 s units.
// Lead's MOV is a preview. Its optional .gray file is tightly packed 960x540.
import AVFoundation
import Accelerate
import Foundation
import VideoToolbox

private let width = 1920
private let height = 1080
private let fps = 240
private let scale: CMTimeScale = 60000

private struct Failure: Error, CustomStringConvertible {
  let description: String
  init(_ message: String) { description = message }
}

private func check(_ status: OSStatus, _ operation: String) throws {
  if status != noErr { throw Failure("\(operation) failed with status \(status)") }
}

// A pipe can return part of a frame. Do not silently pad or repeat it.
private func readExact(_ raw: UnsafeMutableRawBufferPointer) throws {
  var index = 0
  while index < raw.count {
    let n = Darwin.read(STDIN_FILENO, raw.baseAddress! + index, raw.count - index)
    if n == 0 { throw Failure("Premature end of RGB24 input.") }
    if n < 0 {
      if errno == EINTR { continue }
      throw Failure("Cannot read RGB24 input.")
    }
    index += n
  }
}

private func unpack(_ rgb: [UInt8], gray: FileHandle?) throws -> CVPixelBuffer {
  var buffer: CVPixelBuffer?
  let attributes = [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary
  try check(
    CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA, attributes, &buffer),
    "Sensor buffer allocation")
  guard let buffer else { throw Failure("Missing sensor buffer.") }
  try check(CVPixelBufferLockBaseAddress(buffer, []), "Sensor buffer lock")
  defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
  let pitch = CVPixelBufferGetBytesPerRow(buffer)
  guard let output = CVPixelBufferGetBaseAddress(buffer), pitch >= width * 4 else {
    throw Failure("Invalid BGRA stride.")
  }
  rgb.withUnsafeBufferPointer { source in
    for y in 0..<height {
      let dst = (output + y * pitch).assumingMemoryBound(to: UInt8.self)
      let src = source.baseAddress! + y * width * 3
      for x in 0..<width {
        dst[x * 4] = src[x * 3 + 2]
        dst[x * 4 + 1] = src[x * 3 + 1]
        dst[x * 4 + 2] = src[x * 3]
        dst[x * 4 + 3] = 255
      }
    }
  }
  if let gray {
    // A rendered RGB frame has no native sensor Y plane. Approximate full-range
    // luma with Dimple's StudyDetector coefficients, then use StrikeCamera's scaler.
    var plane = [UInt8](repeating: 0, count: width * height)
    for i in plane.indices {
      let r = Int(rgb[3 * i])
      let g = Int(rgb[3 * i + 1])
      let b = Int(rgb[3 * i + 2])
      plane[i] = UInt8((9798 * r + 19235 * g + 3735 * b + 16384) >> 15)
    }
    var data = Data(count: 960 * 540)
    let status = plane.withUnsafeMutableBytes { src in
      data.withUnsafeMutableBytes { dst in
        var input = vImage_Buffer(
          data: src.baseAddress, height: 1080, width: 1920, rowBytes: width)
        var output = vImage_Buffer(
          data: dst.baseAddress, height: 540, width: 960, rowBytes: 960)
        return vImageScale_Planar8(&input, &output, nil, vImage_Flags(kvImageNoFlags))
      }
    }
    guard status == kvImageNoError else { throw Failure("Lead luma conversion failed.") }
    try gray.write(contentsOf: data)
  }
  return buffer
}

// Mirror ImpactBuffer's real-time encoder. Drain in batches to bound memory.
// An encoder drop invalidates the entire comparison.
private final class Encoder: @unchecked Sendable {
  private let session: VTCompressionSession
  private let lock = NSLock()
  private var frames: [CMSampleBuffer] = []
  private var dropped = false

  init() throws {
    var value: VTCompressionSession?
    try check(
      VTCompressionSessionCreate(
        allocator: nil, width: Int32(width), height: Int32(height),
        codecType: kCMVideoCodecType_H264, encoderSpecification: nil,
        imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil,
        refcon: nil, compressionSessionOut: &value), "H.264 encoder")
    guard let value else { throw Failure("No H.264 encoder.") }
    session = value
    let properties: [CFString: Any] = [
      kVTCompressionPropertyKey_RealTime: true,
      kVTCompressionPropertyKey_AllowFrameReordering: false,
      kVTCompressionPropertyKey_MaxKeyFrameInterval: fps / 4,
      kVTCompressionPropertyKey_ExpectedFrameRate: fps,
      kVTCompressionPropertyKey_AverageBitRate: fps * 300000,
    ]
    try check(
      VTSessionSetProperties(value, propertyDictionary: properties as CFDictionary),
      "H.264 capture settings")
  }
  deinit { VTCompressionSessionInvalidate(session) }

  func send(_ buffer: CVPixelBuffer, _ tick: Int64) throws {
    let status = VTCompressionSessionEncodeFrame(
      session, imageBuffer: buffer, presentationTimeStamp: CMTime(value: tick, timescale: scale),
      duration: CMTime(value: 1, timescale: Int32(fps)), frameProperties: nil, infoFlagsOut: nil
    ) { [self] code, flags, sample in
      lock.withLock {
        if code == noErr, !flags.contains(.frameDropped), let sample {
          frames.append(sample)
        } else {
          dropped = true
        }
      }
    }
    try check(status, "Frame compression")
  }

  func drain() throws -> [CMSampleBuffer] {
    try check(
      VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid),
      "VideoToolbox flush")
    return try lock.withLock {
      guard !dropped else { throw Failure("VideoToolbox dropped a frame.") }
      defer { frames.removeAll() }
      return frames
    }
  }
}

private func compress(_ ticks: [Int64], _ view: String, _ url: URL, _ gray: FileHandle?) throws {
  let encoder = try Encoder()
  let writer = try AVAssetWriter(outputURL: url, fileType: .mov)
  var track: AVAssetWriterInput?
  defer { if writer.status == .writing { writer.cancelWriting() } }
  var rgb = [UInt8](repeating: 0, count: width * height * 3)
  var count = 0
  for (index, tick) in ticks.enumerated() {
    try autoreleasepool {
      try rgb.withUnsafeMutableBytes { try readExact($0) }
      try encoder.send(unpack(rgb, gray: gray), tick)
    }
    if (index + 1) % 60 != 0 && index + 1 < ticks.count { continue }
    let batch = try encoder.drain()
    if track == nil {
      guard let description = batch.first?.formatDescription else {
        throw Failure("No compressed output.")
      }
      let input = AVAssetWriterInput(
        mediaType: .video, outputSettings: nil, sourceFormatHint: description)
      input.mediaTimeScale = scale
      if view == "behind" {
        input.transform = CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: CGFloat(height), ty: 0)
      }
      guard writer.canAdd(input) else { throw Failure("Cannot add MOV track.") }
      writer.add(input)
      guard writer.startWriting() else { throw writer.error ?? Failure("Cannot start MOV.") }
      writer.startSession(atSourceTime: .zero)
      track = input
    }
    guard let input = track else { throw Failure("Missing MOV track.") }
    for frame in batch {
      guard count < ticks.count,
        frame.presentationTimeStamp == CMTime(value: ticks[count], timescale: scale)
      else { throw Failure("VideoToolbox shifted frame \(count).") }
      let deadline = ContinuousClock.now + .seconds(10)
      while !input.isReadyForMoreMediaData, writer.status == .writing {
        guard ContinuousClock.now < deadline else { throw Failure("MOV writer stalled.") }
        Thread.sleep(forTimeInterval: 0.002)
      }
      guard input.append(frame) else { throw writer.error ?? Failure("Cannot write MOV.") }
      count += 1
    }
    guard count == index + 1 else { throw Failure("Missing compressed frame.") }
  }
  if let extra = try FileHandle.standardInput.read(upToCount: 1), !extra.isEmpty {
    throw Failure("Extra input after final RGB frame.")
  }
  track?.markAsFinished()
  let done = DispatchSemaphore(value: 0)
  writer.finishWriting { done.signal() }
  guard done.wait(timeout: .now() + 30) == .success, writer.status == .completed else {
    throw writer.error ?? Failure("MOV finalization failed.")
  }
}

private func run() throws {
  let args = CommandLine.arguments
  guard args.count == 4 || args.count == 5, ["behind", "trail", "lead"].contains(args[1]) else {
    throw Failure("Usage: PhoneMovie behind|trail|lead clock.json dest.mov [dest.gray]")
  }
  let manager = FileManager.default
  let ticks = try JSONDecoder().decode(
    [Int64].self, from: Data(contentsOf: URL(fileURLWithPath: args[2])))
  guard ticks.first == 0, ticks.count >= 2,
    zip(ticks, ticks.dropFirst()).allSatisfy({ $0 < $1 })
  else { throw Failure("Need increasing 60000 Hz timestamps starting at zero.") }
  let movie = URL(fileURLWithPath: args[3]).standardizedFileURL
  let gray = args.count == 5 ? URL(fileURLWithPath: args[4]).standardizedFileURL : nil
  let outputs = [movie, gray].compactMap { $0 }
  guard movie != gray, outputs.allSatisfy({ !manager.fileExists(atPath: $0.path) }) else {
    throw Failure("Use distinct new output paths.")
  }
  let pending = outputs.map {
    $0.deletingLastPathComponent().appendingPathComponent(".\(UUID().uuidString).\($0.pathExtension)")
  }
  defer { for url in pending { try? manager.removeItem(at: url) } }
  var stream: FileHandle?
  if gray != nil {
    guard manager.createFile(atPath: pending[1].path, contents: nil) else {
      throw Failure("Cannot create luma file.")
    }
    stream = try FileHandle(forWritingTo: pending[1])
  }
  defer { try? stream?.close() }
  try compress(ticks, args[1], pending[0], stream)
  try stream?.close()
  stream = nil
  try manager.moveItem(at: pending[0], to: movie)
  if let gray {
    do { try manager.moveItem(at: pending[1], to: gray) }
    catch {
      try? manager.removeItem(at: movie)
      throw error
    }
  }
}

do {
  try run()
} catch {
  FileHandle.standardError.write(Data("PhoneMovie: \(error)\n".utf8))
  exit(1)
}
