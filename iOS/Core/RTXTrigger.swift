import Foundation

/// One chronological 240 Hz camera stream. Use only from its capture queue.
/// Features mirror temporal_features.py. No contact index or future image is required.
final class RTXTrigger {
  private struct Node {
    let feature: Int32
    let right: Int32
    let value: Double
  }
  private enum ModelError: Error { case invalidForest }
  private let roots: [Int]
  private let nodes: [Node]
  private let single: Bool
  let threshold: Double
  private(set) var probability = 0.0

  private static let side = 192
  private static let imageBytes = side * side * 3
  private static let offsets = [0, 1, 2, 3, 4, 5, 6, 8, 11, 16]
  private static let differences = [4, 8, 16]
  private typealias Mark = (score: Double, x: Int, y: Int, radius: Int)
  private static let initial: Mark = (0, 96, 105, 6)
  private var anchor = initial
  private var candidate: Mark?
  private var anchoredAt = 0
  private var index = 0
  private var lastAlert = -38
  private var previous: [UInt8]?
  private var history = [Float](repeating: 0, count: 17 * 33)
  private var input = [Float](repeating: 0, count: 429)
  private var integral = [Float](repeating: 0, count: 193 * 193)

  /// The directory is the root of the exported camera pack. Validate edges,
  /// depth, leaf probabilities and camera identity before accepting any model.
  convenience init(directory: URL, view: String, single: Bool = false) throws {
    guard ["behind", "trail", "lead"].contains(view) else { throw ModelError.invalidForest }
    let suffix = single ? "single" : "temporal"
    let file = directory.appendingPathComponent("temporal/\(view)-\(suffix).bin")
    try self.init(model: Data(contentsOf: file, options: .mappedIfSafe), view: view, single: single)
  }

  init(model data: Data, view: String, single: Bool = false) throws {
    guard data.count >= 28, data.prefix(4).elementsEqual("RTG1".utf8),
      let position = ["behind", "trail", "lead"].firstIndex(of: view)
    else { throw ModelError.invalidForest }
    self.single = single
    (threshold, roots, nodes) = try data.withUnsafeBytes { (p: UnsafeRawBufferPointer) in
      func integer(_ at: Int) -> Int32 {
        Int32(littleEndian: p.loadUnaligned(fromByteOffset: at, as: Int32.self))
      }
      func number(_ at: Int) -> Double {
        Double(
          bitPattern: UInt64(littleEndian: p.loadUnaligned(fromByteOffset: at, as: UInt64.self)))
      }
      let width = Int(integer(8))
      let count = Int(integer(16))
      let cutoff = number(20)
      guard Int(integer(4)) == position, width == (single ? 33 : 429), integer(12) == 48,
        count >= 48, count <= 1_000_000, p.count == 28 + count * 16,
        cutoff > 0, cutoff <= 1
      else { throw ModelError.invalidForest }
      var nodes = [Node]()
      nodes.reserveCapacity(count)
      func readTree(_ depth: Int) throws {
        guard depth <= 16, nodes.count < count else { throw ModelError.invalidForest }
        let at = 28 + nodes.count * 16
        let node = Node(feature: integer(at), right: integer(at + 4), value: number(at + 8))
        guard node.value.isFinite else { throw ModelError.invalidForest }
        nodes.append(node)
        if node.feature == -1 {
          guard node.right == -1, (0...1).contains(node.value) else {
            throw ModelError.invalidForest
          }
          return
        }
        guard node.feature >= 0, Int(node.feature) < width else { throw ModelError.invalidForest }
        try readTree(depth + 1)
        guard Int(node.right) == nodes.count else { throw ModelError.invalidForest }
        try readTree(depth + 1)
      }
      var roots = [Int]()
      for _ in 0..<48 {
        roots.append(nodes.count)
        try readTree(0)
      }
      guard nodes.count == count else { throw ModelError.invalidForest }
      return (cutoff, roots, nodes)
    }
  }

  func reset() {
    previous = nil
    candidate = nil
    anchor = Self.initial
    index = 0
    anchoredAt = 0
    lastAlert = -38
    probability = 0
    // At index zero all feature lags clamp to the newly written first row.
  }

  /// Use a fresh integral for an isolated setup mark outside the live path.
  static func locate(_ rgb: [UInt8]) -> (score: Double, x: Int, y: Int, radius: Int)? {
    guard rgb.count == imageBytes else { return nil }
    var work = [Float](repeating: 0, count: 193 * 193)
    return locate(rgb, &work)
  }

  private static func locate(_ rgb: [UInt8], _ work: inout [Float]) -> Mark {
    // Accumulate down columns, then across rows, preserving Float precision
    // and tie order in tee_registration.locate.
    for y in 0..<192 {
      for x in 0..<192 {
        let k = (y * 192 + x) * 3
        let red = Float(rgb[k]) / 255
        let green = Float(rgb[k + 1]) / 255
        let blue = Float(rgb[k + 2]) / 255
        let value = 0.78 * red + 0.22 * blue - 0.48 * max(0, green - red)
        let p = (y + 1) * 193 + x + 1
        work[p] = work[p - 193] + value
      }
    }
    for y in 1...192 {
      for x in 1...192 {
        let p = y * 193 + x
        work[p] += work[p - 1]
      }
    }
    func mean(_ p: Int, _ radius: Int) -> Float {
      let left = p - radius
      let right = p + radius + 1
      let top = -radius * 193
      let bottom = (radius + 1) * 193
      let span = radius * 2 + 1
      let size = work[right + bottom] - work[right + top]
      return (size - work[left + bottom] + work[left + top]) / Float(span * span)
    }
    var best: Mark = (-Double.infinity, 0, 0, 4)
    for r in [4, 6, 8] {
      let ratio = Double(2 * r + 1) / Double(2 * r + 11)
      let area = Float(1 - ratio * ratio)
      for y in 43..<150 {
        for x in 43..<150 {
          let p = y * 193 + x
          let center = mean(p, r)
          let score = Double((center - mean(p, r + 5)) / area + 0.12 * center)
          if score > best.score { best = (score, x, y, r) }
        }
      }
    }
    return best
  }

  /// The anchor search is bounded to [43,149] with a maximum radius of 8.
  /// All 84 probes, including the outermost 5r ring, lie inside the image.
  private static let probes: [[Int]] = [4, 6, 8].map { radius in
    var offsets = [Int]()
    for scale in [0.0, 0.42, 0.82, 1.4, 2.2, 3.55, 5.0] {
      for step in 0..<12 {
        let phi = Double(step) * .pi / 6
        let x = Int((scale * cos(phi) * Double(radius)).rounded(.toNearestOrEven))
        let y = Int((scale * sin(phi) * Double(radius)).rounded(.toNearestOrEven))
        offsets.append(3 * (y * 192 + x))
      }
    }
    return offsets
  }

  fileprivate static func color(_ image: [UInt8], _ k: Int) -> SIMD3<Float> {
    SIMD3(Float(image[k]), Float(image[k + 1]), Float(image[k + 2])) / 255
  }

  private static func average(_ a: SIMD3<Float>) -> Float { (a.x + a.y + a.z) / 3 }

  fileprivate static func distance(_ a: SIMD3<Float>, _ b: SIMD3<Float>) -> Float {
    (abs(a.x - b.x) + abs(a.y - b.y) + abs(a.z - b.z)) / 3
  }

  /// NumPy uses eight partial sums on contiguous groups of 24 or 36 values.
  private static func sum(_ values: UnsafeMutableBufferPointer<Float>, _ count: Int) -> Float {
    var acc = SIMD8<Float>(repeating: 0)
    let n = count - count % 8
    for i in stride(from: 0, to: n, by: 8) {
      for j in 0..<8 { acc[j] += values[i + j] }
    }
    let left = (acc[0] + acc[1]) + (acc[2] + acc[3])
    let right = (acc[4] + acc[5]) + (acc[6] + acc[7])
    var total = left + right
    for i in n..<count { total += values[i] }
    return total
  }

  private static func features(
    _ rgb: [UInt8], _ prior: [UInt8], _ mark: Mark, _ age: Int,
    _ row: Int, _ x: inout [Float]
  ) {
    let offsets = probes[(mark.radius - 4) / 2]
    let center = 3 * (mark.y * 192 + mark.x)
    x[row + 1] = Float(mark.score)
    x[row + 2] = Float(mark.radius) / 8
    x[row + 3] = Float(max(0, 1 - Double(age) / 60))
    withUnsafeTemporaryAllocation(of: Float.self, capacity: 72) { scratch in
      let gray = UnsafeMutableBufferPointer(rebasing: scratch[..<36])
      let delta = UnsafeMutableBufferPointer(rebasing: scratch[36...])
      var core = SIMD3<Float>(repeating: 0)
      for group in 0..<3 {
        let start = group == 0 ? 0 : group == 1 ? 36 : 60
        let count = group == 0 ? 36 : 24
        var mean = SIMD3<Float>(repeating: 0)
        var changed = 0
        for i in 0..<count {
          let k = center + offsets[start + i]
          let c = color(rgb, k)
          mean += c
          gray[i] = average(c)
          delta[i] = distance(c, color(prior, k))
          if delta[i] > 0.08 { changed += 1 }
        }
        mean /= Float(count)
        if group == 0 { core = mean }
        if group == 1 { x[row] = distance(core, mean) }
        let mid = sum(gray, count) / Float(count)
        for i in 0..<count {
          let diff = gray[i] - mid
          gray[i] = diff * diff
        }
        let at = row + 4 + group * 6
        x[at] = average(mean)
        x[at + 1] = mean.x - mean.y
        x[at + 2] = mean.x - mean.z
        x[at + 3] = (sum(gray, count) / Float(count)).squareRoot()
        x[at + 4] = sum(delta, count) / Float(count)
        x[at + 5] = Float(changed) / Float(count)
      }
    }

    var sums = SIMD4<Int32>(repeating: 0)
    var peaks = SIMD4<Int32>(repeating: 0)
    var changed = 0
    for y in 0..<19 {
      for u in 0..<19 {
        let k = ((5 + 10 * y) * 192 + 5 + 10 * u) * 3
        let diff =
          abs(Int32(rgb[k]) - Int32(prior[k]))
          + abs(Int32(rgb[k + 1]) - Int32(prior[k + 1]))
          + abs(Int32(rgb[k + 2]) - Int32(prior[k + 2]))
        let part = (y < 9 ? 0 : 2) + (u < 9 ? 0 : 1)
        sums[part] += diff
        peaks[part] = max(peaks[part], diff)
        if diff >= 69 { changed += 1 }
      }
    }
    x[row + 22] = Float(sums.wrappedSum()) / (765 * 361)
    x[row + 23] = Float(changed) / 361
    x[row + 24] = Float(peaks.max()) / 765
    for part in 0..<4 {
      let count = part == 0 ? 81 : part == 3 ? 100 : 90
      x[row + 25 + 2 * part] = Float(sums[part]) / Float(765 * count)
      x[row + 26 + 2 * part] = Float(peaks[part]) / 765
    }
  }

  @discardableResult
  func update(rgb: [UInt8]) -> Bool {
    guard rgb.count == Self.imageBytes else {
      reset()
      return false
    }
    if index % 10 == 0 {
      let next = Self.locate(rgb, &integral)
      if let last = candidate, min(last.score, next.score) > 0.10,
        abs(last.x - next.x) + abs(last.y - next.y) <= 5
      {
        anchor = next
        anchoredAt = index
      }
      candidate = next
    }
    let row = (index % 17) * 33
    Self.features(rgb, previous ?? rgb, anchor, index - anchoredAt, row, &history)
    previous = rgb
    let count = single ? 1 : Self.offsets.count
    for n in 0..<count {
      let offset = (max(0, index - Self.offsets[n]) % 17) * 33
      for i in 0..<33 { input[33 * n + i] = history[offset + i] }
    }
    if !single {
      for n in 0..<3 {
        let offset = (max(0, index - Self.differences[n]) % 17) * 33
        for i in 0..<33 { input[330 + 33 * n + i] = history[row + i] - history[offset + i] }
      }
    }
    var total = 0.0
    for root in roots {
      var at = root
      while nodes[at].feature != -1 {
        let node = nodes[at]
        at = Double(input[Int(node.feature)]) <= node.value ? at + 1 : Int(node.right)
      }
      total += nodes[at].value
    }
    probability = total / Double(roots.count)
    defer { index += 1 }
    guard probability >= threshold, index - lastAlert >= 38 else { return false }
    lastAlert = index
    return true
  }
}

/// One confirmed address per stream. Discard history on a move, a missing
/// crop or a dropped frame. An alert is evidence for *which window to inspect*.
final class RTXLiveCue {
  private let model: RTXTrigger
  private var last: Double?
  private var address: (x: Double, y: Double)?
  private var count = 0
  private(set) var alert: Double?

  init(model: RTXTrigger) { self.model = model }

  func reset() {
    if count > 0 { model.reset() }
    last = nil
    address = nil
    count = 0
    alert = nil
  }

  @discardableResult
  func observe(at time: Double, x: Double, y: Double, rgb: () -> [UInt8]?) -> Bool {
    guard time.isFinite, x.isFinite, y.isFinite else {
      reset()
      return false
    }
    if let last, !(0.0039...0.0046).contains(time - last) { reset() }
    if let address, hypot(x - address.x, y - address.y) > 3 { reset() }
    guard let frame = rgb(), frame.count == 192 * 192 * 3 else {
      reset()
      return false
    }
    if address == nil { address = (x, y) }
    last = time
    count += 1
    guard model.update(rgb: frame), count >= 17 else { return false }
    alert = time
    return true
  }

  // The positive label spans frames 1 through 5 after contact. Keep the
  // optical departure if compatible. For a short club cover use the earliest
  // compatible time, at most 5 ticks later. Never trim an extended cover.
  func confirmedHint(departure: Double, cover: Double = 0) -> Double {
    guard cover == 0, let alert, alert > departure, alert - departure <= 10.0 / 240.0
    else { return departure }
    return max(departure, alert - 5.0 / 240.0)
  }
}

/// A separate classifier for a pass whose contact window is already known.
/// Inputs are the consecutive 240 Hz images from -7 through +8, inclusive.
struct RTXRegistration {
  private enum ModelError: Error { case invalidClassifier }
  let threshold: Double
  private let mean: [Double]
  private let scale: [Double]
  private let weights: [Double]

  init(directory: URL, view: String) throws {
    guard let position = ["behind", "trail", "lead"].firstIndex(of: view) else {
      throw ModelError.invalidClassifier
    }
    let file = directory.appendingPathComponent("temporal/\(view)-register.bin")
    let data = try Data(contentsOf: file)
    guard data.count == 1008, data.prefix(4).elementsEqual("RTR1".utf8) else {
      throw ModelError.invalidClassifier
    }
    let values: [Double] = try data.withUnsafeBytes { p in
      guard
        UInt32(littleEndian: p.loadUnaligned(fromByteOffset: 4, as: UInt32.self))
          == UInt32(position)
      else { throw ModelError.invalidClassifier }
      return (1...125).map { i in
        Double(
          bitPattern: UInt64(littleEndian: p.loadUnaligned(fromByteOffset: i * 8, as: UInt64.self)))
      }
    }
    guard values.allSatisfy(\.isFinite), values[0] > 0, values[0] <= 1,
      values[42..<83].allSatisfy({ $0 > 0 })
    else { throw ModelError.invalidClassifier }
    threshold = values[0]
    mean = Array(values[1..<42])
    scale = Array(values[42..<83])
    weights = Array(values[83...])
  }

  func probability(pass: [[UInt8]]) -> Double? {
    guard pass.count == 16, pass.allSatisfy({ $0.count == 192 * 192 * 3 }),
      let mark = RTXTrigger.locate(pass[2])
    else { return nil }
    // Match the 41 features in tee_registration.extract. Compare the small
    // disk with an outer ring to separate disappearance from a shadow.
    var disk = [Int]()
    var ring = [Int]()
    let radius = mark.radius
    let limit = 0.87 * Double(radius)
    for dy in -15...15 {
      for dx in -15...15 {
        let d = dx * dx + dy * dy
        let offset = 3 * ((mark.y + dy) * 192 + mark.x + dx)
        if Double(d) <= limit * limit { disk.append(offset) }
        if d > (radius + 3) * (radius + 3), d <= (radius + 7) * (radius + 7) { ring.append(offset) }
      }
    }

    func stats(_ image: [UInt8], _ area: [Int]) -> (SIMD3<Float>, Float, Double) {
      var avg = SIMD3<Float>(repeating: 0)
      var dif: Float = 0
      var changed = 0
      for k in area {
        let c = RTXTrigger.color(image, k)
        let delta = RTXTrigger.distance(c, RTXTrigger.color(pass[2], k))
        avg += c
        dif += delta
        if delta > 0.10 { changed += 1 }
      }
      return (
        avg / Float(area.count), dif / Float(area.count), Double(changed) / Double(area.count)
      )
    }
    var x = [Double](repeating: 0, count: 41)
    var original = SIMD3<Float>(repeating: 0)
    var contrast: Float = 0
    for (i, t) in [2, 5, 6, 7, 8, 9, 10].enumerated() {
      let (center, local, changed) = stats(pass[t], disk)
      let (outer, env, _) = stats(pass[t], ring)
      let color = ((center - outer) * (center - outer)).sum().squareRoot()
      if i == 0 {
        original = center
        contrast = color + 0.05
        continue
      }
      let j = i - 1
      x[j] = Double(local)
      x[j + 6] = Double(env)
      x[j + 12] = Double(local - env)
      x[j + 18] = Double(color / contrast)
      x[j + 24] = changed
      let diff = center - original
      x[j + 30] = Double(max(abs(diff.x), abs(diff.y), abs(diff.z)))
    }
    x[36] = min(x[3], x[4], x[5])
    x[37] = (x[3] + x[4] + x[5]) / 3
    x[38] = min(x[27], x[28], x[29])
    x[39] = min(x[33], x[34], x[35])
    x[40] = max(x[21], x[22], x[23])
    var logit = weights[0]
    for i in 0..<41 { logit += (x[i] - mean[i]) / scale[i] * weights[i + 1] }
    guard logit.isFinite else { return nil }
    return 1 / (1 + exp(-logit))
  }
}
