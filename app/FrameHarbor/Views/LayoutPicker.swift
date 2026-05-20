import SwiftUI

/// Chooses a preset or a custom template, and shows where a file would end up.
struct LayoutPicker: View {
    @Environment(AppModel.self) private var model
    @Binding var layout: String
    @State private var check: LayoutCheck?

    var body: some View {
        Picker("Layout", selection: choice) {
            ForEach(model.catalog.layouts) { Text($0.name).tag(LayoutChoice.preset($0.id)) }
            Divider()
            Text("Custom").tag(LayoutChoice.custom)
        }
        if preset == nil {
            HStack {
                TextField("Template", text: $layout, prompt: Text(verbatim: "{date}/{camera}"))
                    .labelsHidden()
                    .autocorrectionDisabled()
                Menu("Insert token", systemImage: "curlybraces") {
                    ForEach(model.catalog.tokens) { token in
                        Button("\(token.token)  \(token.description)") { layout += token.token }
                    }
                }
                .labelStyle(.iconOnly)
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .fixedSize()
                .help("Insert a token")
            }
        }
        example
            .task(id: layout) { await validate() }
    }

    @ViewBuilder
    private var example: some View {
        if preset == nil, let error = check?.problem {
            ProblemLabel(message: error)
        } else {
            Text(preset?.example ?? check?.example ?? " ")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityLabel("Example: \(preset?.example ?? check?.example ?? "none")")
        }
    }

    /// Presets are stored by id, so spelling out a preset's template by hand
    /// stays a custom layout while it is being edited.
    private var preset: Layout? {
        model.catalog.layouts.first { $0.id == layout }
    }

    private var choice: Binding<LayoutChoice> {
        Binding {
            preset.map { .preset($0.id) } ?? .custom
        } set: { choice in
            switch choice {
            case .preset(let id): layout = id
            case .custom: layout = model.catalog.template(for: layout)
            }
        }
    }

    private func validate() async {
        guard preset == nil, let engine = model.engine else { return }
        do {
            try await Task.sleep(for: .milliseconds(200))
            check = try await engine.checkLayout(layout)
        } catch is CancellationError {
            return
        } catch {
            check = LayoutCheck(template: layout, valid: false, example: nil, error: error.localizedDescription)
        }
    }
}
