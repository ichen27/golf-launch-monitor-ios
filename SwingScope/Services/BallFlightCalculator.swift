import Foundation

// MARK: - Supporting Types

enum ClubType: String, CaseIterable {
    case driver
    case wood3
    case wood5
    case hybrid
    case iron3
    case iron4
    case iron5
    case iron6
    case iron7
    case iron8
    case iron9
    case pitchingWedge
    case gapWedge
    case sandWedge
    case lobWedge
    case putter
}

struct ShotData {
    let carryDistanceYards: Double
    let totalDistanceYards: Double
    let maxHeightYards: Double
    let landingAngleDeg: Double
    let spinRateRPM: Double
    let ballSpeedMPH: Double
    let launchAngleDeg: Double
    let clubType: ClubType
    let clubHeadSpeedMPH: Double?
    let launchDirectionDeg: Double?
    let hangTimeSeconds: Double
    let peakHeightFeet: Double
}

// MARK: - Ball Flight Calculator

struct BallFlightCalculator {

    // MARK: - Physics Constants

    private static let gravity: Double = 32.174                // ft/s^2
    private static let seaLevelAirDensity: Double = 0.0023769  // slugs/ft^3 (standard atmosphere)
    private static let golfBallMass: Double = 0.09922          // slugs (1.620 oz = 45.93g)
    private static let golfBallDiameter: Double = 0.1396       // ft (1.68 inches)
    private static let golfBallRadius: Double = 0.0698         // ft
    private static let golfBallArea: Double = 0.01531          // ft^2 (pi * r^2)
    private static let dragCoefficient: Double = 0.25          // Cd for dimpled golf ball
    private static let liftCoefficientScale: Double = 0.00012  // tuned for realistic Magnus lift
    private static let timestep: Double = 0.001                // seconds (1ms for accuracy)

    // MARK: - Air Density

    /// Compute air density adjusted for altitude using barometric formula.
    /// altitude is in feet above sea level.
    private static func airDensity(altitudeFeet: Double) -> Double {
        // Standard atmosphere: density decreases ~3% per 1000ft
        // Using exponential approximation: rho = rho0 * exp(-altitude / scaleHeight)
        // Scale height for density ~ 29,000 ft
        let scaleHeight: Double = 29_000.0
        return seaLevelAirDensity * exp(-altitudeFeet / scaleHeight)
    }

    // MARK: - Spin Decay

    /// Spin rate decays over time due to aerodynamic torque.
    /// Returns spin in rad/s at a given time.
    private static func spinAtTime(initialSpinRadPerSec: Double, time: Double) -> Double {
        // Spin decays roughly exponentially with a time constant ~8-10 seconds
        let spinDecayConstant: Double = 9.0
        return initialSpinRadPerSec * exp(-time / spinDecayConstant)
    }

    // MARK: - Trajectory Simulation

    /// Runs a full trajectory simulation and returns key results.
    /// Returns (carryDistanceFt, maxHeightFt, landingAngleDeg, hangTimeS)
    private static func simulateTrajectory(
        ballSpeedMPH: Double,
        launchAngleDeg: Double,
        spinRateRPM: Double,
        altitudeFeet: Double = 0
    ) -> (carryFt: Double, maxHeightFt: Double, landingAngleDeg: Double, hangTime: Double) {

        let rho = airDensity(altitudeFeet: altitudeFeet)

        // Convert inputs to simulation units (ft, ft/s, rad/s)
        let ballSpeedFtPerSec = ballSpeedMPH * 5280.0 / 3600.0
        let launchAngleRad = launchAngleDeg * .pi / 180.0
        let spinRadPerSec = spinRateRPM * 2.0 * .pi / 60.0

        // Initial velocity components
        var vx = ballSpeedFtPerSec * cos(launchAngleRad)
        var vy = ballSpeedFtPerSec * sin(launchAngleRad)

        // Position
        var x: Double = 0.0
        var y: Double = 0.0

        var maxHeight: Double = 0.0
        var time: Double = 0.0

        let dt = timestep
        let maxTime: Double = 30.0 // safety cap

        // Previous y for landing detection
        var prevY: Double = 0.0
        var prevVx: Double = vx
        var prevVy: Double = vy

        // Simulation loop
        while time < maxTime {
            prevY = y
            prevVx = vx
            prevVy = vy

            let speed = sqrt(vx * vx + vy * vy)
            guard speed > 0 else { break }

            // Current spin (with decay)
            let currentSpin = spinAtTime(initialSpinRadPerSec: spinRadPerSec, time: time)

            // Drag force magnitude: F_drag = 0.5 * Cd * rho * A * v^2
            let dragMag = 0.5 * dragCoefficient * rho * golfBallArea * speed * speed

            // Drag acceleration (opposes velocity)
            let ax_drag = -dragMag * (vx / speed) / golfBallMass
            let ay_drag = -dragMag * (vy / speed) / golfBallMass

            // Magnus (lift) force: backspin creates upward lift
            // Spin parameter: S = (omega * r) / v
            let spinParam = (currentSpin * golfBallRadius) / speed

            // Lift coefficient scales with spin parameter
            // Cl ~ liftCoefficientScale * spinRPM (empirical fit for golf balls)
            let currentSpinRPM = currentSpin * 60.0 / (2.0 * .pi)
            let liftCoeff = liftCoefficientScale * currentSpinRPM

            // Lift force magnitude: F_lift = 0.5 * Cl * rho * A * v^2
            let liftMag = 0.5 * liftCoeff * rho * golfBallArea * speed * speed

            // Lift direction: perpendicular to velocity, upward for backspin
            // For 2D: lift acts perpendicular to velocity vector
            // Unit perpendicular (pointing "up" relative to velocity): (-vy/speed, vx/speed)
            let ax_lift = liftMag * (-vy / speed) / golfBallMass
            let ay_lift = liftMag * (vx / speed) / golfBallMass

            // Total acceleration
            let ax = ax_drag + ax_lift
            let ay = -gravity + ay_drag + ay_lift

            // Euler integration
            vx += ax * dt
            vy += ay * dt
            x += vx * dt
            y += vy * dt

            time += dt

            if y > maxHeight {
                maxHeight = y
            }

            // Ball has landed (crossed y=0 after being airborne)
            if y <= 0 && time > 0.1 {
                // Interpolate to find exact landing point
                let fraction = prevY / (prevY - y)
                x -= vx * dt * (1.0 - fraction)
                let landVx = prevVx + (vx - prevVx) * fraction
                let landVy = prevVy + (vy - prevVy) * fraction
                time -= dt * (1.0 - fraction)

                // Landing angle (angle of descent, positive value)
                let landingAngle = atan2(-landVy, landVx) * 180.0 / .pi

                return (carryFt: x, maxHeightFt: maxHeight, landingAngleDeg: landingAngle, hangTime: time)
            }
        }

        // Fallback if ball never lands (shouldn't happen with normal inputs)
        let landingAngle = atan2(-vy, vx) * 180.0 / .pi
        return (carryFt: x, maxHeightFt: maxHeight, landingAngleDeg: max(landingAngle, 0), hangTime: time)
    }

    // MARK: - Public API

    /// Calculate carry distance in yards.
    static func calculateCarryDistance(
        ballSpeedMPH: Double,
        launchAngleDeg: Double,
        spinRateRPM: Double,
        altitude: Double = 0
    ) -> Double {
        let result = simulateTrajectory(
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            spinRateRPM: spinRateRPM,
            altitudeFeet: altitude
        )
        return result.carryFt / 3.0
    }

    /// Calculate maximum height of the ball flight in yards.
    static func calculateMaxHeight(
        ballSpeedMPH: Double,
        launchAngleDeg: Double,
        spinRateRPM: Double
    ) -> Double {
        let result = simulateTrajectory(
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            spinRateRPM: spinRateRPM
        )
        return result.maxHeightFt / 3.0
    }

    /// Calculate the angle of descent at landing in degrees.
    static func calculateLandingAngle(
        ballSpeedMPH: Double,
        launchAngleDeg: Double,
        spinRateRPM: Double
    ) -> Double {
        let result = simulateTrajectory(
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            spinRateRPM: spinRateRPM
        )
        return result.landingAngleDeg
    }

    /// Estimate total distance (carry + roll) in yards.
    /// Roll depends on landing angle and ball speed — steeper landing = less roll.
    static func calculateTotalDistance(
        carryDistance: Double,
        ballSpeedMPH: Double,
        landingAngle: Double
    ) -> Double {
        // Roll model: steeper angle = less roll, higher speed = more roll
        // Typical roll is 5-15% of carry for irons, 10-25% for driver
        //
        // Roll factor decreases with landing angle:
        //   - 25 deg landing -> ~20% roll
        //   - 35 deg landing -> ~12% roll
        //   - 45 deg landing -> ~5% roll
        //   - 50+ deg landing -> ~2% roll
        //
        // Also factor in ball speed (faster = more energy to roll)
        let clampedAngle = max(15.0, min(landingAngle, 60.0))

        // Base roll percentage from landing angle (empirical fit)
        let rollPercent: Double
        if clampedAngle < 30 {
            rollPercent = 0.30 - (clampedAngle - 15.0) * 0.01
        } else if clampedAngle < 45 {
            rollPercent = 0.15 - (clampedAngle - 30.0) * 0.0067
        } else {
            rollPercent = 0.05 - (clampedAngle - 45.0) * 0.002
        }

        // Speed factor: normalize around 150 mph ball speed
        let speedFactor = min(ballSpeedMPH / 150.0, 1.3)

        let rollDistance = carryDistance * max(rollPercent, 0.01) * speedFactor
        return carryDistance + rollDistance
    }

    /// Estimate spin rate (RPM) based on ball speed and club type.
    /// Uses lookup data from TrackMan averages.
    static func estimateSpinRate(ballSpeedMPH: Double, clubType: ClubType) -> Double {
        // Base spin rates at reference ball speeds (TrackMan PGA Tour averages)
        // Format: (referenceSpeed, baseSpinRPM, spinSpeedSlope)
        // Slope: how spin changes per mph of ball speed
        let params: (refSpeed: Double, baseSpin: Double, slope: Double) = {
            switch clubType {
            case .driver:
                return (167, 2686, -5.0)           // Low spin, decreases slightly with speed
            case .wood3:
                return (158, 3655, -4.0)
            case .wood5:
                return (152, 4350, -3.0)
            case .hybrid:
                return (146, 4437, -2.0)
            case .iron3:
                return (142, 4630, 0.0)
            case .iron4:
                return (137, 4836, 5.0)
            case .iron5:
                return (132, 5361, 8.0)
            case .iron6:
                return (127, 6231, 12.0)
            case .iron7:
                return (120, 7097, 18.0)            // Mid irons: higher spin
            case .iron8:
                return (115, 7998, 22.0)
            case .iron9:
                return (109, 8647, 28.0)
            case .pitchingWedge:
                return (102, 9316, 35.0)
            case .gapWedge:
                return (97, 10000, 40.0)
            case .sandWedge:
                return (91, 10700, 45.0)            // High spin wedges
            case .lobWedge:
                return (83, 11400, 50.0)
            case .putter:
                return (30, 200, 0.0)               // Putters: minimal backspin
            }
        }()

        // Adjust spin based on difference from reference speed
        let speedDelta = ballSpeedMPH - params.refSpeed
        let estimatedSpin = params.baseSpin + speedDelta * params.slope

        // Clamp to reasonable range
        return max(200, min(estimatedSpin, 14000))
    }

    /// Calculate a complete shot with all metrics.
    static func calculateFullShot(
        ballSpeedMPH: Double,
        launchAngleDeg: Double,
        clubHeadSpeedMPH: Double? = nil,
        clubType: ClubType,
        launchDirectionDeg: Double? = nil
    ) -> ShotData {
        let spinRate = estimateSpinRate(ballSpeedMPH: ballSpeedMPH, clubType: clubType)

        let trajectory = simulateTrajectory(
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            spinRateRPM: spinRate
        )

        let carryYards = trajectory.carryFt / 3.0
        let maxHeightYards = trajectory.maxHeightFt / 3.0
        let landingAngle = trajectory.landingAngleDeg

        let totalDistance = calculateTotalDistance(
            carryDistance: carryYards,
            ballSpeedMPH: ballSpeedMPH,
            landingAngle: landingAngle
        )

        return ShotData(
            carryDistanceYards: carryYards,
            totalDistanceYards: totalDistance,
            maxHeightYards: maxHeightYards,
            landingAngleDeg: landingAngle,
            spinRateRPM: spinRate,
            ballSpeedMPH: ballSpeedMPH,
            launchAngleDeg: launchAngleDeg,
            clubType: clubType,
            clubHeadSpeedMPH: clubHeadSpeedMPH,
            launchDirectionDeg: launchDirectionDeg,
            hangTimeSeconds: trajectory.hangTime,
            peakHeightFeet: trajectory.maxHeightFt
        )
    }
}
