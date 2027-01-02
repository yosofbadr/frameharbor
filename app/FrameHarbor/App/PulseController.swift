import Foundation
import Observation

@MainActor
@Observable
final class PulseController {
    let pulse: AppPulse
    var isPresentingFeedback = false

    init(
        pulse: AppPulse = AppPulse(
            config: AppPulseConfig(
                app: "frameharbor",
                processName: "FrameHarbor",
                defaultTelemetryEnabled: false
            )
        )
    ) {
        self.pulse = pulse
    }

    func recordLaunch() {
        pulse.recordDailyActiveIfNeeded()
    }

    func presentFeedback() {
        isPresentingFeedback = true
    }

    func recordIngestStarted(destinationCount: Int) {
        pulse.track(
            "ingest_started",
            properties: ["destination_count": String(destinationCount)]
        )
    }

    func recordIngestFinished(_ run: IngestRun) {
        let destinationCount = String(run.destinations.count)
        switch run.state {
        case .finished(let report):
            switch report.outcome {
            case .verified:
                pulse.track(
                    "ingest_succeeded",
                    properties: [
                        "destination_count": destinationCount,
                        "verified": "true",
                    ]
                )
            case .incomplete:
                recordIngestFailure(destinationCount: destinationCount, errorKind: "incomplete")
            case .failed:
                recordIngestFailure(destinationCount: destinationCount, errorKind: "failed")
            case .cancelled:
                break
            }
        case .failed(let error):
            guard error.code != EngineError.cancelled else { return }
            recordIngestFailure(destinationCount: destinationCount, errorKind: error.code)
        case .running, .cancelling:
            break
        }
    }

    func recordReverifyUsed() {
        pulse.track("reverify_used")
    }

    private func recordIngestFailure(destinationCount: String, errorKind: String) {
        pulse.track(
            "ingest_failed",
            properties: [
                "destination_count": destinationCount,
                "error_kind": errorKind,
            ]
        )
        pulse.captureError(
            IngestTelemetryError(kind: errorKind),
            context: "ingest",
            properties: ["destination_count": destinationCount]
        )
    }
}

private struct IngestTelemetryError: Error, LocalizedError {
    let kind: String

    var errorDescription: String? { kind }
}
