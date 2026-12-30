import SwiftUI

struct ModelPriceRow: View {
    @ObservedObject var m: AppState
    let model: ModelUsage
    @State private var editing = false

    private var summary: String {
        func text(_ source: String, _ rates: TokenRates) -> String {
            "\(source)  $\(PriceDraft.text(rates.input)) in · $\(PriceDraft.text(rates.output)) out per 1M"
        }
        if let own = model.ownPrice { return text(source(own), own.standard) }
        if let list = model.listPrice { return text("List price", list.standard) }
        // Dated, prefixed and tiered IDs use the price of the model they name.
        return model.stats.estimate == nil ? "No list price found" : "Priced as the model it names"
    }

    private func source(_ price: ModelPrice) -> String {
        guard m.computers.count > 1, let origin = price.origin, let time = price.asOf else { return "Custom price" }
        return "Set on \(origin.name), \(shortDay(Date(ms: time)))"
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(summary).foregroundStyle(secondaryInk).lineLimit(1).help(costNote)
            Spacer(minLength: 0)
            // Responses without a model ID can come from different models, so they share no price.
            if !model.name.isEmpty {
                Button(model.ownPrice == nil ? "Set price" : "Edit price") { editing = true }
                    .buttonStyle(GlassCommand()).fixedSize()
                    .popover(isPresented: $editing) {
                        PriceEditor(m: m, model: model) { editing = false }
                    }
            }
        }
    }
}

struct PriceEditor: View {
    @ObservedObject var m: AppState
    let model: ModelUsage
    let close: () -> Void
    @State private var draft: PriceDraft
    @FocusState private var focused: Bool

    init(m: AppState, model: ModelUsage, close: @escaping () -> Void) {
        self.m = m
        self.model = model
        self.close = close
        _draft = State(initialValue: PriceDraft((model.ownPrice ?? model.listPrice)?.standard))
    }

    private var note: String {
        var text = "Applies to every response logged as this ID, past and future. A blank cache price uses the input price."
        if let hour = model.listPrice?.standard.write1h {
            text += " Custom rates cover all cache writes. The list price is \(dollars(hour)) for those that last an hour."
        }
        if let above = model.listPrice?.above {
            text += " Custom rates apply at any prompt size. The list price changes above \(number(above)) tokens."
        }
        return text
    }

    private func set(_ rates: TokenRates?) {
        close()
        Task { await m.setPrice(rates, for: model.name) }
    }

    private func field(_ title: String, _ value: Binding<String>, prompt: String) -> some View {
        GridRow {
            Text(title).foregroundStyle(secondaryInk)
            TextField(title, text: value, prompt: Text(prompt)).labelsHidden()
                .multilineTextAlignment(.trailing).monospacedDigit().frame(width: 130)
        }
    }

    var body: some View {
        let rates = draft.rates
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text("USD per 1M tokens").font(.system(size: 13, weight: .semibold))
                Text(verbatim: model.name).foregroundStyle(secondaryInk).lineLimit(1).truncationMode(.middle)
                    .help(model.name)
            }
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 8) {
                field("Input", $draft.input, prompt: "Required")
                field("Output", $draft.output, prompt: "Required")
                field("Cache reads", $draft.read, prompt: "Same as input")
                field("Cache writes", $draft.write, prompt: "Same as input")
            }
            Note(text: note)
            HStack(spacing: 8) {
                if model.ownPrice != nil {
                    Button(model.listPrice == nil ? "Remove price" : "Use list price") { set(nil) }
                        .buttonStyle(GlassCommand())
                }
                Spacer(minLength: 0)
                Button("Cancel", action: close).buttonStyle(GlassCommand()).keyboardShortcut(.cancelAction)
                Button("Save") {
                    if let rates { set(rates) }
                }.buttonStyle(GlassCommand()).keyboardShortcut(.defaultAction).disabled(rates == nil)
                    .help(rates == nil ? "Enter input and output prices from 0 to 1,000,000" : "Save this price")
            }
        }.font(.system(size: 12)).padding(16).frame(width: 330)
    }
}
