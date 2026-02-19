import SwiftUI

struct SessionHistoryView: View {
    @EnvironmentObject var dataStore: DataStore

    var body: some View {
        NavigationStack {
            Group {
                if dataStore.sessions.isEmpty {
                    emptyState
                } else {
                    sessionList
                }
            }
            .navigationTitle("History")
        }
    }

    // MARK: - Empty State

    private var emptyState: some View {
        ContentUnavailableView(
            "No Sessions Yet",
            systemImage: "clock.arrow.circlepath",
            description: Text("Your shot sessions will appear here after you start tracking.")
        )
    }

    // MARK: - Session List

    private var sessionList: some View {
        List {
            ForEach(groupedSessions, id: \.key) { date, sessions in
                Section(header: Text(date, style: .date)) {
                    ForEach(sessions) { session in
                        NavigationLink(value: session) {
                            SessionRow(session: session)
                        }
                    }
                    .onDelete { offsets in
                        deleteSessions(from: sessions, at: offsets)
                    }
                }
            }
        }
        .navigationDestination(for: Session.self) { session in
            SessionDetailView(session: session)
        }
    }

    // MARK: - Grouping

    private var groupedSessions: [(key: Date, value: [Session])] {
        let calendar = Calendar.current
        let grouped = Dictionary(grouping: dataStore.sessions) { session in
            calendar.startOfDay(for: session.date)
        }
        return grouped.sorted { $0.key > $1.key }
    }

    // MARK: - Delete

    private func deleteSessions(from sessions: [Session], at offsets: IndexSet) {
        for index in offsets {
            dataStore.deleteSession(id: sessions[index].id)
        }
    }
}

// MARK: - Session Row

private struct SessionRow: View {
    let session: Session

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(session.date, format: .dateTime.hour().minute())
                    .font(.headline)
                Spacer()
                Text("\(session.totalShots) shots")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }

            HStack {
                if let location = session.location {
                    Label(location, systemImage: "location.fill")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Spacer()
                }

                if !session.shots.isEmpty {
                    Text("Avg Carry: \(averageCarry, specifier: "%.0f") yds")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 2)
    }

    private var averageCarry: Double {
        guard !session.shots.isEmpty else { return 0 }
        let total = session.shots.reduce(0.0) { $0 + $1.carryDistance }
        return total / Double(session.shots.count)
    }
}

// MARK: - Session Detail View

private struct SessionDetailView: View {
    let session: Session

    var body: some View {
        List(session.shots, id: \.timestamp) { shot in
            ShotRow(shot: shot)
        }
        .navigationTitle(session.date, format: .dateTime.month().day().year())
    }
}

// MARK: - Shot Row

private struct ShotRow: View {
    let shot: ShotData

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: clubIcon)
                .font(.title2)
                .frame(width: 36, height: 36)
                .foregroundStyle(.accent)

            VStack(alignment: .leading, spacing: 2) {
                Text(shot.clubType.displayName)
                    .font(.headline)
                Text(shot.timestamp, format: .dateTime.hour().minute().second())
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }

            Spacer()

            VStack(alignment: .trailing, spacing: 2) {
                Text("\(shot.ballSpeed, specifier: "%.0f") mph")
                    .font(.subheadline)
                HStack(spacing: 8) {
                    Text("\(shot.carryDistance, specifier: "%.0f") yds")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text("\(shot.launchAngle, specifier: "%.1f")°")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 2)
    }

    private var clubIcon: String {
        switch shot.clubType.displayName.lowercased() {
        case let name where name.contains("driver"):
            return "figure.golf"
        case let name where name.contains("wood"):
            return "figure.golf"
        case let name where name.contains("iron"):
            return "hockey.puck.fill"
        case let name where name.contains("wedge"):
            return "arrow.up.right"
        case let name where name.contains("putter"):
            return "target"
        default:
            return "figure.golf"
        }
    }
}

#Preview {
    SessionHistoryView()
        .environmentObject(DataStore())
}
