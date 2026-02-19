import AVFoundation
import CoreMotion
import Combine

final class CameraService: NSObject, ObservableObject {

    // MARK: - Published State

    @Published var isCapturing = false
    @Published var isReady = false

    // MARK: - Capture Pipeline

    let captureSession = AVCaptureSession()
    private let videoOutput = AVCaptureVideoDataOutput()
    private let sessionQueue = DispatchQueue(label: "com.swingscope.camera.session")
    private let outputQueue = DispatchQueue(label: "com.swingscope.camera.output")

    // MARK: - Circular Frame Buffer

    /// Stores the last 120 frames (~0.5s at 240fps).
    private var frameBuffer: [CMSampleBuffer] = []
    private let frameBufferCapacity = 120

    // MARK: - Impact Detection

    var onFramesCaptured: (([CMSampleBuffer]) -> Void)?
    private var impactDetected = false
    private let motionManager = CMMotionManager()
    private var postImpactFrames: [CMSampleBuffer] = []
    private var postImpactFrameCount = 0
    private let preImpactFrameCount = 30
    private let postImpactFrameTarget = 90
    private let accelerationThreshold: Double = 8.0  // g-force spike threshold

    // MARK: - Audio-Based Impact Detection (Alternative)

    private var audioEngine: AVAudioEngine?
    private var useAudioDetection = false

    // MARK: - Setup

    func requestCameraPermission() async -> Bool {
        let status = AVCaptureDevice.authorizationStatus(for: .video)
        switch status {
        case .authorized:
            return true
        case .notDetermined:
            return await AVCaptureDevice.requestAccess(for: .video)
        default:
            return false
        }
    }

    func setupCamera() {
        sessionQueue.async { [weak self] in
            self?.configureCaptureSession()
        }
    }

    private func configureCaptureSession() {
        captureSession.beginConfiguration()
        defer { captureSession.commitConfiguration() }

        captureSession.sessionPreset = .inputPriority

        // Back wide-angle camera
        guard let camera = AVCaptureDevice.default(
            .builtInWideAngleCamera, for: .video, position: .back
        ) else {
            print("[CameraService] No back wide-angle camera available")
            return
        }

        // Add input
        guard let input = try? AVCaptureDeviceInput(device: camera),
              captureSession.canAddInput(input) else {
            print("[CameraService] Cannot add camera input")
            return
        }
        captureSession.addInput(input)

        // Configure 240fps format
        configure240fps(for: camera)

        // Configure video data output
        videoOutput.alwaysDiscardsLateVideoFrames = false
        videoOutput.videoSettings = [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
        ]
        videoOutput.setSampleBufferDelegate(self, queue: outputQueue)

        guard captureSession.canAddOutput(videoOutput) else {
            print("[CameraService] Cannot add video output")
            return
        }
        captureSession.addOutput(videoOutput)

        DispatchQueue.main.async { [weak self] in
            self?.isReady = true
        }
    }

    private func configure240fps(for device: AVCaptureDevice) {
        var bestFormat: AVCaptureDevice.Format?
        var bestRange: AVFrameRateRange?

        for format in device.formats {
            let desc = format.formatDescription
            let dims = CMVideoFormatDescriptionGetDimensions(desc)
            let mediaSubType = CMFormatDescriptionGetMediaSubType(desc)

            // Prefer full-range 420 biplanar
            guard mediaSubType == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange else {
                continue
            }

            for range in format.videoSupportedFrameRateRanges where range.maxFrameRate >= 240 {
                // Pick the highest resolution among 240fps-capable formats
                if bestFormat == nil ||
                    dims.width > CMVideoFormatDescriptionGetDimensions(
                        bestFormat!.formatDescription
                    ).width {
                    bestFormat = format
                    bestRange = range
                }
            }
        }

        guard let format = bestFormat, let range = bestRange else {
            print("[CameraService] No 240fps format found — falling back to default")
            return
        }

        do {
            try device.lockForConfiguration()

            device.activeFormat = format

            // Lock to 240fps
            let frameDuration = CMTime(value: 1, timescale: 240)
            device.activeVideoMinFrameDuration = frameDuration
            device.activeVideoMaxFrameDuration = frameDuration

            // Fast exposure to reduce motion blur
            if device.isExposureModeSupported(.custom) {
                // Target ~1/2000s exposure for sharp ball capture
                let shortExposure = CMTime(value: 1, timescale: 2000)
                let clampedExposure = max(
                    device.activeFormat.minExposureDuration,
                    min(shortExposure, device.activeFormat.maxExposureDuration)
                )
                device.setExposureModeCustom(
                    duration: clampedExposure,
                    iso: AVCaptureDevice.currentISO,
                    completionHandler: nil
                )
            } else if device.isExposureModeSupported(.continuousAutoExposure) {
                device.exposureMode = .continuousAutoExposure
            }

            device.unlockForConfiguration()

            let dims = CMVideoFormatDescriptionGetDimensions(format.formatDescription)
            print("[CameraService] Configured: \(dims.width)x\(dims.height) @ \(range.maxFrameRate)fps")
        } catch {
            print("[CameraService] Failed to configure device: \(error)")
        }
    }

    // MARK: - Capture Control

    func startCapture() {
        sessionQueue.async { [weak self] in
            guard let self, !self.captureSession.isRunning else { return }
            self.frameBuffer.removeAll(keepingCapacity: true)
            self.impactDetected = false
            self.postImpactFrames.removeAll()
            self.postImpactFrameCount = 0
            self.captureSession.startRunning()
            self.startImpactDetection()
            DispatchQueue.main.async {
                self.isCapturing = true
            }
        }
    }

    func stopCapture() {
        sessionQueue.async { [weak self] in
            guard let self, self.captureSession.isRunning else { return }
            self.captureSession.stopRunning()
            self.stopImpactDetection()
            DispatchQueue.main.async {
                self.isCapturing = false
            }
        }
    }

    // MARK: - Circular Buffer

    private func appendToBuffer(_ sampleBuffer: CMSampleBuffer) {
        frameBuffer.append(sampleBuffer)
        if frameBuffer.count > frameBufferCapacity {
            frameBuffer.removeFirst(frameBuffer.count - frameBufferCapacity)
        }
    }

    // MARK: - Accelerometer Impact Detection

    private func startImpactDetection() {
        if useAudioDetection {
            startAudioImpactDetection()
            return
        }
        guard motionManager.isAccelerometerAvailable else {
            print("[CameraService] Accelerometer not available")
            return
        }
        motionManager.accelerometerUpdateInterval = 1.0 / 500.0  // 500Hz sampling
        motionManager.startAccelerometerUpdates(to: .main) { [weak self] data, error in
            guard let self, let data, !self.impactDetected else { return }
            let magnitude = sqrt(
                data.acceleration.x * data.acceleration.x +
                data.acceleration.y * data.acceleration.y +
                data.acceleration.z * data.acceleration.z
            )
            if magnitude > self.accelerationThreshold {
                self.triggerImpactCapture()
            }
        }
    }

    private func stopImpactDetection() {
        motionManager.stopAccelerometerUpdates()
        stopAudioImpactDetection()
    }

    private func triggerImpactCapture() {
        guard !impactDetected else { return }
        impactDetected = true
        print("[CameraService] Impact detected — capturing frames")

        // Grab pre-impact frames from buffer
        let preFrames = Array(frameBuffer.suffix(preImpactFrameCount))
        postImpactFrames = preFrames
        postImpactFrameCount = 0
    }

    // MARK: - Audio-Based Impact Detection (Alternative)

    func enableAudioImpactDetection() {
        useAudioDetection = true
    }

    private func startAudioImpactDetection() {
        let engine = AVAudioEngine()
        let inputNode = engine.inputNode
        let format = inputNode.outputFormat(forBus: 0)

        inputNode.installTap(onBus: 0, bufferSize: 512, format: format) {
            [weak self] buffer, _ in
            guard let self, !self.impactDetected else { return }

            let channelData = buffer.floatChannelData?[0]
            let frameLength = Int(buffer.frameLength)
            guard let samples = channelData, frameLength > 0 else { return }

            // Detect sharp transient: high peak-to-RMS ratio
            var peak: Float = 0
            var sumSquares: Float = 0
            for i in 0..<frameLength {
                let sample = abs(samples[i])
                peak = max(peak, sample)
                sumSquares += samples[i] * samples[i]
            }
            let rms = sqrt(sumSquares / Float(frameLength))
            let crestFactor = rms > 0.0001 ? peak / rms : 0

            // Golf impact: loud transient with high crest factor
            if peak > 0.3 && crestFactor > 6.0 {
                DispatchQueue.main.async {
                    self.triggerImpactCapture()
                }
            }
        }

        do {
            try engine.start()
            audioEngine = engine
        } catch {
            print("[CameraService] Audio engine failed to start: \(error)")
        }
    }

    private func stopAudioImpactDetection() {
        audioEngine?.inputNode.removeTap(onBus: 0)
        audioEngine?.stop()
        audioEngine = nil
    }
}

// MARK: - AVCaptureVideoDataOutputSampleBufferDelegate

extension CameraService: AVCaptureVideoDataOutputSampleBufferDelegate {

    func captureOutput(
        _ output: AVCaptureOutput,
        didOutput sampleBuffer: CMSampleBuffer,
        from connection: AVCaptureConnection
    ) {
        if impactDetected {
            // Collecting post-impact frames
            postImpactFrames.append(sampleBuffer)
            postImpactFrameCount += 1

            if postImpactFrameCount >= postImpactFrameTarget {
                let capturedFrames = postImpactFrames
                impactDetected = false
                postImpactFrames.removeAll()
                postImpactFrameCount = 0

                DispatchQueue.main.async { [weak self] in
                    self?.onFramesCaptured?(capturedFrames)
                }
            }
        } else {
            appendToBuffer(sampleBuffer)
        }
    }

    func captureOutput(
        _ output: AVCaptureOutput,
        didDrop sampleBuffer: CMSampleBuffer,
        from connection: AVCaptureConnection
    ) {
        print("[CameraService] Dropped frame")
    }
}
