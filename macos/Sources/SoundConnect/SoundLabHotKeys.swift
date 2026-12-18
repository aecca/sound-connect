import Carbon.HIToolbox
import Foundation

/// Sound Lab's keyboard shortcuts, working in every app with no permission
/// needed (Carbon hot keys):
///
///   ⌃⌥⌘S  turn Sound Lab on or off
///   ⌃⌥⌘P  next profile
///   ⌃⌥⌘B  hold to hear the original sound, let go to hear Sound Lab again
///
/// Installed after Sound Connect's own ⌃⌥⌘N handler, so this one sees hot
/// key events first. It handles only its own IDs and passes everything else
/// on, which keeps ⌃⌥⌘N working.
@MainActor
final class SoundLabHotKeys {
    static let shared = SoundLabHotKeys()
    nonisolated private static let signature = OSType(0x534C_4142)  // "SLAB"
    private static let modifiers = UInt32(controlKey | optionKey | cmdKey)
    static let help = "⌃⌥⌘S on/off · ⌃⌥⌘P next profile · hold ⌃⌥⌘B to compare with the original"

    private enum Key: UInt32, CaseIterable {
        case toggle = 1, nextProfile = 2, bypass = 3

        var code: UInt32 {
            switch self {
            case .toggle: UInt32(kVK_ANSI_S)
            case .nextProfile: UInt32(kVK_ANSI_P)
            case .bypass: UInt32(kVK_ANSI_B)
            }
        }
    }

    private var refs: [EventHotKeyRef?] = []
    private var installed = false

    func install() {
        guard !installed else { return }
        installed = true
        var specs = [
            EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)),
            EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyReleased)),
        ]
        InstallEventHandler(
            GetApplicationEventTarget(),
            { _, event, _ in
                guard let event else { return OSStatus(eventNotHandledErr) }
                var id = EventHotKeyID()
                let status = GetEventParameter(
                    event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
                    MemoryLayout<EventHotKeyID>.size, nil, &id)
                guard status == noErr, id.signature == SoundLabHotKeys.signature, let key = Key(rawValue: id.id) else {
                    return OSStatus(eventNotHandledErr)
                }
                let pressed = GetEventKind(event) == UInt32(kEventHotKeyPressed)
                MainActor.assumeIsolated { SoundLabHotKeys.handle(key, pressed: pressed) }
                return noErr
            },
            2, &specs, nil, nil)

        for key in Key.allCases {
            var ref: EventHotKeyRef?
            let id = EventHotKeyID(signature: Self.signature, id: key.rawValue)
            let status = RegisterEventHotKey(key.code, Self.modifiers, id, GetApplicationEventTarget(), 0, &ref)
            if status != noErr { NSLog("Sound Lab: shortcut \(key) unavailable (\(status))") }
            refs.append(ref)
        }
    }

    private static func handle(_ key: Key, pressed: Bool) {
        let engine = SoundLabEngine.shared
        switch key {
        case .toggle:
            if pressed { engine.settings.enabled.toggle() }
        case .nextProfile:
            guard pressed else { return }
            let names = engine.profileNames
            guard !names.isEmpty else { return }
            let next: String
            if let current = engine.activeProfile, let i = names.firstIndex(of: current) {
                next = names[(i + 1) % names.count]
            } else {
                next = names[0]
            }
            engine.switchToProfile(next)
            if !engine.settings.enabled { engine.settings.enabled = true }
        case .bypass:
            engine.bypassed = pressed
        }
    }
}
