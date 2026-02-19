import Foundation

enum ClubType: String, CaseIterable, Codable, Identifiable {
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
    case pw
    case gw
    case sw
    case lw
    case putter

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .driver: return "Driver"
        case .wood3: return "3 Wood"
        case .wood5: return "5 Wood"
        case .hybrid: return "Hybrid"
        case .iron3: return "3 Iron"
        case .iron4: return "4 Iron"
        case .iron5: return "5 Iron"
        case .iron6: return "6 Iron"
        case .iron7: return "7 Iron"
        case .iron8: return "8 Iron"
        case .iron9: return "9 Iron"
        case .pw: return "Pitching Wedge"
        case .gw: return "Gap Wedge"
        case .sw: return "Sand Wedge"
        case .lw: return "Lob Wedge"
        case .putter: return "Putter"
        }
    }

    /// Typical loft angle in degrees
    var typicalLoft: Double {
        switch self {
        case .driver: return 10.5
        case .wood3: return 15.0
        case .wood5: return 18.0
        case .hybrid: return 21.0
        case .iron3: return 21.0
        case .iron4: return 24.0
        case .iron5: return 27.0
        case .iron6: return 30.0
        case .iron7: return 34.0
        case .iron8: return 38.0
        case .iron9: return 42.0
        case .pw: return 46.0
        case .gw: return 50.0
        case .sw: return 56.0
        case .lw: return 60.0
        case .putter: return 3.5
        }
    }

    /// SF Symbol icon name
    var iconName: String {
        switch self {
        case .driver: return "figure.golf"
        case .wood3, .wood5: return "arrow.up.right.circle"
        case .hybrid: return "arrow.up.right.circle.fill"
        case .iron3, .iron4, .iron5: return "lineweight"
        case .iron6, .iron7, .iron8, .iron9: return "line.diagonal"
        case .pw, .gw, .sw, .lw: return "arrow.up.to.line"
        case .putter: return "circle.bottomhalf.filled"
        }
    }
}
