import Foundation

extension BinaryInteger {
    /// "1 file", "1,284 files".
    func counted(_ singular: String, _ plural: String? = nil) -> String {
        formatted() + " " + (self == 1 ? singular : plural ?? singular + "s")
    }
}

extension Int64 {
    var fileSize: String { formatted(.byteCount(style: .file)) }
}

extension Double {
    var transferSpeed: String { Int64(self).fileSize + "/s" }

    /// A finished duration in seconds, such as "5 minutes, 22 seconds".
    var elapsedTime: String {
        if self < 1 { return "less than a second" }
        return Duration.seconds(rounded())
            .formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide, maximumUnitCount: 2))
    }

    /// An estimate in seconds, such as "About 3 minutes remaining".
    var remainingTime: String {
        let duration = Duration.seconds(Swift.max(rounded(), 1))
        return "About " + duration.formatted(
            .units(allowed: [.hours, .minutes, .seconds], width: .wide, maximumUnitCount: self < 3600 ? 1 : 2))
            + " remaining"
    }
}

extension Scan.CaptureRange {
    /// "10 May 2026", or "10–12 May 2026" for a longer shoot.
    var dates: String {
        if Calendar.current.isDate(from, inSameDayAs: to) {
            return from.formatted(date: .abbreviated, time: .omitted)
        }
        return (from..<to).formatted(.interval.day().month(.abbreviated).year())
    }
}

extension Report {
    var headline: String {
        switch outcome {
        case .verified:
            if totals.verified == 0 { return "\(totals.existing.counted("file")) already there" }
            return "\(totals.verified.counted("file")) verified"
        case .incomplete:
            return "\(totals.failed.counted("file")) could not be copied"
        case .cancelled:
            return "Ingest cancelled"
        case .failed:
            return "Ingest failed"
        }
    }

    /// One sentence that puts the headline in context.
    var detail: String {
        if let error { return error }
        let existing = totals.existing > 0 ? "\(totals.existing.counted("file")) already there." : nil
        switch outcome {
        case .verified:
            let pace = "Copied and verified in \(durationSecs.elapsedTime)\(speedClause)."
            return totals.verified == 0
                ? "Nothing new to copy from \(source.name)."
                : [pace, existing].compactMap(\.self).joined(separator: " ")
        case .incomplete, .cancelled:
            let verified = "\(totals.verified.counted("file")) verified in \(durationSecs.elapsedTime)."
            return [verified, existing].compactMap(\.self).joined(separator: " ")
        case .failed:
            return "The ingest stopped before it was done."
        }
    }

    /// Nil unless files appeared on the source while it was being copied.
    var addedFilesNote: String? {
        guard let addedFiles, addedFiles > 0 else { return nil }
        return addedFiles == 1
            ? "1 file was added to \(source.name) during the copy. Ingest again to copy it."
            : "\(addedFiles.formatted()) files were added to \(source.name) during the copy. Ingest again to copy them."
    }

    private var speedClause: String {
        bytesPerSec.map { " at \($0.transferSpeed)" } ?? ""
    }
}

extension Report.Destination {
    var manifests: [URL] {
        let folder = URL(filePath: path, directoryHint: .isDirectory)
        return (mhl ?? []).map { folder.appending(path: $0) }
    }
}

extension Source.LastIngest {
    /// "Copied 12 May", with the year once it is no longer this year.
    var summary: String {
        let day = Date.FormatStyle.dateTime.day().month(.abbreviated)
        let isThisYear = Calendar.current.isDate(finishedAt, equalTo: .now, toGranularity: .year)
        let date = finishedAt.formatted(isThisYear ? day : day.year())
        return switch outcome {
        case .verified: "Copied \(date)"
        case .incomplete: "Partly copied \(date)"
        case .cancelled: "Copy cancelled \(date)"
        case .failed: "Copy failed \(date)"
        }
    }
}

extension VerifyEvent.Result {
    var isClean: Bool { missing.isEmpty && mismatched.isEmpty && unreachable.isEmpty }

    var headline: String {
        isClean ? "All \(checked.counted("copy", "copies")) match" : "\(ok.formatted()) of \(checked.counted("copy", "copies")) match"
    }

    var detail: String? {
        guard !isClean else { return nil }
        var parts: [String] = []
        if !missing.isEmpty { parts.append("\(missing.count.formatted()) missing") }
        if !mismatched.isEmpty { parts.append("\(mismatched.count.formatted()) changed") }
        if !unreachable.isEmpty {
            parts.append("\(unreachable.count.counted("destination")) not connected")
        }
        return parts.joined(separator: ", ")
    }
}

extension MediaKind {
    var name: String {
        switch self {
        case .raw: "Raw"
        case .photo: "Photo"
        case .video: "Video"
        case .audio: "Audio"
        case .sidecar: "Sidecar"
        case .other: "Other"
        }
    }

    /// As the label of a group of files.
    var pluralName: String {
        switch self {
        case .photo: "Photos"
        case .sidecar: "Sidecars"
        case .raw, .video, .audio, .other: name
        }
    }
}

extension MediaItem {
    /// The second line of a tile: when the picture was taken and what it is.
    var detail: String {
        "\(captured.formatted(date: .omitted, time: .shortened)) · \(format)"
    }

    var format: String {
        let type = (path as NSString).pathExtension.uppercased()
        let photo = type == "JPG" ? "JPEG" : type
        return switch kind {
        case .raw: "RAW"
        case .photo: isRawPair ? "RAW + \(photo)" : photo
        case .video: "Video"
        case .audio: "Audio"
        case .sidecar, .other: type
        }
    }
}

extension LayoutCheck {
    /// The CLI words its reason as the end of a sentence, with code in backticks.
    var problem: String? {
        guard let error, let first = error.first else { return nil }
        let quoted = error.dropFirst().replacing(/`([^`]*)`/) { "“\($0.1)”" }
        return first.uppercased() + quoted + "."
    }
}
