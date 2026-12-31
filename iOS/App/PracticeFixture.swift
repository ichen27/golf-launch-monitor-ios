#if targetEnvironment(simulator)
import Foundation

// Isolated visual sample for UI tests. Never seed or overwrite the device library.
enum PracticeFixture {
  static let enabled = CommandLine.arguments.contains("-practiceDashboardFixture")
  static let golfer: Golfer = {
    var player = Golfer()
    player.name = "Alex Chen"
    player.handicap = "12.4"
    return player
  }()
  static let round = RoundRecord(.range, camera: .swing, golferID: golfer.id)
  static let shots: [PracticeShot] = {
    let now = Date()
    let calendar = Calendar.current
    let dow = (calendar.component(.weekday, from: now) + 5) % 7
    let days = [0, min(2, dow), -7, -5, -2, -13, -11, -21, -19]
    let dispersion = [0, -3, 8, -2, 4, -9, 0, 1, -7, 3, 2, -1, 9, -4, -2, 7, 1, -8, 3, -2]
    var samples = [PracticeShot]()
    for (name, mean) in [("7 iron", 158), ("Driver", 246), ("5 iron", 181), ("PW", 119)] {
      for (i, delta) in dispersion.enumerated() {
        let distance = Double(mean + delta)
        let height = Double(20 + (i * 7) % 11)
        let path = (0...32).map { step -> CGPoint in
          let t = Double(step) / 32
          return CGPoint(x: distance * 0.9144 * t, y: height * 4 * t * (1 - t) * (0.6 + 0.8 * t))
        }
        let day = days[i % days.count]
        let date = calendar.date(byAdding: .day, value: day - dow, to: now)!
        samples.append(PracticeShot(date: date, club: .init(name: name, foam: false),
          yards: distance, range: true, path: path))
      }
    }
    if CommandLine.arguments.contains("-practiceEmpty") { return [] }
    if CommandLine.arguments.contains("-practiceThreeShots") { return Array(samples.prefix(3)) }
    return samples
  }()
}
#endif
