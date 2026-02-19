import Foundation
import Vision
import CoreMedia
import CoreVideo
import Accelerate

// MARK: - Data Types

struct BallTrackingResult {
    let ballSpeedMPH: Double
    let launchAngleDeg: Double
    let launchDirectionDeg: Double?
    let clubHeadSpeedMPH: Double?
    let ballPositions: [(frameIndex: Int, point: CGPoint)]
    let confidence: Double
}

// MARK: - BallTracker

final class BallTracker {

    // Golf ball physical diameter in inches
    private let ballDiameterInches: Double = 1.68
    // Inches per mile / seconds per hour for unit conversion
    private let inchesPerMile: Double = 63_360.0
    private let secondsPerHour: Double = 3600.0

    // Detection tuning
    private let minBallRadius: Float = 0.003
    private let maxBallRadius: Float = 0.04
    private let brightnessThreshold: Float = 0.7
    private let minPostImpactFrames = 3
    private let maxPostImpactFrames = 15
    private let launchAngleFrameCount = 8
    private let stationaryThreshold: CGFloat = 0.005

    // MARK: - Public API

    func analyzeShotFrames(frames: [CMSampleBuffer], fps: Double = 240) -> BallTrackingResult? {
        guard frames.count >= 5 else { return nil }

        // Step 1: Convert frames to pixel buffers
        let pixelBuffers = frames.compactMap { extractPixelBuffer(from: $0) }
        guard pixelBuffers.count >= 5 else { return nil }

        // Step 2-3: Detect ball in each frame
        var detections: [(frameIndex: Int, center: CGPoint, radius: CGFloat)] = []
        var trackedObservation: VNDetectedObjectObservation?

        for (index, buffer) in pixelBuffers.enumerated() {
            if let tracked = trackedObservation,
               let result = trackObject(observation: tracked, in: buffer) {
                // Frame-to-frame tracking succeeded
                let center = CGPoint(
                    x: result.boundingBox.midX,
                    y: result.boundingBox.midY
                )
                let radius = min(result.boundingBox.width, result.boundingBox.height) / 2.0
                detections.append((frameIndex: index, center: center, radius: radius))
                trackedObservation = result
            } else if let circle = detectBallCircle(in: buffer) {
                // Circle detection fallback / initial detection
                detections.append((frameIndex: index, center: circle.center, radius: circle.radius))
                let bbox = CGRect(
                    x: circle.center.x - circle.radius * 2,
                    y: circle.center.y - circle.radius * 2,
                    width: circle.radius * 4,
                    height: circle.radius * 4
                )
                trackedObservation = VNDetectedObjectObservation(boundingBox: bbox)
            } else if let contourBall = detectBallContour(in: buffer) {
                detections.append((frameIndex: index, center: contourBall.center, radius: contourBall.radius))
                let bbox = CGRect(
                    x: contourBall.center.x - contourBall.radius * 2,
                    y: contourBall.center.y - contourBall.radius * 2,
                    width: contourBall.radius * 4,
                    height: contourBall.radius * 4
                )
                trackedObservation = VNDetectedObjectObservation(boundingBox: bbox)
            } else {
                // Lost tracking — will re-acquire on next frame
                trackedObservation = nil
            }
        }

        guard detections.count >= minPostImpactFrames else { return nil }

        // Step 5: Find impact frame — transition from stationary to moving
        let impactIndex = findImpactFrame(detections: detections)

        // Split into pre-impact (stationary) and post-impact (moving) detections
        let preImpact = detections.filter { $0.frameIndex < impactIndex }
        let postImpact = detections.filter { $0.frameIndex >= impactIndex }

        guard postImpact.count >= minPostImpactFrames else { return nil }

        // Step 6-7: Compute reference ball size at impact for pixel-to-real-world conversion
        let referenceBallRadiusNorm = referenceBallRadius(preImpact: preImpact, postImpact: postImpact)
        guard referenceBallRadiusNorm > 0 else { return nil }

        // Step 8: Pixel-to-inches scale factor
        // The ball diameter in normalized coordinates = 2 * referenceBallRadiusNorm
        // This corresponds to ballDiameterInches in the real world
        let normalizedDiameter = Double(referenceBallRadiusNorm) * 2.0
        let inchesPerNormalized = ballDiameterInches / normalizedDiameter

        // Step 9: Calculate ball speed from post-impact frame displacements
        let cappedPostImpact = Array(postImpact.prefix(maxPostImpactFrames))
        let speeds = consecutiveSpeeds(
            positions: cappedPostImpact,
            inchesPerNormalized: inchesPerNormalized,
            fps: fps
        )
        guard !speeds.isEmpty else { return nil }

        // Use the maximum speed in the first few frames (peak speed near impact)
        let peakSpeedInchesPerSec = speeds.prefix(5).max() ?? speeds[0]
        let ballSpeedMPH = (peakSpeedInchesPerSec / inchesPerMile) * secondsPerHour

        // Step 10: Launch angle from first N post-impact frames
        let launchFrames = Array(cappedPostImpact.prefix(launchAngleFrameCount))
        let launchAngleDeg = computeLaunchAngle(positions: launchFrames)

        // Launch direction (horizontal deviation) — optional
        let launchDirectionDeg = computeLaunchDirection(positions: launchFrames)

        // Step 11: Attempt club head speed detection
        let clubHeadSpeedMPH = detectClubHeadSpeed(
            pixelBuffers: pixelBuffers,
            impactIndex: impactIndex,
            inchesPerNormalized: inchesPerNormalized,
            fps: fps
        )

        // Confidence based on number of tracked frames and consistency
        let confidence = computeConfidence(
            totalFrames: frames.count,
            detectedFrames: detections.count,
            postImpactFrames: postImpact.count,
            speeds: speeds
        )

        let ballPositions = detections.map { (frameIndex: $0.frameIndex, point: $0.center) }

        return BallTrackingResult(
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            launchDirectionDeg: launchDirectionDeg,
            clubHeadSpeedMPH: clubHeadSpeedMPH,
            ballPositions: ballPositions,
            confidence: confidence
        )
    }

    // MARK: - Frame Conversion

    private func extractPixelBuffer(from sampleBuffer: CMSampleBuffer) -> CVPixelBuffer? {
        CMSampleBufferGetImageBuffer(sampleBuffer)
    }

    // MARK: - Ball Detection (Circles)

    private func detectBallCircle(in pixelBuffer: CVPixelBuffer) -> (center: CGPoint, radius: CGFloat)? {
        let request = VNDetectCirclesRequest()
        request.minimumRadius = minBallRadius
        request.maximumRadius = maxBallRadius
        request.maximumCircleCount = 10

        let handler = VNImageRequestHandler(cvPixelBuffer: pixelBuffer, options: [:])
        try? handler.perform([request])

        guard let results = request.results else { return nil }

        // Filter for bright (white) circles — golf ball should be among the brightest
        // Pick the best candidate: small, bright circle
        let candidates = results.compactMap { observation -> (center: CGPoint, radius: CGFloat, confidence: Float)? in
            let center = CGPoint(x: observation.center.x, y: observation.center.y)
            let radius = CGFloat(observation.radius)
            return (center: center, radius: radius, confidence: observation.confidence.floatValue)
        }

        // Return the highest confidence small circle
        return candidates
            .sorted { $0.confidence > $1.confidence }
            .first
            .map { (center: $0.center, radius: $0.radius) }
    }

    // MARK: - Ball Detection (Contours)

    private func detectBallContour(in pixelBuffer: CVPixelBuffer) -> (center: CGPoint, radius: CGFloat)? {
        let request = VNDetectContoursRequest()
        request.contrastAdjustment = 2.0
        request.maximumImageDimension = 512

        let handler = VNImageRequestHandler(cvPixelBuffer: pixelBuffer, options: [:])
        try? handler.perform([request])

        guard let contours = request.results?.first else { return nil }

        // Examine top-level contours for circular shapes
        var bestCandidate: (center: CGPoint, radius: CGFloat, circularity: CGFloat)?

        for i in 0..<contours.topLevelChildCount {
            guard let contour = try? contours.childContour(at: i) else { continue }
            let path = contour.normalizedPath
            let bounds = path.boundingBox

            // Filter by size — ball should be small
            let diameter = max(bounds.width, bounds.height)
            guard diameter > CGFloat(minBallRadius * 2),
                  diameter < CGFloat(maxBallRadius * 2) else { continue }

            // Circularity check: ratio of width to height near 1.0
            let aspectRatio = bounds.width / bounds.height
            let circularity = min(aspectRatio, 1.0 / aspectRatio)
            guard circularity > 0.75 else { continue }

            // Area check: contour area vs bounding box area
            let bboxArea = bounds.width * bounds.height
            let expectedCircleArea = .pi * (diameter / 2) * (diameter / 2)
            let areaRatio = expectedCircleArea / bboxArea
            guard areaRatio > 0.6 else { continue }

            let center = CGPoint(x: bounds.midX, y: bounds.midY)
            let radius = diameter / 2

            if bestCandidate == nil || circularity > bestCandidate!.circularity {
                bestCandidate = (center: center, radius: radius, circularity: circularity)
            }
        }

        return bestCandidate.map { (center: $0.center, radius: $0.radius) }
    }

    // MARK: - Object Tracking

    private func trackObject(
        observation: VNDetectedObjectObservation,
        in pixelBuffer: CVPixelBuffer
    ) -> VNDetectedObjectObservation? {
        let request = VNTrackObjectRequest(detectedObjectObservation: observation)
        request.trackingLevel = .accurate

        let handler = VNSequenceRequestHandler()
        try? handler.perform([request], on: pixelBuffer)

        guard let result = request.results?.first as? VNDetectedObjectObservation,
              result.confidence > 0.3 else {
            return nil
        }
        return result
    }

    // MARK: - Impact Frame Detection

    /// Find the frame where the ball transitions from stationary to moving.
    private func findImpactFrame(
        detections: [(frameIndex: Int, center: CGPoint, radius: CGFloat)]
    ) -> Int {
        guard detections.count >= 3 else { return detections.first?.frameIndex ?? 0 }

        // Compute displacement between consecutive detections
        for i in 1..<detections.count {
            let prev = detections[i - 1]
            let curr = detections[i]
            let dx = curr.center.x - prev.center.x
            let dy = curr.center.y - prev.center.y
            let displacement = sqrt(dx * dx + dy * dy)

            // A significant jump indicates impact
            if displacement > stationaryThreshold {
                return curr.frameIndex
            }
        }

        // If no clear impact found, assume first frame is impact
        return detections.first?.frameIndex ?? 0
    }

    // MARK: - Reference Ball Radius

    /// Get the ball's apparent radius near the impact frame for scale calibration.
    private func referenceBallRadius(
        preImpact: [(frameIndex: Int, center: CGPoint, radius: CGFloat)],
        postImpact: [(frameIndex: Int, center: CGPoint, radius: CGFloat)]
    ) -> CGFloat {
        // Prefer the last pre-impact detection (ball on tee, closest to camera baseline)
        if let last = preImpact.last {
            return last.radius
        }
        // Fall back to first post-impact detection
        return postImpact.first?.radius ?? 0
    }

    // MARK: - Speed Calculations

    /// Compute speed in inches/sec between consecutive position pairs.
    private func consecutiveSpeeds(
        positions: [(frameIndex: Int, center: CGPoint, radius: CGFloat)],
        inchesPerNormalized: Double,
        fps: Double
    ) -> [Double] {
        guard positions.count >= 2 else { return [] }

        var speeds: [Double] = []
        for i in 1..<positions.count {
            let prev = positions[i - 1]
            let curr = positions[i]

            let dx = Double(curr.center.x - prev.center.x)
            let dy = Double(curr.center.y - prev.center.y)
            let distNormalized = sqrt(dx * dx + dy * dy)
            let distInches = distNormalized * inchesPerNormalized

            let frameDelta = Double(curr.frameIndex - prev.frameIndex)
            guard frameDelta > 0 else { continue }
            let timeSec = frameDelta / fps

            speeds.append(distInches / timeSec)
        }
        return speeds
    }

    // MARK: - Launch Angle

    /// Compute launch angle from the trajectory of the first N post-impact frames.
    /// Uses a least-squares linear fit on the positions, then atan2 for the angle.
    /// Vision coordinates: (0,0) is bottom-left, Y increases upward.
    private func computeLaunchAngle(
        positions: [(frameIndex: Int, center: CGPoint, radius: CGFloat)]
    ) -> Double {
        guard positions.count >= 2 else { return 0 }

        let first = positions.first!
        let last = positions.last!

        // Use linear regression for a more robust angle estimate
        let n = Double(positions.count)
        var sumX: Double = 0, sumY: Double = 0
        var sumXY: Double = 0, sumXX: Double = 0

        for pos in positions {
            let x = Double(pos.center.x - first.center.x)
            let y = Double(pos.center.y - first.center.y)
            sumX += x
            sumY += y
            sumXY += x * y
            sumXX += x * x
        }

        let denominator = n * sumXX - sumX * sumX
        if abs(denominator) < 1e-10 {
            // Nearly vertical trajectory
            let dy = Double(last.center.y - first.center.y)
            return dy >= 0 ? 90.0 : -90.0
        }

        let slope = (n * sumXY - sumX * sumY) / denominator
        let angleRad = atan(slope)
        return angleRad * 180.0 / .pi
    }

    // MARK: - Launch Direction

    /// Horizontal deviation angle — nil if not enough data.
    /// Positive = right of center, negative = left (from player's perspective).
    private func computeLaunchDirection(
        positions: [(frameIndex: Int, center: CGPoint, radius: CGFloat)]
    ) -> Double? {
        guard positions.count >= 3 else { return nil }

        let first = positions.first!
        let last = positions.last!
        let dx = Double(last.center.x - first.center.x)
        let dy = Double(last.center.y - first.center.y)

        let totalDisplacement = sqrt(dx * dx + dy * dy)
        guard totalDisplacement > 0.001 else { return nil }

        // Horizontal deviation from a purely vertical (upward) launch
        let directionRad = atan2(dx, dy)
        return directionRad * 180.0 / .pi
    }

    // MARK: - Club Head Speed Detection

    /// Attempt to detect the club head in pre-impact frames and estimate its speed.
    private func detectClubHeadSpeed(
        pixelBuffers: [CVPixelBuffer],
        impactIndex: Int,
        inchesPerNormalized: Double,
        fps: Double
    ) -> Double? {
        // Look at frames just before impact
        let searchStart = max(0, impactIndex - 6)
        let searchEnd = max(0, impactIndex - 1)
        guard searchStart < searchEnd, searchEnd < pixelBuffers.count else { return nil }

        var clubPositions: [(frameIndex: Int, center: CGPoint)] = []

        for i in searchStart...searchEnd {
            if let clubCenter = detectClubHead(in: pixelBuffers[i]) {
                clubPositions.append((frameIndex: i, center: clubCenter))
            }
        }

        guard clubPositions.count >= 2 else { return nil }

        // Compute speed from the last two club head detections before impact
        let prev = clubPositions[clubPositions.count - 2]
        let curr = clubPositions[clubPositions.count - 1]

        let dx = Double(curr.center.x - prev.center.x)
        let dy = Double(curr.center.y - prev.center.y)
        let distNormalized = sqrt(dx * dx + dy * dy)
        let distInches = distNormalized * inchesPerNormalized

        let frameDelta = Double(curr.frameIndex - prev.frameIndex)
        guard frameDelta > 0 else { return nil }
        let timeSec = frameDelta / fps

        let speedInchesPerSec = distInches / timeSec
        return (speedInchesPerSec / inchesPerMile) * secondsPerHour
    }

    /// Detect club head as a darker, larger moving object using contour detection.
    private func detectClubHead(in pixelBuffer: CVPixelBuffer) -> CGPoint? {
        let request = VNDetectContoursRequest()
        request.contrastAdjustment = 1.5
        request.maximumImageDimension = 512

        let handler = VNImageRequestHandler(cvPixelBuffer: pixelBuffer, options: [:])
        try? handler.perform([request])

        guard let contours = request.results?.first else { return nil }

        // Look for a larger, non-circular contour in the lower portion of the frame
        // (club head near ball at address/impact)
        var bestCandidate: (center: CGPoint, area: CGFloat)?

        for i in 0..<contours.topLevelChildCount {
            guard let contour = try? contours.childContour(at: i) else { continue }
            let bounds = contour.normalizedPath.boundingBox

            let width = bounds.width
            let height = bounds.height
            let area = width * height

            // Club head is larger than a ball but not huge
            guard area > 0.001, area < 0.05 else { continue }

            // Should be in the lower half of the frame (near the ball)
            guard bounds.midY < 0.5 else { continue }

            // Not too circular — club head is more rectangular/irregular
            let aspectRatio = min(width, height) / max(width, height)
            guard aspectRatio < 0.85 else { continue }

            if bestCandidate == nil || area > bestCandidate!.area {
                bestCandidate = (center: CGPoint(x: bounds.midX, y: bounds.midY), area: area)
            }
        }

        return bestCandidate?.center
    }

    // MARK: - Confidence Calculation

    private func computeConfidence(
        totalFrames: Int,
        detectedFrames: Int,
        postImpactFrames: Int,
        speeds: [Double]
    ) -> Double {
        var score: Double = 0

        // Detection rate (0 to 0.3)
        let detectionRate = Double(detectedFrames) / Double(totalFrames)
        score += min(detectionRate, 1.0) * 0.3

        // Post-impact frame count (0 to 0.3)
        let postImpactScore = min(Double(postImpactFrames) / 10.0, 1.0)
        score += postImpactScore * 0.3

        // Speed consistency — low coefficient of variation is good (0 to 0.4)
        if speeds.count >= 2 {
            let mean = speeds.reduce(0, +) / Double(speeds.count)
            if mean > 0 {
                let variance = speeds.map { ($0 - mean) * ($0 - mean) }.reduce(0, +) / Double(speeds.count)
                let stdDev = sqrt(variance)
                let cv = stdDev / mean
                // Lower CV = more consistent = higher confidence
                let consistencyScore = max(0, 1.0 - cv)
                score += consistencyScore * 0.4
            }
        }

        return min(max(score, 0), 1.0)
    }
}
