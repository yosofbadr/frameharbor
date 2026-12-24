import SwiftUI

/// The scrolling column of an inspector.
struct InspectorPage<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) { content }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

/// A headline with what belongs to it underneath.
struct DetailSection<Content: View>: View {
    private let title: String
    private let content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.headline)
            content
        }
    }
}

/// Names on the left, their values on the right.
struct FactGrid<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 6) { content }
            .monospacedDigit()
    }
}

struct Fact<Value: View>: View {
    private let title: String
    private let value: Value

    init(_ title: String, @ViewBuilder value: () -> Value) {
        self.title = title
        self.value = value()
    }

    var body: some View {
        GridRow {
            Text(title)
                .foregroundStyle(.secondary)
            value
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}

extension Fact where Value == Text {
    init(_ title: String, _ value: String) {
        self.init(title) { Text(value) }
    }
}

extension View {
    /// Glass for what floats over the content, such as the progress of an ingest.
    func floatingPanel() -> some View {
        padding(.horizontal, 18)
            .padding(.vertical, 14)
            .frame(maxWidth: 640)
            .glassEffect(.regular, in: .rect(cornerRadius: 18))
            .padding(.horizontal, 24)
            .padding(.bottom, 20)
    }
}
