// "Discover My Sound": finds settings by ear instead of by sliders.
//
// For each quality (bass, warmth, vocals, treble, rumble, loudness, width)
// it plays two versions, A and B, live through Sound Lab and asks which
// sounds better. Each answer halves the range left to search, so three
// picks per quality land close to what the listener likes. Louder almost
// always sounds "better", so every candidate is level-matched by lowering
// the preamp by its boost, keeping the comparison about tone.

import Foundation
import Observation
import SwiftUI

struct DiscoverDimension {
    let name: String
    /// What to listen for while comparing.
    let hint: String
    let range: ClosedRange<Float>
    let apply: (inout SoundLabSettings, Float) -> Void
}

@MainActor
@Observable
final class DiscoverSession: Identifiable {
    let id = UUID()
    static let roundsPerDimension = 3

    static let dimensions: [DiscoverDimension] = [
        DiscoverDimension(
            name: "Bass", hint: "Kick drums and bass lines: punchy and full, or tight and clean?",
            range: -8...8, apply: { s, v in s.bass = v; s.bassHz = 110 }),
        DiscoverDimension(
            name: "Warmth", hint: "Body of guitars, pianos and male voices: warm, or boxy and muddy?",
            range: -5...4, apply: { s, v in s.bands[3] += v * 0.8; s.bands[4] += v }),
        DiscoverDimension(
            name: "Vocals", hint: "Singers and speech: up front and clear, or harsh and shouty?",
            range: -4...5, apply: { s, v in s.bands[5] += v * 0.5; s.bands[6] += v; s.bands[7] += v * 0.7 }),
        DiscoverDimension(
            name: "Treble", hint: "Cymbals, hi-hats and detail: sparkly and airy, or sharp and tiring?",
            range: -6...6, apply: { s, v in s.bands[8] += v * 0.8; s.bands[9] += v }),
        DiscoverDimension(
            name: "Deep Rumble", hint: "The lowest sub-bass: deep and physical, or tighter? (Tighter also calms noise cancelling flutter.)",
            range: 0...90, apply: { s, v in s.subGuardHz = v < 15 ? 0 : v }),
        DiscoverDimension(
            name: "Loudness", hint: "Overall energy: dense and loud, or open and dynamic?",
            range: 0...10, apply: { s, v in s.drive = v; s.ceiling = -0.5 }),
        DiscoverDimension(
            name: "Width", hint: "Stereo image: wide and spacious, or focused in the middle?",
            range: 0.7...1.6, apply: { s, v in s.width = v }),
    ]

    enum Choice { case a, b }

    private let engine: SoundLabEngine
    private let original: SoundLabSettings
    /// The value picked for each quality so far (midpoint until decided).
    private(set) var values: [Float]
    private(set) var index = 0
    private(set) var round = 0
    private var low: Float
    private var high: Float
    private(set) var playing: Choice = .a
    private(set) var finished = false
    var autoSwitch = false {
        didSet { autoSwitch ? startTimer() : stopTimer() }
    }
    @ObservationIgnored private var timer: Timer?

    init(engine: SoundLabEngine) {
        self.engine = engine
        original = engine.settings
        values = Self.dimensions.map { neutral($0) }
        let first = Self.dimensions[0].range
        low = first.lowerBound
        high = first.upperBound
        if !engine.settings.enabled { engine.settings.enabled = true }
        engine.suspendProfileSync = true
        play(.a)
    }

    var dimension: DiscoverDimension { Self.dimensions[index] }
    var step: Int { index * Self.roundsPerDimension + round + 1 }
    var totalSteps: Int { Self.dimensions.count * Self.roundsPerDimension }

    /// The two values being compared: a quarter and three quarters into what's left.
    var candidateA: Float { low + (high - low) * 0.25 }
    var candidateB: Float { low + (high - low) * 0.75 }

    func play(_ choice: Choice) {
        playing = choice
        engine.settings = settings(trying: choice == .a ? candidateA : candidateB)
    }

    func pick(_ choice: Choice) {
        let mid = (low + high) / 2
        if choice == .a { high = mid } else { low = mid }
        values[index] = (low + high) / 2
        advance(roundDone: true)
    }

    /// Can't tell them apart: keep the middle and move on to the next quality.
    func same() {
        values[index] = (low + high) / 2
        advance(roundDone: false)
    }

    func cancel() {
        stopTimer()
        engine.settings = original
        engine.suspendProfileSync = false
    }

    /// The settings found, level-matched and ready to keep.
    var result: SoundLabSettings { compose(values) }

    /// Keeps the result; with a name, stores it as that person's profile and switches to it.
    func keep(asProfile name: String?) {
        stopTimer()
        engine.suspendProfileSync = false
        engine.settings = result
        if let name, !name.isEmpty { engine.saveProfile(named: name) }
    }

    var suggestedProfileName: String { engine.activeProfile ?? "Adham" }
    var profileNames: [String] { engine.profileNames }

    private func advance(roundDone: Bool) {
        if roundDone && round + 1 < Self.roundsPerDimension {
            round += 1
        } else {
            index += 1
            round = 0
            if index >= Self.dimensions.count {
                index = Self.dimensions.count - 1
                finished = true
                stopTimer()
                engine.settings = result
                return
            }
            low = dimension.range.lowerBound
            high = dimension.range.upperBound
        }
        play(.a)
    }

    private func settings(trying value: Float) -> SoundLabSettings {
        var trial = values
        trial[index] = value
        return compose(trial)
    }

    private func compose(_ values: [Float]) -> SoundLabSettings {
        var s = SoundLabSettings()
        s.enabled = true
        s.limiter = true
        for (dimension, value) in zip(Self.dimensions, values) { dimension.apply(&s, value) }
        // Level-match: take back most of the biggest boost so louder doesn't win by default.
        let boost = max(0, s.bands.max() ?? 0, s.bass * 0.7)
        s.preamp = -boost * 0.8
        return s
    }

    private func startTimer() {
        stopTimer()
        timer = Timer.scheduledTimer(withTimeInterval: 4, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.finished else { return }
                self.play(self.playing == .a ? .b : .a)
            }
        }
    }

    private func stopTimer() {
        timer?.invalidate()
        timer = nil
    }
}

/// Where a quality sits when nothing has been decided: no change.
private func neutral(_ d: DiscoverDimension) -> Float {
    d.range.contains(0) ? 0 : (d.name == "Width" ? 1 : d.range.lowerBound)
}

struct DiscoverView: View {
    @State var session: DiscoverSession
    @State private var name = ""
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if session.finished { results } else { comparing }
        }
        .padding(24)
        .frame(width: 460)
        .onAppear { if name.isEmpty { name = session.suggestedProfileName } }
    }

    private var comparing: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Discover My Sound").font(.title2.bold())
                Spacer()
                Text("\(session.step) of \(session.totalSteps)").foregroundStyle(.secondary).monospacedDigit()
            }
            ProgressView(value: Double(session.step - 1), total: Double(session.totalSteps))
            Text("Play a song you know well and switch between A and B.")
                .foregroundStyle(.secondary)

            VStack(alignment: .leading, spacing: 4) {
                Text(session.dimension.name).font(.headline)
                Text(session.dimension.hint).fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: 12) {
                listenButton(.a, "A")
                listenButton(.b, "B")
            }
            Toggle("Switch between A and B every 4 seconds", isOn: $session.autoSwitch)

            Divider()
            Text("Which sounds better?").font(.headline)
            HStack {
                Button("A is better") { session.pick(.a) }.keyboardShortcut("a", modifiers: [])
                Button("B is better") { session.pick(.b) }.keyboardShortcut("b", modifiers: [])
                Button("Can't tell") { session.same() }
                Spacer()
                Button("Cancel") {
                    session.cancel()
                    close()
                }
            }
            Text("Shortcuts: A and B. Levels are matched, so pick by tone, not volume.")
                .font(.caption).foregroundStyle(.secondary)
        }
    }

    private func listenButton(_ choice: DiscoverSession.Choice, _ label: String) -> some View {
        let active = session.playing == choice
        return Button { session.play(choice) } label: {
            VStack(spacing: 2) {
                Text(label).font(.system(size: 34, weight: .bold))
                Text(active ? "Playing" : "Listen").font(.caption)
            }
            .frame(maxWidth: .infinity, minHeight: 80)
            .background(active ? Color.accentColor.opacity(0.25) : Color.secondary.opacity(0.1), in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(active ? Color.accentColor : .clear, lineWidth: 2))
        }
        .buttonStyle(.plain)
    }

    private var results: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Your sound is on").font(.title2.bold())
            Text("You're hearing it now. Here's what you chose:").foregroundStyle(.secondary)
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 6) {
                ForEach(DiscoverSession.dimensions.indices, id: \.self) { i in
                    GridRow {
                        Text(DiscoverSession.dimensions[i].name).foregroundStyle(.secondary)
                        Text(describe(i, session.values[i]))
                    }
                }
            }
            Text("Save it as whose sound?").font(.headline)
            HStack {
                TextField("Profile name, e.g. Adham or Zaina", text: $name).textFieldStyle(.roundedBorder)
                if !session.profileNames.isEmpty {
                    Menu("Existing") {
                        ForEach(session.profileNames, id: \.self) { existing in
                            Button(existing) { name = existing }
                        }
                    }
                    .fixedSize()
                }
            }
            HStack {
                Button("Save to Profile") {
                    session.keep(asProfile: name.trimmingCharacters(in: .whitespaces))
                    close()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                Button("Keep Without Saving") {
                    session.keep(asProfile: nil)
                    close()
                }
                Button("Undo, Go Back") {
                    session.cancel()
                    close()
                }
            }
        }
    }

    private func describe(_ i: Int, _ v: Float) -> String {
        switch DiscoverSession.dimensions[i].name {
        case "Deep Rumble": return v < 15 ? "Full depth" : "Tightened below \(Int(v)) Hz"
        case "Loudness": return v < 0.5 ? "Natural" : String(format: "+%.1f dB denser", v)
        case "Width": return String(format: "%.0f%%", v * 100)
        default:
            if abs(v) < 0.3 { return "Neutral" }
            return String(format: "%+.1f dB (%@)", v, v > 0 ? "more" : "less")
        }
    }
}
