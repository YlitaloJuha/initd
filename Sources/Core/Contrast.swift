import Foundation

/// WCAG 2.x contrast and hue arithmetic on sRGB hex values, so colour rules can be tested rather than eyeballed.
enum Contrast {
    /// Relative luminance, 0 (black) to 1 (white).
    static func luminance(_ rgb: UInt32) -> Double {
        func channel(_ shift: UInt32) -> Double {
            let c = Double((rgb >> shift) & 0xFF) / 255
            return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    /// The contrast ratio between two colours, 1 to 21. Order does not matter.
    static func ratio(_ a: UInt32, _ b: UInt32) -> Double {
        let (la, lb) = (luminance(a), luminance(b))
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    /// HSV hue in degrees, 0 ..< 360. Greys report 0.
    static func hue(_ rgb: UInt32) -> Double {
        let r = Double((rgb >> 16) & 0xFF) / 255, g = Double((rgb >> 8) & 0xFF) / 255, b = Double(rgb & 0xFF) / 255
        let high = max(r, g, b), span = high - min(r, g, b)
        guard span > 0 else { return 0 }
        let sector: Double
        if high == r {
            sector = (g - b) / span
        } else if high == g {
            sector = (b - r) / span + 2
        } else {
            sector = (r - g) / span + 4
        }
        let degrees = sector * 60
        return degrees < 0 ? degrees + 360 : degrees
    }

    /// HSV saturation, 0 (grey) to 1.
    static func saturation(_ rgb: UInt32) -> Double {
        let r = Double((rgb >> 16) & 0xFF), g = Double((rgb >> 8) & 0xFF), b = Double(rgb & 0xFF)
        let high = max(r, g, b)
        return high == 0 ? 0 : (high - min(r, g, b)) / high
    }

    /// The shorter way round the colour wheel between two hues, 0 to 180 degrees.
    static func hueDistance(_ a: UInt32, _ b: UInt32) -> Double {
        let d = abs(hue(a) - hue(b)).truncatingRemainder(dividingBy: 360)
        return min(d, 360 - d)
    }
}
