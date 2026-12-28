import AppKit
import SoundConnectCore
import SwiftUI

/// Sound Lab: the Mac-side processor plus precise headset noise control.
@MainActor
enum SoundLabWindow {
    private static var window: NSWindow?

    static func show(model: HeadsetModel) {
        if window == nil {
            let view = SoundLabView(model: model, engine: .shared)
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = "Sound Lab"
            window.styleMask = [.titled, .closable, .miniaturizable]
            window.isReleasedWhenClosed = false
            window.center()
            self.window = window
        }
        NSApp.activate()
        window?.makeKeyAndOrderFront(nil)
    }
}

private struct SoundLabView: View {
    let model: HeadsetModel
    @Bindable var engine: SoundLabEngine
    @State private var presetName = ""
    @State private var discover: DiscoverSession?
    @State private var confirmReset = false
    @State private var newProfileName = ""
    @State private var hearingTest: HearingTest?
    @State private var newAppID = ""
    @State private var newAppProfile = ""
    @State private var copiedToHeadset = false
    @State private var profileToDelete: String?

    var body: some View {
        HStack(alignment: .top, spacing: 22) {
            VStack(alignment: .leading, spacing: 16) {
                header
                Divider()
                equalizer
                Divider()
                bassSection
                Divider()
                pitchAndSpace
            }
            .frame(width: 560)
            Divider()
            VStack(alignment: .leading, spacing: 16) {
                profilesSection
                Divider()
                loudness
                Divider()
                meters
                Divider()
                noiseControl
                Spacer(minLength: 0)
                presets
            }
            .frame(width: 280)
            Divider()
            VStack(alignment: .leading, spacing: 16) {
                switching
                Divider()
                hearing
                Divider()
                extras
                Spacer(minLength: 0)
            }
            .frame(width: 300)
        }
        .padding(20)
        .fixedSize()
        .sheet(item: $hearingTest) { test in
            HearingTestView(test: test, engine: engine) { hearingTest = nil }
                .interactiveDismissDisabled()
        }
        .sheet(item: $discover) { session in
            DiscoverView(session: session) { discover = nil }
                .interactiveDismissDisabled()
        }
        .confirmationDialog("Reset Sound Lab to defaults?", isPresented: $confirmReset) {
            Button("Reset", role: .destructive) { engine.resetToDefaults() }
        } message: {
            Text("EQ, bass, pitch, loudness, width and balance go back to neutral. Saved presets are kept.")
        }
    }

    // MARK: Sections

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            Toggle(isOn: $engine.settings.enabled) {
                Text("Process all Mac audio").font(.headline)
            }
            .toggleStyle(.switch)
            .disabled(!SoundLabEngine.isSupported)
            HStack(spacing: 10) {
                Button {
                    discover = DiscoverSession(engine: engine)
                } label: {
                    Label("Discover My Sound…", systemImage: "wand.and.stars")
                }
                .buttonStyle(.borderedProminent)
                .disabled(!SoundLabEngine.isSupported)
                .help("Compare A and B a few times and Sound Lab finds the settings you like best")
                Button {
                    confirmReset = true
                } label: {
                    Label("Reset to Defaults", systemImage: "arrow.counterclockwise")
                }
                .help("Put every Sound Lab setting back to neutral")
            }
            Toggle("Step aside during calls (FaceTime, Zoom, Teams…)", isOn: $engine.stepsAsideForCalls)
                .help("While any app uses a microphone, Sound Lab turns its processing off so calls sound normal")
            Text(engine.status)
                .font(.callout)
                .foregroundStyle(engine.running ? .green : (engine.pausedForCall || engine.pausedIdle || engine.offForDevice ? .orange : .secondary))
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var equalizer: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("10-Band Equalizer").font(.headline)
                Spacer()
                Text("Width").foregroundStyle(.secondary)
                Slider(value: $engine.settings.bandQ, in: 0.4...4).frame(width: 90)
                Button("Reset") { engine.settings.bands = Array(repeating: 0, count: 10) }
            }
            HStack(alignment: .bottom, spacing: 8) {
                LabSlider(label: "Pre", unit: "dB", value: $engine.settings.preamp, range: -24...12, step: 0.5)
                Divider().frame(height: 190)
                ForEach(0..<10, id: \.self) { i in
                    LabSlider(
                        label: Self.bandLabel(SoundLabSettings.bandFrequencies[i]), unit: "dB",
                        value: bandBinding(i), range: -15...15, step: 0.5)
                }
            }
        }
    }

    private var bassSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Bass").font(.headline)
            row("Bass level", value: engine.settings.bass <= SoundLabSettings.bassOff ? "Off" : String(format: "%+.1f dB", engine.settings.bass)) {
                Slider(value: $engine.settings.bass, in: SoundLabSettings.bassOff...12, step: 0.5)
            }
            row("Bass corner", value: "\(Int(engine.settings.bassHz)) Hz") {
                Slider(value: $engine.settings.bassHz, in: 40...400, step: 5)
            }
            row("Sub-bass guard", value: engine.settings.subGuardHz == 0 ? "Off" : "\(Int(engine.settings.subGuardHz)) Hz") {
                Slider(value: $engine.settings.subGuardHz, in: 0...150, step: 5)
            }
            Text("The guard removes everything below its frequency very steeply (48 dB/octave). 50–80 Hz stops deep bass from setting off noise cancelling flutter.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var pitchAndSpace: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Pitch and Space").font(.headline)
            row("Pitch", value: String(format: "%+.1f st", engine.settings.pitch)) {
                Slider(value: $engine.settings.pitch, in: -12...12, step: 0.1)
            }
            row("Stereo width", value: engine.settings.width == 0 ? "Mono" : String(format: "%.0f%%", engine.settings.width * 100)) {
                Slider(value: $engine.settings.width, in: 0...2, step: 0.05)
            }
            row("Balance", value: balanceText) {
                Slider(value: $engine.settings.balance, in: -1...1, step: 0.02)
            }
        }
    }

    private var loudness: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Loudness Maximizer").font(.headline)
            Toggle("Limiter", isOn: $engine.settings.limiter)
            labeled("Drive", String(format: "+%.1f dB", engine.settings.drive)) {
                Slider(value: $engine.settings.drive, in: 0...24, step: 0.5)
            }
            labeled("Ceiling", String(format: "%.1f dB", engine.settings.ceiling)) {
                Slider(value: $engine.settings.ceiling, in: -12...0, step: 0.1)
            }
            labeled("Output", String(format: "%+.1f dB", engine.settings.output)) {
                Slider(value: $engine.settings.output, in: -24...6, step: 0.5)
            }
            Text("Drive pushes quiet parts up while the limiter keeps peaks under the ceiling.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var meters: some View {
        VStack(alignment: .leading, spacing: 6) {
            Meter(title: "In", value: engine.meters.input)
            Meter(title: "Out", value: engine.meters.output)
            Meter(title: "Limit", value: engine.meters.reduction, tint: .orange)
        }
    }

    /// The headset's own noise control, every step it allows.
    @ViewBuilder private var noiseControl: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Headset Noise Control").font(.headline)
            if let device = model.device, !device.modes.isEmpty {
                Picker("Mode", selection: modeBinding) {
                    ForEach(device.modes, id: \.mode) { mode in Text(mode.name).tag(Optional(mode.mode)) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                if model.mode == .ambient, let ambient = device.ambient {
                    let level = Int(model.ambientLevel ?? ambient.maxLevel)
                    labeled("Ambient level", "\(level) / \(ambient.maxLevel)") {
                        HStack(spacing: 4) {
                            Button("−") { setAmbient(level - 1, ambient) }
                            Slider(value: ambientBinding(ambient), in: Double(ambient.minLevel)...Double(ambient.maxLevel), step: 1)
                            Button("+") { setAmbient(level + 1, ambient) }
                        }
                    }
                    if ambient.focusOnVoice {
                        Toggle("Focus on Voice", isOn: Binding(
                            get: { model.focusOnVoice == true },
                            set: { model.change(.focusOnVoice(on: $0)) }))
                    }
                }
                Text("The WH-1000XM5 has no adjustable noise cancelling strength in its firmware; these are all the steps it exposes.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            } else {
                Text("Connect your headphones to change noise control.").foregroundStyle(.secondary)
            }
        }
    }

    // MARK: Automatic switching

    private var switching: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Automatic Switching").font(.headline)
            Text("On \(engine.currentDeviceName ?? "this output")").font(.subheadline)
            Picker("Use", selection: Binding(
                get: { engine.currentDeviceUID.flatMap { engine.deviceRules[$0] } ?? "" },
                set: { engine.setRuleForCurrentDevice($0.isEmpty ? nil : $0) })
            ) {
                Text("Don't switch").tag("")
                Text("Sound Lab off").tag(SoundLabEngine.offRule)
                ForEach(engine.profileNames, id: \.self) { Text($0).tag($0) }
            }
            .labelsHidden()
            let others = engine.deviceRules.filter { $0.key != engine.currentDeviceUID }
            ForEach(others.keys.sorted(), id: \.self) { uid in
                HStack {
                    Text("\(engine.deviceNames[uid] ?? "Device"): \(ruleName(others[uid]!))")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button { engine.deviceRules[uid] = nil } label: { Image(systemName: "xmark.circle") }
                        .buttonStyle(.borderless)
                }
            }

            Text("By app (while it's in front)").font(.subheadline).padding(.top, 4)
            ForEach(engine.appRules.keys.sorted(), id: \.self) { id in
                HStack {
                    Text("\(engine.appNames[id] ?? id) → \(engine.appRules[id] ?? "")").font(.caption)
                    Spacer()
                    Button { engine.setAppRule(bundleID: id, name: "", profile: nil) } label: {
                        Image(systemName: "xmark.circle")
                    }
                    .buttonStyle(.borderless)
                }
            }
            if engine.profileNames.isEmpty {
                Text("Make a profile first, then pick which apps use it.")
                    .font(.caption).foregroundStyle(.secondary)
            } else {
                HStack {
                    Picker("App", selection: $newAppID) {
                        Text("App…").tag("")
                        ForEach(runningApps, id: \.id) { app in Text(app.name).tag(app.id) }
                    }
                    .labelsHidden()
                    Picker("Profile", selection: $newAppProfile) {
                        Text("Profile…").tag("")
                        ForEach(engine.profileNames, id: \.self) { Text($0).tag($0) }
                    }
                    .labelsHidden()
                    Button("Add") {
                        let name = runningApps.first { $0.id == newAppID }?.name ?? newAppID
                        engine.setAppRule(bundleID: newAppID, name: name, profile: newAppProfile)
                        newAppID = ""
                        newAppProfile = ""
                    }
                    .disabled(newAppID.isEmpty || newAppProfile.isEmpty)
                }
            }
            if let app = engine.appRuleActive {
                Text("Using \(app)'s profile right now").font(.caption).foregroundStyle(.orange)
            }
        }
    }

    private func ruleName(_ rule: String) -> String { rule == SoundLabEngine.offRule ? "Sound Lab off" : rule }

    private var runningApps: [AppChoice] {
        NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular && $0.bundleIdentifier != nil && $0.bundleIdentifier != Bundle.main.bundleIdentifier }
            .map { AppChoice(id: $0.bundleIdentifier!, name: $0.localizedName ?? $0.bundleIdentifier!) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
    }

    // MARK: Hearing

    private var hearing: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Hearing Match").font(.headline)
            Text("A 3-minute test that tunes each ear separately for whoever is listening. Saved into the profile in use.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("Take the Test…") { hearingTest = HearingTest() }
                if hasHearingMatch {
                    Button("Clear") {
                        engine.settings.hearingLeft = Array(repeating: 0, count: 10)
                        engine.settings.hearingRight = Array(repeating: 0, count: 10)
                    }
                }
            }
            if hasHearingMatch {
                Text("Hearing match is on for this profile").font(.caption).foregroundStyle(.green)
            }
        }
    }

    private var hasHearingMatch: Bool {
        (engine.settings.hearingLeft + engine.settings.hearingRight).contains { abs($0) > 0.01 }
    }

    // MARK: Extras

    private var extras: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Extras").font(.headline)
            labeled("Crossfeed", engine.settings.crossfeed == 0 ? "Off" : String(format: "%.0f%%", engine.settings.crossfeed * 100)) {
                Slider(value: $engine.settings.crossfeed, in: 0...1, step: 0.05)
            }
            Toggle("Volume leveler (evens out loud and quiet)", isOn: $engine.settings.leveler)
            if engine.settings.leveler {
                labeled("Leveler strength", String(format: "%.0f%%", engine.settings.levelerAmount * 100)) {
                    Slider(value: $engine.settings.levelerAmount, in: 0...1, step: 0.05)
                }
            }
            Toggle("Rest when nothing is playing (saves battery)", isOn: $engine.pausesWhenIdle)
            Button(copiedToHeadset ? "Copied to headset ✓" : "Copy Sound to Headset EQ") { copyToHeadset() }
                .disabled(model.device?.equalizer != .fiveBands)
                .help("Saves a 5-band version of this sound into the headphones, so your phone gets it too")
            Text("Tip: with the headset's EQ set, turn Sound Lab off on this Mac (or set the headset to Flat) so the sound isn't doubled.")
                .font(.caption2).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Text(SoundLabHotKeys.help).font(.caption2).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    /// The headset's own EQ: 400 Hz, 1k, 2.5k, 6.3k, 16k (±10) and Clear Bass (±10).
    private func copyToHeadset() {
        let s = engine.settings
        let rate: Float = 48000
        var filters: [Biquad] = [.lowShelf(s.bassHz, gainDB: max(s.bass, SoundLabSettings.bassOff), rate: rate)]
        for (i, f) in SoundLabSettings.bandFrequencies.enumerated() {
            filters.append(.peaking(f, q: s.bandQ, gainDB: i < s.bands.count ? s.bands[i] : 0, rate: rate))
            let ear = ((i < s.hearingLeft.count ? s.hearingLeft[i] : 0) + (i < s.hearingRight.count ? s.hearingRight[i] : 0)) / 2
            filters.append(.peaking(f, q: 1.0, gainDB: ear, rate: rate))
        }
        func response(_ f: Float) -> Float { filters.reduce(0) { $0 + $1.magnitudeDB(at: f, rate: rate) } }
        func step(_ db: Float) -> Int8 { Int8(max(-10, min(10, db.rounded()))) }
        let bands = [400, 1000, 2500, 6300, 16000].map { step(response(Float($0))) }
        let clearBass = step(response(60) - response(400))
        model.change(.equalizerBands(bands: .five(clearBass: clearBass, bands: bands)))
        copiedToHeadset = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { copiedToHeadset = false }
    }

    /// One sound per person. Changes save into the active profile as you make them.
    private var profilesSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Profiles").font(.headline)
            Picker("Listening as", selection: Binding(
                get: { engine.activeProfile ?? "" },
                set: { engine.switchToProfile($0.isEmpty ? nil : $0) })
            ) {
                Text("No profile").tag("")
                ForEach(engine.profileNames, id: \.self) { Text($0).tag($0) }
            }
            HStack {
                TextField("New profile (e.g. Zaina)", text: $newProfileName).textFieldStyle(.roundedBorder)
                    .onSubmit(addProfile)
                Button("Add", action: addProfile)
                    .disabled(newProfileName.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            if let active = engine.activeProfile {
                HStack {
                    Text("Saving changes to \(active)").font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button("Delete", role: .destructive) { profileToDelete = active }
                        .controlSize(.small)
                }
            } else {
                Text("Add a profile to keep this sound under a name. New profiles start from the current sound.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .confirmationDialog(
            "Delete the profile \(profileToDelete ?? "")?",
            isPresented: Binding(get: { profileToDelete != nil }, set: { if !$0 { profileToDelete = nil } })
        ) {
            Button("Delete", role: .destructive) {
                if let name = profileToDelete { engine.deleteProfile(name) }
                profileToDelete = nil
            }
        } message: {
            Text("The current sound stays on; only the saved profile is removed.")
        }
    }

    private func addProfile() {
        let name = newProfileName.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        engine.saveProfile(named: name)
        newProfileName = ""
    }

    private var presets: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Presets").font(.headline)
            Menu("Load Preset") {
                ForEach(SoundLabPreset.allCases) { preset in
                    Button(preset.rawValue) { engine.settings = preset.apply(to: engine.settings) }
                }
                if !engine.customPresets.isEmpty {
                    Divider()
                    ForEach(engine.customPresets.keys.sorted(), id: \.self) { name in
                        Button(name) { if let p = engine.customPresets[name] { engine.load(p) } }
                    }
                }
            }
            HStack {
                TextField("Name", text: $presetName).textFieldStyle(.roundedBorder)
                Button("Save") {
                    let name = presetName.trimmingCharacters(in: .whitespaces)
                    guard !name.isEmpty else { return }
                    engine.savePreset(named: name)
                    presetName = ""
                }
            }
            if !engine.customPresets.isEmpty {
                Menu("Delete Preset") {
                    ForEach(engine.customPresets.keys.sorted(), id: \.self) { name in
                        Button(name) { engine.deletePreset(named: name) }
                    }
                }
            }
        }
    }

    // MARK: Helpers

    private var balanceText: String {
        let b = engine.settings.balance
        if abs(b) < 0.01 { return "Center" }
        return String(format: "%.0f%% %@", abs(b) * 100, b < 0 ? "L" : "R")
    }

    private func bandBinding(_ i: Int) -> Binding<Float> {
        Binding(
            get: { i < engine.settings.bands.count ? engine.settings.bands[i] : 0 },
            set: { value in
                var bands = engine.settings.bands
                while bands.count < 10 { bands.append(0) }
                bands[i] = value
                engine.settings.bands = bands
            })
    }

    private var modeBinding: Binding<ListeningMode?> {
        Binding(get: { model.mode }, set: { if let mode = $0 { model.change(.mode(mode: mode)) } })
    }

    private func ambientBinding(_ ambient: Ambient) -> Binding<Double> {
        Binding(
            get: { Double(model.ambientLevel ?? ambient.maxLevel) },
            set: { setAmbient(Int($0.rounded()), ambient) })
    }

    private func setAmbient(_ level: Int, _ ambient: Ambient) {
        let clamped = min(max(level, Int(ambient.minLevel)), Int(ambient.maxLevel))
        model.change(.ambientLevel(level: UInt8(clamped)))
    }

    private func row(_ title: String, value: String, @ViewBuilder control: () -> some View) -> some View {
        HStack {
            Text(title).frame(width: 110, alignment: .leading)
            control()
            Text(value).monospacedDigit().frame(width: 70, alignment: .trailing).foregroundStyle(.secondary)
        }
    }

    private func labeled(_ title: String, _ value: String, @ViewBuilder control: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(title)
                Spacer()
                Text(value).monospacedDigit().foregroundStyle(.secondary)
            }
            control()
        }
    }

    private static func bandLabel(_ f: Float) -> String {
        f >= 1000 ? "\(Int(f / 1000))k" : "\(Int(f))"
    }
}

private struct AppChoice: Hashable {
    let id: String
    let name: String
}

/// A vertical slider with its value above and label below.
private struct LabSlider: View {
    let label: String
    let unit: String
    @Binding var value: Float
    let range: ClosedRange<Float>
    let step: Float

    var body: some View {
        VStack(spacing: 6) {
            Text(String(format: "%+.1f", value)).font(.caption).monospacedDigit().foregroundStyle(.secondary)
            Slider(value: $value, in: range, step: step)
                .frame(width: 150)
                .rotationEffect(.degrees(-90))
                .frame(width: 34, height: 150)
            Text(label).font(.caption)
        }
        .onTapGesture(count: 2) { value = 0 }
        .help("\(label): double-click to reset")
    }
}

private struct Meter: View {
    let title: String
    let value: Float
    var tint: Color = .green

    var body: some View {
        HStack {
            Text(title).font(.caption).frame(width: 36, alignment: .leading)
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(.quaternary)
                    Capsule().fill(value > 0.97 && tint == .green ? .red : tint)
                        .frame(width: geo.size.width * CGFloat(min(max(value, 0), 1)))
                }
            }
            .frame(height: 8)
        }
    }
}
