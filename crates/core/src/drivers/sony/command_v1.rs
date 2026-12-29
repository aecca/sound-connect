//! The older (v1) protocol, spoken by Sony headsets from before the
//! WH-1000XM5, like the WH-1000XM4: the same requests and replies as
//! [`super::command`], in other byte layouts.
//!
//! Layouts follow Gadgetbridge (`SonyProtocolImplV1`, whose tests give the
//! requests' bytes) and SonyHeadphonesClient (`libmdr`, protocol v1 table 1),
//! which agree on them except where a comment says otherwise. They haven't
//! been tried on hardware here yet.

use super::Protocol;
use super::command::{
    ChatOptions, NoiseControl, NoiseLayout, Reply, Request, TOUCH_NOISE_CONTROL, auto_off_code, auto_off_from_code,
    chat_end_code, chat_options, codec_name, eq_byte, five_band_equalizer, preset_code, sensitivity_code,
    touch_function, touch_function_code,
};
use crate::device::{Battery, ListeningMode};
use crate::equalizer::{EqBands, EqLayout};

/// Battery "inquired types".
const BATTERY_SINGLE: u8 = 0x00;
const BATTERY_EARBUDS: u8 = 0x01;
const BATTERY_CASE: u8 = 0x02;
/// Noise control's "inquired type": noise cancelling and ambient sound
/// together.
const NOISE_TYPE: u8 = 0x02;
/// How a headset sets noise cancelling: on or off, or as dual (noise
/// cancelling), single (wind noise reduction) or neither.
const NC_ON_OFF: u8 = 0x00;
const NC_DUAL_SINGLE: u8 = 0x02;
/// The ambient sound level can be adjusted, rather than only switched.
const AMBIENT_LEVELS: u8 = 0x01;
/// Turns noise control on, as Gadgetbridge sends it ("adjustment complete").
/// Headsets report it as 0x01.
const NOISE_CONTROL_ON: u8 = 0x11;
/// The "system" settings (0xf6..0xf9) by type.
const PAUSE_WHEN_TAKEN_OFF: u8 = 0x03;
const AUTO_OFF: u8 = 0x04;
const SPEAK_TO_CHAT: u8 = 0x05;
/// Speak-to-Chat's switch, among its settings of type 0x05. Gadgetbridge
/// reads it with 0x01; libmdr's layout for the reply has 0x00. 0x02 is
/// another switch, for a preview.
const SPEAK_TO_CHAT_SWITCH: [u8; 2] = [0x00, 0x01];
/// The equalizer's "inquired type": presets with bands that can be changed.
const EQUALIZER: u8 = 0x01;
/// Bands are sent with no preset; the headset switches to its custom one.
const NO_PRESET: u8 = 0xff;
/// DSEE Extreme, among the audio settings.
const UPSCALING: u8 = 0x02;
/// Sound quality over a steadier connection, next to DSEE. Its value is
/// inverted: 0x00 means sound quality.
const SOUND_QUALITY: u8 = 0x01;
/// What each earbud does when touched, among the system settings; left and
/// right follow.
const TOUCH_FUNCTIONS: u8 = 0x06;
const PAIR: u8 = 0x02;
/// The touch panel, among the touch settings (0xd6..0xd9).
const TOUCH_SENSOR: u8 = 0xd2;
/// Voice prompts' switch, in the second table.
const VOICE_PROMPTS: [u8; 2] = [0x01, 0x01];
/// Noise cancelling optimizer states: checking how they're worn, measuring
/// the air pressure, and analyzing. The others mean it isn't running.
const OPTIMIZING: [u8; 3] = [0x01, 0x02, 0x10];

/// The payload of a request, or `None` for those this protocol isn't used
/// for here: the ten-band equalizer, the NC/AMB button's setting, Quick
/// Access and the connected devices.
pub(super) fn payload(request: &Request) -> Option<Vec<u8>> {
    let payload = match request {
        Request::Init => vec![0x00, 0x00],
        Request::FirmwareVersion => vec![0x04, 0x02],
        Request::Battery => vec![0x10, BATTERY_SINGLE],
        Request::EarbudBattery(_) => vec![0x10, BATTERY_EARBUDS],
        Request::CaseBattery => vec![0x10, BATTERY_CASE],
        Request::Codec => vec![0x18, 0x00],
        Request::NoiseControl => vec![0x66, NOISE_TYPE],
        Request::SetNoiseControl(nc) => noise_payload(nc),
        Request::SpeakToChat => vec![0xf6, SPEAK_TO_CHAT],
        Request::SetSpeakToChat(on) => vec![0xf8, SPEAK_TO_CHAT, 0x01, u8::from(*on)],
        Request::SpeakToChatOptions => vec![0xfa, SPEAK_TO_CHAT],
        Request::SetSpeakToChatOptions(options) => chat_options_payload(options),
        Request::Equalizer(EqLayout::FiveBands) => vec![0x56, EQUALIZER],
        Request::SetEqualizerPreset(EqLayout::FiveBands, preset) => vec![0x58, EQUALIZER, preset_code(*preset), 0x00],
        Request::SetEqualizerBands(EqBands::Five { clear_bass, bands }) => {
            let mut payload = vec![0x58, EQUALIZER, NO_PRESET, 6];
            payload.extend(std::iter::once(*clear_bass).chain(bands.iter().copied()).map(eq_byte));
            payload
        }
        Request::Dsee => vec![0xe6, UPSCALING],
        Request::SetDsee(on) => vec![0xe8, UPSCALING, 0x00, u8::from(*on)],
        Request::PauseWhenTakenOff => vec![0xf6, PAUSE_WHEN_TAKEN_OFF],
        // As Gadgetbridge sends it, the way it's read. libmdr sends it as an
        // extended setting instead (0xfc).
        Request::SetPauseWhenTakenOff(on) => vec![0xf8, PAUSE_WHEN_TAKEN_OFF, 0x00, u8::from(*on)],
        Request::AutoOff => vec![0xf6, AUTO_OFF],
        Request::SetAutoOff(choice) => [&[0xf8, AUTO_OFF, 0x01][..], &auto_off_code(*choice)].concat(),
        Request::PowerOff => vec![0x22, 0x00, 0x01],
        Request::VoicePrompts => [&[0x46][..], &VOICE_PROMPTS].concat(),
        Request::SetVoicePrompts(on) => [&[0x48][..], &VOICE_PROMPTS, &[u8::from(*on)]].concat(),
        Request::TouchSensor => vec![0xd6, TOUCH_SENSOR],
        Request::SetTouchSensor(on) => vec![0xd8, TOUCH_SENSOR, 0x01, u8::from(*on)],
        Request::SoundQuality => vec![0xe6, SOUND_QUALITY],
        Request::SetSoundQuality(on) => vec![0xe8, SOUND_QUALITY, 0x00, u8::from(!on)],
        Request::TouchFunctions => vec![0xf6, TOUCH_FUNCTIONS],
        // Noise control is always 0x00 in this protocol.
        Request::SetTouchFunctions { left, right, .. } => {
            let code = |function| touch_function_code(function, TOUCH_NOISE_CONTROL);
            vec![0xf8, TOUCH_FUNCTIONS, PAIR, code(*left), code(*right)]
        }
        Request::OptimizeNoiseCancelling => vec![0x84, 0x01, 0x00, 0x01],
        Request::QuickAccess
        | Request::SetQuickAccess { .. }
        | Request::Equalizer(EqLayout::TenBands)
        | Request::SetEqualizerPreset(EqLayout::TenBands, _)
        | Request::SetEqualizerBands(EqBands::Ten(_))
        | Request::AdaptiveNoiseControl
        | Request::NoiseButton
        | Request::SetNoiseButton(_)
        | Request::Table2Functions
        | Request::ConnectedDevices(_)
        | Request::PlayFrom(_) => return None,
    };
    Some(payload)
}

/// `0x68, 0x02, on, nc type, nc, 0x01, focus, level`. The level only goes out
/// in Ambient Sound and Off: headsets report 0 in the other modes.
fn noise_payload(nc: &NoiseControl) -> Vec<u8> {
    let (nc_type, nc_value) = match nc.layout {
        // Older headsets don't have the adaptive layout.
        NoiseLayout::Standard | NoiseLayout::Adaptive { .. } => {
            (NC_ON_OFF, u8::from(nc.mode == ListeningMode::NoiseCancelling))
        }
        NoiseLayout::WithWind => (
            NC_DUAL_SINGLE,
            match nc.mode {
                ListeningMode::NoiseCancelling => 0x02,
                ListeningMode::WindReduction => 0x01,
                _ => 0x00,
            },
        ),
    };
    let on = if nc.mode == ListeningMode::Off { 0x00 } else { NOISE_CONTROL_ON };
    let level = match nc.mode {
        ListeningMode::Ambient | ListeningMode::Off => nc.ambient_level.clamp(1, 20),
        _ => 0,
    };
    vec![0x68, NOISE_TYPE, on, nc_type, nc_value, AMBIENT_LEVELS, u8::from(nc.focus_on_voice), level]
}

fn chat_options_payload(options: &ChatOptions) -> Vec<u8> {
    vec![
        0xfc,
        SPEAK_TO_CHAT,
        0x00,
        sensitivity_code(options.sensitivity),
        u8::from(options.voice_focus),
        chat_end_code(options.end),
    ]
}

/// Parses a reply or notification payload. Returns `None` for messages this
/// app doesn't use.
pub(super) fn parse(p: &[u8]) -> Option<Reply> {
    let battery = |i: usize| Battery { level: p[i], charging: p[i + 1] == 0x01 };
    match *p.first()? {
        // Its protocol version follows, which nothing here needs.
        0x01 => Some(Reply::Ready { protocol: Protocol::V1, table2: false }),
        0x05 if p.len() > 3 && p[1] == 0x02 => Some(Reply::Firmware(String::from_utf8_lossy(&p[3..]).into_owned())),
        0x11 | 0x13 if p.len() == 4 && p[1] == BATTERY_SINGLE => Some(Reply::Battery(battery(2))),
        0x11 | 0x13 if p.len() == 4 && p[1] == BATTERY_CASE => Some(Reply::CaseBattery(battery(2))),
        // An earbud that isn't reporting, e.g. while in its case, says 0.
        0x11 | 0x13 if p.len() == 6 && p[1] == BATTERY_EARBUDS => {
            let earbud = |i: usize| (p[i] != 0).then(|| battery(i));
            Some(Reply::EarbudBattery { left: earbud(2), right: earbud(4) })
        }
        0x19 | 0x1b if p.len() == 3 && p[1] == 0x00 => Some(Reply::Codec(codec_name(p[2]))),
        0x67 | 0x69 if p.len() == 8 && p[1] == NOISE_TYPE => noise_control(p).map(Reply::NoiseControl),
        0xf7 | 0xf9 if p.len() == 4 && p[1] == SPEAK_TO_CHAT && SPEAK_TO_CHAT_SWITCH.contains(&p[2]) => {
            Some(Reply::SpeakToChat(p[3] == 0x01))
        }
        0xf7 | 0xf9 if p.len() == 4 && p[1] == PAUSE_WHEN_TAKEN_OFF => Some(Reply::PauseWhenTakenOff(p[3] == 0x01)),
        // The setting, then the timer kept for when a timer is picked.
        0xf7 | 0xf9 if p.len() == 5 && p[1] == AUTO_OFF => auto_off_from_code(p[3]).map(Reply::AutoOff),
        0xfb | 0xfd if p.len() == 6 && p[1] == SPEAK_TO_CHAT => {
            chat_options(p[3], p[5], p[4] == 0x01).map(Reply::SpeakToChatOptions)
        }
        0x57 | 0x59 if p.len() == 10 && p[1] == EQUALIZER && p[3] == 6 => {
            Some(Reply::Equalizer(five_band_equalizer(p[2], p[4..10].try_into().ok()?)))
        }
        0xe7 | 0xe9 if p.len() == 4 && p[1] == UPSCALING => Some(Reply::Dsee(p[3] == 0x01)),
        0xe7 | 0xe9 if p.len() == 4 && p[1] == SOUND_QUALITY => Some(Reply::SoundQuality(p[3] == 0x00)),
        0xd7 | 0xd9 if p.len() == 4 && p[1] == TOUCH_SENSOR => Some(Reply::TouchSensor(p[3] == 0x01)),
        0xf7 | 0xf9 if p.len() == 5 && p[1] == TOUCH_FUNCTIONS && p[2] == PAIR => {
            Some(Reply::TouchFunctions { left: touch_function(p[3])?, right: touch_function(p[4])? })
        }
        0x85 if p.len() == 4 => Some(Reply::Optimizing(OPTIMIZING.contains(&p[3]))),
        _ => None,
    }
}

/// Parses a reply or notification from the second command table.
pub(super) fn parse_table_2(p: &[u8]) -> Option<Reply> {
    match *p.first()? {
        0x47 | 0x49 if p.len() == 4 && p[1..3] == VOICE_PROMPTS => Some(Reply::VoicePrompts(p[3] == 0x01)),
        _ => None,
    }
}

/// `.. on, nc type, nc, ambient type, focus, level`.
fn noise_control(p: &[u8]) -> Option<NoiseControl> {
    let on = match p[2] {
        0x00 => false,
        0x01 => true,
        _ => return None,
    };
    let (layout, mode) = match (p[3], p[4]) {
        (NC_ON_OFF, 0x00) => (NoiseLayout::Standard, ListeningMode::Ambient),
        (NC_ON_OFF, 0x01) => (NoiseLayout::Standard, ListeningMode::NoiseCancelling),
        (NC_DUAL_SINGLE, 0x00) => (NoiseLayout::WithWind, ListeningMode::Ambient),
        (NC_DUAL_SINGLE, 0x01) => (NoiseLayout::WithWind, ListeningMode::WindReduction),
        (NC_DUAL_SINGLE, 0x02) => (NoiseLayout::WithWind, ListeningMode::NoiseCancelling),
        _ => return None,
    };
    Some(NoiseControl {
        mode: if on { mode } else { ListeningMode::Off },
        focus_on_voice: p[6] == 0x01,
        ambient_level: p[7],
        layout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::TouchFunction;
    use crate::device::{AutoOff, SpeakToChatEnd, VoiceSensitivity};
    use crate::drivers::sony::command::EarbudBattery;
    use crate::drivers::sony::frame::kind;
    use crate::equalizer::{EqPreset, Equalizer};

    fn noise(mode: ListeningMode, focus_on_voice: bool, ambient_level: u8) -> NoiseControl {
        NoiseControl { mode, focus_on_voice, ambient_level, layout: NoiseLayout::WithWind }
    }

    fn sent(request: Request) -> Vec<u8> {
        payload(&request).expect("the older protocol has this request")
    }

    #[test]
    fn asks_for_the_state_like_other_apps() {
        assert_eq!(sent(Request::Init), [0x00, 0x00]);
        assert_eq!(sent(Request::FirmwareVersion), [0x04, 0x02]);
        assert_eq!(sent(Request::Battery), [0x10, 0x00]);
        assert_eq!(sent(Request::Codec), [0x18, 0x00]);
        assert_eq!(sent(Request::NoiseControl), [0x66, 0x02]);
        assert_eq!(sent(Request::SpeakToChat), [0xf6, 0x05]);
        assert_eq!(sent(Request::SpeakToChatOptions), [0xfa, 0x05]);
        assert_eq!(sent(Request::Equalizer(EqLayout::FiveBands)), [0x56, 0x01]);
        assert_eq!(sent(Request::Dsee), [0xe6, 0x02]);
        assert_eq!(sent(Request::PauseWhenTakenOff), [0xf6, 0x03]);
        assert_eq!(sent(Request::AutoOff), [0xf6, 0x04]);
        assert_eq!(sent(Request::PowerOff), [0x22, 0x00, 0x01]);
    }

    #[test]
    fn has_no_messages_for_what_it_isnt_used_for() {
        assert_eq!(payload(&Request::Equalizer(EqLayout::TenBands)), None);
        assert_eq!(payload(&Request::NoiseButton), None);
        assert_eq!(payload(&Request::PlayFrom(*b"AA:BB:CC:DD:EE:FF")), None);
    }

    // The bytes Gadgetbridge's tests expect, for a headset with wind noise
    // reduction and for one without.
    #[test]
    fn encodes_noise_control_changes() {
        assert_eq!(sent(Request::SetNoiseControl(noise(ListeningMode::Off, true, 5))), [0x68, 2, 0, 2, 0, 1, 1, 5]);
        let ambient = noise(ListeningMode::Ambient, true, 15);
        assert_eq!(sent(Request::SetNoiseControl(ambient)), [0x68, 2, 0x11, 2, 0, 1, 1, 15]);
        let nc = noise(ListeningMode::NoiseCancelling, false, 15);
        assert_eq!(sent(Request::SetNoiseControl(nc)), [0x68, 2, 0x11, 2, 2, 1, 0, 0]);
        let wind = noise(ListeningMode::WindReduction, true, 15);
        assert_eq!(sent(Request::SetNoiseControl(wind)), [0x68, 2, 0x11, 2, 1, 1, 1, 0]);

        let without_wind = |mode| NoiseControl { layout: NoiseLayout::Standard, ..noise(mode, false, 10) };
        assert_eq!(
            sent(Request::SetNoiseControl(without_wind(ListeningMode::Ambient))),
            [0x68, 2, 0x11, 0, 0, 1, 0, 10]
        );
        let nc = without_wind(ListeningMode::NoiseCancelling);
        assert_eq!(sent(Request::SetNoiseControl(nc)), [0x68, 2, 0x11, 0, 1, 1, 0, 0]);
    }

    // Replies in libmdr's layout, which notifications share.
    #[test]
    fn parses_noise_control() {
        let parsed = |p: &[u8]| match parse(p) {
            Some(Reply::NoiseControl(nc)) => nc,
            other => panic!("not parsed: {other:?}"),
        };
        assert_eq!(parsed(&[0x67, 2, 1, 2, 2, 1, 0, 0]), noise(ListeningMode::NoiseCancelling, false, 0));
        assert_eq!(parsed(&[0x69, 2, 1, 2, 1, 1, 0, 0]), noise(ListeningMode::WindReduction, false, 0));
        assert_eq!(parsed(&[0x67, 2, 1, 2, 0, 1, 1, 12]), noise(ListeningMode::Ambient, true, 12));
        assert_eq!(parsed(&[0x67, 2, 0, 2, 0, 1, 0, 20]), noise(ListeningMode::Off, false, 20));
        let nc = parsed(&[0x67, 2, 1, 0, 1, 1, 0, 0]);
        assert_eq!((nc.mode, nc.layout), (ListeningMode::NoiseCancelling, NoiseLayout::Standard));
        // A level being adjusted, and a layout nobody has documented.
        assert_eq!(parse(&[0x69, 2, 0x10, 2, 0, 1, 0, 8]), None);
        assert_eq!(parse(&[0x67, 2, 1, 1, 0, 1, 0, 8]), None);
    }

    #[test]
    fn noise_control_round_trips_through_its_notification() {
        for nc in [noise(ListeningMode::Ambient, true, 7), noise(ListeningMode::WindReduction, false, 0)] {
            let mut notify = sent(Request::SetNoiseControl(nc));
            notify[0] = 0x69;
            // Headsets report "on" as 0x01.
            notify[2] = 0x01;
            assert_eq!(parse(&notify), Some(Reply::NoiseControl(nc)));
        }
    }

    #[test]
    fn parses_the_handshake_battery_and_codec() {
        assert_eq!(parse(&[0x01, 0x00, 0x40, 0x10]), Some(Reply::Ready { protocol: Protocol::V1, table2: false }));
        assert_eq!(parse(&[0x05, 0x02, 0x05, b'2', b'.', b'6', b'.', b'1']), Some(Reply::Firmware("2.6.1".into())));
        assert_eq!(parse(&[0x11, 0x00, 70, 0x00]), Some(Reply::Battery(Battery { level: 70, charging: false })));
        assert_eq!(parse(&[0x13, 0x00, 71, 0x01]), Some(Reply::Battery(Battery { level: 71, charging: true })));
        // Gadgetbridge's test notification.
        assert_eq!(parse(&[0x1b, 0x00, 0x01]), Some(Reply::Codec("SBC".into())));
        assert_eq!(parse(&[0x19, 0x00, 0x10]), Some(Reply::Codec("LDAC".into())));
    }

    // Layouts per Gadgetbridge, which reads the WF-1000XM3 and WF-SP800N's
    // batteries this way.
    #[test]
    fn reads_earbud_and_case_batteries() {
        assert_eq!(sent(Request::EarbudBattery(EarbudBattery::Dual)), [0x10, 0x01]);
        assert_eq!(sent(Request::EarbudBattery(EarbudBattery::Dual2)), [0x10, 0x01]);
        assert_eq!(sent(Request::CaseBattery), [0x10, 0x02]);
        let level = |level, charging| Some(Battery { level, charging });
        assert_eq!(
            parse(&[0x11, 0x01, 80, 0x00, 75, 0x01]),
            Some(Reply::EarbudBattery { left: level(80, false), right: level(75, true) })
        );
        assert_eq!(
            parse(&[0x13, 0x01, 0, 0x00, 60, 0x00]),
            Some(Reply::EarbudBattery { left: None, right: level(60, false) })
        );
        assert_eq!(parse(&[0x13, 0x02, 45, 0x01]), Some(Reply::CaseBattery(Battery { level: 45, charging: true })));
    }

    // Unlike the newer protocol's, these switches aren't inverted.
    #[test]
    fn encodes_and_parses_the_switches() {
        assert_eq!(sent(Request::SetSpeakToChat(true)), [0xf8, 0x05, 0x01, 0x01]);
        assert_eq!(sent(Request::SetSpeakToChat(false)), [0xf8, 0x05, 0x01, 0x00]);
        assert_eq!(parse(&[0xf7, 0x05, 0x00, 0x01]), Some(Reply::SpeakToChat(true)));
        assert_eq!(parse(&[0xf9, 0x05, 0x01, 0x00]), Some(Reply::SpeakToChat(false)));
        assert_eq!(parse(&[0xf9, 0x05, 0x02, 0x01]), None);

        assert_eq!(sent(Request::SetPauseWhenTakenOff(true)), [0xf8, 0x03, 0x00, 0x01]);
        assert_eq!(parse(&[0xf7, 0x03, 0x00, 0x01]), Some(Reply::PauseWhenTakenOff(true)));
        assert_eq!(parse(&[0xf9, 0x03, 0x00, 0x00]), Some(Reply::PauseWhenTakenOff(false)));

        assert_eq!(sent(Request::SetDsee(true)), [0xe8, 0x02, 0x00, 0x01]);
        assert_eq!(sent(Request::SetDsee(false)), [0xe8, 0x02, 0x00, 0x00]);
        assert_eq!(parse(&[0xe7, 0x02, 0x00, 0x01]), Some(Reply::Dsee(true)));
        assert_eq!(parse(&[0xe9, 0x02, 0x00, 0x00]), Some(Reply::Dsee(false)));
    }

    // Layouts per Gadgetbridge; sound quality and voice prompts are
    // WH-1000XM3 settings, the touch functions the WF-1000XM3's.
    #[test]
    fn encodes_and_parses_the_newer_settings() {
        // The same opcodes as DSEE, inverted: 0x00 is sound quality.
        assert_eq!(sent(Request::SoundQuality), [0xe6, 0x01]);
        assert_eq!(sent(Request::SetSoundQuality(true)), [0xe8, 0x01, 0x00, 0x00]);
        assert_eq!(parse(&[0xe7, 0x01, 0x00, 0x01]), Some(Reply::SoundQuality(false)));
        assert_eq!(parse(&[0xe9, 0x01, 0x00, 0x00]), Some(Reply::SoundQuality(true)));

        assert_eq!(sent(Request::SetTouchSensor(false)), [0xd8, 0xd2, 0x01, 0x00]);
        assert_eq!(parse(&[0xd7, 0xd2, 0x01, 0x01]), Some(Reply::TouchSensor(true)));

        assert_eq!(Request::VoicePrompts.kind(), kind::COMMAND_2);
        assert_eq!(sent(Request::VoicePrompts), [0x46, 0x01, 0x01]);
        assert_eq!(sent(Request::SetVoicePrompts(true)), [0x48, 0x01, 0x01, 0x01]);
        assert_eq!(parse_table_2(&[0x49, 0x01, 0x01, 0x00]), Some(Reply::VoicePrompts(false)));
        assert_eq!(parse(&[0x49, 0x01, 0x01, 0x00]), None);

        let touch = |left, right| Request::SetTouchFunctions { left, right, noise_control: 0x35 };
        // Noise control is 0x00 here, whatever the model.
        assert_eq!(sent(touch(TouchFunction::NoiseControl, TouchFunction::Playback)), [0xf8, 0x06, 0x02, 0x00, 0x20]);
        assert_eq!(sent(touch(TouchFunction::Volume, TouchFunction::Nothing)), [0xf8, 0x06, 0x02, 0x10, 0xff]);
        assert_eq!(
            parse(&[0xf7, 0x06, 0x02, 0x20, 0x00]),
            Some(Reply::TouchFunctions { left: TouchFunction::Playback, right: TouchFunction::NoiseControl })
        );
        assert_eq!(parse(&[0xf7, 0x06, 0x02, 0x42, 0x00]), None);
        assert_eq!(payload(&Request::QuickAccess), None);
    }

    #[test]
    fn optimizes_noise_cancelling() {
        assert_eq!(sent(Request::OptimizeNoiseCancelling), [0x84, 0x01, 0x00, 0x01]);
        // Checking how they're worn, then analyzing, then done.
        assert_eq!(parse(&[0x85, 0x01, 0x00, 0x01]), Some(Reply::Optimizing(true)));
        assert_eq!(parse(&[0x85, 0x01, 0x00, 0x10]), Some(Reply::Optimizing(true)));
        assert_eq!(parse(&[0x85, 0x01, 0x00, 0x11]), Some(Reply::Optimizing(false)));
    }

    #[test]
    fn encodes_and_parses_speak_to_chat_options() {
        let options = ChatOptions { sensitivity: VoiceSensitivity::High, end: SpeakToChatEnd::Long, voice_focus: true };
        assert_eq!(sent(Request::SetSpeakToChatOptions(options)), [0xfc, 0x05, 0x00, 0x01, 0x01, 0x02]);
        assert_eq!(parse(&[0xfb, 0x05, 0x00, 0x01, 0x01, 0x02]), Some(Reply::SpeakToChatOptions(options)));
        let auto_never =
            ChatOptions { sensitivity: VoiceSensitivity::Auto, end: SpeakToChatEnd::Never, voice_focus: false };
        assert_eq!(parse(&[0xfd, 0x05, 0x00, 0x00, 0x00, 0x03]), Some(Reply::SpeakToChatOptions(auto_never)));
        assert_eq!(parse(&[0xfb, 0x05, 0x00, 0x07, 0x00, 0x00]), None);
    }

    #[test]
    fn encodes_and_parses_automatic_power_off() {
        assert_eq!(sent(Request::SetAutoOff(AutoOff::WhenTakenOff)), [0xf8, 0x04, 0x01, 0x10, 0x00]);
        assert_eq!(sent(Request::SetAutoOff(AutoOff::Never)), [0xf8, 0x04, 0x01, 0x11, 0x00]);
        assert_eq!(parse(&[0xf7, 0x04, 0x01, 0x10, 0x00]), Some(Reply::AutoOff(AutoOff::WhenTakenOff)));
        assert_eq!(parse(&[0xf9, 0x04, 0x01, 0x11, 0x00]), Some(Reply::AutoOff(AutoOff::Never)));
        // A timer, which headsets without a wear sensor offer (WH-1000XM3).
        assert_eq!(parse(&[0xf7, 0x04, 0x01, 0x02, 0x02]), Some(Reply::AutoOff(AutoOff::Minutes(60))));
        assert_eq!(sent(Request::SetAutoOff(AutoOff::Minutes(30))), [0xf8, 0x04, 0x01, 0x01, 0x01]);
    }

    #[test]
    fn encodes_and_parses_the_equalizer() {
        assert_eq!(sent(Request::SetEqualizerPreset(EqLayout::FiveBands, EqPreset::Bright)), [0x58, 0x01, 0x10, 0x00]);
        assert_eq!(sent(Request::SetEqualizerPreset(EqLayout::FiveBands, EqPreset::Manual)), [0x58, 0x01, 0xa0, 0x00]);
        // Gadgetbridge's test: Clear Bass 7, then the five bands.
        let bands = EqBands::Five { clear_bass: 7, bands: [-3, -7, 0, 2, 9] };
        assert_eq!(sent(Request::SetEqualizerBands(bands)), [0x58, 0x01, 0xff, 0x06, 17, 7, 3, 10, 12, 19]);
        assert_eq!(
            parse(&[0x57, 0x01, 0xa0, 0x06, 17, 7, 3, 10, 12, 19]),
            Some(Reply::Equalizer(Equalizer { preset: EqPreset::Manual, bands }))
        );
        let excited = parse(&[0x59, 0x01, 0x11, 0x06, 10, 10, 10, 10, 10, 10]);
        assert!(matches!(excited, Some(Reply::Equalizer(Equalizer { preset: EqPreset::Excited, .. }))));
        // Clear Bass alone ("EBB") isn't read.
        assert_eq!(parse(&[0x57, 0x02, 0x00, 0x01, 10]), None);
    }

    #[test]
    fn ignores_unknown_messages() {
        assert_eq!(parse(&[0xaa, 0x00]), None);
        assert_eq!(parse(&[]), None);
    }
}
