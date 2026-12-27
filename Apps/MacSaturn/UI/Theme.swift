import SwiftUI

/// Dark grey, a sandy planet, and the coloured buttons of the pads that weren't sold in America.
enum Theme {
    static let green = Color(red: 0.22, green: 0.72, blue: 0.42)
    static let yellow = Color(red: 0.98, green: 0.78, blue: 0.22)
    static let blue = Color(red: 0.25, green: 0.48, blue: 0.95)
    static let sand = Color(red: 0.93, green: 0.76, blue: 0.52)
    static let grey = Color(red: 0.25, green: 0.26, blue: 0.29)
    static let night = Color(red: 0.055, green: 0.06, blue: 0.075)
    /// The bottom row's three, in order.
    static let buttons = [green, yellow, blue]
}
