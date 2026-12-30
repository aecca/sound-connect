//! What apps know about a headset, whatever its brand: which controls it
//! has ([`Device`]), what it reports ([`Update`]) and what the user can
//! change ([`Setting`]).

use std::ops::RangeInclusive;

use crate::equalizer::{EqBands, EqLayout, EqPreset, Equalizer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Brand {
    Sony,
    Bose,
}

impl Brand {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sony => "Sony",
            Self::Bose => "Bose",
        }
    }
}

/// A headset and the controls it offers. Apps build their UI from this, so
/// they never need to know which brand they're talking to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub brand: Brand,
    pub model: String,
    pub battery: BatteryLayout,
    /// Listening modes, in the order the brand's own app lists them.
    pub modes: Vec<Mode>,
    /// Settings for [`ListeningMode::Ambient`], when the headset has them.
    pub ambient: Option<Ambient>,
    pub features: Vec<Feature>,
    /// Choices for turning off by itself; empty when it can't be changed.
    pub auto_off: Vec<AutoOff>,
    /// Choices for what its noise control button switches between; empty
    /// when it can't be changed.
    pub noise_button: Vec<NoiseButton>,
    /// Speak-to-Chat's sensitivity and when it ends can be changed.
    pub speak_to_chat_options: bool,
    pub equalizer: Option<EqLayout>,
    /// It can be turned off from the app, with [`Setting::PowerOff`].
    pub power_off: bool,
    /// Choices for what each earbud does when touched; empty when it can't
    /// be changed.
    pub touch_functions: Vec<TouchFunction>,
    /// Choices for what tapping it two or three times opens (Sony's Quick
    /// Access); empty when it doesn't have it.
    pub quick_access: Vec<QuickAccess>,
    /// Noise cancelling can be tuned to the wearer, with
    /// [`Setting::OptimizeNoiseCancelling`].
    pub noise_optimizer: bool,
}

impl Device {
    /// The listening mode after `current` in [`modes`](Self::modes), and the
    /// first after the last: what a "next mode" shortcut switches to.
    pub fn mode_after(&self, current: Option<ListeningMode>) -> Option<ListeningMode> {
        let position = current.and_then(|current| self.modes.iter().position(|mode| mode.mode == current));
        let next = position.map_or(0, |position| (position + 1) % self.modes.len());
        self.modes.get(next).map(|mode| mode.mode)
    }

    /// A headset that's been recognized but whose controls aren't known yet.
    pub fn unidentified(brand: Brand, model: impl Into<String>) -> Self {
        Self {
            brand,
            model: model.into(),
            battery: BatteryLayout::Single,
            modes: Vec::new(),
            ambient: None,
            features: Vec::new(),
            auto_off: Vec::new(),
            noise_button: Vec::new(),
            speak_to_chat_options: false,
            equalizer: None,
            power_off: false,
            touch_functions: Vec::new(),
            quick_access: Vec::new(),
            noise_optimizer: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryLayout {
    /// One battery (over-ear headphones).
    Single,
    /// Left and right earbuds plus the charging case.
    Earbuds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Percent.
    pub level: u8,
    pub charging: bool,
}

/// How much outside sound the headset lets in, and how it plays the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListeningMode {
    NoiseCancelling,
    /// Lighter noise cancelling (Bose's "Low").
    NoiseCancellingLow,
    /// Noise cancelling tuned for wind.
    WindReduction,
    /// Lets outside sound in (Sony's "Ambient Sound").
    Ambient,
    Off,
    /// Spatial audio that follows the wearer's head (Bose's "Immersion").
    Immersion,
    /// Spatial audio that stays in front, for films (Bose's "Cinema").
    Cinema,
    /// A mode the wearer made in the brand's own app, by its place in the
    /// headset's list.
    Custom {
        index: u8,
    },
}

impl ListeningMode {
    /// Every mode but the wearer's own.
    pub const BUILT_IN: [Self; 7] = [
        Self::NoiseCancelling,
        Self::NoiseCancellingLow,
        Self::WindReduction,
        Self::Ambient,
        Self::Off,
        Self::Immersion,
        Self::Cinema,
    ];

    /// A name that stays the same, for commands and scripts.
    pub fn id(self) -> String {
        match self {
            Self::NoiseCancelling => "noise-cancelling".into(),
            Self::NoiseCancellingLow => "noise-cancelling-low".into(),
            Self::WindReduction => "wind-reduction".into(),
            Self::Ambient => "ambient".into(),
            Self::Off => "off".into(),
            Self::Immersion => "immersion".into(),
            Self::Cinema => "cinema".into(),
            Self::Custom { index } => format!("custom-{index}"),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let custom = id.strip_prefix("custom-").and_then(|index| index.parse().ok());
        Self::BUILT_IN.into_iter().chain(custom.map(|index| Self::Custom { index })).find(|mode| mode.id() == id)
    }
}

/// A listening mode under the name the brand gives it, e.g. Bose's "High", or
/// the wearer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub mode: ListeningMode,
    pub name: String,
}

/// What can be adjusted in [`ListeningMode::Ambient`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ambient {
    /// How much outside sound to let in.
    pub levels: RangeInclusive<u8>,
    pub focus_on_voice: bool,
}

/// A feature that's simply on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    SpeakToChat,
    Dsee,
    VoicePrompts,
    /// Pause playback while the headset is off your head or out of your ears.
    PauseWhenTakenOff,
    /// A button that can either change noise cancelling or call the phone's
    /// voice assistant (Bose's Action button) changes noise cancelling.
    ActionButtonNoiseCancelling,
    /// The touch panel on an ear cup controls playback and calls.
    TouchControls,
    /// Prefer sound quality, with codecs like LDAC, to a steadier connection.
    SoundQuality,
}

impl Feature {
    pub fn name(self) -> &'static str {
        match self {
            Self::SpeakToChat => "Speak-to-Chat",
            Self::Dsee => "DSEE Extreme",
            Self::VoicePrompts => "Voice Prompts",
            Self::PauseWhenTakenOff => "Pause When Taken Off",
            Self::ActionButtonNoiseCancelling => "Action Button for Noise Cancelling",
            Self::TouchControls => "Touch Controls",
            Self::SoundQuality => "Prioritize Sound Quality",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::SpeakToChat => "Switches to ambient sound when you start talking",
            Self::Dsee => "Restores detail lost in compressed music",
            Self::VoicePrompts => "Spoken announcements, like the battery level when turning on",
            Self::PauseWhenTakenOff => "Pauses music when you take them off, and plays it when you put them back on",
            Self::ActionButtonNoiseCancelling => {
                "The Action button switches noise cancelling, instead of your phone's voice assistant"
            }
            Self::TouchControls => "Play, pause, skip and answer calls by touching the ear cup",
            Self::SoundQuality => {
                "Uses the best sound your computer can stream, like LDAC, instead of a steadier connection"
            }
        }
    }
}

/// When the headset turns itself off while unused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AutoOff {
    Never,
    Minutes(u16),
    /// A while after being taken off, for headsets that can tell.
    WhenTakenOff,
}

impl AutoOff {
    pub fn name(self) -> String {
        match self {
            Self::Never => "Never".into(),
            Self::Minutes(minutes) if minutes % 60 == 0 => match minutes / 60 {
                1 => "After 1 hour".into(),
                hours => format!("After {hours} hours"),
            },
            Self::Minutes(minutes) => format!("After {minutes} minutes"),
            Self::WhenTakenOff => "When taken off".into(),
        }
    }
}

/// The listening modes the headset's noise control button switches between,
/// in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoiseButton {
    NoiseCancellingAmbientOff,
    NoiseCancellingAmbient,
    NoiseCancellingOff,
    AmbientOff,
}

impl NoiseButton {
    pub const ALL: [Self; 4] =
        [Self::NoiseCancellingAmbientOff, Self::NoiseCancellingAmbient, Self::NoiseCancellingOff, Self::AmbientOff];

    pub fn name(self) -> &'static str {
        match self {
            Self::NoiseCancellingAmbientOff => "Noise Cancelling, Ambient Sound and Off",
            Self::NoiseCancellingAmbient => "Noise Cancelling and Ambient Sound",
            Self::NoiseCancellingOff => "Noise Cancelling and Off",
            Self::AmbientOff => "Ambient Sound and Off",
        }
    }
}

/// One earbud of a pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Earbud {
    Left,
    Right,
}

/// What touching an earbud does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TouchFunction {
    /// Switches between the listening modes.
    NoiseControl,
    /// Plays, pauses and skips tracks.
    Playback,
    Volume,
    Nothing,
}

impl TouchFunction {
    pub const ALL: [Self; 4] = [Self::NoiseControl, Self::Playback, Self::Volume, Self::Nothing];

    pub fn name(self) -> &'static str {
        match self {
            Self::NoiseControl => "Noise Control",
            Self::Playback => "Playback Control",
            Self::Volume => "Volume Control",
            Self::Nothing => "Nothing",
        }
    }
}

/// Tapping twice or three times, for [`QuickAccess`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tap {
    Double,
    Triple,
}

/// What a Quick Access tap opens on the phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuickAccess {
    Nothing,
    Spotify,
}

impl QuickAccess {
    pub const ALL: [Self; 2] = [Self::Nothing, Self::Spotify];

    pub fn name(self) -> &'static str {
        match self {
            Self::Nothing => "Nothing",
            Self::Spotify => "Spotify",
        }
    }
}

/// How readily Speak-to-Chat notices you talking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoiceSensitivity {
    Auto,
    High,
    Low,
}

impl VoiceSensitivity {
    pub const ALL: [Self; 3] = [Self::Auto, Self::High, Self::Low];

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::High => "High",
            Self::Low => "Low",
        }
    }
}

/// When Speak-to-Chat goes back to the previous mode after you stop talking,
/// under the names Sony's app gives the choices. Sources disagree on how many
/// seconds each one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpeakToChatEnd {
    Short,
    Standard,
    Long,
    /// Only when you change the mode.
    Never,
}

impl SpeakToChatEnd {
    pub const ALL: [Self; 4] = [Self::Short, Self::Standard, Self::Long, Self::Never];

    pub fn name(self) -> &'static str {
        match self {
            Self::Short => "Short",
            Self::Standard => "Standard",
            Self::Long => "Long",
            Self::Never => "Never",
        }
    }
}

/// A device the headset is connected to; with multipoint, two at once, one
/// of them usually this computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConnectedDevice {
    /// How the headset tells it apart, for [`Setting::PlayFrom`].
    pub id: String,
    pub name: String,
    /// The headset plays this device's audio.
    pub playing: bool,
}

/// A device the headset is paired with, from the list it keeps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PairedDevice {
    /// Its Bluetooth address, "AA:BB:CC:DD:EE:FF", for
    /// [`Setting::ConnectDevice`] and [`Setting::DisconnectDevice`].
    pub id: String,
    pub name: String,
    pub connected: bool,
    /// The device this app runs on: it can't disconnect itself from here.
    pub this_device: bool,
}

/// Something the headset reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// What the headset is and which controls it has. Sent once it's known,
    /// and again if it changes.
    Device(Device),
    /// The headset can't be controlled; the reason is shown to the user.
    Unsupported(String),
    Firmware(String),
    Codec(String),
    Battery(Battery),
    /// `None` for an earbud that isn't reporting, e.g. while in its case.
    Earbuds {
        left: Option<Battery>,
        right: Option<Battery>,
    },
    CaseBattery(Battery),
    Mode(ListeningMode),
    /// It's in a mode that isn't one of [`Device::modes`].
    OtherMode,
    AmbientLevel(u8),
    FocusOnVoice(bool),
    Feature(Feature, bool),
    AutoOff(AutoOff),
    NoiseButton(NoiseButton),
    VoiceSensitivity(VoiceSensitivity),
    SpeakToChatEnd(SpeakToChatEnd),
    Equalizer(Equalizer),
    /// The devices it's connected to, when it says.
    ConnectedDevices(Vec<ConnectedDevice>),
    /// Every device it's paired with, when it says.
    PairedDevices(Vec<PairedDevice>),
    TouchFunctions {
        left: TouchFunction,
        right: TouchFunction,
    },
    QuickAccess {
        double_tap: QuickAccess,
        triple_tap: QuickAccess,
    },
    /// Noise cancelling is being optimized, or no longer is.
    OptimizingNoiseCancelling(bool),
}

/// Something the user changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    Mode(ListeningMode),
    AmbientLevel(u8),
    FocusOnVoice(bool),
    Feature(Feature, bool),
    AutoOff(AutoOff),
    NoiseButton(NoiseButton),
    VoiceSensitivity(VoiceSensitivity),
    SpeakToChatEnd(SpeakToChatEnd),
    EqualizerPreset(EqPreset),
    EqualizerBands(EqBands),
    /// Play the audio of this connected device, by its
    /// [`id`](ConnectedDevice::id).
    PlayFrom(String),
    /// Connect the headset to this paired device, by its
    /// [`id`](PairedDevice::id).
    ConnectDevice(String),
    /// Disconnect the headset from this paired device, by its
    /// [`id`](PairedDevice::id).
    DisconnectDevice(String),
    /// Turn the headset off, on every device it's connected to.
    PowerOff,
    TouchFunction(Earbud, TouchFunction),
    QuickAccess(Tap, QuickAccess),
    /// Tune noise cancelling to the wearer and the air pressure, which takes
    /// a few seconds of quiet.
    OptimizeNoiseCancelling,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_the_modes_and_wraps_around() {
        let mut device = Device::unidentified(Brand::Sony, "WH-1000XM5");
        assert_eq!(device.mode_after(None), None);
        device.modes = [ListeningMode::Off, ListeningMode::Ambient, ListeningMode::NoiseCancelling]
            .map(|mode| Mode { mode, name: String::new() })
            .to_vec();
        assert_eq!(device.mode_after(Some(ListeningMode::Off)), Some(ListeningMode::Ambient));
        assert_eq!(device.mode_after(Some(ListeningMode::NoiseCancelling)), Some(ListeningMode::Off));
        // Not known yet, or not one of this headset's: start from the first.
        assert_eq!(device.mode_after(None), Some(ListeningMode::Off));
        assert_eq!(device.mode_after(Some(ListeningMode::WindReduction)), Some(ListeningMode::Off));
    }

    #[test]
    fn names_modes_for_scripts() {
        for mode in ListeningMode::BUILT_IN.into_iter().chain([ListeningMode::Custom { index: 4 }]) {
            assert_eq!(ListeningMode::from_id(&mode.id()), Some(mode));
        }
        for unknown in ["Ambient", "custom-", "custom-04", "custom-256"] {
            assert_eq!(ListeningMode::from_id(unknown), None);
        }
    }

    #[test]
    fn names_auto_off_times() {
        assert_eq!(AutoOff::Never.name(), "Never");
        assert_eq!(AutoOff::Minutes(20).name(), "After 20 minutes");
        assert_eq!(AutoOff::Minutes(60).name(), "After 1 hour");
        assert_eq!(AutoOff::Minutes(180).name(), "After 3 hours");
        assert_eq!(AutoOff::WhenTakenOff.name(), "When taken off");
    }
}
