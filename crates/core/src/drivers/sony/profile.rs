//! What each Sony model supports, so the app only offers controls that work
//! and asks for the right things after connecting.
//!
//! Capabilities come from Sony Device Center's `DeviceProfileRegistry.cpp`
//! (MIT) and Gadgetbridge's per-model coordinators.

use super::command::{EarbudBattery, Request, auto_off_choices, auto_off_timers};
use crate::device::{
    Ambient, BatteryLayout, Brand, Device, Feature, ListeningMode, Mode, NoiseButton, QuickAccess, TouchFunction,
};
use crate::equalizer::EqLayout;

/// Which batteries a model reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Batteries {
    Single,
    /// Each earbud's, under this type, and the case's if `case`.
    Earbuds {
        left_right: EarbudBattery,
        case: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Profile {
    /// The model's name, or "" when it isn't recognized.
    pub model: &'static str,
    pub batteries: Batteries,
    pub noise_cancelling: bool,
    pub ambient_sound: bool,
    /// Reports noise control along with Auto Ambient Sound.
    pub adaptive_ambient: bool,
    pub wind_reduction: bool,
    pub speak_to_chat: bool,
    pub equalizer: Option<EqLayout>,
    pub dsee: bool,
    /// Knows when it's worn: it can pause when taken off, and turn off a while
    /// after.
    pub wear_sensor: bool,
    /// Without a wear sensor, it turns off after a time that can be changed.
    pub auto_off_timers: bool,
    /// What its NC/AMB button switches between can be changed.
    pub noise_button: bool,
    /// How Speak-to-Chat listens and when it ends can be changed.
    pub speak_to_chat_options: bool,
    /// Of those, how readily it notices you talking.
    pub voice_sensitivity: bool,
    pub power_off: bool,
    pub voice_prompts: bool,
    /// The ear cup's touch panel can be turned off.
    pub touch_sensor: bool,
    /// It can prefer sound quality to a steadier connection.
    pub sound_quality: bool,
    /// What each earbud does when touched can be changed.
    pub touch_functions: bool,
    /// One of those is changing the volume.
    pub touch_volume: bool,
    pub quick_access: bool,
    /// It can tune noise cancelling to the wearer (older protocol).
    pub noise_optimizer: bool,
}

/// Headsets that aren't in the list get the WH-1000XM5's feature set, the
/// common v2 one. Anything they don't answer simply stays hidden.
const UNKNOWN: Profile = Profile {
    model: "",
    batteries: Batteries::Single,
    noise_cancelling: true,
    ambient_sound: true,
    adaptive_ambient: false,
    wind_reduction: false,
    speak_to_chat: true,
    equalizer: Some(EqLayout::FiveBands),
    dsee: true,
    wear_sensor: true,
    auto_off_timers: false,
    noise_button: false,
    speak_to_chat_options: false,
    voice_sensitivity: true,
    power_off: true,
    voice_prompts: true,
    touch_sensor: false,
    sound_quality: false,
    touch_functions: false,
    touch_volume: true,
    quick_access: false,
    noise_optimizer: false,
};

/// Earbuds that report each side and their case.
const EARBUDS: Batteries = Batteries::Earbuds { left_right: EarbudBattery::Dual, case: true };
/// The WF-C series reports each side under another type.
const WF_C_EARBUDS: Batteries = Batteries::Earbuds { left_right: EarbudBattery::Dual2, case: true };

/// The over-ear 1000X models, with everything the protocol offers.
const fn over_ear(model: &'static str, equalizer: EqLayout) -> Profile {
    Profile {
        model,
        equalizer: Some(equalizer),
        noise_button: true,
        speak_to_chat_options: true,
        touch_sensor: true,
        ..UNKNOWN
    }
}

/// Other over-ear models: without Speak-to-Chat, and some without a wear
/// sensor.
const fn plain_over_ear(model: &'static str, wear_sensor: bool) -> Profile {
    Profile { model, speak_to_chat: false, wear_sensor, ..UNKNOWN }
}

const fn earbuds(model: &'static str, wind_reduction: bool, speak_to_chat_options: bool) -> Profile {
    Profile { model, batteries: EARBUDS, wind_reduction, speak_to_chat_options, touch_functions: true, ..UNKNOWN }
}

/// Models from before Speak-to-Chat, which speak the older protocol, like
/// the WH-1000XM3: with wind noise reduction and without a wear sensor.
const fn older(model: &'static str) -> Profile {
    Profile { model, wind_reduction: true, speak_to_chat: false, wear_sensor: false, ..UNKNOWN }
}

/// Basic models, like the WF-C series: without Speak-to-Chat or a wear
/// sensor, and some without noise cancelling or ambient sound.
const fn basic(model: &'static str, batteries: Batteries, noise_cancelling: bool, ambient_sound: bool) -> Profile {
    Profile { model, batteries, noise_cancelling, ambient_sound, speak_to_chat: false, wear_sensor: false, ..UNKNOWN }
}

/// The WF-C series after the WF-C500, with ambient sound, and noise
/// cancelling on some. Gadgetbridge has no voice prompts for them.
const fn wf_c(model: &'static str, noise_cancelling: bool) -> Profile {
    Profile { voice_prompts: false, touch_functions: true, ..basic(model, WF_C_EARBUDS, noise_cancelling, true) }
}

/// How a model is told apart by its Bluetooth name, in upper case.
#[derive(Clone, Copy, Debug)]
enum Name {
    Contains(&'static str),
    /// The whole name, for one that other models' names start with.
    Is(&'static str),
}

impl Name {
    fn matches(self, name: &str) -> bool {
        match self {
            Self::Contains(fragment) => name.contains(fragment),
            Self::Is(whole) => name == whole,
        }
    }
}

use Name::{Contains, Is};

/// The models and the names that identify them.
const PROFILES: [(&[Name], Profile); 20] = [
    (&[Contains("WH-1000XM5")], Profile { quick_access: true, ..over_ear("WH-1000XM5", EqLayout::FiveBands) }),
    // The older protocol has no setting for what the NC/AMB button switches
    // between. Gadgetbridge lists wind noise reduction for this model.
    (
        &[Contains("WH-1000XM4")],
        Profile {
            model: "WH-1000XM4",
            wind_reduction: true,
            speak_to_chat_options: true,
            touch_sensor: true,
            noise_optimizer: true,
            ..UNKNOWN
        },
    ),
    // Sony Device Center's users checked its noise control on firmware 3.1.5.
    (&[Contains("WH-1000XM6")], Profile { adaptive_ambient: true, ..over_ear("WH-1000XM6", EqLayout::TenBands) }),
    // Neither can be turned off from an app, per Gadgetbridge, and only the
    // WH-1000XM3 lets you choose when it turns off by itself.
    (
        &[Contains("WH-1000XM3")],
        Profile {
            auto_off_timers: true,
            power_off: false,
            touch_sensor: true,
            sound_quality: true,
            noise_optimizer: true,
            ..older("WH-1000XM3")
        },
    ),
    (
        &[Contains("WH-1000XM2")],
        Profile { power_off: false, voice_prompts: false, noise_optimizer: true, ..older("WH-1000XM2") },
    ),
    (&[Contains("WH-CH720N")], plain_over_ear("WH-CH720N", false)),
    // Sony Device Center lists a wear sensor on the ULT WEAR.
    (
        &[Contains("ULT WEAR"), Contains("WH-ULT900N")],
        Profile { touch_sensor: true, sound_quality: true, quick_access: true, ..plain_over_ear("ULT WEAR", true) },
    ),
    // Neckbands.
    (&[Contains("WI-SP600N")], Profile { dsee: false, auto_off_timers: true, ..older("WI-SP600N") }),
    (&[Contains("WI-C100")], basic("WI-C100", Batteries::Single, false, false)),
    // Gadgetbridge has no Speak-to-Chat options for the WF-1000XM4.
    (&[Contains("WF-1000XM4")], earbuds("WF-1000XM4", true, false)),
    // Gadgetbridge has no voice prompts for these.
    (&[Contains("WF-1000XM5")], Profile { voice_prompts: false, ..earbuds("WF-1000XM5", true, true) }),
    // Checked on hardware, firmware 1.5.0: they turn the volume function into
    // none, and answer any change of sensitivity with the one they have.
    (
        &[Contains("WF-1000XM6")],
        Profile {
            voice_prompts: false,
            adaptive_ambient: true,
            equalizer: Some(EqLayout::TenBands),
            noise_button: true,
            quick_access: true,
            touch_volume: false,
            voice_sensitivity: false,
            ..earbuds("WF-1000XM6", false, true)
        },
    ),
    (
        &[Contains("WF-1000XM3")],
        Profile { batteries: EARBUDS, wear_sensor: true, touch_functions: true, ..older("WF-1000XM3") },
    ),
    (
        &[Contains("WF-SP800N")],
        Profile {
            batteries: EARBUDS,
            wind_reduction: false,
            dsee: false,
            wear_sensor: true,
            touch_functions: true,
            ..older("WF-SP800N")
        },
    ),
    (
        &[Contains("LINKBUDS S"), Contains("WF-LS900N")],
        Profile { quick_access: true, ..earbuds("LinkBuds S", false, true) },
    ),
    // Open earbuds: they let outside sound in, with nothing to switch.
    (
        &[Is("LINKBUDS"), Contains("WF-L900")],
        Profile { noise_cancelling: false, ambient_sound: false, power_off: false, ..earbuds("LinkBuds", false, true) },
    ),
    // The WF-C500 doesn't report its case's battery.
    (
        &[Contains("WF-C500")],
        basic("WF-C500", Batteries::Earbuds { left_right: EarbudBattery::Dual2, case: false }, false, false),
    ),
    (&[Contains("WF-C510")], wf_c("WF-C510", false)),
    // Gadgetbridge changes their NC/AMB button and when they turn off with
    // other messages than the ones here, so neither is offered.
    (&[Contains("WF-C700N")], wf_c("WF-C700N", true)),
    (&[Contains("WF-C710N")], wf_c("WF-C710N", true)),
];

/// The profile for a headset, from its Bluetooth name.
pub(super) fn profile_for(name: &str) -> Profile {
    let name = name.to_uppercase();
    PROFILES
        .iter()
        .find(|(names, _)| names.iter().any(|known| known.matches(&name)))
        .map_or(UNKNOWN, |(_, profile)| *profile)
}

impl Profile {
    /// The headset as apps see it. `name` stands in for an unknown model.
    pub fn device(&self, name: &str) -> Device {
        let switches = [
            (self.has_noise_control(), ListeningMode::Off, "Off"),
            (self.ambient_sound, ListeningMode::Ambient, "Ambient Sound"),
            (self.noise_cancelling, ListeningMode::NoiseCancelling, "Noise Cancelling"),
            (self.wind_reduction, ListeningMode::WindReduction, "Wind Noise Reduction"),
        ];
        let modes = switches
            .into_iter()
            .filter(|(has, ..)| *has)
            .map(|(_, mode, name)| Mode { mode, name: name.into() })
            .collect();
        let features = [
            (self.speak_to_chat, Feature::SpeakToChat),
            (self.dsee, Feature::Dsee),
            (self.wear_sensor, Feature::PauseWhenTakenOff),
            (self.voice_prompts, Feature::VoicePrompts),
            (self.touch_sensor, Feature::TouchControls),
            (self.sound_quality, Feature::SoundQuality),
        ]
        .into_iter()
        .filter_map(|(has, feature)| has.then_some(feature))
        .collect();
        Device {
            brand: Brand::Sony,
            model: if self.model.is_empty() { name.to_owned() } else { self.model.to_owned() },
            battery: match self.batteries {
                Batteries::Single => BatteryLayout::Single,
                Batteries::Earbuds { .. } => BatteryLayout::Earbuds,
            },
            modes,
            ambient: self.ambient_sound.then_some(Ambient { levels: 1..=20, focus_on_voice: true }),
            features,
            auto_off: match (self.wear_sensor, self.auto_off_timers) {
                (true, _) => auto_off_choices(),
                (false, true) => auto_off_timers(),
                (false, false) => Vec::new(),
            },
            noise_button: if self.noise_button { NoiseButton::ALL.to_vec() } else { Vec::new() },
            speak_to_chat_options: self.speak_to_chat && self.speak_to_chat_options,
            equalizer: self.equalizer,
            power_off: self.power_off,
            // Switching noise control by touch needs something to switch.
            touch_functions: TouchFunction::ALL
                .into_iter()
                .filter(|function| {
                    self.touch_functions
                        && (self.has_noise_control() || *function != TouchFunction::NoiseControl)
                        && (self.touch_volume || *function != TouchFunction::Volume)
                })
                .collect(),
            quick_access: if self.quick_access { QuickAccess::ALL.to_vec() } else { Vec::new() },
            noise_optimizer: self.noise_optimizer,
        }
    }

    /// What to ask the headset right after connecting, to fill in the UI.
    pub fn initial_requests(&self) -> Vec<Request> {
        let mut requests = vec![Request::Init, Request::FirmwareVersion];
        requests.extend(self.battery_requests());
        requests.push(Request::Codec);
        if self.has_noise_control() {
            requests.push(if self.adaptive_ambient { Request::AdaptiveNoiseControl } else { Request::NoiseControl });
        }
        if self.speak_to_chat {
            requests.push(Request::SpeakToChat);
        }
        if self.speak_to_chat && self.speak_to_chat_options {
            requests.push(Request::SpeakToChatOptions);
        }
        if let Some(layout) = self.equalizer {
            requests.push(Request::Equalizer(layout));
        }
        if self.dsee {
            requests.push(Request::Dsee);
        }
        if self.wear_sensor {
            requests.push(Request::PauseWhenTakenOff);
        }
        if self.wear_sensor || self.auto_off_timers {
            requests.push(Request::AutoOff);
        }
        if self.noise_button {
            requests.push(Request::NoiseButton);
        }
        let settings = [
            (self.voice_prompts, Request::VoicePrompts),
            (self.touch_sensor, Request::TouchSensor),
            (self.sound_quality, Request::SoundQuality),
            (self.touch_functions, Request::TouchFunctions),
            (self.quick_access, Request::QuickAccess),
        ];
        requests.extend(settings.into_iter().filter_map(|(has, request)| has.then_some(request)));
        requests
    }

    /// What to ask to refresh the battery levels.
    pub fn battery_requests(&self) -> Vec<Request> {
        match self.batteries {
            Batteries::Single => vec![Request::Battery],
            Batteries::Earbuds { left_right, case } => {
                let mut requests = vec![Request::EarbudBattery(left_right)];
                if case {
                    requests.push(Request::CaseBattery);
                }
                requests
            }
        }
    }

    /// It has noise cancelling, ambient sound or both to switch between.
    fn has_noise_control(&self) -> bool {
        self.noise_cancelling || self.ambient_sound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::AutoOff;

    #[test]
    fn recognizes_models_by_name() {
        assert_eq!(profile_for("WH-1000XM5").model, "WH-1000XM5");
        assert_eq!(profile_for("Andy's WF-1000XM5").batteries, EARBUDS);
        assert_eq!(profile_for("LinkBuds S").model, "LinkBuds S");
        assert_eq!(profile_for("wh-1000xm6").equalizer, Some(EqLayout::TenBands));
        let xm6_earbuds = profile_for("WF-1000XM6").initial_requests();
        assert!(xm6_earbuds.contains(&Request::AdaptiveNoiseControl));
        assert!(!xm6_earbuds.contains(&Request::NoiseControl));
        assert_eq!(profile_for("Some Speaker"), UNKNOWN);
        assert_eq!(profile_for("WH-1000XM3").model, "WH-1000XM3");
        // "LinkBuds" alone is the first LinkBuds; later ones add a word.
        assert_eq!(profile_for("LinkBuds").model, "LinkBuds");
        assert_eq!(profile_for("LinkBuds Fit"), UNKNOWN);
        assert_eq!(profile_for("WF-C700N").batteries, WF_C_EARBUDS);
    }

    /// No model's names are taken by one listed before it.
    #[test]
    fn finds_every_model_by_each_of_its_names() {
        for (names, profile) in PROFILES {
            for name in names {
                let (Contains(text) | Is(text)) = *name;
                assert_eq!(profile_for(text).model, profile.model, "{text}");
            }
        }
    }

    #[test]
    fn asks_each_model_for_what_it_has() {
        // What the WH-1000XM5 was tested with, and what other apps change on
        // it: Speak-to-Chat's options, pausing and turning off when taken off,
        // and its NC/AMB button.
        assert_eq!(
            profile_for("WH-1000XM5").initial_requests(),
            [
                Request::Init,
                Request::FirmwareVersion,
                Request::Battery,
                Request::Codec,
                Request::NoiseControl,
                Request::SpeakToChat,
                Request::SpeakToChatOptions,
                Request::Equalizer(EqLayout::FiveBands),
                Request::Dsee,
                Request::PauseWhenTakenOff,
                Request::AutoOff,
                Request::NoiseButton,
                Request::VoicePrompts,
                Request::TouchSensor,
                Request::QuickAccess,
            ]
        );
        assert!(!profile_for("WF-1000XM5").initial_requests().contains(&Request::NoiseButton));
        assert!(!profile_for("WF-1000XM4").initial_requests().contains(&Request::SpeakToChatOptions));
        let earbuds = profile_for("WF-1000XM5").initial_requests();
        assert!(
            earbuds.contains(&Request::EarbudBattery(EarbudBattery::Dual)) && earbuds.contains(&Request::CaseBattery)
        );
        assert!(!earbuds.contains(&Request::Battery));
        assert!(!profile_for("WH-CH720N").initial_requests().contains(&Request::SpeakToChat));
        assert!(!profile_for("WH-CH720N").initial_requests().contains(&Request::AutoOff));
        assert!(profile_for("ULT WEAR").initial_requests().contains(&Request::AutoOff));
        let xm6 = profile_for("WH-1000XM6").initial_requests();
        assert!(xm6.contains(&Request::Equalizer(EqLayout::TenBands)) && xm6.contains(&Request::AdaptiveNoiseControl));
        // Everything the WH-1000XM5 is asked but the NC/AMB button and Quick
        // Access.
        let xm4 = profile_for("WH-1000XM4").initial_requests();
        let xm5 = profile_for("WH-1000XM5").initial_requests();
        let newer_only = [Request::NoiseButton, Request::QuickAccess];
        assert_eq!(xm4, xm5.into_iter().filter(|request| !newer_only.contains(request)).collect::<Vec<_>>());
    }

    #[test]
    fn asks_older_and_basic_models_for_less() {
        let xm3 = profile_for("WH-1000XM3").initial_requests();
        assert!(xm3.contains(&Request::AutoOff) && xm3.contains(&Request::Dsee));
        assert!(!xm3.contains(&Request::PauseWhenTakenOff) && !xm3.contains(&Request::SpeakToChat));
        assert!(!profile_for("WH-1000XM2").initial_requests().contains(&Request::AutoOff));

        let c500 = profile_for("WF-C500").initial_requests();
        assert!(c500.contains(&Request::EarbudBattery(EarbudBattery::Dual2)));
        assert!(!c500.contains(&Request::CaseBattery) && !c500.contains(&Request::NoiseControl));
        assert!(profile_for("WF-C510").initial_requests().contains(&Request::NoiseControl));
        // Open earbuds have Speak-to-Chat but nothing to switch.
        let linkbuds = profile_for("LinkBuds").initial_requests();
        assert!(linkbuds.contains(&Request::SpeakToChatOptions) && !linkbuds.contains(&Request::NoiseControl));
    }

    #[test]
    fn describes_the_device_for_apps() {
        let xm5 = profile_for("WH-1000XM5").device("WH-1000XM5");
        assert_eq!(
            xm5.features,
            [
                Feature::SpeakToChat,
                Feature::Dsee,
                Feature::PauseWhenTakenOff,
                Feature::VoicePrompts,
                Feature::TouchControls
            ]
        );
        assert_eq!(xm5.quick_access, QuickAccess::ALL);
        assert!(xm5.touch_functions.is_empty() && !xm5.noise_optimizer);
        assert_eq!(xm5.auto_off, [AutoOff::WhenTakenOff, AutoOff::Never]);
        assert_eq!(xm5.modes.len(), 3);
        assert!(profile_for("WH-CH720N").device("WH-CH720N").auto_off.is_empty());

        let wf = profile_for("WF-1000XM5").device("WF-1000XM5");
        assert!(wf.modes.iter().any(|mode| mode.mode == ListeningMode::WindReduction));

        let xm4 = profile_for("WH-1000XM4").device("WH-1000XM4");
        assert_eq!(xm4.features, xm5.features);
        assert_eq!(xm4.modes.len(), 4);
        assert!(xm4.noise_button.is_empty() && xm4.speak_to_chat_options);
        assert!(xm4.noise_optimizer && xm4.quick_access.is_empty());

        let wf = profile_for("WF-1000XM4").device("WF-1000XM4");
        assert_eq!(wf.touch_functions, TouchFunction::ALL);

        let unknown = profile_for("Sony Speaker").device("Sony Speaker");
        assert_eq!(unknown.model, "Sony Speaker");
    }

    #[test]
    fn describes_older_and_basic_models() {
        let xm3 = profile_for("WH-1000XM3").device("WH-1000XM3");
        assert_eq!(xm3.features, [Feature::Dsee, Feature::VoicePrompts, Feature::TouchControls, Feature::SoundQuality]);
        assert!(xm3.noise_optimizer);
        assert_eq!(xm3.auto_off.first(), Some(&AutoOff::Minutes(5)));
        assert_eq!(xm3.modes.len(), 4);
        assert!(!xm3.power_off);

        let modes = |name| profile_for(name).device(name).modes.iter().map(|mode| mode.mode).collect::<Vec<_>>();
        assert_eq!(modes("WF-SP800N"), [ListeningMode::Off, ListeningMode::Ambient, ListeningMode::NoiseCancelling]);
        assert_eq!(modes("WF-C510"), [ListeningMode::Off, ListeningMode::Ambient]);
        assert_eq!(modes("WF-C500"), []);

        let linkbuds = profile_for("LinkBuds").device("LinkBuds");
        assert!(linkbuds.modes.is_empty() && linkbuds.ambient.is_none());
        assert_eq!(linkbuds.battery, BatteryLayout::Earbuds);
        assert!(linkbuds.speak_to_chat_options && !linkbuds.power_off);
        // Nothing to switch by touch, either.
        assert!(!linkbuds.touch_functions.contains(&TouchFunction::NoiseControl));
        assert!(!profile_for("WF-1000XM5").device("WF-1000XM5").features.contains(&Feature::VoicePrompts));
        assert_eq!(profile_for("WI-C100").device("WI-C100").battery, BatteryLayout::Single);
    }
}
