//! Sony's requests and the replies parsed from what the headset sends.
//!
//! Byte layouts here are the v2 protocol's (WH-1000XM5 and newer), as documented
//! by Gadgetbridge, Sony Device Center (`libs/sony-protocol`) and
//! SonyHeadphonesClient (`libmdr`). The basics (noise control, battery,
//! codec, equalizer, DSEE, Speak-to-Chat) are checked against a WH-1000XM5;
//! the rest come from those projects and messages they captured from other
//! models, as the tests say, and haven't been tried on hardware here yet.
//! Older headsets write the same requests and replies in the layouts of
//! [`super::command_v1`].

use super::Protocol;
use super::frame::kind;
use crate::device::{
    AutoOff, Battery, ConnectedDevice, ListeningMode, NoiseButton, QuickAccess, SpeakToChatEnd, TouchFunction,
    VoiceSensitivity,
};
use crate::equalizer::{EqBands, EqLayout, EqPreset, Equalizer};

/// How a headset lays out its noise-control message: with wind noise
/// reduction or without. Read from its replies and kept in [`NoiseControl`],
/// so changes go back in the same layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum NoiseLayout {
    /// `.. on, ambient, focus, level` (WH-1000XM5). In the older protocol,
    /// noise cancelling is on or off.
    #[default]
    Standard,
    /// `.. on, ambient, wind, focus, level` (WF-1000XM4 and WF-1000XM5, per
    /// Gadgetbridge). In the older protocol, noise cancelling, wind noise
    /// reduction or neither (WH-1000XM4).
    WithWind,
    /// `.. on, ambient, focus, level, auto, sensitivity`, under a type of its
    /// own (WH-1000XM6 and WF-1000XM6). The last two are Auto Ambient Sound's,
    /// which goes back as it came.
    Adaptive { auto: u8, sensitivity: u8 },
}

/// How a headset lists the devices it's paired with: with each one's
/// Bluetooth class or without, depending on the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceList {
    Classic,
    WithClass,
}

/// The battery type earbuds report their left and right levels under. The
/// older protocol has one for all earbuds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EarbudBattery {
    /// 0x09, like the WF-1000XM5.
    Dual,
    /// 0x01, like the WF-C700N (Gadgetbridge's `BatteryDual2`).
    Dual2,
}

/// Speak-to-Chat's options travel together, like the noise-control state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ChatOptions {
    pub sensitivity: VoiceSensitivity,
    pub end: SpeakToChatEnd,
    /// Older headsets send a focus-on-voice setting of Speak-to-Chat's own
    /// along with these. It goes back as it came; newer ones don't have it.
    pub voice_focus: bool,
}

/// Sony sends and takes the whole noise-control state in one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NoiseControl {
    pub mode: ListeningMode,
    pub focus_on_voice: bool,
    /// 1..=20
    pub ambient_level: u8,
    pub layout: NoiseLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    Init,
    FirmwareVersion,
    /// Battery of a single-battery headset.
    Battery,
    /// Left and right earbud batteries.
    EarbudBattery(EarbudBattery),
    /// Earbuds' charging case battery.
    CaseBattery,
    Codec,
    NoiseControl,
    /// [`NoiseControl`](Self::NoiseControl) of headsets that report
    /// [`NoiseLayout::Adaptive`]. They answer the other with zeros.
    AdaptiveNoiseControl,
    SetNoiseControl(NoiseControl),
    SpeakToChat,
    SetSpeakToChat(bool),
    SpeakToChatOptions,
    SetSpeakToChatOptions(ChatOptions),
    Equalizer(EqLayout),
    SetEqualizerPreset(EqLayout, EqPreset),
    /// Switches to the Manual preset with these values.
    SetEqualizerBands(EqBands),
    /// DSEE Extreme, Sony's upscaling for compressed music.
    Dsee,
    SetDsee(bool),
    PauseWhenTakenOff,
    SetPauseWhenTakenOff(bool),
    AutoOff,
    /// One of [`auto_off_choices`] or [`auto_off_timers`].
    SetAutoOff(AutoOff),
    NoiseButton,
    SetNoiseButton(NoiseButton),
    /// Which functions of the second command table the headset has.
    Table2Functions,
    /// The devices it's paired with, and which it's connected to.
    ConnectedDevices(DeviceList),
    /// Play the audio of the connected device with this address, as the
    /// headset writes it: "AA:BB:CC:DD:EE:FF".
    PlayFrom([u8; 17]),
    PowerOff,
    /// Spoken announcements (Sony's voice guidance), in the second table.
    VoicePrompts,
    SetVoicePrompts(bool),
    /// The ear cup's touch panel.
    TouchSensor,
    SetTouchSensor(bool),
    /// Sound quality rather than a steadier connection.
    SoundQuality,
    SetSoundQuality(bool),
    /// What each earbud does when touched.
    TouchFunctions,
    /// Both earbuds' functions go together. Noise control's code depends on
    /// the model, see [`touch_noise_control`].
    SetTouchFunctions {
        left: TouchFunction,
        right: TouchFunction,
        noise_control: u8,
    },
    QuickAccess,
    SetQuickAccess {
        double_tap: QuickAccess,
        triple_tap: QuickAccess,
    },
    /// Starts tuning noise cancelling, which only the older protocol has.
    OptimizeNoiseCancelling,
}

/// What the headset sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Reply {
    /// The handshake's answer, in the layout of the protocol the headset
    /// speaks. `table2` says whether it has the second command table.
    Ready {
        protocol: Protocol,
        table2: bool,
    },
    Firmware(String),
    Battery(Battery),
    /// `None` for an earbud that isn't reporting, e.g. while in its case.
    EarbudBattery {
        left: Option<Battery>,
        right: Option<Battery>,
    },
    CaseBattery(Battery),
    Codec(String),
    NoiseControl(NoiseControl),
    SpeakToChat(bool),
    SpeakToChatOptions(ChatOptions),
    Equalizer(Equalizer),
    Dsee(bool),
    PauseWhenTakenOff(bool),
    AutoOff(AutoOff),
    NoiseButton(NoiseButton),
    Table2Functions(Vec<u8>),
    ConnectedDevices(Vec<ConnectedDevice>),
    /// The headset answered a [`Request::PlayFrom`], whether or not it could
    /// switch (it can't during a call, for one).
    PlayedFrom,
    VoicePrompts(bool),
    TouchSensor(bool),
    SoundQuality(bool),
    TouchFunctions {
        left: TouchFunction,
        right: TouchFunction,
    },
    QuickAccess {
        double_tap: QuickAccess,
        triple_tap: QuickAccess,
    },
    /// Noise cancelling is being optimized, or no longer is.
    Optimizing(bool),
}

/// Noise-control "inquired type" used by v2 headsets. 0x15 gets no reply on
/// a WH-1000XM5, 0x17 does.
const NOISE_TYPE: u8 = 0x17;
/// The one of headsets with Auto Ambient Sound.
const NOISE_TYPE_ADAPTIVE: u8 = 0x19;
/// Speak-to-Chat lives among the "system" settings (0xf6..0xf9), as type 0x0c.
/// Its value is inverted: 0x00 means on.
const SPEAK_TO_CHAT: u8 = 0x0c;
/// Pausing when taken off is the system setting of type 0x01, inverted too.
const PAUSE_WHEN_TAKEN_OFF: u8 = 0x01;
/// Automatic power off of headsets that know when they're worn. Others use
/// type 0x04, which isn't supported here yet.
const AUTO_OFF_WEARING: u8 = 0x05;
/// Its choices, as Sony's app offers them, and the two bytes each is sent as.
const AUTO_OFF_CODES: [(AutoOff, [u8; 2]); 2] = [(AutoOff::WhenTakenOff, [0x10, 0x00]), (AutoOff::Never, [0x11, 0x00])];
/// Timers the same setting can also hold: minutes, by the first byte. Older
/// headsets have all but the last.
const AUTO_OFF_TIMERS: [(u8, u16); 5] = [(0x00, 5), (0x01, 30), (0x02, 60), (0x03, 180), (0x04, 15)];
/// The timers Sony's app offers on older headsets that can't tell when
/// they're worn, like the WH-1000XM3, per Gadgetbridge. Each is sent as its
/// code twice.
const OFFERED_TIMERS: [u16; 4] = [5, 30, 60, 180];
/// What the NC/AMB button switches between, among the noise-control settings.
const NOISE_BUTTON: u8 = 0x30;
/// Five-band equalizer values are sent offset by 10, so -10..=10 becomes 0..=20.
const EQ_OFFSET: i8 = 10;
/// Turning the headset off is opcode 0x24 with this type and the value 0x01,
/// as acouplet (MIT) sends it.
const POWER_OFF: u8 = 0x03;
/// What each earbud does when touched, and Quick Access, among the system
/// settings, per Gadgetbridge.
const TOUCH_FUNCTIONS: u8 = 0x03;
const QUICK_ACCESS: u8 = 0x0d;
/// Two values follow: left and right, or double and triple tap.
const PAIR: u8 = 0x02;
/// The touch panel, among the touch settings (0xd6..0xd9).
const TOUCH_SENSOR: u8 = 0xd2;
/// Sound quality over a steadier connection, among the audio settings next
/// to DSEE. Its value is inverted: 0x00 means sound quality.
const SOUND_QUALITY: u8 = 0x02;
/// Voice prompts' switch, in the second table. Inverted too.
const VOICE_PROMPTS: u8 = 0x01;
/// Battery "inquired types".
const BATTERY_SINGLE: u8 = 0x00;
const BATTERY_EARBUDS: u8 = 0x09;
const BATTERY_EARBUDS_DUAL2: u8 = 0x01;
const BATTERY_CASE: u8 = 0x0a;

/// Second-table functions for listing the devices a headset is paired with.
const DEVICE_LIST_CLASSIC: u8 = 0x30;
const DEVICE_LIST_WITH_CLASS: [u8; 2] = [0x32, 0x33];
/// Switching which connected device plays, among the second table's
/// peripheral settings.
const PLAYBACK_DEVICE: u8 = 0x01;

impl Request {
    /// The command table it's in, as a frame's kind.
    pub fn kind(&self) -> u8 {
        match self {
            Self::Table2Functions
            | Self::ConnectedDevices(_)
            | Self::PlayFrom(_)
            | Self::VoicePrompts
            | Self::SetVoicePrompts(_) => kind::COMMAND_2,
            _ => kind::COMMAND,
        }
    }

    /// Its payload, or `None` for one only the older protocol has.
    pub fn payload(&self) -> Option<Vec<u8>> {
        let payload = match self {
            Self::Init => vec![0x00, 0x00],
            Self::FirmwareVersion => vec![0x04, 0x02],
            Self::Battery => vec![0x22, BATTERY_SINGLE],
            Self::EarbudBattery(EarbudBattery::Dual) => vec![0x22, BATTERY_EARBUDS],
            Self::EarbudBattery(EarbudBattery::Dual2) => vec![0x22, BATTERY_EARBUDS_DUAL2],
            Self::CaseBattery => vec![0x22, BATTERY_CASE],
            Self::Codec => vec![0x12, 0x02],
            Self::NoiseControl => vec![0x66, NOISE_TYPE],
            Self::AdaptiveNoiseControl => vec![0x66, NOISE_TYPE_ADAPTIVE],
            Self::SetNoiseControl(nc) => noise_payload(0x68, nc),
            Self::SpeakToChat => vec![0xf6, SPEAK_TO_CHAT],
            Self::SetSpeakToChat(on) => vec![0xf8, SPEAK_TO_CHAT, u8::from(!on), 0x01],
            Self::SpeakToChatOptions => vec![0xfa, SPEAK_TO_CHAT],
            Self::SetSpeakToChatOptions(options) => {
                vec![0xfc, SPEAK_TO_CHAT, sensitivity_code(options.sensitivity), chat_end_code(options.end)]
            }
            Self::Equalizer(layout) => vec![0x56, layout_code(*layout)],
            Self::SetEqualizerPreset(layout, preset) => vec![0x58, layout_code(*layout), preset_code(*preset), 0x00],
            Self::SetEqualizerBands(EqBands::Five { clear_bass, bands }) => {
                let mut payload = vec![0x58, layout_code(EqLayout::FiveBands), preset_code(EqPreset::Manual), 6];
                let values = std::iter::once(*clear_bass).chain(bands.iter().copied());
                payload.extend(values.map(eq_byte));
                payload
            }
            Self::SetEqualizerBands(EqBands::Ten(bands)) => {
                let mut payload = vec![0x58, layout_code(EqLayout::TenBands), preset_code(EqPreset::Manual), 10];
                payload.extend(bands.iter().map(|value| (*value).min(12)));
                payload
            }
            Self::Dsee => vec![0xe6, 0x01],
            Self::SetDsee(on) => vec![0xe8, 0x01, u8::from(*on)],
            Self::PauseWhenTakenOff => vec![0xf6, PAUSE_WHEN_TAKEN_OFF],
            Self::SetPauseWhenTakenOff(on) => vec![0xf8, PAUSE_WHEN_TAKEN_OFF, u8::from(!on)],
            Self::AutoOff => vec![0x26, AUTO_OFF_WEARING],
            Self::SetAutoOff(choice) => [&[0x28, AUTO_OFF_WEARING][..], &auto_off_code(*choice)].concat(),
            Self::NoiseButton => vec![0x66, NOISE_BUTTON],
            Self::SetNoiseButton(choice) => vec![0x68, NOISE_BUTTON, noise_button_code(*choice)],
            Self::Table2Functions => vec![0x06, 0x00],
            Self::ConnectedDevices(list) => vec![0x36, device_list_code(*list)],
            Self::PlayFrom(address) => [&[0x3c, PLAYBACK_DEVICE][..], address].concat(),
            Self::PowerOff => vec![0x24, POWER_OFF, 0x01],
            Self::VoicePrompts => vec![0x46, VOICE_PROMPTS],
            Self::SetVoicePrompts(on) => vec![0x48, VOICE_PROMPTS, u8::from(!on)],
            Self::TouchSensor => vec![0xd6, TOUCH_SENSOR],
            Self::SetTouchSensor(on) => vec![0xd8, TOUCH_SENSOR, 0x00, u8::from(!on)],
            Self::SoundQuality => vec![0xe6, SOUND_QUALITY],
            Self::SetSoundQuality(on) => vec![0xe8, SOUND_QUALITY, u8::from(!on)],
            Self::TouchFunctions => vec![0xf6, TOUCH_FUNCTIONS],
            Self::SetTouchFunctions { left, right, noise_control } => {
                let code = |function| touch_function_code(function, *noise_control);
                vec![0xf8, TOUCH_FUNCTIONS, PAIR, code(*left), code(*right)]
            }
            Self::QuickAccess => vec![0xf6, QUICK_ACCESS],
            Self::SetQuickAccess { double_tap, triple_tap } => {
                vec![0xf8, QUICK_ACCESS, PAIR, quick_access_code(*double_tap), quick_access_code(*triple_tap)]
            }
            Self::OptimizeNoiseCancelling => return None,
        };
        Some(payload)
    }
}

/// How noise control is written among a model's touch functions: as
/// [`TOUCH_NOISE_CONTROL_ALT`] on those with wind noise reduction or without
/// noise cancelling, as Gadgetbridge writes it in this protocol. Both are read
/// back.
pub(super) fn touch_noise_control(wind_reduction: bool, noise_cancelling: bool) -> u8 {
    if wind_reduction || !noise_cancelling { TOUCH_NOISE_CONTROL_ALT } else { TOUCH_NOISE_CONTROL }
}

/// Touch functions' codes, the same in both protocols but for noise control.
pub(super) const TOUCH_NOISE_CONTROL: u8 = 0x00;
const TOUCH_NOISE_CONTROL_ALT: u8 = 0x35;
const TOUCH_CODES: [(TouchFunction, u8); 3] =
    [(TouchFunction::Playback, 0x20), (TouchFunction::Volume, 0x10), (TouchFunction::Nothing, 0xff)];

pub(super) fn touch_function_code(function: TouchFunction, noise_control: u8) -> u8 {
    TOUCH_CODES.iter().find(|(known, _)| *known == function).map_or(noise_control, |&(_, code)| code)
}

pub(super) fn touch_function(code: u8) -> Option<TouchFunction> {
    match code {
        TOUCH_NOISE_CONTROL | TOUCH_NOISE_CONTROL_ALT => Some(TouchFunction::NoiseControl),
        code => TOUCH_CODES.iter().find(|(_, known)| *known == code).map(|&(function, _)| function),
    }
}

fn quick_access_code(choice: QuickAccess) -> u8 {
    match choice {
        QuickAccess::Nothing => 0x00,
        QuickAccess::Spotify => 0x01,
    }
}

fn quick_access(code: u8) -> Option<QuickAccess> {
    QuickAccess::ALL.into_iter().find(|&choice| quick_access_code(choice) == code)
}

/// How a headset lists its devices, from the second-table functions it has.
pub(super) fn device_list(functions: &[u8]) -> Option<DeviceList> {
    if functions.iter().any(|function| DEVICE_LIST_WITH_CLASS.contains(function)) {
        Some(DeviceList::WithClass)
    } else if functions.contains(&DEVICE_LIST_CLASSIC) {
        Some(DeviceList::Classic)
    } else {
        None
    }
}

fn device_list_code(list: DeviceList) -> u8 {
    match list {
        DeviceList::Classic => 0x00,
        DeviceList::WithClass => 0x02,
    }
}

/// The automatic power off choices of headsets that know when they're worn.
pub(super) fn auto_off_choices() -> Vec<AutoOff> {
    AUTO_OFF_CODES.iter().map(|(choice, _)| *choice).collect()
}

/// The automatic power off choices of older headsets that can't tell when
/// they're worn: timers, or never.
pub(super) fn auto_off_timers() -> Vec<AutoOff> {
    OFFERED_TIMERS.into_iter().map(AutoOff::Minutes).chain([AutoOff::Never]).collect()
}

/// The two bytes an offered automatic power off choice is sent as, in both
/// protocols.
pub(super) fn auto_off_code(choice: AutoOff) -> [u8; 2] {
    if let AutoOff::Minutes(minutes) = choice {
        let (code, _) =
            AUTO_OFF_TIMERS.iter().find(|(_, timer)| *timer == minutes).expect("only offered timers are sent");
        return [*code; 2];
    }
    let (_, code) =
        AUTO_OFF_CODES.iter().find(|(offered, _)| *offered == choice).expect("only offered choices are sent");
    *code
}

/// The automatic power off setting from the first byte the headset reports
/// it with: one of the choices offered, or a timer another app set.
pub(super) fn auto_off_from_code(code: u8) -> Option<AutoOff> {
    let choice = AUTO_OFF_CODES.iter().find(|(_, offered)| offered[0] == code).map(|(choice, _)| *choice);
    let timer =
        || AUTO_OFF_TIMERS.iter().find(|(timer, _)| *timer == code).map(|&(_, minutes)| AutoOff::Minutes(minutes));
    choice.or_else(timer)
}

/// Speak-to-Chat's options from the codes the headset reports, the same in
/// both protocols.
pub(super) fn chat_options(sensitivity: u8, end: u8, voice_focus: bool) -> Option<ChatOptions> {
    let sensitivity = VoiceSensitivity::ALL.into_iter().find(|&choice| sensitivity_code(choice) == sensitivity)?;
    let end = SpeakToChatEnd::ALL.into_iter().find(|&choice| chat_end_code(choice) == end)?;
    Some(ChatOptions { sensitivity, end, voice_focus })
}

/// A five-band equalizer from its preset and the six steps after it: Clear
/// Bass, then the bands.
pub(super) fn five_band_equalizer(preset: u8, steps: [u8; 6]) -> Equalizer {
    let [clear_bass, bands @ ..] = steps.map(eq_value);
    Equalizer { preset: preset_from_code(preset), bands: EqBands::Five { clear_bass, bands } }
}

fn noise_payload(opcode: u8, nc: &NoiseControl) -> Vec<u8> {
    let on = u8::from(nc.mode != ListeningMode::Off);
    let ambient = u8::from(nc.mode == ListeningMode::Ambient);
    let noise_type = match nc.layout {
        NoiseLayout::Adaptive { .. } => NOISE_TYPE_ADAPTIVE,
        _ => NOISE_TYPE,
    };
    let mut payload = vec![opcode, noise_type, 0x01, on, ambient];
    if nc.layout == NoiseLayout::WithWind {
        payload.push(if nc.mode == ListeningMode::WindReduction { 0x03 } else { 0x02 });
    }
    payload.extend([u8::from(nc.focus_on_voice), nc.ambient_level.clamp(1, 20)]);
    if let NoiseLayout::Adaptive { auto, sensitivity } = nc.layout {
        payload.extend([auto, sensitivity]);
    }
    payload
}

/// A five-band step, -10..=10, as the 0..=20 the headset uses.
pub(super) fn eq_byte(value: i8) -> u8 {
    // Never negative once clamped.
    (value.clamp(-10, 10) + EQ_OFFSET) as u8
}

/// The headset's 0..=20 as a five-band step, -10..=10. Out-of-range bytes
/// are capped rather than trusted.
fn eq_value(byte: u8) -> i8 {
    byte.min(20) as i8 - EQ_OFFSET
}

fn layout_code(layout: EqLayout) -> u8 {
    match layout {
        EqLayout::FiveBands => 0x00,
        EqLayout::TenBands => 0x04,
    }
}

pub(super) fn preset_code(preset: EqPreset) -> u8 {
    match preset {
        EqPreset::Off => 0x00,
        EqPreset::Bright => 0x10,
        EqPreset::Excited => 0x11,
        EqPreset::Mellow => 0x12,
        EqPreset::Relaxed => 0x13,
        EqPreset::Vocal => 0x14,
        EqPreset::TrebleBoost => 0x15,
        EqPreset::BassBoost => 0x16,
        EqPreset::Speech => 0x17,
        EqPreset::Heavy => 0x30,
        EqPreset::Clear => 0x31,
        EqPreset::Hard => 0x32,
        EqPreset::Soft => 0x33,
        EqPreset::Manual => 0xa0,
        EqPreset::Custom1 => 0xa1,
        EqPreset::Custom2 => 0xa2,
        EqPreset::Unknown(code) => code,
    }
}

fn preset_from_code(code: u8) -> EqPreset {
    EqPreset::ALL.into_iter().find(|preset| preset_code(*preset) == code).unwrap_or(EqPreset::Unknown(code))
}

pub(super) fn sensitivity_code(sensitivity: VoiceSensitivity) -> u8 {
    match sensitivity {
        VoiceSensitivity::Auto => 0x00,
        VoiceSensitivity::High => 0x01,
        VoiceSensitivity::Low => 0x02,
    }
}

pub(super) fn chat_end_code(end: SpeakToChatEnd) -> u8 {
    match end {
        SpeakToChatEnd::Short => 0x00,
        SpeakToChatEnd::Standard => 0x01,
        SpeakToChatEnd::Long => 0x02,
        SpeakToChatEnd::Never => 0x03,
    }
}

/// 0x00 would make the button do nothing, which isn't offered.
fn noise_button_code(choice: NoiseButton) -> u8 {
    match choice {
        NoiseButton::NoiseCancellingAmbientOff => 0x01,
        NoiseButton::NoiseCancellingAmbient => 0x02,
        NoiseButton::NoiseCancellingOff => 0x03,
        NoiseButton::AmbientOff => 0x04,
    }
}

pub(super) fn codec_name(code: u8) -> String {
    match code {
        0x01 => "SBC".into(),
        0x02 => "AAC".into(),
        0x10 => "LDAC".into(),
        0x20 => "aptX".into(),
        0x21 => "aptX HD".into(),
        other => format!("0x{other:02x}"),
    }
}

/// Parses a reply or notification payload. Returns `None` for messages this
/// app doesn't use.
pub(super) fn parse(p: &[u8]) -> Option<Reply> {
    let battery = |i: usize| Battery { level: p[i], charging: p[i + 1] == 1 };
    match *p.first()? {
        // Older headsets answer in four bytes. Of a newer one's eight, the
        // last is 0x00 when the second table is there.
        0x01 => Some(if p.len() == 8 {
            Reply::Ready { protocol: Protocol::V2, table2: p[7] == 0x00 }
        } else {
            Reply::Ready { protocol: Protocol::V1, table2: false }
        }),
        0x05 if p.len() > 3 && p[1] == 0x02 => Some(Reply::Firmware(String::from_utf8_lossy(&p[3..]).into_owned())),
        0x23 | 0x25 if p.len() >= 4 => match p[1] {
            BATTERY_SINGLE => Some(Reply::Battery(battery(2))),
            BATTERY_CASE => Some(Reply::CaseBattery(battery(2))),
            BATTERY_EARBUDS | BATTERY_EARBUDS_DUAL2 if p.len() >= 6 => {
                let earbud = |i: usize| (p[i] != 0).then(|| battery(i));
                Some(Reply::EarbudBattery { left: earbud(2), right: earbud(4) })
            }
            _ => None,
        },
        0x13 | 0x15 if p.len() >= 3 && p[1] == 0x02 => Some(Reply::Codec(codec_name(p[2]))),
        0x67 | 0x69 if p.len() == 7 && p[1] == NOISE_TYPE => Some(Reply::NoiseControl(NoiseControl {
            mode: noise_mode(p[3], p[4], None),
            focus_on_voice: p[5] == 1,
            ambient_level: p[6],
            layout: NoiseLayout::Standard,
        })),
        0x67 | 0x69 if p.len() == 8 && p[1] == NOISE_TYPE => Some(Reply::NoiseControl(NoiseControl {
            mode: noise_mode(p[3], p[4], Some(p[5])),
            focus_on_voice: p[6] == 1,
            ambient_level: p[7],
            layout: NoiseLayout::WithWind,
        })),
        0x67 | 0x69 if p.len() == 9 && p[1] == NOISE_TYPE_ADAPTIVE => Some(Reply::NoiseControl(NoiseControl {
            mode: noise_mode(p[3], p[4], None),
            focus_on_voice: p[5] == 1,
            ambient_level: p[6],
            layout: NoiseLayout::Adaptive { auto: p[7], sensitivity: p[8] },
        })),
        0xf7 | 0xf9 if p.len() >= 3 && p[1] == SPEAK_TO_CHAT => Some(Reply::SpeakToChat(p[2] == 0x00)),
        0xf7 | 0xf9 if p.len() == 3 && p[1] == PAUSE_WHEN_TAKEN_OFF => Some(Reply::PauseWhenTakenOff(p[2] == 0x00)),
        0xfb | 0xfd if p.len() == 4 && p[1] == SPEAK_TO_CHAT => {
            chat_options(p[2], p[3], false).map(Reply::SpeakToChatOptions)
        }
        0x67 | 0x69 if p.len() == 3 && p[1] == NOISE_BUTTON => {
            NoiseButton::ALL.into_iter().find(|&choice| noise_button_code(choice) == p[2]).map(Reply::NoiseButton)
        }
        0x27 | 0x29 if p.len() >= 3 && p[1] == AUTO_OFF_WEARING => auto_off_from_code(p[2]).map(Reply::AutoOff),
        0x57 | 0x59 if p.len() == 10 && p[1] == layout_code(EqLayout::FiveBands) && p[3] == 6 => {
            Some(Reply::Equalizer(five_band_equalizer(p[2], p[4..10].try_into().ok()?)))
        }
        0x57 | 0x59 if p.len() == 14 && p[1] == layout_code(EqLayout::TenBands) && p[3] == 10 => {
            let mut bands = [0; 10];
            bands.copy_from_slice(&p[4..14]);
            Some(Reply::Equalizer(Equalizer { preset: preset_from_code(p[2]), bands: EqBands::Ten(bands) }))
        }
        0xe7 | 0xe9 if p.len() >= 3 && p[1] == 0x01 => Some(Reply::Dsee(p[2] == 0x01)),
        0xe7 | 0xe9 if p.len() == 3 && p[1] == SOUND_QUALITY => Some(Reply::SoundQuality(p[2] == 0x00)),
        0xd7 | 0xd9 if p.len() == 4 && p[1] == TOUCH_SENSOR => Some(Reply::TouchSensor(p[3] == 0x00)),
        0xf7 | 0xf9 if p.len() == 5 && p[1] == TOUCH_FUNCTIONS && p[2] == PAIR => {
            Some(Reply::TouchFunctions { left: touch_function(p[3])?, right: touch_function(p[4])? })
        }
        0xf7 | 0xf9 if p.len() == 5 && p[1] == QUICK_ACCESS && p[2] == PAIR => {
            Some(Reply::QuickAccess { double_tap: quick_access(p[3])?, triple_tap: quick_access(p[4])? })
        }
        _ => None,
    }
}

/// Parses a reply or notification from the second command table, per
/// SonyHeadphonesClient, checked against messages captured from a WF-1000XM5.
pub(super) fn parse_table_2(p: &[u8]) -> Option<Reply> {
    match *p.first()? {
        // The functions and a priority for each.
        0x07 if p.len() >= 3 && p[1] == 0x00 => {
            let count = usize::from(p[2]);
            let (pairs, _) = p[3..].as_chunks::<2>();
            Some(Reply::Table2Functions(pairs.iter().take(count).map(|&[function, _priority]| function).collect()))
        }
        0x37 | 0x39 if p.len() >= 3 && [0x00, 0x02].contains(&p[1]) => {
            connected_devices(&p[2..], p[1] == 0x02).map(Reply::ConnectedDevices)
        }
        0x3d if p.len() >= 2 && p[1] == PLAYBACK_DEVICE => Some(Reply::PlayedFrom),
        0x47 | 0x49 if p.len() >= 3 && p[1] == VOICE_PROMPTS => Some(Reply::VoicePrompts(p[2] == 0x00)),
        _ => None,
    }
}

/// `<count>`, then for each paired device its address as 17 characters, the
/// slot it's connected in (0 when it isn't), its class (3 bytes, in the
/// layout that has it), and its name after its length; then the slot whose
/// audio plays. Only the connected devices come back.
fn connected_devices(p: &[u8], with_class: bool) -> Option<Vec<ConnectedDevice>> {
    let (&count, mut rest) = p.split_first()?;
    let mut paired = Vec::new();
    for _ in 0..count {
        let (address, after) = rest.split_at_checked(17)?;
        let (&slot, after) = after.split_first()?;
        let after = if with_class { after.get(3..)? } else { after };
        let (&length, after) = after.split_first()?;
        let (name, after) = after.split_at_checked(length.into())?;
        paired.push((address, slot, name));
        rest = after;
    }
    let &playing = rest.first()?;
    let connected = paired.into_iter().filter(|&(_, slot, _)| slot != 0);
    Some(
        connected
            .map(|(address, slot, name)| ConnectedDevice {
                id: String::from_utf8_lossy(address).into_owned(),
                name: String::from_utf8_lossy(name).into_owned(),
                playing: slot == playing,
            })
            .collect(),
    )
}

fn noise_mode(on: u8, ambient: u8, wind: Option<u8>) -> ListeningMode {
    match (on, ambient, wind) {
        (0, _, _) => ListeningMode::Off,
        (_, _, Some(0x03 | 0x05)) => ListeningMode::WindReduction,
        (_, 0, _) => ListeningMode::NoiseCancelling,
        _ => ListeningMode::Ambient,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(request: Request) -> Vec<u8> {
        request.payload().expect("the newer protocol has this request")
    }

    fn noise(mode: ListeningMode, focus_on_voice: bool, ambient_level: u8) -> NoiseControl {
        NoiseControl { mode, focus_on_voice, ambient_level, layout: NoiseLayout::Standard }
    }

    // Replies captured from a WH-1000XM5 (firmware 2.4.1).
    #[test]
    fn parses_real_replies() {
        assert_eq!(
            parse(&[0x01, 0x00, 0x03, 0x00, 0x20, 0x16, 0x00, 0x00]),
            Some(Reply::Ready { protocol: Protocol::V2, table2: true })
        );
        assert_eq!(parse(&[0x05, 0x02, 0x05, b'2', b'.', b'4', b'.', b'1']), Some(Reply::Firmware("2.4.1".into())));
        assert_eq!(parse(&[0x23, 0x00, 0x21, 0x00]), Some(Reply::Battery(Battery { level: 33, charging: false })));
        assert_eq!(parse(&[0x13, 0x02, 0x02]), Some(Reply::Codec("AAC".into())));
        assert_eq!(
            parse(&[0x67, 0x17, 0x01, 0x01, 0x01, 0x00, 0x14]),
            Some(Reply::NoiseControl(noise(ListeningMode::Ambient, false, 20)))
        );
        assert_eq!(
            parse(&[0x57, 0x00, 0x00, 0x06, 10, 10, 10, 10, 10, 10]),
            Some(Reply::Equalizer(Equalizer {
                preset: EqPreset::Off,
                bands: EqBands::Five { clear_bass: 0, bands: [0; 5] },
            }))
        );
        assert_eq!(parse(&[0xe7, 0x01, 0x00]), Some(Reply::Dsee(false)));
    }

    #[test]
    fn encodes_noise_control_changes() {
        let nc = noise(ListeningMode::NoiseCancelling, false, 12);
        assert_eq!(sent(Request::SetNoiseControl(nc)), [0x68, 0x17, 0x01, 1, 0, 0, 12]);
        let ambient = noise(ListeningMode::Ambient, true, 20);
        assert_eq!(sent(Request::SetNoiseControl(ambient)), [0x68, 0x17, 0x01, 1, 1, 1, 20]);
        let off = noise(ListeningMode::Off, false, 0);
        assert_eq!(sent(Request::SetNoiseControl(off)), [0x68, 0x17, 0x01, 0, 0, 0, 1]);
    }

    #[test]
    fn noise_control_round_trips_through_its_notification() {
        let nc = noise(ListeningMode::Ambient, true, 7);
        let mut notify = sent(Request::SetNoiseControl(nc));
        notify[0] = 0x69;
        assert_eq!(parse(&notify), Some(Reply::NoiseControl(nc)));
    }

    // WF-1000XM4/XM5 layout with the wind byte, per Gadgetbridge.
    #[test]
    fn handles_the_wind_layout() {
        let wind = parse(&[0x67, 0x17, 0x01, 0x01, 0x00, 0x03, 0x00, 0x14]);
        let Some(Reply::NoiseControl(nc)) = wind else { panic!("not parsed: {wind:?}") };
        assert_eq!((nc.mode, nc.layout), (ListeningMode::WindReduction, NoiseLayout::WithWind));

        let to_ambient = NoiseControl { mode: ListeningMode::Ambient, focus_on_voice: true, ..nc };
        assert_eq!(sent(Request::SetNoiseControl(to_ambient)), [0x68, 0x17, 0x01, 1, 1, 0x02, 1, 20]);
        assert_eq!(sent(Request::SetNoiseControl(nc)), [0x68, 0x17, 0x01, 1, 0, 0x03, 0, 20]);
    }

    // Captured from a WF-1000XM6 (firmware 1.5.0).
    #[test]
    fn handles_the_adaptive_layout() {
        let Some(Reply::NoiseControl(nc)) = parse(&[0x69, 0x19, 0x01, 0x01, 0x00, 0x00, 0x14, 0x00, 0x00]) else {
            panic!("not parsed");
        };
        assert_eq!((nc.mode, nc.ambient_level), (ListeningMode::NoiseCancelling, 20));
        let to_ambient = NoiseControl {
            mode: ListeningMode::Ambient,
            layout: NoiseLayout::Adaptive { auto: 1, sensitivity: 2 },
            ..nc
        };
        assert_eq!(sent(Request::SetNoiseControl(to_ambient)), [0x68, 0x19, 0x01, 1, 1, 0, 20, 1, 2]);
        assert_eq!(sent(Request::AdaptiveNoiseControl), [0x66, 0x19]);
    }

    #[test]
    fn reads_the_ten_band_equalizer_and_its_own_presets() {
        let reply = parse(&[0x57, 0x04, 0x30, 0x0a, 10, 10, 10, 5, 5, 6, 6, 6, 6, 6]);
        let bands = EqBands::Ten([10, 10, 10, 5, 5, 6, 6, 6, 6, 6]);
        assert_eq!(reply, Some(Reply::Equalizer(Equalizer { preset: EqPreset::Heavy, bands })));
    }

    // Earbud layouts, per Gadgetbridge and Sony Device Center.
    #[test]
    fn parses_earbud_batteries() {
        let level = |level| Some(Battery { level, charging: false });
        assert_eq!(
            parse(&[0x23, 0x09, 80, 0, 75, 1]),
            Some(Reply::EarbudBattery { left: level(80), right: Some(Battery { level: 75, charging: true }) })
        );
        assert_eq!(parse(&[0x25, 0x09, 0, 0, 60, 0]), Some(Reply::EarbudBattery { left: None, right: level(60) }));
        assert_eq!(parse(&[0x23, 0x0a, 40, 1]), Some(Reply::CaseBattery(Battery { level: 40, charging: true })));
        assert_eq!(sent(Request::EarbudBattery(EarbudBattery::Dual)), [0x22, 0x09]);
        assert_eq!(sent(Request::CaseBattery), [0x22, 0x0a]);
        // The WF-C series' type.
        assert_eq!(sent(Request::EarbudBattery(EarbudBattery::Dual2)), [0x22, 0x01]);
        assert_eq!(parse(&[0x25, 0x01, 55, 0, 0, 0]), Some(Reply::EarbudBattery { left: level(55), right: None }));
    }

    #[test]
    fn speak_to_chat_is_inverted_on_the_wire() {
        assert_eq!(sent(Request::SetSpeakToChat(true)), [0xf8, 0x0c, 0x00, 0x01]);
        assert_eq!(sent(Request::SetSpeakToChat(false)), [0xf8, 0x0c, 0x01, 0x01]);
        assert_eq!(parse(&[0xf7, 0x0c, 0x00, 0x01]), Some(Reply::SpeakToChat(true)));
        assert_eq!(parse(&[0xf9, 0x0c, 0x01, 0x01]), Some(Reply::SpeakToChat(false)));
        // Other system settings share these opcodes.
        assert_eq!(parse(&[0xf7, 0x01, 0x00, 0x01]), None);
    }

    // Layout per Gadgetbridge and SonyHeadphonesClient; the first reply was
    // captured from a WF-1000XM5 (firmware 6.1.0), in SonyHeadphonesClient's
    // test data.
    #[test]
    fn encodes_and_parses_speak_to_chat_options() {
        let options =
            |sensitivity, end| Some(Reply::SpeakToChatOptions(ChatOptions { sensitivity, end, voice_focus: false }));
        assert_eq!(parse(&[0xfb, 0x0c, 0x00, 0x00]), options(VoiceSensitivity::Auto, SpeakToChatEnd::Short));
        assert_eq!(parse(&[0xfd, 0x0c, 0x02, 0x03]), options(VoiceSensitivity::Low, SpeakToChatEnd::Never));
        // The same opcodes carry other settings.
        assert_eq!(parse(&[0xfb, 0x03, 0x00, 0x00]), None);
        assert_eq!(sent(Request::SpeakToChatOptions), [0xfa, 0x0c]);
        let high_long =
            ChatOptions { sensitivity: VoiceSensitivity::High, end: SpeakToChatEnd::Long, voice_focus: false };
        assert_eq!(sent(Request::SetSpeakToChatOptions(high_long)), [0xfc, 0x0c, 0x01, 0x02]);
    }

    // Replies captured from a WF-1000XM5 (firmware 6.1.0), from
    // SonyHeadphonesClient's test data.
    #[test]
    fn pause_when_taken_off_is_inverted_on_the_wire() {
        assert_eq!(parse(&[0xf7, 0x01, 0x00]), Some(Reply::PauseWhenTakenOff(true)));
        assert_eq!(parse(&[0xf9, 0x01, 0x01]), Some(Reply::PauseWhenTakenOff(false)));
        assert_eq!(sent(Request::PauseWhenTakenOff), [0xf6, 0x01]);
        assert_eq!(sent(Request::SetPauseWhenTakenOff(true)), [0xf8, 0x01, 0x00]);
        assert_eq!(sent(Request::SetPauseWhenTakenOff(false)), [0xf8, 0x01, 0x01]);
    }

    #[test]
    fn encodes_and_parses_automatic_power_off() {
        assert_eq!(parse(&[0x27, 0x05, 0x10, 0x00]), Some(Reply::AutoOff(AutoOff::WhenTakenOff)));
        assert_eq!(parse(&[0x29, 0x05, 0x11, 0x00]), Some(Reply::AutoOff(AutoOff::Never)));
        // Timers aren't offered, but another app may have set one.
        assert_eq!(parse(&[0x27, 0x05, 0x01, 0x01]), Some(Reply::AutoOff(AutoOff::Minutes(30))));
        assert_eq!(parse(&[0x27, 0x05, 0x99, 0x00]), None);
        assert_eq!(sent(Request::AutoOff), [0x26, 0x05]);
        assert_eq!(sent(Request::SetAutoOff(AutoOff::WhenTakenOff)), [0x28, 0x05, 0x10, 0x00]);
        assert_eq!(sent(Request::SetAutoOff(AutoOff::Never)), [0x28, 0x05, 0x11, 0x00]);
        assert_eq!(auto_off_choices(), [AutoOff::WhenTakenOff, AutoOff::Never]);
    }

    // Gadgetbridge's codes for the timers.
    #[test]
    fn sends_each_timer_as_its_code_twice() {
        let codes: Vec<_> = auto_off_timers().into_iter().map(auto_off_code).collect();
        assert_eq!(codes, [[0x00, 0x00], [0x01, 0x01], [0x02, 0x02], [0x03, 0x03], [0x11, 0x00]]);
        assert_eq!(auto_off_timers().last(), Some(&AutoOff::Never));
    }

    // Layout per SonyHeadphonesClient, whose users run it on WH-1000XM5 and XM6;
    // Gadgetbridge has the same choice codes.
    #[test]
    fn encodes_and_parses_the_noise_control_button() {
        assert_eq!(sent(Request::NoiseButton), [0x66, 0x30]);
        assert_eq!(sent(Request::SetNoiseButton(NoiseButton::NoiseCancellingAmbient)), [0x68, 0x30, 0x02]);
        assert_eq!(parse(&[0x67, 0x30, 0x01]), Some(Reply::NoiseButton(NoiseButton::NoiseCancellingAmbientOff)));
        assert_eq!(parse(&[0x69, 0x30, 0x04]), Some(Reply::NoiseButton(NoiseButton::AmbientOff)));
        // A button that does nothing isn't one of the choices.
        assert_eq!(parse(&[0x67, 0x30, 0x00]), None);
    }

    #[test]
    fn encodes_and_parses_the_five_band_equalizer() {
        assert_eq!(
            sent(Request::SetEqualizerPreset(EqLayout::FiveBands, EqPreset::BassBoost)),
            [0x58, 0x00, 0x16, 0x00]
        );
        let bands = EqBands::Five { clear_bass: 3, bands: [-10, -1, 0, 1, 12] };
        assert_eq!(sent(Request::SetEqualizerBands(bands)), [0x58, 0x00, 0xa0, 0x06, 13, 0, 9, 10, 11, 20]);
        assert_eq!(
            parse(&[0x59, 0x00, 0xa0, 0x06, 13, 0, 9, 10, 11, 20]),
            Some(Reply::Equalizer(Equalizer {
                preset: EqPreset::Manual,
                bands: EqBands::Five { clear_bass: 3, bands: [-10, -1, 0, 1, 10] },
            }))
        );
        let unknown = parse(&[0x57, 0x00, 0x99, 0x06, 10, 10, 10, 10, 10, 10]);
        assert!(matches!(unknown, Some(Reply::Equalizer(Equalizer { preset: EqPreset::Unknown(0x99), .. }))));
    }

    // WH-1000XM6 layout, per Sony Device Center (issue #10).
    #[test]
    fn encodes_and_parses_the_ten_band_equalizer() {
        assert_eq!(sent(Request::Equalizer(EqLayout::TenBands)), [0x56, 0x04]);
        let bands = EqBands::Ten([0, 1, 2, 3, 4, 5, 6, 7, 8, 20]);
        assert_eq!(sent(Request::SetEqualizerBands(bands)), [0x58, 0x04, 0xa0, 0x0a, 0, 1, 2, 3, 4, 5, 6, 7, 8, 12]);
        assert_eq!(
            parse(&[0x57, 0x04, 0x10, 0x0a, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6]),
            Some(Reply::Equalizer(Equalizer { preset: EqPreset::Bright, bands: EqBands::Ten([6; 10]) }))
        );
    }

    #[test]
    fn caps_out_of_range_equalizer_values() {
        let reply = parse(&[0x57, 0x00, 0xa0, 0x06, 0xff, 21, 0, 10, 20, 0x80]);
        let Some(Reply::Equalizer(Equalizer { bands: EqBands::Five { clear_bass, bands }, .. })) = reply else {
            panic!("not parsed: {reply:?}");
        };
        assert_eq!((clear_bass, bands), (10, [10, -10, 0, 10, 10]));
    }

    #[test]
    fn encodes_and_parses_dsee() {
        assert_eq!(sent(Request::SetDsee(true)), [0xe8, 0x01, 0x01]);
        assert_eq!(parse(&[0xe9, 0x01, 0x01]), Some(Reply::Dsee(true)));
    }

    /// A device list in the layout a WF-1000XM5 sends (firmware 6.1.0, per
    /// SonyHeadphonesClient's test data), with made-up devices.
    fn listed(entries: &[(&str, u8, &str)], playing: u8) -> Vec<u8> {
        let mut p = vec![0x37, 0x02, u8::try_from(entries.len()).unwrap()];
        for (address, slot, name) in entries {
            p.extend(address.as_bytes());
            p.push(*slot);
            p.extend([0x5a, 0x02, 0x0c]);
            p.push(u8::try_from(name.len()).unwrap());
            p.extend(name.as_bytes());
        }
        p.push(playing);
        p
    }

    #[test]
    fn parses_the_connected_devices() {
        let list = listed(
            &[
                ("11:22:33:44:55:66", 1, "Laptop"),
                ("AA:BB:CC:DD:EE:FF", 2, "Phone"),
                ("00:11:22:33:44:55", 0, "Old PC"),
            ],
            2,
        );
        let device = |id: &str, name: &str, playing| ConnectedDevice { id: id.into(), name: name.into(), playing };
        assert_eq!(
            parse_table_2(&list),
            Some(Reply::ConnectedDevices(vec![
                device("11:22:33:44:55:66", "Laptop", false),
                device("AA:BB:CC:DD:EE:FF", "Phone", true),
            ]))
        );
        // The layout without each device's class.
        let classic = [&[0x39, 0x00, 0x01][..], b"11:22:33:44:55:66", &[0x01, 0x06], b"Laptop", &[0x01]].concat();
        assert_eq!(
            parse_table_2(&classic),
            Some(Reply::ConnectedDevices(vec![device("11:22:33:44:55:66", "Laptop", true)]))
        );
        // Cut short.
        assert_eq!(parse_table_2(&list[..list.len() - 1]), None);
    }

    #[test]
    fn reads_which_second_table_functions_there_are() {
        // Captured from a WF-1000XM5 (firmware 6.1.0).
        let functions = parse_table_2(&[
            0x07, 0x00, 0x0b, 0x42, 0x3d, 0x53, 0xff, 0x54, 0xff, 0xf1, 0xff, 0x60, 0xff, 0x61, 0xff, 0xf2, 0xff, 0x63,
            0xff, 0xf8, 0x30, 0x32, 0x04, 0x31, 0xff,
        ]);
        let Some(Reply::Table2Functions(functions)) = functions else { panic!("not parsed: {functions:?}") };
        assert_eq!(functions, [0x42, 0x53, 0x54, 0xf1, 0x60, 0x61, 0xf2, 0x63, 0xf8, 0x32, 0x31]);
        assert_eq!(device_list(&functions), Some(DeviceList::WithClass));
        assert_eq!(device_list(&[0x30, 0x31]), Some(DeviceList::Classic));
        assert_eq!(device_list(&[0x42]), None);
    }

    #[test]
    fn switches_which_device_plays() {
        let request = Request::PlayFrom(*b"AA:BB:CC:DD:EE:FF");
        assert_eq!(request.kind(), kind::COMMAND_2);
        assert_eq!(sent(request), [&[0x3c, 0x01][..], b"AA:BB:CC:DD:EE:FF"].concat());
        assert_eq!(sent(Request::ConnectedDevices(DeviceList::WithClass)), [0x36, 0x02]);
        assert_eq!(Request::Battery.kind(), kind::COMMAND);
        assert_eq!(parse_table_2(&[0x3d, 0x01, 0x02]), Some(Reply::PlayedFrom));
    }

    // Layouts per Gadgetbridge, whose users change these on the WH-1000XM5,
    // LinkBuds S and WF-1000XM4.
    #[test]
    fn encodes_and_parses_the_newer_settings() {
        assert_eq!(Request::VoicePrompts.kind(), kind::COMMAND_2);
        assert_eq!(sent(Request::VoicePrompts), [0x46, 0x01]);
        // Inverted, like Speak-to-Chat.
        assert_eq!(sent(Request::SetVoicePrompts(true)), [0x48, 0x01, 0x00]);
        assert_eq!(parse_table_2(&[0x47, 0x01, 0x00, 0x00]), Some(Reply::VoicePrompts(true)));
        assert_eq!(parse_table_2(&[0x49, 0x01, 0x01, 0x00]), Some(Reply::VoicePrompts(false)));

        assert_eq!(sent(Request::SetTouchSensor(false)), [0xd8, 0xd2, 0x00, 0x01]);
        assert_eq!(parse(&[0xd7, 0xd2, 0x00, 0x00]), Some(Reply::TouchSensor(true)));

        assert_eq!(sent(Request::SetSoundQuality(true)), [0xe8, 0x02, 0x00]);
        assert_eq!(parse(&[0xe9, 0x02, 0x01]), Some(Reply::SoundQuality(false)));
        // DSEE shares the opcodes.
        assert_eq!(parse(&[0xe9, 0x01, 0x01]), Some(Reply::Dsee(true)));
        assert_eq!(Request::OptimizeNoiseCancelling.payload(), None);
    }

    #[test]
    fn encodes_and_parses_touch_functions_and_quick_access() {
        use QuickAccess::{Nothing, Spotify};
        let touch = |noise_control| Request::SetTouchFunctions {
            left: TouchFunction::NoiseControl,
            right: TouchFunction::Volume,
            noise_control,
        };
        // Models with wind noise reduction write noise control as 0x35.
        assert_eq!(sent(touch(touch_noise_control(true, true))), [0xf8, 0x03, 0x02, 0x35, 0x10]);
        assert_eq!(sent(touch(touch_noise_control(false, true))), [0xf8, 0x03, 0x02, 0x00, 0x10]);
        assert_eq!(touch_noise_control(false, false), 0x35);
        assert_eq!(
            parse(&[0xf9, 0x03, 0x02, 0x35, 0xff]),
            Some(Reply::TouchFunctions { left: TouchFunction::NoiseControl, right: TouchFunction::Nothing })
        );
        // Pausing when taken off shares the opcodes.
        assert_eq!(parse(&[0xf7, 0x01, 0x00]), Some(Reply::PauseWhenTakenOff(true)));

        assert_eq!(sent(Request::QuickAccess), [0xf6, 0x0d]);
        let quick = Request::SetQuickAccess { double_tap: Spotify, triple_tap: Nothing };
        assert_eq!(sent(quick), [0xf8, 0x0d, 0x02, 0x01, 0x00]);
        assert_eq!(
            parse(&[0xf7, 0x0d, 0x02, 0x00, 0x01]),
            Some(Reply::QuickAccess { double_tap: Nothing, triple_tap: Spotify })
        );
    }

    #[test]
    fn turns_the_headset_off() {
        assert_eq!(Request::PowerOff.kind(), kind::COMMAND);
        assert_eq!(sent(Request::PowerOff), [0x24, 0x03, 0x01]);
    }

    #[test]
    fn ignores_unknown_messages() {
        assert_eq!(parse(&[0xaa, 0x00]), None);
        assert_eq!(parse(&[]), None);
    }
}
