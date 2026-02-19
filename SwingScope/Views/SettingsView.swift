import SwiftUI

struct SettingsView: View {
    @AppStorage("useAudioDetection") private var useAudioDetection = true
    @AppStorage("detectionSensitivity") private var detectionSensitivity = 5.0
    @AppStorage("distanceUnit") private var distanceUnit = "yards"
    @AppStorage("speedUnit") private var speedUnit = "mph"
    @AppStorage("playerName") private var playerName = ""
    @AppStorage("playerHandicap") private var playerHandicap = ""

    @State private var showDeleteConfirmation = false
    @State private var showShareSheet = false
    @State private var exportURL: URL?

    var body: some View {
        NavigationStack {
            Form {
                cameraSection
                unitsSection
                playerProfileSection
                dataSection
                aboutSection
            }
            .navigationTitle("Settings")
        }
        .alert("Delete All Data", isPresented: $showDeleteConfirmation) {
            Button("Delete", role: .destructive) {
                deleteAllData()
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Are you sure you want to delete all recorded sessions? This cannot be undone.")
        }
        .sheet(isPresented: $showShareSheet) {
            if let url = exportURL {
                ShareSheet(activityItems: [url])
            }
        }
    }

    // MARK: - Sections

    private var cameraSection: some View {
        Section("Camera Settings") {
            Toggle("Audio-Based Impact Detection", isOn: $useAudioDetection)

            VStack(alignment: .leading) {
                Text("Detection Sensitivity: \(Int(detectionSensitivity))")
                Slider(value: $detectionSensitivity, in: 1...10, step: 1)
            }

            HStack {
                Text("Frame Rate")
                Spacer()
                Text("240 fps")
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var unitsSection: some View {
        Section("Units") {
            Picker("Distance", selection: $distanceUnit) {
                Text("Yards").tag("yards")
                Text("Meters").tag("meters")
            }

            Picker("Speed", selection: $speedUnit) {
                Text("mph").tag("mph")
                Text("kph").tag("kph")
            }
        }
    }

    private var playerProfileSection: some View {
        Section("Player Profile") {
            TextField("Name", text: $playerName)

            TextField("Handicap", text: $playerHandicap)
                .keyboardType(.decimalPad)
        }
    }

    private var dataSection: some View {
        Section("Data") {
            Button("Export All Data") {
                exportData()
            }

            Button("Delete All Data", role: .destructive) {
                showDeleteConfirmation = true
            }
        }
    }

    private var aboutSection: some View {
        Section("About") {
            HStack {
                Text("Version")
                Spacer()
                Text(appVersion)
                    .foregroundStyle(.secondary)
            }

            Text("SwingScope uses your device's high-speed camera to analyze golf ball launch conditions including speed, angle, and spin.")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    // MARK: - Helpers

    private var appVersion: String {
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
        let build = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"
        return "\(version) (\(build))"
    }

    private func exportData() {
        let fileManager = FileManager.default
        let tempURL = fileManager.temporaryDirectory.appendingPathComponent("swingscope_data.json")

        // Placeholder: replace with actual data export
        let placeholder: [String: Any] = ["sessions": [], "exportDate": ISO8601DateFormatter().string(from: Date())]
        if let data = try? JSONSerialization.data(withJSONObject: placeholder, options: .prettyPrinted) {
            try? data.write(to: tempURL)
            exportURL = tempURL
            showShareSheet = true
        }
    }

    private func deleteAllData() {
        // Placeholder: replace with actual data deletion
    }
}

// MARK: - Share Sheet

private struct ShareSheet: UIViewControllerRepresentable {
    let activityItems: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: activityItems, applicationActivities: nil)
    }

    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}

#Preview {
    SettingsView()
}
