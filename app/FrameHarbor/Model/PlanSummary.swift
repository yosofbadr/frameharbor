import Foundation

/// The numbers the options form shows for a plan.
struct PlanSummary: Hashable, Sendable {
    var newFiles: Int
    var existingFiles: Int
    var bytesToCopy: Int64
    /// Per-destination figures, present only when the destinations disagree.
    var breakdown: [Plan.Destination]

    init(_ plan: Plan) {
        let copies = plan.destinations.map(\.copy)
        // Each file is read once however many copies are made, so the largest
        // destination, not the sum, is the size of the job.
        newFiles = copies.map(\.files).max() ?? 0
        bytesToCopy = copies.map(\.bytes).max() ?? 0
        existingFiles = plan.files - newFiles
        breakdown = Set(copies).count > 1 ? plan.destinations : []
    }
}

extension Plan {
    func problems(at destination: String) -> [Problem] {
        problems.filter { $0.destination == destination }
    }

    var generalProblems: [Problem] {
        let listed = Set(destinations.map(\.path))
        return problems.filter { problem in
            guard let destination = problem.destination else { return true }
            return !listed.contains(destination)
        }
    }
}
