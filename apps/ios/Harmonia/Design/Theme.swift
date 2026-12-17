import SwiftUI

extension Color {
    init(hex: UInt32, opacity: Double = 1.0) {
        let red = Double((hex >> 16) & 0xFF) / 255.0
        let green = Double((hex >> 8) & 0xFF) / 255.0
        let blue = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: red, green: green, blue: blue, opacity: opacity)
    }

    static let abyss = Color(hex: 0x06141B)
    static let harbour = Color(hex: 0x0B2029)
    static let shoal = Color(hex: 0x12313C)
    static let shell = Color(hex: 0xF4EDDF)
    static let fog = Color(hex: 0x8FA9B0)
    static let lantern = Color(hex: 0xF3C969)
    static let coral = Color(hex: 0xFF7E6B)
    static let tidal = Color(hex: 0x62E0CF)
    static let violet = Color(hex: 0xB8A1FF)
    static let danger = Color(hex: 0xFF6B7A)
    static let hairline = Color(hex: 0xF4EDDF, opacity: 0.09)
    static let softFill = Color(hex: 0xF4EDDF, opacity: 0.06)
}

/// Harmonia type ramp: Syne for display, Manrope for interface text.
enum HF {
    static func display(_ size: CGFloat) -> Font {
        .custom("Syne-Bold", size: size, relativeTo: .title)
    }

    static func displayHeavy(_ size: CGFloat) -> Font {
        .custom("Syne-ExtraBold", size: size, relativeTo: .largeTitle)
    }

    static func displayFixed(_ size: CGFloat) -> Font {
        .custom("Syne-ExtraBold", size: size)
    }

    static func body(_ size: CGFloat = 15) -> Font {
        .custom("Manrope-Regular", size: size, relativeTo: .body)
    }

    static func medium(_ size: CGFloat = 15) -> Font {
        .custom("Manrope-Medium", size: size, relativeTo: .body)
    }

    static func semibold(_ size: CGFloat = 15) -> Font {
        .custom("Manrope-SemiBold", size: size, relativeTo: .body)
    }

    static func bold(_ size: CGFloat = 15) -> Font {
        .custom("Manrope-Bold", size: size, relativeTo: .body)
    }

    static func caption(_ size: CGFloat = 12) -> Font {
        .custom("Manrope-SemiBold", size: size, relativeTo: .caption)
    }
}

struct PaletteStops {
    let a: Color
    let b: Color
    let c: Color
}

extension VisualizerPalette {
    var stops: PaletteStops {
        switch self {
        case .lantern:
            return PaletteStops(a: Color(hex: 0xF3C969), b: Color(hex: 0xFF9B6B), c: Color(hex: 0xF4EDDF))
        case .tidal:
            return PaletteStops(a: Color(hex: 0x62E0CF), b: Color(hex: 0x4AA8C9), c: Color(hex: 0xDCFFF8))
        case .orchid:
            return PaletteStops(a: Color(hex: 0xB8A1FF), b: Color(hex: 0xF09AE0), c: Color(hex: 0xFFE8FA))
        case .coral:
            return PaletteStops(a: Color(hex: 0xFF7E6B), b: Color(hex: 0xFFB56B), c: Color(hex: 0xFFE7D6))
        case .mono:
            return PaletteStops(a: Color(hex: 0xF4EDDF), b: Color(hex: 0xA9B9BE), c: Color(hex: 0x6D7F85))
        }
    }
}

enum ThemeMetrics {
    static let screenPadding: CGFloat = 20
    static let sectionGap: CGFloat = 28
    static let rowMinHeight: CGFloat = 56
    static let tapTarget: CGFloat = 44
}
