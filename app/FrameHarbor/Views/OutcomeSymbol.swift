import SwiftUI

struct OutcomeSymbol: View {
    let outcome: Outcome

    var body: some View {
        Image(systemName: name)
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(style)
            .accessibilityHidden(true)
    }

    private var name: String {
        switch outcome {
        case .verified: "checkmark.circle.fill"
        case .incomplete: "exclamationmark.triangle.fill"
        case .cancelled: "slash.circle.fill"
        case .failed: "xmark.octagon.fill"
        }
    }

    private var style: AnyShapeStyle {
        switch outcome {
        case .verified: AnyShapeStyle(.green)
        case .incomplete: AnyShapeStyle(.orange)
        case .cancelled: AnyShapeStyle(.secondary)
        case .failed: AnyShapeStyle(.red)
        }
    }
}
