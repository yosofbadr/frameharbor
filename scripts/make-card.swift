#!/usr/bin/env swift
//
// Builds a fake camera card for testing: an exFAT disk image mounted under
// /Volumes, laid out the way a Canon, Sony or Fujifilm body writes it.
//
//   scripts/make-card.swift                       # Canon card named EOS_DIGITAL
//   scripts/make-card.swift --brand sony --name A7IV --photos 80 --clips 4
//   scripts/make-card.swift --folder /tmp/card    # plain folder, no disk image
//   scripts/make-card.swift --images ~/Pictures/shoot   # use your own photos
//   scripts/make-card.swift --eject EOS_DIGITAL   # unmount and delete the image
//
// Photos are drawn scenes, or the pictures in --images, saved as JPEGs with
// real EXIF. Raw files are random bytes of a plausible size, since nothing
// here needs to decode them.

import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

struct Brand {
    let make: String
    let model: String
    let lens: String
    let stillFolder: String
    let stillPrefix: String
    let digits: Int
    let rawExtension: String
    let clipFolder: String
    let clipPrefix: String
    let clipExtension: String
    let extraFolders: [String]
}

let brands: [String: Brand] = [
    "canon": Brand(
        make: "Canon", model: "Canon EOS R5", lens: "RF24-70mm F2.8 L IS USM",
        stillFolder: "DCIM/100CANON", stillPrefix: "IMG_", digits: 4, rawExtension: "CR3",
        clipFolder: "DCIM/100CANON", clipPrefix: "MVI_", clipExtension: "MP4",
        extraFolders: ["MISC"]),
    "sony": Brand(
        make: "SONY", model: "ILCE-7M4", lens: "FE 35mm F1.4 GM",
        stillFolder: "DCIM/100MSDCF", stillPrefix: "DSC", digits: 5, rawExtension: "ARW",
        clipFolder: "PRIVATE/M4ROOT/CLIP", clipPrefix: "C", clipExtension: "MP4",
        extraFolders: ["PRIVATE/M4ROOT/THMBNL", "PRIVATE/M4ROOT/SUB", "PRIVATE/M4ROOT/GENERAL"]),
    "fuji": Brand(
        make: "FUJIFILM", model: "X-T5", lens: "XF33mmF1.4 R LM WR",
        stillFolder: "DCIM/100_FUJI", stillPrefix: "DSCF", digits: 4, rawExtension: "RAF",
        clipFolder: "DCIM/100_FUJI", clipPrefix: "DSCF", clipExtension: "MOV",
        extraFolders: []),
]

struct Options {
    var name = "EOS_DIGITAL"
    var brand = "canon"
    var photos = 36
    var clips = 3
    var rawMegabytes = 6
    var days = 3
    var seed: UInt64 = 7
    var folder: String?
    var images: String?
    var eject: String?
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("make-card: \(message)\n".utf8))
    exit(1)
}

func parseOptions() -> Options {
    var options = Options()
    var arguments = Array(CommandLine.arguments.dropFirst())
    func value(for flag: String) -> String {
        guard !arguments.isEmpty else { fail("\(flag) needs a value") }
        return arguments.removeFirst()
    }
    func number(for flag: String) -> Int {
        guard let parsed = Int(value(for: flag)), parsed >= 0 else { fail("\(flag) needs a number") }
        return parsed
    }
    while !arguments.isEmpty {
        let flag = arguments.removeFirst()
        switch flag {
        case "--name": options.name = value(for: flag)
        case "--brand": options.brand = value(for: flag).lowercased()
        case "--photos": options.photos = number(for: flag)
        case "--clips": options.clips = number(for: flag)
        case "--raw-mb": options.rawMegabytes = number(for: flag)
        case "--days": options.days = max(1, number(for: flag))
        case "--seed": options.seed = UInt64(number(for: flag))
        case "--folder": options.folder = value(for: flag)
        case "--images": options.images = value(for: flag)
        case "--eject": options.eject = value(for: flag)
        case "-h", "--help":
            print("""
                usage: make-card.swift [--name NAME] [--brand canon|sony|fuji] [--photos N]
                                       [--clips N] [--raw-mb N] [--days N] [--seed N]
                                       [--folder DIR] [--images DIR]
                       make-card.swift --eject NAME

                Prints the path of the card it made. Clips need ffmpeg on PATH.
                """)
            exit(0)
        default: fail("unknown option \(flag)")
        }
    }
    return options
}

// SplitMix64: small, seedable, and good enough to make each card reproducible.
struct Generator: RandomNumberGenerator {
    var state: UInt64
    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }
}

@discardableResult
func run(_ tool: String, _ arguments: [String], quiet: Bool = true) -> (status: Int32, output: String) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
    process.arguments = [tool] + arguments
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = quiet ? FileHandle.nullDevice : FileHandle.standardError
    do { try process.run() } catch { return (127, "") }
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    return (process.terminationStatus, String(decoding: data, as: UTF8.self))
}

let imageStore = FileManager.default.temporaryDirectory.appendingPathComponent("frameharbor-cards")

func imageURL(for name: String) -> URL {
    imageStore.appendingPathComponent("\(name).sparseimage")
}

func eject(_ name: String) {
    let mounted = "/Volumes/\(name)"
    if FileManager.default.fileExists(atPath: mounted) {
        let result = run("hdiutil", ["detach", mounted, "-force"])
        if result.status != 0 { fail("could not detach \(mounted)") }
    }
    try? FileManager.default.removeItem(at: imageURL(for: name))
}

func mountImage(named name: String, megabytes: Int) -> URL {
    if FileManager.default.fileExists(atPath: "/Volumes/\(name)") {
        fail("/Volumes/\(name) is already mounted. Eject it first: make-card.swift --eject \(name)")
    }
    try? FileManager.default.createDirectory(at: imageStore, withIntermediateDirectories: true)
    let image = imageURL(for: name)
    try? FileManager.default.removeItem(at: image)
    let created = run("hdiutil", [
        "create", "-size", "\(megabytes)m", "-fs", "ExFAT", "-volname", name,
        "-type", "SPARSE", image.path,
    ])
    if created.status != 0 { fail("hdiutil create failed") }
    let attached = run("hdiutil", ["attach", image.path])
    guard attached.status == 0,
        let mountPoint = attached.output.split(separator: "\t").last?
            .trimmingCharacters(in: .whitespacesAndNewlines),
        mountPoint.hasPrefix("/Volumes/")
    else { fail("hdiutil attach failed") }
    return URL(fileURLWithPath: mountPoint)
}

func colour(hue: Double, saturation: Double, brightness: Double) -> CGColor {
    let h = (hue.truncatingRemainder(dividingBy: 1) + 1).truncatingRemainder(dividingBy: 1) * 6
    let c = brightness * saturation
    let x = c * (1 - abs(h.truncatingRemainder(dividingBy: 2) - 1))
    let m = brightness - c
    let (r, g, b): (Double, Double, Double) =
        switch Int(h) {
        case 0: (c, x, 0)
        case 1: (x, c, 0)
        case 2: (0, c, x)
        case 3: (0, x, c)
        case 4: (x, 0, c)
        default: (c, 0, x)
        }
    return CGColor(srgbRed: r + m, green: g + m, blue: b + m, alpha: 1)
}

/// A stylised landscape: gradient sky, a sun, and a few ridgelines. Cheap to
/// draw, different for every seed, and recognisable at thumbnail size.
func renderScene(width: Int, height: Int, using generator: inout Generator) -> CGImage {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    let w = Double(width), h = Double(height)

    let hue = Double.random(in: 0...1, using: &generator)
    let dusk = Double.random(in: 0...1, using: &generator)
    let sky = [
        colour(hue: hue + 0.08, saturation: 0.25 + 0.5 * dusk, brightness: 0.98),
        colour(hue: hue, saturation: 0.55, brightness: 0.85 - 0.3 * dusk),
        colour(hue: hue - 0.08, saturation: 0.7, brightness: 0.45 - 0.2 * dusk),
    ]
    let gradient = CGGradient(colorsSpace: space, colors: sky as CFArray, locations: [0, 0.55, 1])!
    context.drawLinearGradient(
        gradient, start: CGPoint(x: 0, y: h * 0.25), end: CGPoint(x: 0, y: h), options: [.drawsBeforeStartLocation])

    let sun = CGPoint(
        x: w * Double.random(in: 0.2...0.8, using: &generator),
        y: h * Double.random(in: 0.45...0.8, using: &generator))
    let glow = CGGradient(
        colorsSpace: space,
        colors: [
            CGColor(srgbRed: 1, green: 0.97, blue: 0.88, alpha: 0.95),
            CGColor(srgbRed: 1, green: 0.9, blue: 0.7, alpha: 0),
        ] as CFArray, locations: [0, 1])!
    context.drawRadialGradient(
        glow, startCenter: sun, startRadius: h * 0.03, endCenter: sun, endRadius: h * 0.4,
        options: [.drawsBeforeStartLocation])

    let ridges = Int.random(in: 3...5, using: &generator)
    for ridge in 0..<ridges {
        let depth = Double(ridge) / Double(ridges)
        let base = h * (0.42 - 0.34 * depth)
        let amplitude = h * Double.random(in: 0.04...0.12, using: &generator)
        let frequency = Double.random(in: 1.2...3.5, using: &generator)
        let phase = Double.random(in: 0...(2 * .pi), using: &generator)
        let path = CGMutablePath()
        path.move(to: CGPoint(x: 0, y: 0))
        for step in 0...120 {
            let t = Double(step) / 120
            let y = base + amplitude * sin(t * frequency * 2 * .pi + phase)
                + amplitude * 0.4 * sin(t * frequency * 5.3 * .pi + phase * 2)
            path.addLine(to: CGPoint(x: t * w, y: y))
        }
        path.addLine(to: CGPoint(x: w, y: 0))
        path.closeSubpath()
        context.addPath(path)
        context.setFillColor(
            colour(hue: hue - 0.05 - 0.03 * depth, saturation: 0.45 + 0.3 * depth, brightness: 0.5 - 0.38 * depth))
        context.fillPath()
    }
    return context.makeImage()!
}

/// The pictures in a folder, in name order, to use instead of drawn scenes.
func pictures(in folder: String) -> [URL] {
    let types: Set = ["jpg", "jpeg", "png", "heic", "tif", "tiff"]
    let found = (try? FileManager.default.contentsOfDirectory(
        at: URL(fileURLWithPath: folder), includingPropertiesForKeys: nil)) ?? []
    let pictures = found.filter { types.contains($0.pathExtension.lowercased()) }
        .sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }
    if pictures.isEmpty { fail("no pictures in \(folder)") }
    return pictures
}

/// Decodes a picture upright and no larger than a drawn scene.
func loadPicture(_ url: URL) -> CGImage {
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: 2400,
    ]
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
        let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { fail("cannot read \(url.path)") }
    return image
}

let exifDateFormat: DateFormatter = {
    let formatter = DateFormatter()
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.dateFormat = "yyyy:MM:dd HH:mm:ss"
    return formatter
}()

func writeJPEG(_ image: CGImage, to url: URL, brand: Brand, taken: Date, using generator: inout Generator) {
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
    else { fail("cannot write \(url.path)") }
    let stamp = exifDateFormat.string(from: taken)
    let properties: [CFString: Any] = [
        kCGImageDestinationLossyCompressionQuality: 0.86,
        kCGImagePropertyTIFFDictionary: [
            kCGImagePropertyTIFFMake: brand.make,
            kCGImagePropertyTIFFModel: brand.model,
            kCGImagePropertyTIFFDateTime: stamp,
        ],
        kCGImagePropertyExifDictionary: [
            kCGImagePropertyExifDateTimeOriginal: stamp,
            kCGImagePropertyExifDateTimeDigitized: stamp,
            kCGImagePropertyExifLensModel: brand.lens,
            kCGImagePropertyExifFNumber: [1.8, 2.8, 4.0, 5.6, 8.0].randomElement(using: &generator)!,
            kCGImagePropertyExifExposureTime: 1.0 / Double([60, 125, 250, 500, 1000].randomElement(using: &generator)!),
            kCGImagePropertyExifISOSpeedRatings: [[100, 200, 400, 800, 1600].randomElement(using: &generator)!],
            kCGImagePropertyExifFocalLength: [24, 35, 50, 70].randomElement(using: &generator)!,
        ],
    ]
    CGImageDestinationAddImage(destination, image, properties as CFDictionary)
    if !CGImageDestinationFinalize(destination) { fail("cannot write \(url.path)") }
}

func writeFiller(to url: URL, megabytes: Int, using generator: inout Generator) {
    var block = [UInt8](repeating: 0, count: 1 << 20)
    FileManager.default.createFile(atPath: url.path, contents: nil)
    guard let handle = try? FileHandle(forWritingTo: url) else { fail("cannot write \(url.path)") }
    for _ in 0..<max(1, megabytes) {
        block.withUnsafeMutableBytes { bytes in
            for word in stride(from: 0, to: bytes.count, by: 8) {
                bytes.storeBytes(of: generator.next(), toByteOffset: word, as: UInt64.self)
            }
        }
        handle.write(Data(block))
    }
    try? handle.close()
}

func stamp(_ url: URL, _ date: Date) {
    try? FileManager.default.setAttributes(
        [.modificationDate: date, .creationDate: date], ofItemAtPath: url.path)
}

func populate(_ root: URL, with options: Options, brand: Brand) {
    var generator = Generator(state: options.seed)
    let files = FileManager.default
    for folder in [brand.stillFolder, brand.clipFolder] + brand.extraFolders {
        try? files.createDirectory(at: root.appendingPathComponent(folder), withIntermediateDirectories: true)
    }
    let stills = root.appendingPathComponent(brand.stillFolder)
    let clips = root.appendingPathComponent(brand.clipFolder)
    let pictures = options.images.map(pictures(in:))

    // Spread the shoot over the last few days, in bursts through each day.
    let calendar = Calendar.current
    let firstDay = calendar.date(
        byAdding: .day, value: -options.days, to: calendar.startOfDay(for: Date()))!
    func moment(_ index: Int, of total: Int) -> Date {
        let day = index * options.days / max(total, 1)
        let withinDay = index - day * total / options.days
        let seconds = 9 * 3600 + withinDay * 420 + Int.random(in: 0..<240, using: &generator)
        return calendar.date(byAdding: .day, value: day, to: firstDay)!.addingTimeInterval(Double(seconds))
    }
    func numbered(_ prefix: String, _ index: Int) -> String {
        prefix + String(format: "%0\(brand.digits)d", index)
    }

    for index in 0..<options.photos {
        let taken = moment(index, of: options.photos)
        let image: CGImage
        if let pictures {
            image = loadPicture(pictures[index % pictures.count])
        } else {
            let portrait = Int.random(in: 0..<6, using: &generator) == 0
            image = renderScene(
                width: portrait ? 1600 : 2400, height: portrait ? 2400 : 1600, using: &generator)
        }
        let stem = numbered(brand.stillPrefix, index + 1)
        let jpeg = stills.appendingPathComponent("\(stem).JPG")
        writeJPEG(image, to: jpeg, brand: brand, taken: taken, using: &generator)
        stamp(jpeg, taken)
        let raw = stills.appendingPathComponent("\(stem).\(brand.rawExtension)")
        writeFiller(to: raw, megabytes: options.rawMegabytes, using: &generator)
        stamp(raw, taken)
    }

    let haveFFmpeg = run("ffmpeg", ["-version"]).status == 0
    if options.clips > 0 && !haveFFmpeg {
        FileHandle.standardError.write(Data("make-card: ffmpeg not found, skipping clips\n".utf8))
    }
    for index in 0..<(haveFFmpeg ? options.clips : 0) {
        let position = options.photos * (index + 1) / (options.clips + 1)
        let taken = moment(position, of: options.photos).addingTimeInterval(95)
        let number = brand.clipFolder == brand.stillFolder ? options.photos + index + 1 : index + 1
        let stem = numbered(brand.clipPrefix, number)
        let clip = clips.appendingPathComponent("\(stem).\(brand.clipExtension)")
        let seconds = Int.random(in: 4...9, using: &generator)
        // A clip is a moving gradient, or a still of the scene shot next to it.
        let picture: [String] =
            if let pictures {
                ["-loop", "1", "-framerate", "25", "-t", "\(seconds)", "-i", pictures[position % pictures.count].path]
            } else {
                [
                    "-f", "lavfi",
                    "-i", "gradients=s=1920x1080:d=\(seconds):speed=0.03:seed=\(index + Int(options.seed))",
                ]
            }
        let result = run(
            "ffmpeg",
            ["-loglevel", "error", "-y"] + picture + [
                "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-shortest",
                "-vf", "scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080",
                "-c:v", "h264_videotoolbox", "-b:v", "12M", "-pix_fmt", "yuv420p", "-c:a", "aac",
                clip.path,
            ])
        if result.status != 0 { fail("ffmpeg could not write \(clip.path)") }
        stamp(clip, taken)
        if brand.make == "SONY" {
            let sidecar = clips.appendingPathComponent("\(stem)M01.XML")
            let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<NonRealTimeMeta><Device manufacturer=\"Sony\" modelName=\"\(brand.model)\"/></NonRealTimeMeta>\n"
            try? Data(xml.utf8).write(to: sidecar)
            stamp(sidecar, taken)
        }
    }
}

let options = parseOptions()
if let name = options.eject {
    eject(name)
    exit(0)
}
guard let brand = brands[options.brand] else { fail("unknown brand \(options.brand)") }

let root: URL
if let folder = options.folder {
    root = URL(fileURLWithPath: folder)
    try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
} else {
    let needed = options.photos * (options.rawMegabytes + 2) + options.clips * 24 + 96
    root = mountImage(named: options.name, megabytes: max(needed, 256))
}
populate(root, with: options, brand: brand)
print(root.path)
