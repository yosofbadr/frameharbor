#!/usr/bin/env swift
//
// Draws the FrameHarbor icon and writes every size the app and the Raycast
// extension need. Run from the repo root:
//
//   scripts/make-icon.swift
//
// The icon is drawn in code so it stays editable without a design file.

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let space = CGColorSpace(name: CGColorSpace.sRGB)!

func rgb(_ hex: UInt32, alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
}

/// A wave band that fills everything below a sine crest.
func wave(in body: CGRect, crest: CGFloat, amplitude: CGFloat, cycles: CGFloat, phase: CGFloat) -> CGPath {
    let path = CGMutablePath()
    path.move(to: CGPoint(x: body.minX, y: body.minY))
    for step in 0...160 {
        let t = CGFloat(step) / 160
        let y = body.minY + crest + amplitude * sin(t * cycles * 2 * .pi + phase)
        path.addLine(to: CGPoint(x: body.minX + t * body.width, y: y))
    }
    path.addLine(to: CGPoint(x: body.maxX, y: body.minY))
    path.closeSubpath()
    return path
}

/// Draws the icon on a square canvas. `inset` is the margin around the rounded
/// body: macOS icons keep one (and a shadow), the Raycast icon is nearly full bleed.
func render(canvas: Int, inset: CGFloat, shadow: Bool) -> CGImage {
    let size = CGFloat(canvas)
    let context = CGContext(
        data: nil, width: canvas, height: canvas, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high

    let body = CGRect(x: 0, y: 0, width: size, height: size).insetBy(dx: size * inset, dy: size * inset)
    let radius = body.width * 0.225
    let shape = CGPath(roundedRect: body, cornerWidth: radius, cornerHeight: radius, transform: nil)

    if shadow {
        context.saveGState()
        context.setShadow(
            offset: CGSize(width: 0, height: -size * 0.01), blur: size * 0.02,
            color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.3))
        context.addPath(shape)
        context.setFillColor(rgb(0x0E2742))
        context.fillPath()
        context.restoreGState()
    }

    context.saveGState()
    context.addPath(shape)
    context.clip()

    let sky = CGGradient(
        colorsSpace: space, colors: [rgb(0x0D2540), rgb(0x14466F), rgb(0x1B7F9A)] as CFArray,
        locations: [0, 0.55, 1])!
    context.drawLinearGradient(
        sky, start: CGPoint(x: body.midX, y: body.maxY), end: CGPoint(x: body.midX, y: body.minY), options: [])

    // Water: three overlapping bands, lightest in front.
    let unit = body.width
    let bands: [(crest: CGFloat, amplitude: CGFloat, cycles: CGFloat, phase: CGFloat, colour: CGColor)] = [
        (0.40, 0.028, 1.15, 0.6, rgb(0x2AA7B8, alpha: 0.55)),
        (0.31, 0.030, 1.35, 2.4, rgb(0x3CC4C9, alpha: 0.70)),
        (0.21, 0.026, 1.60, 4.1, rgb(0x8BE3DC, alpha: 0.90)),
    ]
    for band in bands {
        context.addPath(
            wave(
                in: body, crest: unit * band.crest, amplitude: unit * band.amplitude, cycles: band.cycles,
                phase: band.phase))
        context.setFillColor(band.colour)
        context.fillPath()
    }
    context.restoreGState()

    // Viewfinder corners with a check mark inside: a frame that has been verified.
    let frame = CGRect(
        x: body.midX - unit * 0.27, y: body.midY - unit * 0.17, width: unit * 0.54, height: unit * 0.46)
    let arm = unit * 0.13
    let corner = unit * 0.05
    context.setStrokeColor(rgb(0xFFFFFF))
    context.setLineWidth(unit * 0.05)
    context.setLineCap(.round)
    context.setLineJoin(.round)
    context.setShadow(
        offset: CGSize(width: 0, height: -unit * 0.008), blur: unit * 0.02,
        color: CGColor(srgbRed: 0, green: 0.1, blue: 0.2, alpha: 0.35))

    let corners: [(CGPoint, CGFloat, CGFloat)] = [
        (CGPoint(x: frame.minX, y: frame.maxY), 1, -1),
        (CGPoint(x: frame.maxX, y: frame.maxY), -1, -1),
        (CGPoint(x: frame.minX, y: frame.minY), 1, 1),
        (CGPoint(x: frame.maxX, y: frame.minY), -1, 1),
    ]
    for (point, dx, dy) in corners {
        let path = CGMutablePath()
        path.move(to: CGPoint(x: point.x + dx * arm, y: point.y))
        path.addArc(
            tangent1End: point, tangent2End: CGPoint(x: point.x, y: point.y + dy * arm), radius: corner)
        path.addLine(to: CGPoint(x: point.x, y: point.y + dy * arm))
        context.addPath(path)
        context.strokePath()
    }

    let check = CGMutablePath()
    check.move(to: CGPoint(x: frame.midX - unit * 0.105, y: frame.midY + unit * 0.005))
    check.addLine(to: CGPoint(x: frame.midX - unit * 0.03, y: frame.midY - unit * 0.07))
    check.addLine(to: CGPoint(x: frame.midX + unit * 0.115, y: frame.midY + unit * 0.085))
    context.setLineWidth(unit * 0.058)
    context.addPath(check)
    context.strokePath()

    return context.makeImage()!
}

func resized(_ image: CGImage, to pixels: Int) -> CGImage {
    let context = CGContext(
        data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    context.interpolationQuality = .high
    context.draw(image, in: CGRect(x: 0, y: 0, width: pixels, height: pixels))
    return context.makeImage()!
}

func write(_ image: CGImage, to path: String) {
    let url = URL(fileURLWithPath: path)
    try? FileManager.default.createDirectory(
        at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else { fatalError("cannot write \(path)") }
    CGImageDestinationAddImage(destination, image, nil)
    if !CGImageDestinationFinalize(destination) { fatalError("cannot write \(path)") }
}

let appIcon = render(canvas: 1024, inset: 100.0 / 1024, shadow: true)
let iconSet = "app/FrameHarbor/Resources/Assets.xcassets/AppIcon.appiconset"
for pixels in [16, 32, 64, 128, 256, 512, 1024] {
    write(resized(appIcon, to: pixels), to: "\(iconSet)/icon_\(pixels).png")
}
write(resized(render(canvas: 1024, inset: 0.03, shadow: false), to: 512), to: "raycast/assets/extension-icon.png")
