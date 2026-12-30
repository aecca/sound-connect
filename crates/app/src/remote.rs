//! Every setting of the panel for other programs, such as a status bar's own
//! panel: `sound-connect settings` prints them all as JSON and `sound-connect
//! set <setting> <value>` changes one. Settings and their choices go by IDs
//! that stay the same, and only what the headset has is listed or accepted.

use gpui_kit::{App, Entity};
use sc_bluetooth::PairedHeadset;
use sc_core::{
    AutoOff, Battery, Device, Earbud, EqBands, EqPreset, Feature, ListeningMode, NoiseButton, QuickAccess, Setting,
    SpeakToChatEnd, Tap, TouchFunction, VoiceSensitivity,
};
use serde_json::{Value, json};

use crate::calls::Calls;
use crate::headset::{Connection, Headset};
use crate::settings::{self, Settings};

const FEATURES: [(Feature, &str); 7] = [
    (Feature::SpeakToChat, "speak-to-chat"),
    (Feature::Dsee, "dsee"),
    (Feature::VoicePrompts, "voice-prompts"),
    (Feature::PauseWhenTakenOff, "pause-when-taken-off"),
    (Feature::ActionButtonNoiseCancelling, "action-button-noise-cancelling"),
    (Feature::TouchControls, "touch-controls"),
    (Feature::SoundQuality, "sound-quality"),
];

const NOISE_BUTTON: [(NoiseButton, &str); 4] = [
    (NoiseButton::NoiseCancellingAmbientOff, "noise-cancelling-ambient-off"),
    (NoiseButton::NoiseCancellingAmbient, "noise-cancelling-ambient"),
    (NoiseButton::NoiseCancellingOff, "noise-cancelling-off"),
    (NoiseButton::AmbientOff, "ambient-off"),
];

const TOUCH: [(TouchFunction, &str); 4] = [
    (TouchFunction::NoiseControl, "noise-control"),
    (TouchFunction::Playback, "playback"),
    (TouchFunction::Volume, "volume"),
    (TouchFunction::Nothing, "nothing"),
];

const QUICK_ACCESS: [(QuickAccess, &str); 2] = [(QuickAccess::Nothing, "nothing"), (QuickAccess::Spotify, "spotify")];

const SENSITIVITY: [(VoiceSensitivity, &str); 3] =
    [(VoiceSensitivity::Auto, "auto"), (VoiceSensitivity::High, "high"), (VoiceSensitivity::Low, "low")];

const SPEAK_TO_CHAT_END: [(SpeakToChatEnd, &str); 4] = [
    (SpeakToChatEnd::Short, "short"),
    (SpeakToChatEnd::Standard, "standard"),
    (SpeakToChatEnd::Long, "long"),
    (SpeakToChatEnd::Never, "never"),
];

const PRESETS: [(EqPreset, &str); 16] = [
    (EqPreset::Off, "off"),
    (EqPreset::Bright, "bright"),
    (EqPreset::Excited, "excited"),
    (EqPreset::Mellow, "mellow"),
    (EqPreset::Relaxed, "relaxed"),
    (EqPreset::Vocal, "vocal"),
    (EqPreset::TrebleBoost, "treble-boost"),
    (EqPreset::BassBoost, "bass-boost"),
    (EqPreset::Speech, "speech"),
    (EqPreset::Heavy, "heavy"),
    (EqPreset::Clear, "clear"),
    (EqPreset::Hard, "hard"),
    (EqPreset::Soft, "soft"),
    (EqPreset::Manual, "manual"),
    (EqPreset::Custom1, "custom-1"),
    (EqPreset::Custom2, "custom-2"),
];

fn id_of<T: Copy + PartialEq>(ids: &[(T, &'static str)], value: T) -> Option<&'static str> {
    ids.iter().find(|(known, _)| *known == value).map(|(_, id)| *id)
}

fn from_id<T: Copy>(ids: &[(T, &'static str)], id: &str) -> Option<T> {
    ids.iter().find(|(_, known)| *known == id).map(|(value, _)| *value)
}

fn auto_off_id(auto_off: AutoOff) -> String {
    match auto_off {
        AutoOff::Never => "never".into(),
        AutoOff::Minutes(minutes) => format!("{minutes}m"),
        AutoOff::WhenTakenOff => "when-taken-off".into(),
    }
}

/// A setting with a few choices: the current one, and all there are.
fn choice<T: Copy + PartialEq>(ids: &[(T, &'static str)], current: Option<T>, choices: &[T]) -> Value {
    match current {
        Some(current) if !choices.is_empty() => json!({
            "value": id_of(ids, current),
            "choices": choices.iter().filter_map(|&choice| id_of(ids, choice)).collect::<Vec<_>>(),
        }),
        _ => Value::Null,
    }
}

/// Everything the panel shows, as one line of JSON.
pub fn json(headset: &Headset, settings: &Settings, calls_supported: bool) -> String {
    let battery = |battery: Option<Battery>| battery.map(|b| json!({ "level": b.level, "charging": b.charging }));
    let mut state = json!({
        "connection": match headset.connection {
            Connection::Searching => "searching",
            Connection::Connected => "connected",
            Connection::Unsupported(_) => "unsupported",
        },
        "problem": match &headset.connection {
            Connection::Unsupported(reason) => Some(reason.as_str()),
            _ => headset.notice,
        },
        "connecting": headset.connecting,
        "paired": headset.paired.iter().map(|p| json!({ "address": p.address, "name": p.name })).collect::<Vec<_>>(),
        "name": headset.name,
        "codec": headset.codec,
        "battery": battery(headset.battery),
        "left-battery": battery(headset.left_battery),
        "right-battery": battery(headset.right_battery),
        "case-battery": battery(headset.case_battery),
        "ambient-during-calls": (calls_supported && headset.offers(ListeningMode::Ambient))
            .then_some(settings.ambient_during_calls),
        "low-battery-alerts": settings.low_battery_alerts,
        "mode-pop-up": settings.mode_pop_up,
        "device": null,
    });
    if let Some(device) = headset.device.as_ref().filter(|_| headset.connection == Connection::Connected) {
        state["device"] = device_json(headset, device);
    }
    state.to_string()
}

fn device_json(headset: &Headset, device: &Device) -> Value {
    let quick = headset.quick_access;
    let touch = headset.touch_functions;
    let features = device
        .features
        .iter()
        .filter_map(|feature| Some(json!({ "id": id_of(&FEATURES, *feature)?, "on": headset.features.get(feature)? })));
    json!({
        "model": format!("{} {}", device.brand.name(), device.model),
        "mode": headset.mode.map(ListeningMode::id),
        "modes": device.modes.iter().map(|mode| mode.mode.id()).collect::<Vec<_>>(),
        "ambient": device.ambient.as_ref().map(|ambient| json!({
            "level": headset.ambient_level,
            "min": ambient.levels.start(),
            "max": ambient.levels.end(),
            "focus-on-voice": ambient.focus_on_voice.then_some(headset.focus_on_voice.unwrap_or(false)),
        })),
        "features": features.collect::<Vec<_>>(),
        "voice-sensitivity": choice(&SENSITIVITY, headset.voice_sensitivity.filter(|_| device.speak_to_chat_options),
            &VoiceSensitivity::ALL),
        "speak-to-chat-end": choice(&SPEAK_TO_CHAT_END,
            headset.speak_to_chat_end.filter(|_| device.speak_to_chat_options), &SpeakToChatEnd::ALL),
        "auto-off": headset.auto_off.filter(|_| !device.auto_off.is_empty()).map(|auto_off| json!({
            "value": auto_off_id(auto_off),
            "choices": device.auto_off.iter().copied().map(auto_off_id).collect::<Vec<_>>(),
        })),
        "noise-button": choice(&NOISE_BUTTON, headset.noise_button, &device.noise_button),
        "touch-left": choice(&TOUCH, touch.map(|touch| touch.0), &device.touch_functions),
        "touch-right": choice(&TOUCH, touch.map(|touch| touch.1), &device.touch_functions),
        "quick-access-double": choice(&QUICK_ACCESS, quick.map(|quick| quick.0), &device.quick_access),
        "quick-access-triple": choice(&QUICK_ACCESS, quick.map(|quick| quick.1), &device.quick_access),
        "equalizer": headset.equalizer.map(|equalizer| {
            // Clear Bass comes last, after the five bands.
            let (bands, min, max): (Vec<i16>, i8, i8) = match equalizer.bands {
                EqBands::Five { clear_bass, bands } => {
                    (bands.into_iter().chain([clear_bass]).map(i16::from).collect(), -10, 10)
                }
                EqBands::Ten(bands) => (bands.into_iter().map(i16::from).collect(), 0, 12),
            };
            json!({
                "preset": id_of(&PRESETS, equalizer.preset),
                "presets": equalizer.bands.layout().presets().iter().filter_map(|&preset| id_of(&PRESETS, preset))
                    .collect::<Vec<_>>(),
                "bands": bands, "min": min, "max": max,
            })
        }),
        "optimizing": device.noise_optimizer.then_some(headset.optimizing),
        "play-from": headset.connected_devices.iter()
            .map(|d| json!({ "id": d.id, "name": d.name, "playing": d.playing })).collect::<Vec<_>>(),
        "devices": headset.paired_devices.iter()
            .map(|d| json!({ "id": d.id, "name": d.name, "connected": d.connected, "this-device": d.this_device }))
            .collect::<Vec<_>>(),
        "power-off": device.power_off,
    })
}

/// The full state, as `settings` prints it.
pub fn current(headset: &Entity<Headset>, cx: &App) -> String {
    let calls_supported = cx.try_global::<Calls>().is_some_and(|calls| calls.supported);
    json(headset.read(cx), cx.global::<Settings>(), calls_supported)
}

/// Runs `set <key> <value>`.
pub fn set(headset: &Entity<Headset>, key: &str, value: &str, cx: &mut App) -> Result<String, String> {
    let app_setting: Option<fn(&mut Settings, bool)> = match key {
        "ambient-during-calls" => Some(|settings, on| settings.ambient_during_calls = on),
        "low-battery-alerts" => Some(|settings, on| settings.low_battery_alerts = on),
        "mode-pop-up" => Some(|settings, on| settings.mode_pop_up = on),
        _ => None,
    };
    if let Some(apply) = app_setting {
        let on = switch(value).ok_or_else(|| refused(key, value))?;
        settings::change(cx, |settings| apply(settings, on));
        return Ok(String::new());
    }
    headset.update(cx, |headset, cx| {
        if key == "connect" {
            let paired = to_connect(headset, value).ok_or_else(|| refused(key, value))?;
            headset.connect(&paired, cx);
            return Ok(String::new());
        }
        let device = headset.device.as_ref().filter(|_| headset.connection == Connection::Connected);
        let device = device.ok_or("No headphones are connected.")?;
        let setting = setting_for(headset, device, key, value).ok_or_else(|| refused(key, value))?;
        headset.change(setting, cx);
        Ok(String::new())
    })
}

/// The paired headset to connect. None while one is connected: the link
/// ignores the request then, so the app would wait for it forever.
fn to_connect(headset: &Headset, address: &str) -> Option<PairedHeadset> {
    let searching = headset.connection == Connection::Searching;
    headset.paired.iter().find(|paired| searching && paired.address == address).cloned()
}

fn refused(key: &str, value: &str) -> String {
    format!("Can't set \"{key}\" to \"{value}\". Run sound-connect settings to see what there is.")
}

fn switch(value: &str) -> Option<bool> {
    match value {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// The change `key` and `value` ask for, if the headset has it.
fn setting_for(headset: &Headset, device: &Device, key: &str, value: &str) -> Option<Setting> {
    if let Some(feature) = from_id(&FEATURES, key) {
        return device.features.contains(&feature).then_some(Setting::Feature(feature, switch(value)?));
    }
    let touch = |earbud| {
        let function = from_id(&TOUCH, value).filter(|function| device.touch_functions.contains(function))?;
        Some(Setting::TouchFunction(earbud, function))
    };
    let quick = |tap| {
        let choice = from_id(&QUICK_ACCESS, value).filter(|choice| device.quick_access.contains(choice))?;
        Some(Setting::QuickAccess(tap, choice))
    };
    let paired = || headset.paired_devices.iter().find(|paired| paired.id == value);
    match key {
        "mode" => ListeningMode::from_id(value).filter(|&mode| headset.offers(mode)).map(Setting::Mode),
        "ambient-level" => {
            let level = value.parse().ok()?;
            device.ambient.as_ref()?.levels.contains(&level).then_some(Setting::AmbientLevel(level))
        }
        "focus-on-voice" => device.ambient.as_ref()?.focus_on_voice.then_some(Setting::FocusOnVoice(switch(value)?)),
        "voice-sensitivity" if device.speak_to_chat_options => {
            from_id(&SENSITIVITY, value).map(Setting::VoiceSensitivity)
        }
        "speak-to-chat-end" if device.speak_to_chat_options => {
            from_id(&SPEAK_TO_CHAT_END, value).map(Setting::SpeakToChatEnd)
        }
        "auto-off" => {
            device.auto_off.iter().copied().find(|&choice| auto_off_id(choice) == value).map(Setting::AutoOff)
        }
        "noise-button" => from_id(&NOISE_BUTTON, value)
            .filter(|choice| device.noise_button.contains(choice))
            .map(Setting::NoiseButton),
        "touch-left" => touch(Earbud::Left),
        "touch-right" => touch(Earbud::Right),
        "quick-access-double" => quick(Tap::Double),
        "quick-access-triple" => quick(Tap::Triple),
        "equalizer" => {
            let presets = headset.equalizer?.bands.layout().presets();
            from_id(&PRESETS, value).filter(|preset| presets.contains(preset)).map(Setting::EqualizerPreset)
        }
        "equalizer-bands" => bands(headset.equalizer?.bands, value).map(Setting::EqualizerBands),
        "play-from" => {
            let known = headset.connected_devices.iter().any(|connected| connected.id == value);
            known.then(|| Setting::PlayFrom(value.into()))
        }
        "connect-device" => paired().map(|paired| Setting::ConnectDevice(paired.id.clone())),
        "disconnect-device" => {
            paired().filter(|paired| !paired.this_device).map(|paired| Setting::DisconnectDevice(paired.id.clone()))
        }
        "optimize-noise-cancelling" => {
            (device.noise_optimizer && value == "now").then_some(Setting::OptimizeNoiseCancelling)
        }
        "power" => (device.power_off && value == "off").then_some(Setting::PowerOff),
        _ => None,
    }
}

/// Reads "0,2,-3,0,1,4": as many bands as the headset has now, in range.
fn bands(current: EqBands, value: &str) -> Option<EqBands> {
    let values: Vec<i8> = value.split(',').map(|band| band.parse().ok()).collect::<Option<_>>()?;
    match current {
        EqBands::Five { .. } => {
            let [bands @ .., clear_bass] = <[i8; 6]>::try_from(values).ok()?;
            let fits = bands.iter().chain([&clear_bass]).all(|band| (-10..=10).contains(band));
            fits.then_some(EqBands::Five { clear_bass, bands })
        }
        EqBands::Ten(_) => {
            let values = <[i8; 10]>::try_from(values).ok()?;
            values.iter().all(|band| (0..=12).contains(band)).then(|| EqBands::Ten(values.map(|band| band as u8)))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use sc_bluetooth::{Event, PairedHeadset};
    use sc_core::{
        Ambient, AutoOff, Brand, Device, EqBands, EqPreset, Equalizer, Feature, ListeningMode, Mode, Setting, Update,
    };
    use serde_json::{Value, json};

    // Not a glob import: GPUI's own `test` attribute would shadow the built-in one.
    use super::{setting_for, to_connect};
    use crate::headset::Headset;
    use crate::settings::Settings;

    fn earbuds() -> Headset {
        let mut device = Device::unidentified(Brand::Sony, "WF-1000XM6");
        device.modes = vec![Mode { mode: ListeningMode::Ambient, name: "Ambient Sound".into() }];
        device.ambient = Some(Ambient { levels: 1..=20, focus_on_voice: true });
        device.features = vec![Feature::SpeakToChat, Feature::Dsee];
        device.auto_off = vec![AutoOff::Never, AutoOff::Minutes(30)];
        let mut headset = Headset::new(mpsc::channel().0);
        headset.apply(Event::Connected { name: "Buds".into() });
        for update in [
            Update::Device(device),
            Update::AutoOff(AutoOff::Minutes(30)),
            Update::Feature(Feature::Dsee, true),
            Update::Equalizer(Equalizer { preset: EqPreset::Off, bands: EqBands::Ten([6; 10]) }),
        ] {
            headset.apply(Event::Update(update));
        }
        headset
    }

    fn asked(key: &str, value: &str) -> Option<Setting> {
        let headset = earbuds();
        setting_for(&headset, headset.device.as_ref().unwrap(), key, value)
    }

    #[test]
    fn lists_what_the_headset_has_and_has_said() {
        let state: Value = serde_json::from_str(&super::json(&earbuds(), &Settings::default(), true)).unwrap();
        assert_eq!(state["connection"], "connected");
        assert_eq!(state["ambient-during-calls"], false);
        let device = &state["device"];
        assert_eq!(device["features"], json!([{ "id": "dsee", "on": true }]));
        assert_eq!(device["auto-off"], json!({ "value": "30m", "choices": ["never", "30m"] }));
        assert_eq!(device["equalizer"]["bands"].as_array().unwrap().len(), 10);
        assert_eq!(device["touch-left"], Value::Null);
    }

    #[test]
    fn has_no_device_while_searching() {
        let headset = Headset::new(mpsc::channel().0);
        let state: Value = serde_json::from_str(&super::json(&headset, &Settings::default(), false)).unwrap();
        assert_eq!((&state["connection"], &state["device"]), (&json!("searching"), &Value::Null));
    }

    #[test]
    fn connects_only_while_searching() {
        let paired = PairedHeadset { address: "AA:BB:CC:DD:EE:FF".into(), name: "Buds".into() };
        let mut headset = Headset::new(mpsc::channel().0);
        headset.apply(Event::Paired(vec![paired.clone()]));
        assert_eq!(to_connect(&headset, &paired.address), Some(paired.clone()));
        assert_eq!(to_connect(&headset, "11:22:33:44:55:66"), None);
        headset.apply(Event::Connected { name: "Buds".into() });
        assert_eq!(to_connect(&headset, &paired.address), None);
    }

    #[test]
    fn reads_settings() {
        assert_eq!(asked("dsee", "off"), Some(Setting::Feature(Feature::Dsee, false)));
        assert_eq!(asked("ambient-level", "20"), Some(Setting::AmbientLevel(20)));
        assert_eq!(asked("auto-off", "never"), Some(Setting::AutoOff(AutoOff::Never)));
        assert_eq!(asked("equalizer", "heavy"), Some(Setting::EqualizerPreset(EqPreset::Heavy)));
        let bands = EqBands::Ten([0, 1, 2, 3, 4, 5, 6, 7, 8, 12]);
        assert_eq!(asked("equalizer-bands", "0,1,2,3,4,5,6,7,8,12"), Some(Setting::EqualizerBands(bands)));
    }

    #[test]
    fn refuses_what_the_headset_does_not_have() {
        for (key, value) in [
            ("ambient-level", "21"),
            ("mode", "off"),
            ("touch-controls", "on"),
            ("dsee", "maybe"),
            ("auto-off", "60m"),
            ("noise-button", "ambient-off"),
            ("equalizer", "bass-boost"),
            ("equalizer-bands", "0,0,0,0,0,0"),
            ("equalizer-bands", "0,1,2,3,4,5,6,7,8,13"),
            ("play-from", "AA:BB:CC:DD:EE:FF"),
            ("power", "off"),
            ("colour", "red"),
        ] {
            assert_eq!(asked(key, value), None, "{key} {value}");
        }
    }
}
