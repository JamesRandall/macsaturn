// Draws the app icon's layers:  swiftc Tools/icon/draw.swift -o build/draw-icon && build/draw-icon
// (Apps/MacSaturn/Resources/AppIcon.icon/icon.json puts them together.)
import AppKit

let out = URL(fileURLWithPath: "Apps/MacSaturn/Resources/AppIcon.icon/Assets")
let size = 1024.0
func layer(_ name: String, _ draw: (CGContext) -> Void) {
    let c = CGContext(data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    draw(c)
    try! NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: out.appendingPathComponent(name + ".png"))
}
func colour(_ r: Double, _ g: Double, _ b: Double, _ a: Double = 1) -> CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
func circle(_ c: CGContext, _ p: CGPoint, _ r: Double) { c.addEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)) }
func shade(_ c: CGContext, _ a: CGColor, _ b: CGColor, from: CGPoint, to: CGPoint) {
    c.drawLinearGradient(CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB)!, colors: [a, b] as CFArray, locations: [0, 1])!, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
}
let world = CGPoint(x: 512, y: 590), radius = 236.0, lean = 0.26

/// Half of the rings: the half behind the world, or the half in front.
func rings(_ c: CGContext, front: Bool) {
    c.translateBy(x: world.x, y: world.y); c.rotate(by: lean); c.scaleBy(x: 1, y: 0.29)
    c.clip(to: CGRect(x: -900, y: front ? -900 : 0, width: 1800, height: 900))
    let bands: [(Double, Double, CGColor)] = [(300, 26, colour(0.62, 0.47, 0.33)), (342, 46, colour(0.93, 0.76, 0.54)), (396, 50, colour(1, 0.90, 0.72)), (452, 30, colour(0.78, 0.62, 0.46))]
    for (r, wide, k) in bands { c.setStrokeColor(k); c.setLineWidth(wide); c.strokeEllipse(in: CGRect(x: -r, y: -r, width: r * 2, height: r * 2)) }
}
layer("back") { c in rings(c, front: false) }

// A sandy world, its bands leaning as its rings do.
layer("world") { c in
    circle(c, world, radius); c.clip()
    c.saveGState()
    c.translateBy(x: world.x, y: world.y); c.rotate(by: lean)
    let bands: [(Double, CGColor)] = [(52, colour(0.96, 0.82, 0.58)), (38, colour(0.86, 0.64, 0.41)), (66, colour(0.98, 0.86, 0.64)), (44, colour(0.80, 0.55, 0.34)), (72, colour(0.95, 0.79, 0.54)), (40, colour(0.84, 0.61, 0.39)), (60, colour(0.93, 0.75, 0.50)), (120, colour(0.76, 0.52, 0.33))]
    var y = radius + 8
    for (tall, k) in bands { c.setFillColor(k); c.fill(CGRect(x: -300, y: y - tall, width: 600, height: tall + 1)); y -= tall }
    c.restoreGState()
    // The light's from the top left.
    let space = CGColorSpace(name: CGColorSpace.sRGB)!, lit = CGPoint(x: world.x - 95, y: world.y + 105)
    c.drawRadialGradient(CGGradient(colorsSpace: space, colors: [colour(1, 1, 0.9, 0.35), colour(0.2, 0.08, 0.05, 0), colour(0.10, 0.04, 0.05, 0.88)] as CFArray, locations: [0, 0.42, 1])!, startCenter: lit, startRadius: 0, endCenter: lit, endRadius: radius * 1.72, options: [.drawsAfterEndLocation])
}
layer("front") { c in rings(c, front: true) }

// The pad's three buttons, in a curve below.
layer("buttons") { c in
    let k: [((Double, Double, Double), (Double, Double, Double))] = [((0.30, 0.84, 0.46), (0.02, 0.42, 0.20)), ((1, 0.84, 0.30), (0.78, 0.48, 0.02)), ((0.36, 0.58, 1), (0.05, 0.18, 0.62))]
    for i in 0..<3 {
        let p = CGPoint(x: 512 + Double(i - 1) * 226, y: 196 + abs(Double(i - 1)) * 34), r = 84.0
        c.saveGState()
        circle(c, p, r); c.clip()
        shade(c, colour(k[i].0.0, k[i].0.1, k[i].0.2), colour(k[i].1.0, k[i].1.1, k[i].1.2), from: CGPoint(x: p.x - 30, y: p.y + r), to: CGPoint(x: p.x + 30, y: p.y - r))
        c.restoreGState()
        c.saveGState()
        circle(c, p, r); c.clip()
        c.setStrokeColor(colour(1, 1, 1, 0.28)); c.setLineWidth(10); circle(c, CGPoint(x: p.x, y: p.y - 6), r); c.strokePath()
        c.restoreGState()
    }
}
