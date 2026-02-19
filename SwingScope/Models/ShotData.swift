import Foundation

struct ShotData: Codable, Identifiable {
    let id: UUID
    let timestamp: Date
    let clubType: ClubType

    /// Ball speed in mph
    let ballSpeed: Double

    /// Club head speed in mph
    let clubHeadSpeed: Double?

    /// Launch angle in degrees
    let launchAngle: Double

    /// Launch direction in degrees (negative = left, positive = right)
    let launchDirection: Double?

    /// Estimated spin rate in rpm
    let spinRate: Double?

    /// Spin axis in degrees
    let spinAxis: Double?

    /// Carry distance in yards
    let carryDistance: Double

    /// Total distance in yards (carry + roll)
    let totalDistance: Double?

    /// Maximum height in yards
    let maxHeight: Double?

    /// Landing angle in degrees
    let landingAngle: Double?

    /// Lateral deviation in yards (negative = left, positive = right)
    var lateralDeviation: Double {
        guard let launchDirection else { return 0 }
        return carryDistance * tan(launchDirection * .pi / 180)
    }

    /// Smash factor: ratio of ball speed to club head speed
    var smashFactor: Double? {
        guard let clubHeadSpeed, clubHeadSpeed > 0 else { return nil }
        return ballSpeed / clubHeadSpeed
    }

    init(
        id: UUID = UUID(),
        timestamp: Date = Date(),
        clubType: ClubType,
        ballSpeed: Double,
        clubHeadSpeed: Double? = nil,
        launchAngle: Double,
        launchDirection: Double? = nil,
        spinRate: Double? = nil,
        spinAxis: Double? = nil,
        carryDistance: Double,
        totalDistance: Double? = nil,
        maxHeight: Double? = nil,
        landingAngle: Double? = nil
    ) {
        self.id = id
        self.timestamp = timestamp
        self.clubType = clubType
        self.ballSpeed = ballSpeed
        self.clubHeadSpeed = clubHeadSpeed
        self.launchAngle = launchAngle
        self.launchDirection = launchDirection
        self.spinRate = spinRate
        self.spinAxis = spinAxis
        self.carryDistance = carryDistance
        self.totalDistance = totalDistance
        self.maxHeight = maxHeight
        self.landingAngle = landingAngle
    }
}
