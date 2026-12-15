// Routes all of the Mac's audio through Sound Lab's chain.
//
// A Core Audio process tap (macOS 14.2+) captures every app's output except
// Sound Connect's own and mutes the original. A private aggregate device
// pairs that tap with the current output device (the headset), and an IO
// callback reads the tapped audio, runs `SoundLabChain`, and writes the
// result to the headset. When the output device changes, the route is
// rebuilt on the new one.

import AppKit
import AudioToolbox
import CoreAudio
import Foundation
import Observation
import os

@MainActor
@Observable
final class SoundLabEngine {
    static let shared = SoundLabEngine()
    private static let settingsKey = "SoundLabSettings"
    private static let customPresetsKey = "SoundLabCustomPresets"
    private static let profilesKey = "SoundLabProfiles"
    private static let activeProfileKey = "SoundLabActiveProfile"

    var settings: SoundLabSettings {
        didSet {
            guard settings != oldValue else { return }
            save()
            stage(settings)
            // Tweaks go straight into the profile in use.
            if let activeProfile, !suspendProfileSync { profiles[activeProfile] = stripped(settings) }
            if settings.enabled != oldValue.enabled {
                if !settings.enabled { pausedForCall = false; stop() }
                else if stepsAsideForCalls && Self.anotherAppIsRecording() { pauseForCall() }
                else { start() }
            }
        }
    }
    /// Presets the user saved, by name.
    var customPresets: [String: SoundLabSettings]
    /// One sound per person ("Adham", "Zaina"...). The active one follows every change.
    var profiles: [String: SoundLabSettings] {
        didSet { persist(profiles, Self.profilesKey) }
    }
    var activeProfile: String? {
        didSet { UserDefaults.standard.set(activeProfile, forKey: Self.activeProfileKey) }
    }
    /// Set while Discover tries A and B, so trials don't overwrite the profile.
    @ObservationIgnored var suspendProfileSync = false

    /// Steps aside while another app uses a microphone (FaceTime, Zoom,
    /// Teams...), so calls always get the plain, untouched audio path.
    var stepsAsideForCalls = UserDefaults.standard.object(forKey: "SoundLabStepAsideForCalls") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(stepsAsideForCalls, forKey: "SoundLabStepAsideForCalls")
            if !stepsAsideForCalls && pausedForCall { pausedForCall = false; if settings.enabled { start() } }
        }
    }
    /// True while processing is off because of a call.
    private(set) var pausedForCall = false
    @ObservationIgnored private var callWatcher: Timer?
    @ObservationIgnored private var quietSince: Date?

    // MARK: Automatic switching state

    /// Output device UID -> profile name, or `SoundLabEngine.offRule` to stay off on that device.
    var deviceRules: [String: String] {
        didSet { UserDefaults.standard.set(deviceRules, forKey: "SoundLabDeviceRules") }
    }
    /// Device UID -> its name, for showing rules.
    var deviceNames: [String: String] {
        didSet { UserDefaults.standard.set(deviceNames, forKey: "SoundLabDeviceNames") }
    }
    /// App bundle ID -> profile name, used while that app is in front.
    var appRules: [String: String] {
        didSet { UserDefaults.standard.set(appRules, forKey: "SoundLabAppRules") }
    }
    var appNames: [String: String] {
        didSet { UserDefaults.standard.set(appNames, forKey: "SoundLabAppNames") }
    }
    static let offRule = "__off__"
    /// The current output device, for the rules UI.
    private(set) var currentDeviceUID: String?
    private(set) var currentDeviceName: String?
    /// True while the current device's rule says to stay off.
    private(set) var offForDevice = false
    /// The profile chosen by hand or by the device, to return to when an app rule ends.
    @ObservationIgnored private var baseProfile: String?
    /// The app whose rule is in effect, if any.
    private(set) var appRuleActive: String?

    /// Pauses processing when nothing has played for a while, saving battery.
    var pausesWhenIdle = UserDefaults.standard.object(forKey: "SoundLabPauseWhenIdle") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(pausesWhenIdle, forKey: "SoundLabPauseWhenIdle")
            if !pausesWhenIdle && pausedIdle { pausedIdle = false; resumeIfAllowed() }
        }
    }
    private(set) var pausedIdle = false
    @ObservationIgnored private var silentSince: Date?
    /// Held down by the compare shortcut: plays the original sound.
    var bypassed = false {
        didSet { if #available(macOS 14.2, *) { (router as? TapRouter)?.setBypass(bypassed) } }
    }
    private(set) var status = "Off"
    private(set) var outputName: String?
    private(set) var running = false
    var meters: (input: Float, output: Float, reduction: Float) = (0, 0, 0)

    @ObservationIgnored private var router: AnyObject?
    @ObservationIgnored private var meterTimer: Timer?
    @ObservationIgnored private var listening = false

    private init() {
        let defaults = UserDefaults.standard
        settings = (defaults.data(forKey: Self.settingsKey)).flatMap {
            try? JSONDecoder().decode(SoundLabSettings.self, from: $0)
        } ?? SoundLabSettings()
        customPresets = (defaults.data(forKey: Self.customPresetsKey)).flatMap {
            try? JSONDecoder().decode([String: SoundLabSettings].self, from: $0)
        } ?? [:]
        profiles = (defaults.data(forKey: Self.profilesKey)).flatMap {
            try? JSONDecoder().decode([String: SoundLabSettings].self, from: $0)
        } ?? [:]
        activeProfile = defaults.string(forKey: Self.activeProfileKey)
        deviceRules = defaults.dictionary(forKey: "SoundLabDeviceRules") as? [String: String] ?? [:]
        deviceNames = defaults.dictionary(forKey: "SoundLabDeviceNames") as? [String: String] ?? [:]
        appRules = defaults.dictionary(forKey: "SoundLabAppRules") as? [String: String] ?? [:]
        appNames = defaults.dictionary(forKey: "SoundLabAppNames") as? [String: String] ?? [:]
        if let active = activeProfile, profiles[active] == nil { activeProfile = nil }
        if settings.enabled { Task { @MainActor in self.start() } }
        let watcher = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkForCalls() }
        }
        RunLoop.main.add(watcher, forMode: .common)
        callWatcher = watcher
        baseProfile = activeProfile
        refreshDevice()
        listenForOutputChanges()
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            let id = app?.bundleIdentifier
            MainActor.assumeIsolated { SoundLabEngine.shared.frontAppChanged(to: id) }
        }
    }

    static var isSupported: Bool {
        if #available(macOS 14.2, *) { return true }
        return false
    }

    /// Every Sound Lab setting back to neutral, keeping processing on or off as it is.
    func resetToDefaults() {
        var fresh = SoundLabSettings()
        fresh.enabled = settings.enabled
        settings = fresh
    }

    func savePreset(named name: String) {
        var copy = settings
        copy.enabled = false
        customPresets[name] = copy
        persistPresets()
    }

    var profileNames: [String] { profiles.keys.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending } }

    /// Saves the current sound as a profile (or overwrites one) and switches to it.
    func saveProfile(named name: String) {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty else { return }
        profiles[name] = stripped(settings)
        activeProfile = name
    }

    /// Loads someone's sound, keeping processing on or off as it is.
    func switchToProfile(_ name: String?) {
        baseProfile = name
        appRuleActive = nil
        applyProfile(name)
    }

    /// Loads a profile without changing which one the user picked.
    private func applyProfile(_ name: String?) {
        activeProfile = name
        guard let name, let profile = profiles[name] else { return }
        var copy = profile
        copy.enabled = settings.enabled
        suspendProfileSync = true
        settings = copy
        suspendProfileSync = false
    }

    func renameProfile(_ old: String, to new: String) {
        let new = new.trimmingCharacters(in: .whitespaces)
        guard !new.isEmpty, let profile = profiles[old], profiles[new] == nil else { return }
        profiles[old] = nil
        profiles[new] = profile
        if activeProfile == old { activeProfile = new }
    }

    func deleteProfile(_ name: String) {
        profiles[name] = nil
        if activeProfile == name { activeProfile = nil }
    }

    private func stripped(_ s: SoundLabSettings) -> SoundLabSettings {
        var copy = s
        copy.enabled = false
        return copy
    }

    private func persist(_ value: [String: SoundLabSettings], _ key: String) {
        if let data = try? JSONEncoder().encode(value) { UserDefaults.standard.set(data, forKey: key) }
    }

    func deletePreset(named name: String) {
        customPresets[name] = nil
        persistPresets()
    }

    func load(_ preset: SoundLabSettings) {
        var copy = preset
        copy.enabled = settings.enabled
        settings = copy
    }

    private func persistPresets() {
        if let data = try? JSONEncoder().encode(customPresets) {
            UserDefaults.standard.set(data, forKey: Self.customPresetsKey)
        }
    }

    private func save() {
        if let data = try? JSONEncoder().encode(settings) {
            UserDefaults.standard.set(data, forKey: Self.settingsKey)
        }
    }

    private func stage(_ s: SoundLabSettings) {
        if #available(macOS 14.2, *) { (router as? TapRouter)?.stage(s) }
    }

    func start() {
        guard !offForDevice, !pausedIdle, !pausedForCall else { stop(keepEnabled: true); return }
        guard #available(macOS 14.2, *) else {
            status = "Needs macOS 14.2 or newer"
            return
        }
        stop(keepEnabled: true)
        listenForOutputChanges()
        do {
            let router = try TapRouter(settings: settings)
            self.router = router
            outputName = router.outputName
            running = true
            router.setBypass(bypassed)
            status = "Processing → \(router.outputName)"
            meterTimer = Timer.scheduledTimer(withTimeInterval: 1 / 20, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, let router = self.router as? TapRouter else { return }
                    self.meters = router.readMeters()
                }
            }
        } catch {
            running = false
            status = "Couldn't start: \(error.localizedDescription). Allow Sound Connect under System Settings › Privacy & Security › Screen & System Audio Recording."
            NSLog("Sound Lab: \(error)")
        }
    }

    func stop(keepEnabled: Bool = false) {
        meterTimer?.invalidate()
        meterTimer = nil
        if #available(macOS 14.2, *) { (router as? TapRouter)?.tearDown() }
        router = nil
        running = false
        meters = (0, 0, 0)
        if !keepEnabled { status = "Off" }
    }

    private func pauseForCall() {
        stop(keepEnabled: true)
        pausedForCall = true
        quietSince = nil
        status = "Paused for a call: you hear the call untouched. Back when it ends."
    }

    /// Once a second: pause when a call starts, resume a moment after it ends.
    private func checkForCalls() {
        checkIdle()
        guard settings.enabled, stepsAsideForCalls, Self.isSupported else { return }
        let recording = Self.anotherAppIsRecording()
        if recording {
            quietSince = nil
            if running || !pausedForCall { pauseForCall() }
        } else if pausedForCall {
            // Wait 2 seconds of quiet so a call that blips the mic doesn't flap.
            if quietSince == nil { quietSince = Date() }
            if let quietSince, Date().timeIntervalSince(quietSince) >= 2 {
                pausedForCall = false
                self.quietSince = nil
                start()
            }
        }
    }

    // MARK: Battery saver

    /// Stops processing after 15 seconds with nothing playing, and starts
    /// again as soon as any app plays sound (the first moment plays unprocessed).
    private func checkIdle() {
        guard settings.enabled, pausesWhenIdle, Self.isSupported, !pausedForCall, !offForDevice else {
            silentSince = nil
            return
        }
        let playing = Self.anotherApp(isRunning: kAudioProcessPropertyIsRunningOutput)
        if playing {
            silentSince = nil
            if pausedIdle {
                pausedIdle = false
                start()
            }
        } else if !pausedIdle {
            if silentSince == nil { silentSince = Date() }
            if let silentSince, Date().timeIntervalSince(silentSince) >= 15 {
                pausedIdle = true
                self.silentSince = nil
                stop(keepEnabled: true)
                status = "Resting: nothing is playing. Starts again as soon as sound plays."
            }
        }
    }

    private func resumeIfAllowed() {
        if settings.enabled && !pausedForCall && !offForDevice && !pausedIdle { start() }
    }

    // MARK: Device and app rules

    /// Reads the current output device and applies its rule.
    func refreshDevice() {
        var output = AudioObjectID(kAudioObjectUnknown)
        _ = getProperty(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultOutputDevice, &output)
        guard output != kAudioObjectUnknown, let uid = deviceString(output, kAudioDevicePropertyDeviceUID) else { return }
        let name = deviceString(output, kAudioObjectPropertyName) ?? "Output"
        let changed = uid != currentDeviceUID
        currentDeviceUID = uid
        currentDeviceName = name
        if deviceNames[uid] != name { deviceNames[uid] = name }
        guard changed else { return }
        let rule = deviceRules[uid]
        let wasOff = offForDevice
        offForDevice = rule == Self.offRule
        if let rule, rule != Self.offRule, profiles[rule] != nil {
            baseProfile = rule
            if appRuleActive == nil { applyProfile(rule) }
        }
        if offForDevice {
            stop(keepEnabled: true)
            status = "Off on \(name), as set in Automatic Switching."
        } else if wasOff {
            resumeIfAllowed()
        }
    }

    /// Sets what happens on the device in use now: a profile name, `offRule`, or nil to remove the rule.
    func setRuleForCurrentDevice(_ rule: String?) {
        guard let uid = currentDeviceUID else { return }
        deviceRules[uid] = rule
        let previous = currentDeviceUID
        currentDeviceUID = nil  // force re-apply
        refreshDevice()
        if currentDeviceUID == nil { currentDeviceUID = previous }
        if rule == nil, offForDevice { offForDevice = false; resumeIfAllowed() }
    }

    func setAppRule(bundleID: String, name: String, profile: String?) {
        appRules[bundleID] = profile
        appNames[bundleID] = profile == nil ? nil : name
    }

    fileprivate func frontAppChanged(to bundleID: String?) {
        // Sound Connect's own windows don't count, so tweaking Sound Lab doesn't flip profiles.
        guard let bundleID, bundleID != Bundle.main.bundleIdentifier else { return }
        if let rule = appRules[bundleID], profiles[rule] != nil {
            appRuleActive = appNames[bundleID] ?? bundleID
            if activeProfile != rule { applyProfile(rule) }
        } else if appRuleActive != nil {
            appRuleActive = nil
            if activeProfile != baseProfile { applyProfile(baseProfile) }
        }
    }

    /// Whether any app other than Sound Connect is recording from a microphone.
    /// Reading this needs no microphone permission (macOS 14.2+).
    static func anotherAppIsRecording() -> Bool {
        anotherApp(isRunning: kAudioProcessPropertyIsRunningInput)
    }

    /// Whether any app other than Sound Connect has `selector` (running input or output) set.
    static func anotherApp(isRunning selector: AudioObjectPropertySelector) -> Bool {
        guard #available(macOS 14.2, *) else { return false }
        let system = AudioObjectID(kAudioObjectSystemObject)
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyProcessObjectList, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr else { return false }
        var processes = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &processes) == noErr else { return false }
        let ownPID = getpid()
        return processes.contains { process in
            var pidAddress = AudioObjectPropertyAddress(
                mSelector: kAudioProcessPropertyPID, mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain)
            var pid: pid_t = 0
            var pidSize = UInt32(MemoryLayout<pid_t>.size)
            // Sound Lab's own tap counts as input; never treat it as a call.
            if AudioObjectGetPropertyData(process, &pidAddress, 0, nil, &pidSize, &pid) == noErr, pid == ownPID {
                return false
            }
            var inputAddress = AudioObjectPropertyAddress(
                mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain)
            var running: UInt32 = 0
            var runningSize = UInt32(MemoryLayout<UInt32>.size)
            return AudioObjectGetPropertyData(process, &inputAddress, 0, nil, &runningSize, &running) == noErr
                && running != 0
        }
    }

    /// Rebuilds on the new device when headphones connect or disconnect.
    private func listenForOutputChanges() {
        guard !listening else { return }
        listening = true
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, .main) { _, _ in
            MainActor.assumeIsolated {
                let engine = SoundLabEngine.shared
                engine.refreshDevice()
                guard engine.settings.enabled, !engine.pausedForCall else { return }
                // Give the system a moment to settle on the new device.
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(400))
                    // A headset switching to its call mode changes the device; let the call have it.
                    if engine.stepsAsideForCalls && Self.anotherAppIsRecording() { engine.pauseForCall() }
                    else if !engine.pausedForCall { engine.start() }
                }
            }
        }
    }
}

enum SoundLabError: LocalizedError {
    case coreAudio(String, OSStatus)
    case noOutput

    var errorDescription: String? {
        switch self {
        case .coreAudio(let what, let status): "\(what) failed (\(status))"
        case .noOutput: "no output device"
        }
    }
}

@inline(__always)
private func check(_ status: OSStatus, _ what: String) throws {
    if status != noErr { throw SoundLabError.coreAudio(what, status) }
}

private func getProperty<T>(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, _ value: inout T,
    scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> OSStatus
{
    var address = AudioObjectPropertyAddress(mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain)
    var size = UInt32(MemoryLayout<T>.size)
    return AudioObjectGetPropertyData(object, &address, 0, nil, &size, &value)
}

private func deviceString(_ device: AudioObjectID, _ selector: AudioObjectPropertySelector) -> String? {
    var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var size = UInt32(MemoryLayout<CFString?>.size)
    var value: Unmanaged<CFString>?
    let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
    guard status == noErr, let value else { return nil }
    return value.takeRetainedValue() as String
}

/// Settings handed to the audio thread without blocking it.
private final class SettingsMailbox: @unchecked Sendable {
    private var lock = os_unfair_lock()
    private var pending: SoundLabSettings?

    func post(_ s: SoundLabSettings) {
        os_unfair_lock_lock(&lock)
        pending = s
        os_unfair_lock_unlock(&lock)
    }

    /// Called on the audio thread: never waits.
    func take() -> SoundLabSettings? {
        guard os_unfair_lock_trylock(&lock) else { return nil }
        defer { os_unfair_lock_unlock(&lock) }
        let s = pending
        pending = nil
        return s
    }
}

@available(macOS 14.2, *)
private final class TapRouter: @unchecked Sendable {
    private var tapID = AudioObjectID(kAudioObjectUnknown)
    private var aggregateID = AudioObjectID(kAudioObjectUnknown)
    private var procID: AudioDeviceIOProcID?
    private let chain: SoundLabChain
    private let mailbox = SettingsMailbox()
    private let queue = DispatchQueue(label: "SoundLab.io", qos: .userInteractive)
    let outputName: String

    init(settings: SoundLabSettings) throws {
        // The device the user listens on now, normally the headset.
        var output = AudioObjectID(kAudioObjectUnknown)
        try check(getProperty(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultOutputDevice, &output), "Reading the output device")
        guard output != kAudioObjectUnknown, let outputUID = deviceString(output, kAudioDevicePropertyDeviceUID) else {
            throw SoundLabError.noOutput
        }
        outputName = deviceString(output, kAudioObjectPropertyName) ?? "Output"

        // Tap everything but ourselves, and mute the original so only the processed copy is heard.
        var ownProcess = AudioObjectID(kAudioObjectUnknown)
        var pid = getpid()
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject, mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        _ = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, UInt32(MemoryLayout<pid_t>.size), &pid, &size, &ownProcess)
        let excluded = ownProcess == kAudioObjectUnknown ? [] : [ownProcess]
        let description = CATapDescription(stereoGlobalTapButExcludeProcesses: excluded)
        description.name = "Sound Lab"
        description.isPrivate = true
        description.muteBehavior = .mutedWhenTapped
        var newTap = AudioObjectID(kAudioObjectUnknown)
        try check(AudioHardwareCreateProcessTap(description, &newTap), "Creating the audio tap")

        let aggregate: [String: Any] = [
            "name": "Sound Lab",
            "uid": "com.soundconnect.soundlab.\(UUID().uuidString)",
            "master": outputUID,
            "private": true,
            "stacked": false,
            "tapautostart": true,
            "subdevices": [["uid": outputUID]],
            "taps": [["uid": description.uuid.uuidString, "drift": true]],
        ]
        var newAggregate = AudioObjectID(kAudioObjectUnknown)
        let status = AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &newAggregate)
        if status != noErr {
            AudioHardwareDestroyProcessTap(newTap)
            throw SoundLabError.coreAudio("Creating the Sound Lab device", status)
        }

        var rate = Float64(48000)
        _ = getProperty(newAggregate, kAudioDevicePropertyNominalSampleRate, &rate)
        tapID = newTap
        aggregateID = newAggregate
        chain = SoundLabChain(rate: Float(rate))
        chain.update(settings)

        let chain = self.chain
        let mailbox = self.mailbox
        let ioStatus = AudioDeviceCreateIOProcIDWithBlock(&procID, aggregateID, queue) { _, input, _, output, _ in
            if let s = mailbox.take() { chain.update(s) }
            TapRouter.render(chain: chain, input: input, output: output)
        }
        if ioStatus != noErr {
            tearDown()
            throw SoundLabError.coreAudio("Creating the audio callback", ioStatus)
        }
        let startStatus = AudioDeviceStart(aggregateID, procID)
        if startStatus != noErr {
            tearDown()
            throw SoundLabError.coreAudio("Starting audio", startStatus)
        }
    }

    func stage(_ s: SoundLabSettings) { mailbox.post(s) }

    func setBypass(_ on: Bool) { chain.bypass = on }

    func readMeters() -> (input: Float, output: Float, reduction: Float) { chain.readMeters() }

    func tearDown() {
        if aggregateID != kAudioObjectUnknown {
            if let procID {
                AudioDeviceStop(aggregateID, procID)
                AudioDeviceDestroyIOProcID(aggregateID, procID)
            }
            AudioHardwareDestroyAggregateDevice(aggregateID)
            aggregateID = AudioObjectID(kAudioObjectUnknown)
        }
        procID = nil
        if tapID != kAudioObjectUnknown {
            AudioHardwareDestroyProcessTap(tapID)
            tapID = AudioObjectID(kAudioObjectUnknown)
        }
    }

    /// Reads float32 stereo from the tap and writes the processed frames to
    /// the headset, whether either side is interleaved or not.
    private static func render(
        chain: SoundLabChain, input: UnsafePointer<AudioBufferList>, output: UnsafeMutablePointer<AudioBufferList>
    ) {
        let ins = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
        let outs = UnsafeMutableAudioBufferListPointer(output)
        guard let firstOut = outs.first else { return }
        let outInterleaved = outs.count == 1 && firstOut.mNumberChannels >= 2
        let outChannels = Int(max(firstOut.mNumberChannels, 1))
        let frames = Int(firstOut.mDataByteSize) / (MemoryLayout<Float>.size * (outInterleaved ? outChannels : 1))

        // Input, if the tap has delivered any.
        var inL: UnsafeMutablePointer<Float>?
        var inR: UnsafeMutablePointer<Float>?
        var inStride = 1
        var inFrames = 0
        // The tap's stream comes after any input the output device has (a
        // headset mic during a call), so read from the end of the list.
        if let last = ins.last, let data = last.mData {
            let p = data.assumingMemoryBound(to: Float.self)
            if last.mNumberChannels >= 2 {
                inStride = Int(last.mNumberChannels)
                inL = p
                inR = p + 1
                inFrames = Int(last.mDataByteSize) / (MemoryLayout<Float>.size * inStride)
            } else {
                inR = p
                inL = ins.count > 1 ? ins[ins.count - 2].mData?.assumingMemoryBound(to: Float.self) ?? p : p
                inFrames = Int(last.mDataByteSize) / MemoryLayout<Float>.size
            }
        }

        let outL: UnsafeMutablePointer<Float>?
        let outR: UnsafeMutablePointer<Float>?
        let outStride: Int
        if outInterleaved {
            let p = firstOut.mData?.assumingMemoryBound(to: Float.self)
            outL = p
            outR = p.map { $0 + 1 }
            outStride = outChannels
        } else {
            outL = firstOut.mData?.assumingMemoryBound(to: Float.self)
            outR = outs.count > 1 ? outs[1].mData?.assumingMemoryBound(to: Float.self) : nil
            outStride = 1
        }
        guard let outL else { return }

        for i in 0..<frames {
            var l: Float = 0
            var r: Float = 0
            if i < inFrames, let inL, let inR {
                l = inL[i * inStride]
                r = inR[i * inStride]
            }
            chain.process(&l, &r)
            if let outR {
                outL[i * outStride] = l
                outR[i * outStride] = r
            } else {
                outL[i * outStride] = (l + r) * 0.5
            }
        }
    }
}
