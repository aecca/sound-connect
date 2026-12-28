// Hearing match: finds how quietly each ear can still hear a set of pitches,
// then builds a gentle per-ear EQ that lifts what that ear hears less well.
//
// The tones come from Sound Connect itself, which Sound Lab's tap leaves out,
// so they play untouched. Results are relative to the listener's own average,
// so the test needs no calibrated headphones; corrections are halved and capped
// so it never over-corrects.

import AVFoundation
import Observation
import SwiftUI

/// A pulsing sine tone in one ear.
final class TonePlayer: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private var node: AVAudioSourceNode?
    private var phase: Double = 0
    private var time: Double = 0
    private var rate: Double = 48000
    // Read on the audio thread; plain stores are fine for these values.
    var frequency: Double = 1000
    var level: Float = 0.01
    var pan: Float = 0  // -1 left, +1 right
    var playing = false

    func start() {
        guard node == nil else { playing = true; return }
        let format = engine.outputNode.inputFormat(forBus: 0)
        rate = format.sampleRate > 0 ? format.sampleRate : 48000
        let stereo = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
        let source = AVAudioSourceNode(format: stereo) { [unowned self] _, _, frameCount, buffers -> OSStatus in
            let list = UnsafeMutableAudioBufferListPointer(buffers)
            let left = list[0].mData!.assumingMemoryBound(to: Float.self)
            let right = list[1].mData!.assumingMemoryBound(to: Float.self)
            let step = 2 * Double.pi * self.frequency / self.rate
            for i in 0..<Int(frameCount) {
                // 350 ms on, 250 ms off, with soft edges: pulses are easier to notice.
                let cycle = self.time.truncatingRemainder(dividingBy: 0.6)
                var env: Float = cycle < 0.35 ? 1 : 0
                if cycle < 0.02 { env = Float(cycle / 0.02) }
                if cycle > 0.33 && cycle < 0.35 { env = Float((0.35 - cycle) / 0.02) }
                let sample = self.playing ? Float(sin(self.phase)) * self.level * env : 0
                left[i] = self.pan <= 0 ? sample : 0
                right[i] = self.pan >= 0 ? sample : 0
                self.phase += step
                if self.phase > 2 * Double.pi { self.phase -= 2 * Double.pi }
                self.time += 1 / self.rate
            }
            return noErr
        }
        engine.attach(source)
        engine.connect(source, to: engine.mainMixerNode, format: stereo)
        engine.mainMixerNode.outputVolume = 1
        node = source
        playing = true
        try? engine.start()
    }

    func stop() {
        playing = false
        engine.stop()
        if let node { engine.detach(node) }
        node = nil
    }
}

@MainActor
@Observable
final class HearingTest: Identifiable {
    let id = UUID()
    /// Pitches tested; each maps to the band nearest it.
    static let frequencies: [Float] = [125, 250, 500, 1000, 2000, 4000, 8000]
    private static let bandForFrequency: [Int] = [2, 3, 4, 5, 6, 7, 8]

    private let player = TonePlayer()
    private(set) var ear = 0  // 0 left, 1 right
    private(set) var index = 0
    private(set) var finished = false
    /// The slider, in dBFS: lower is quieter.
    var levelDB: Float = -40 {
        didSet { player.level = powf(10, levelDB / 20) }
    }
    /// Thresholds found, dBFS, per ear.
    private(set) var thresholds: [[Float]] = [[], []]

    var frequency: Float { Self.frequencies[index] }
    var step: Int { ear * Self.frequencies.count + index + 1 }
    var total: Int { Self.frequencies.count * 2 }
    var earName: String { ear == 0 ? "left" : "right" }

    func begin() {
        tone()
        player.start()
    }

    private func tone() {
        player.frequency = Double(frequency)
        player.pan = ear == 0 ? -1 : 1
        levelDB = -40
    }

    /// The listener says the tone is now just barely audible.
    func recordThreshold() {
        thresholds[ear].append(levelDB)
        if index + 1 < Self.frequencies.count {
            index += 1
        } else if ear == 0 {
            ear = 1
            index = 0
        } else {
            finished = true
            player.stop()
            return
        }
        tone()
    }

    func cancel() { player.stop() }

    /// Per-band corrections in dB for each ear, from the thresholds.
    var corrections: (left: [Float], right: [Float]) {
        let all = thresholds[0] + thresholds[1]
        guard thresholds[0].count == Self.frequencies.count, thresholds[1].count == Self.frequencies.count,
            !all.isEmpty
        else { return (Array(repeating: 0, count: 10), Array(repeating: 0, count: 10)) }
        let reference = all.sorted()[all.count / 2]  // the listener's own median
        func curve(_ ear: [Float]) -> [Float] {
            var bands = [Float](repeating: 0, count: 10)
            for (i, threshold) in ear.enumerated() {
                // Needed it louder than usual -> boost that band, at half strength, capped.
                let lift = (threshold - reference) * 0.5
                bands[Self.bandForFrequency[i]] = max(-4, min(8, lift))
            }
            // Ease the bands next to the tested ones so the curve stays smooth.
            bands[1] = bands[2] * 0.5
            bands[9] = bands[8] * 0.6
            return bands.map { ($0 * 2).rounded() / 2 }
        }
        return (curve(thresholds[0]), curve(thresholds[1]))
    }
}

struct HearingTestView: View {
    @State var test: HearingTest
    let engine: SoundLabEngine
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if test.finished { results } else { testing }
        }
        .padding(24)
        .frame(width: 460)
        .onAppear { test.begin() }
    }

    private var testing: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Hearing Match").font(.title2.bold())
                Spacer()
                Text("\(test.step) of \(test.total)").foregroundStyle(.secondary).monospacedDigit()
            }
            ProgressView(value: Double(test.step - 1), total: Double(test.total))
            Text("Wear your headphones in a quiet room, with the Mac's volume where you usually listen. Don't change the volume during the test.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Text("\(Int(test.frequency)) Hz in your \(test.earName) ear").font(.headline)
            Text("Lower the slider until the beeping is just barely audible, then press Next.")
            HStack {
                Image(systemName: "speaker.fill")
                Slider(value: $test.levelDB, in: -90 ... -10, step: 1)
                Image(systemName: "speaker.wave.3.fill")
            }
            Text(String(format: "%.0f dB", test.levelDB)).font(.caption).monospacedDigit().foregroundStyle(.secondary)
            HStack {
                Button("Next") { test.recordThreshold() }.keyboardShortcut(.defaultAction)
                Spacer()
                Button("Cancel") {
                    test.cancel()
                    close()
                }
            }
        }
    }

    private var results: some View {
        let c = test.corrections
        return VStack(alignment: .leading, spacing: 12) {
            Text("Your hearing match").font(.title2.bold())
            Text("Bands each ear hears less well get a gentle lift. It's saved into the profile in use\(engine.activeProfile.map { " (\($0))" } ?? "").")
                .foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 4) {
                GridRow {
                    Text("Band").foregroundStyle(.secondary)
                    Text("Left").foregroundStyle(.secondary)
                    Text("Right").foregroundStyle(.secondary)
                }
                ForEach(1..<10, id: \.self) { i in
                    GridRow {
                        Text(label(SoundLabSettings.bandFrequencies[i]))
                        Text(String(format: "%+.1f dB", c.left[i])).monospacedDigit()
                        Text(String(format: "%+.1f dB", c.right[i])).monospacedDigit()
                    }
                }
            }
            HStack {
                Button("Apply") {
                    engine.settings.hearingLeft = c.left
                    engine.settings.hearingRight = c.right
                    close()
                }
                .keyboardShortcut(.defaultAction)
                Button("Discard") { close() }
            }
        }
    }

    private func label(_ f: Float) -> String { f >= 1000 ? "\(Int(f / 1000)) kHz" : "\(Int(f)) Hz" }
}
