import Foundation

struct Session: Codable, Identifiable {
    let id: UUID
    let date: Date
    var location: String?
    var shots: [ShotData]
    var notes: String?

    var totalShots: Int {
        shots.count
    }

    var averageBallSpeed: Double? {
        guard !shots.isEmpty else { return nil }
        return shots.reduce(0.0) { $0 + $1.ballSpeed } / Double(shots.count)
    }

    var averageCarryDistance: Double? {
        guard !shots.isEmpty else { return nil }
        return shots.reduce(0.0) { $0 + $1.carryDistance } / Double(shots.count)
    }

    var shotsByClub: [ClubType: [ShotData]] {
        Dictionary(grouping: shots, by: \.clubType)
    }

    init(
        id: UUID = UUID(),
        date: Date = Date(),
        location: String? = nil,
        shots: [ShotData] = [],
        notes: String? = nil
    ) {
        self.id = id
        self.date = date
        self.location = location
        self.shots = shots
        self.notes = notes
    }
}
