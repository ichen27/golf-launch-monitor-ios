import SwiftUI

struct StatsView: View {
    @EnvironmentObject var dataStore: DataStore
    @State private var selectedClub: ClubType = .driver

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 20) {
                    clubSelector

                    let stats = dataStore.getClubStats(clubType: selectedClub)

                    if stats.shotCount > 0 {
                        statCards(stats: stats)
                        dispersionChart
                    } else {
                        emptyState
                    }
                }
                .padding()
            }
            .navigationTitle("Stats")
        }
    }

    // MARK: - Club Selector

    private var clubSelector: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                ForEach(ClubType.allCases, id: \.self) { club in
                    Text(club.rawValue)
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 16)
                        .padding(.vertical, 8)
                        .background(
                            Capsule()
                                .fill(selectedClub == club ? Color.accentColor : Color(.systemGray5))
                        )
                        .foregroundStyle(selectedClub == club ? .white : .primary)
                        .onTapGesture {
                            withAnimation(.easeInOut(duration: 0.2)) {
                                selectedClub = club
                            }
                        }
                }
            }
            .padding(.horizontal, 4)
        }
    }

    // MARK: - Stat Cards

    private func statCards(stats: ClubStats) -> some View {
        LazyVGrid(columns: [
            GridItem(.flexible()),
            GridItem(.flexible())
        ], spacing: 12) {
            StatCard(title: "Avg Carry", value: String(format: "%.1f", stats.averageCarryDistance), unit: "yds")
            StatCard(title: "Avg Ball Speed", value: String(format: "%.1f", stats.averageBallSpeed), unit: "mph")
            StatCard(title: "Avg Launch Angle", value: String(format: "%.1f", stats.averageLaunchAngle), unit: "°")
            StatCard(title: "Avg Spin Rate", value: String(format: "%.0f", stats.averageSpinRate), unit: "rpm")
            StatCard(title: "Best Carry", value: String(format: "%.1f", stats.bestCarry), unit: "yds")
            StatCard(title: "Worst Carry", value: String(format: "%.1f", stats.worstCarry), unit: "yds")
            StatCard(title: "Total Shots", value: "\(stats.shotCount)", unit: "")
        }
    }

    // MARK: - Dispersion Chart

    private var dispersionChart: some View {
        let shots = dataStore.getAllShots().filter { $0.clubType == selectedClub }

        return VStack(alignment: .leading, spacing: 8) {
            Text("Shot Dispersion")
                .font(.headline)

            ShotDispersionCanvas(shots: shots)
                .frame(height: 300)
                .background(
                    RoundedRectangle(cornerRadius: 12)
                        .fill(Color(.systemGray6))
                )
                .clipShape(RoundedRectangle(cornerRadius: 12))
        }
    }

    // MARK: - Empty State

    private var emptyState: some View {
        VStack(spacing: 12) {
            Image(systemName: "chart.bar.xaxis")
                .font(.system(size: 48))
                .foregroundStyle(.secondary)
            Text("No Data")
                .font(.title3.weight(.semibold))
            Text("Hit some shots with your \(selectedClub.rawValue) to see stats here.")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .padding(.top, 60)
    }
}

// MARK: - Stat Card

private struct StatCard: View {
    let title: String
    let value: String
    let unit: String

    var body: some View {
        VStack(spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 2) {
                Text(value)
                    .font(.title2.weight(.bold).monospacedDigit())
                if !unit.isEmpty {
                    Text(unit)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 14)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(Color(.systemGray6))
        )
    }
}

// MARK: - Shot Dispersion Canvas

private struct ShotDispersionCanvas: View {
    let shots: [ShotData]

    var body: some View {
        Canvas { context, size in
            let padding: CGFloat = 32
            let chartWidth = size.width - padding * 2
            let chartHeight = size.height - padding * 2

            // Draw center target line
            let centerX = size.width / 2
            var centerLine = Path()
            centerLine.move(to: CGPoint(x: centerX, y: padding))
            centerLine.addLine(to: CGPoint(x: centerX, y: size.height - padding))
            context.stroke(centerLine, with: .color(.secondary.opacity(0.4)), style: StrokeStyle(lineWidth: 1, dash: [6, 4]))

            // Draw horizontal baseline
            var baseline = Path()
            baseline.move(to: CGPoint(x: padding, y: size.height - padding))
            baseline.addLine(to: CGPoint(x: size.width - padding, y: size.height - padding))
            context.stroke(baseline, with: .color(.secondary.opacity(0.3)), lineWidth: 0.5)

            guard !shots.isEmpty else { return }

            // Compute ranges from shot data
            let carries = shots.map { $0.carryDistance }
            let laterals = shots.map { $0.lateralDeviation }

            let minCarry = (carries.min() ?? 0)
            let maxCarry = (carries.max() ?? 1)
            let carryRange = max(maxCarry - minCarry, 1)

            let maxLateral = max(laterals.map { abs($0) }.max() ?? 1, 1)

            // Draw distance grid lines
            let gridSteps = 4
            for i in 0...gridSteps {
                let fraction = CGFloat(i) / CGFloat(gridSteps)
                let y = size.height - padding - fraction * chartHeight
                let distance = minCarry + Double(fraction) * carryRange

                var gridLine = Path()
                gridLine.move(to: CGPoint(x: padding, y: y))
                gridLine.addLine(to: CGPoint(x: size.width - padding, y: y))
                context.stroke(gridLine, with: .color(.secondary.opacity(0.15)), lineWidth: 0.5)

                let label = Text(String(format: "%.0f", distance))
                    .font(.system(size: 9))
                    .foregroundColor(.secondary)
                context.draw(context.resolve(label), at: CGPoint(x: padding - 4, y: y), anchor: .trailing)
            }

            // Draw axis labels
            let yLabel = Text("Distance (yds)")
                .font(.system(size: 9))
                .foregroundColor(.secondary)
            context.draw(context.resolve(yLabel), at: CGPoint(x: padding - 4, y: padding - 14), anchor: .trailing)

            let leftLabel = Text("L")
                .font(.system(size: 9))
                .foregroundColor(.secondary)
            context.draw(context.resolve(leftLabel), at: CGPoint(x: padding, y: size.height - padding + 14), anchor: .center)

            let rightLabel = Text("R")
                .font(.system(size: 9))
                .foregroundColor(.secondary)
            context.draw(context.resolve(rightLabel), at: CGPoint(x: size.width - padding, y: size.height - padding + 14), anchor: .center)

            // Plot each shot as a dot
            for shot in shots {
                let xNormalized = CGFloat(shot.lateralDeviation / maxLateral) // -1 to 1
                let yNormalized = CGFloat((shot.carryDistance - minCarry) / carryRange) // 0 to 1

                let x = centerX + xNormalized * (chartWidth / 2)
                let y = size.height - padding - yNormalized * chartHeight

                let dotRect = CGRect(x: x - 5, y: y - 5, width: 10, height: 10)
                let dot = Path(ellipseIn: dotRect)
                context.fill(dot, with: .color(.accentColor.opacity(0.7)))
                context.stroke(dot, with: .color(.accentColor), lineWidth: 1)
            }
        }
    }
}

#Preview {
    StatsView()
        .environmentObject(DataStore())
}
