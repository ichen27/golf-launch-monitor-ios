import SwiftUI
import AVFoundation

// MARK: - Camera Preview

struct CameraPreviewView: UIViewRepresentable {
    let session: AVCaptureSession

    func makeUIView(context: Context) -> UIView {
        let view = UIView(frame: .zero)
        let previewLayer = AVCaptureVideoPreviewLayer(session: session)
        previewLayer.videoGravity = .resizeAspectFill
        view.layer.addSublayer(previewLayer)
        return view
    }

    func updateUIView(_ uiView: UIView, context: Context) {
        if let layer = uiView.layer.sublayers?.first as? AVCaptureVideoPreviewLayer {
            DispatchQueue.main.async {
                layer.frame = uiView.bounds
            }
        }
    }
}

// MARK: - Capture View

struct CaptureView: View {
    @StateObject private var cameraService = CameraService()
    @EnvironmentObject var dataStore: DataStore

    @State private var selectedClub: ClubType = .driver
    @State private var lastShot: ShotData?
    @State private var status: CaptureStatus = .ready
    @State private var isSessionActive = false

    private let ballTracker = BallTracker()
    private let flightCalculator = BallFlightCalculator()

    enum CaptureStatus {
        case ready, analyzing, detected

        var text: String {
            switch self {
            case .ready: return "Ready — Swing when ready"
            case .analyzing: return "Analyzing..."
            case .detected: return "Shot detected!"
            }
        }

        var color: Color {
            switch self {
            case .ready: return .green
            case .analyzing: return .orange
            case .detected: return .blue
            }
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            cameraPreview
            clubSelector
            statusIndicator
            if let shot = lastShot {
                shotResultCard(shot)
            }
            Spacer()
            sessionButton
        }
        .background(Color(.systemBackground))
        .onAppear {
            cameraService.requestCameraPermission()
            cameraService.setupCamera()
            cameraService.onFramesCaptured = handleFramesCaptured
        }
        .onDisappear {
            if isSessionActive {
                cameraService.stopCapture()
            }
        }
    }

    // MARK: - Camera Preview

    private var cameraPreview: some View {
        CameraPreviewView(session: cameraService.captureSession)
            .frame(height: 300)
            .clipped()
            .overlay(
                Group {
                    if !cameraService.isReady {
                        Color.black.opacity(0.7)
                            .overlay(
                                ProgressView("Setting up camera...")
                                    .foregroundColor(.white)
                            )
                    }
                }
            )
    }

    // MARK: - Club Selector

    private var clubSelector: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                ForEach(ClubType.allCases, id: \.self) { club in
                    Text(club.rawValue)
                        .font(.subheadline)
                        .fontWeight(selectedClub == club ? .bold : .regular)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(
                            Capsule()
                                .fill(selectedClub == club ? Color.green : Color(.systemGray5))
                        )
                        .foregroundColor(selectedClub == club ? .white : .primary)
                        .onTapGesture {
                            selectedClub = club
                        }
                }
            }
            .padding(.horizontal)
        }
        .padding(.vertical, 12)
    }

    // MARK: - Status Indicator

    private var statusIndicator: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(status.color)
                .frame(width: 10, height: 10)
            Text(status.text)
                .font(.subheadline)
                .fontWeight(.medium)
        }
        .padding(.vertical, 10)
    }

    // MARK: - Shot Result Card

    private func shotResultCard(_ shot: ShotData) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Last Shot")
                .font(.headline)

            LazyVGrid(columns: [
                GridItem(.flexible()),
                GridItem(.flexible())
            ], spacing: 14) {
                statCell(title: "Ball Speed", value: String(format: "%.1f", shot.ballSpeedMPH), unit: "mph")
                statCell(title: "Launch Angle", value: String(format: "%.1f", shot.launchAngleDeg), unit: "°")
                statCell(title: "Carry Distance", value: String(format: "%.0f", shot.carryDistanceYards), unit: "yds")
                statCell(title: "Spin Rate", value: String(format: "%.0f", shot.spinRateRPM), unit: "rpm")
            }
        }
        .padding()
        .background(
            RoundedRectangle(cornerRadius: 14)
                .fill(Color(.secondarySystemBackground))
        )
        .padding(.horizontal)
    }

    private func statCell(title: String, value: String, unit: String) -> some View {
        VStack(spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundColor(.secondary)
            HStack(alignment: .firstTextBaseline, spacing: 2) {
                Text(value)
                    .font(.title2)
                    .fontWeight(.bold)
                Text(unit)
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(Color(.systemBackground))
        )
    }

    // MARK: - Session Button

    private var sessionButton: some View {
        Button {
            toggleSession()
        } label: {
            Text(isSessionActive ? "Stop Session" : "Start Session")
                .font(.headline)
                .foregroundColor(.white)
                .frame(maxWidth: .infinity)
                .padding()
                .background(
                    RoundedRectangle(cornerRadius: 14)
                        .fill(isSessionActive ? Color.red : Color.green)
                )
        }
        .disabled(!cameraService.isReady)
        .opacity(cameraService.isReady ? 1.0 : 0.5)
        .padding(.horizontal)
        .padding(.bottom, 20)
    }

    // MARK: - Actions

    private func toggleSession() {
        if isSessionActive {
            cameraService.stopCapture()
            isSessionActive = false
            status = .ready
        } else {
            cameraService.startCapture()
            isSessionActive = true
            status = .ready
        }
    }

    private func handleFramesCaptured(_ frames: [CMSampleBuffer]) {
        status = .analyzing

        DispatchQueue.global(qos: .userInitiated).async {
            let trackingResult = ballTracker.analyzeShotFrames(frames)
            let shotData = flightCalculator.calculateFullShot(
                ballSpeedMPH: trackingResult.ballSpeedMPH,
                launchAngleDeg: trackingResult.launchAngleDeg,
                clubType: selectedClub
            )

            DispatchQueue.main.async {
                lastShot = shotData
                status = .detected
                dataStore.addShot(shotData)

                DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                    if status == .detected {
                        status = .ready
                    }
                }
            }
        }
    }
}

#Preview {
    CaptureView()
        .environmentObject(DataStore())
}
