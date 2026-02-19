import Foundation
import Combine

struct ClubStats {
    let clubType: ClubType
    let averageBallSpeed: Double
    let averageCarryDistance: Double
    let averageLaunchAngle: Double
    let averageSpinRate: Double
    let shotCount: Int
    let bestCarry: Double
    let worstCarry: Double
}

class DataStore: ObservableObject {
    static let shared = DataStore()

    @Published var sessions: [Session] = []

    private let fileName = "sessions.json"

    private var fileURL: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(fileName)
    }

    private init() {
        loadSessions()
    }

    // MARK: - Persistence

    func loadSessions() {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return }
        do {
            let data = try Data(contentsOf: fileURL)
            sessions = try JSONDecoder().decode([Session].self, from: data)
        } catch {
            print("Failed to load sessions: \(error)")
        }
    }

    func saveSessions() {
        do {
            let data = try JSONEncoder().encode(sessions)
            try data.write(to: fileURL, options: .atomic)
        } catch {
            print("Failed to save sessions: \(error)")
        }
    }

    // MARK: - Mutations

    func addSession(_ session: Session) {
        sessions.append(session)
        saveSessions()
    }

    func deleteSession(id: UUID) {
        sessions.removeAll { $0.id == id }
        saveSessions()
    }

    func addShotToSession(sessionId: UUID, shot: ShotData) {
        guard let index = sessions.firstIndex(where: { $0.id == sessionId }) else { return }
        sessions[index].shots.append(shot)
        saveSessions()
    }

    // MARK: - Queries

    func getAllShots() -> [ShotData] {
        sessions.flatMap { $0.shots }
    }

    func getClubStats(clubType: ClubType) -> ClubStats {
        let shots = getAllShots().filter { $0.clubType == clubType }

        guard !shots.isEmpty else {
            return ClubStats(
                clubType: clubType,
                averageBallSpeed: 0,
                averageCarryDistance: 0,
                averageLaunchAngle: 0,
                averageSpinRate: 0,
                shotCount: 0,
                bestCarry: 0,
                worstCarry: 0
            )
        }

        let count = Double(shots.count)
        let carries = shots.map { $0.carryDistance }

        return ClubStats(
            clubType: clubType,
            averageBallSpeed: shots.map { $0.ballSpeed }.reduce(0, +) / count,
            averageCarryDistance: carries.reduce(0, +) / count,
            averageLaunchAngle: shots.map { $0.launchAngle }.reduce(0, +) / count,
            averageSpinRate: shots.map { $0.spinRate }.reduce(0, +) / count,
            shotCount: shots.count,
            bestCarry: carries.max() ?? 0,
            worstCarry: carries.min() ?? 0
        )
    }
}
