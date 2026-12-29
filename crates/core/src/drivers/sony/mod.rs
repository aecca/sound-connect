//! Sony headphones, over the control protocol of their phone app: v2 for the
//! WH-1000XM5 and newer, the older v1 for models before it, like the
//! WH-1000XM4.

mod command;
mod command_v1;
mod frame;
mod profile;
mod session;

use std::time::Instant;

use command::{ChatOptions, DeviceList, NoiseControl, Reply, Request, device_list, touch_noise_control};
use profile::{Profile, profile_for};
use session::Session;

use crate::device::{Device, Earbud, Feature, QuickAccess, Setting, Tap, TouchFunction, Update};
use crate::driver::{Driver, Frame, Output};

/// The control service of v2 headsets.
pub const SERVICE: &str = "956C7B26-D49A-4BA8-B03F-B17D393CB6E2";
/// The control service of older (v1) headsets.
pub const SERVICE_V1: &str = "96CC203E-5068-46AD-B32D-E316F5E069BA";

/// Which of Sony's two control protocols a headset speaks, known from the
/// service it offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// Older headsets, on [`SERVICE_V1`]. Only the models with a profile are
    /// supported.
    V1,
    /// The WH-1000XM5 and newer, on [`SERVICE`].
    V2,
}

/// Until a headset reports an ambient sound level, Ambient Sound starts at
/// the highest.
const AMBIENT_LEVEL: u8 = 20;

pub struct SonyDriver {
    device: Device,
    profile: Profile,
    protocol: Protocol,
    session: Session,
    /// Sony takes the whole noise-control state in each change, so the last
    /// one the headset reported is kept to build the next.
    noise: Option<NoiseControl>,
    /// Likewise for Speak-to-Chat's options, what the earbuds do when touched
    /// (left, right) and Quick Access (double tap, triple tap).
    chat: Option<ChatOptions>,
    touch: Option<(TouchFunction, TouchFunction)>,
    quick_access: Option<(QuickAccess, QuickAccess)>,
    /// How the headset lists the devices it's connected to, once it's said it can.
    devices: Option<DeviceList>,
}

impl SonyDriver {
    pub fn new(name: &str, protocol: Protocol) -> Self {
        let profile = profile_for(name);
        Self {
            device: profile.device(name),
            profile,
            protocol,
            session: Session::new(protocol),
            noise: None,
            chat: None,
            touch: None,
            quick_access: None,
            devices: None,
        }
    }

    fn request_all(&mut self, requests: Vec<Request>, now: Instant) -> Vec<Frame> {
        requests.into_iter().flat_map(|request| self.session.request(request, now)).collect()
    }

    fn change_noise(&mut self, now: Instant, change: impl FnOnce(&mut NoiseControl)) -> Vec<Frame> {
        // Nothing to build on until the headset has reported its state.
        let Some(mut noise) = self.noise else { return Vec::new() };
        change(&mut noise);
        if self.noise == Some(noise) {
            return Vec::new();
        }
        self.noise = Some(noise);
        self.session.request(Request::SetNoiseControl(noise), now)
    }

    fn change_chat(&mut self, now: Instant, change: impl FnOnce(&mut ChatOptions)) -> Vec<Frame> {
        let Some(mut chat) = self.chat.filter(|_| self.device.speak_to_chat_options) else { return Vec::new() };
        change(&mut chat);
        if self.chat == Some(chat) {
            return Vec::new();
        }
        self.chat = Some(chat);
        self.session.request(Request::SetSpeakToChatOptions(chat), now)
    }

    fn change_touch(&mut self, now: Instant, earbud: Earbud, function: TouchFunction) -> Vec<Frame> {
        let Some((mut left, mut right)) = self.touch else { return Vec::new() };
        match earbud {
            Earbud::Left => left = function,
            Earbud::Right => right = function,
        }
        if self.touch == Some((left, right)) {
            return Vec::new();
        }
        self.touch = Some((left, right));
        let noise_control = touch_noise_control(self.profile.wind_reduction, self.profile.noise_cancelling);
        self.session.request(Request::SetTouchFunctions { left, right, noise_control }, now)
    }

    fn change_quick_access(&mut self, now: Instant, tap: Tap, choice: QuickAccess) -> Vec<Frame> {
        let Some((mut double_tap, mut triple_tap)) = self.quick_access else { return Vec::new() };
        match tap {
            Tap::Double => double_tap = choice,
            Tap::Triple => triple_tap = choice,
        }
        if self.quick_access == Some((double_tap, triple_tap)) {
            return Vec::new();
        }
        self.quick_access = Some((double_tap, triple_tap));
        self.session.request(Request::SetQuickAccess { double_tap, triple_tap }, now)
    }

    /// What to show for a reply, and anything to ask the headset because of it.
    fn handle(&mut self, reply: Reply, now: Instant) -> (Vec<Update>, Vec<Frame>) {
        let ask = |driver: &mut Self, request| driver.session.request(request, now);
        match reply {
            Reply::Ready { protocol: Protocol::V2, table2: true } => (Vec::new(), ask(self, Request::Table2Functions)),
            Reply::Table2Functions(functions) => {
                self.devices = device_list(&functions);
                let writes = self.devices.map(|list| ask(self, Request::ConnectedDevices(list))).unwrap_or_default();
                (Vec::new(), writes)
            }
            // Read the list again: switching may not have worked, e.g. during a call.
            Reply::PlayedFrom => {
                let writes = self.devices.map(|list| ask(self, Request::ConnectedDevices(list))).unwrap_or_default();
                (Vec::new(), writes)
            }
            reply => (self.updates(reply), Vec::new()),
        }
    }

    fn updates(&mut self, reply: Reply) -> Vec<Update> {
        match reply {
            // A headset on the newer service that answers in the older protocol.
            Reply::Ready { protocol, .. } if protocol != self.protocol => vec![older_protocol()],
            Reply::Ready { .. } | Reply::Table2Functions(_) | Reply::PlayedFrom => Vec::new(),
            Reply::Firmware(version) => vec![Update::Firmware(version)],
            Reply::Battery(battery) => vec![Update::Battery(battery)],
            Reply::EarbudBattery { left, right } => vec![Update::Earbuds { left, right }],
            Reply::CaseBattery(battery) => vec![Update::CaseBattery(battery)],
            Reply::Codec(codec) => vec![Update::Codec(codec)],
            Reply::NoiseControl(mut noise) => {
                // Older headsets report level 0 outside Ambient Sound: the
                // last level is kept to go back to.
                if noise.ambient_level == 0 {
                    noise.ambient_level = self.noise.map_or(AMBIENT_LEVEL, |last| last.ambient_level);
                }
                self.noise = Some(noise);
                vec![
                    Update::Mode(noise.mode),
                    Update::AmbientLevel(noise.ambient_level),
                    Update::FocusOnVoice(noise.focus_on_voice),
                ]
            }
            Reply::SpeakToChat(on) => vec![Update::Feature(Feature::SpeakToChat, on)],
            Reply::SpeakToChatOptions(chat) => {
                self.chat = Some(chat);
                let sensitivity = self.profile.voice_sensitivity.then_some(Update::VoiceSensitivity(chat.sensitivity));
                sensitivity.into_iter().chain([Update::SpeakToChatEnd(chat.end)]).collect()
            }
            Reply::Dsee(on) => vec![Update::Feature(Feature::Dsee, on)],
            Reply::Equalizer(equalizer) => vec![Update::Equalizer(equalizer)],
            Reply::PauseWhenTakenOff(on) => vec![Update::Feature(Feature::PauseWhenTakenOff, on)],
            Reply::AutoOff(auto_off) => vec![Update::AutoOff(auto_off)],
            Reply::NoiseButton(choice) => vec![Update::NoiseButton(choice)],
            Reply::ConnectedDevices(devices) => vec![Update::ConnectedDevices(devices)],
            Reply::VoicePrompts(on) => vec![Update::Feature(Feature::VoicePrompts, on)],
            Reply::TouchSensor(on) => vec![Update::Feature(Feature::TouchControls, on)],
            Reply::SoundQuality(on) => vec![Update::Feature(Feature::SoundQuality, on)],
            Reply::TouchFunctions { left, right } => {
                self.touch = Some((left, right));
                vec![Update::TouchFunctions { left, right }]
            }
            Reply::QuickAccess { double_tap, triple_tap } => {
                self.quick_access = Some((double_tap, triple_tap));
                vec![Update::QuickAccess { double_tap, triple_tap }]
            }
            Reply::Optimizing(on) => vec![Update::OptimizingNoiseCancelling(on)],
        }
    }
}

impl Driver for SonyDriver {
    fn device(&self) -> &Device {
        &self.device
    }

    fn start(&mut self, now: Instant) -> Output {
        let device = Update::Device(self.device.clone());
        // An unknown older headset may not have what the newer ones do.
        if self.protocol == Protocol::V1 && self.profile.model.is_empty() {
            return Output { writes: Vec::new(), updates: vec![device, older_protocol()] };
        }
        let writes = self.request_all(self.profile.initial_requests(), now);
        Output { writes, updates: vec![device] }
    }

    fn receive(&mut self, bytes: &[u8], now: Instant) -> Output {
        let received = self.session.receive(bytes, now);
        let mut output = Output { writes: received.writes, updates: Vec::new() };
        for reply in received.replies {
            let (updates, writes) = self.handle(reply, now);
            output.updates.extend(updates);
            output.writes.extend(writes);
        }
        output
    }

    fn set(&mut self, setting: Setting, now: Instant) -> Vec<Frame> {
        match setting {
            Setting::Mode(mode) if self.device.modes.iter().any(|offered| offered.mode == mode) => {
                self.change_noise(now, |noise| noise.mode = mode)
            }
            Setting::AmbientLevel(level) => self.change_noise(now, |noise| noise.ambient_level = level),
            Setting::FocusOnVoice(on) => self.change_noise(now, |noise| noise.focus_on_voice = on),
            Setting::Feature(Feature::SpeakToChat, on) if self.profile.speak_to_chat => {
                self.session.request(Request::SetSpeakToChat(on), now)
            }
            Setting::Feature(Feature::Dsee, on) if self.profile.dsee => self.session.request(Request::SetDsee(on), now),
            Setting::Feature(Feature::PauseWhenTakenOff, on) if self.profile.wear_sensor => {
                self.session.request(Request::SetPauseWhenTakenOff(on), now)
            }
            Setting::Feature(Feature::VoicePrompts, on) if self.profile.voice_prompts => {
                self.session.request(Request::SetVoicePrompts(on), now)
            }
            Setting::Feature(Feature::TouchControls, on) if self.profile.touch_sensor => {
                self.session.request(Request::SetTouchSensor(on), now)
            }
            Setting::Feature(Feature::SoundQuality, on) if self.profile.sound_quality => {
                self.session.request(Request::SetSoundQuality(on), now)
            }
            Setting::TouchFunction(earbud, function) if self.device.touch_functions.contains(&function) => {
                self.change_touch(now, earbud, function)
            }
            Setting::QuickAccess(tap, choice) if self.device.quick_access.contains(&choice) => {
                self.change_quick_access(now, tap, choice)
            }
            Setting::OptimizeNoiseCancelling if self.device.noise_optimizer => {
                self.session.request(Request::OptimizeNoiseCancelling, now)
            }
            Setting::AutoOff(auto_off) if self.device.auto_off.contains(&auto_off) => {
                self.session.request(Request::SetAutoOff(auto_off), now)
            }
            Setting::NoiseButton(choice) if self.device.noise_button.contains(&choice) => {
                self.session.request(Request::SetNoiseButton(choice), now)
            }
            Setting::VoiceSensitivity(sensitivity) if self.profile.voice_sensitivity => {
                self.change_chat(now, |chat| chat.sensitivity = sensitivity)
            }
            Setting::SpeakToChatEnd(end) => self.change_chat(now, |chat| chat.end = end),
            Setting::PlayFrom(id) if self.devices.is_some() => match id.as_bytes().try_into() {
                Ok(address) => self.session.request(Request::PlayFrom(address), now),
                // Not an address this headset gave.
                Err(_) => Vec::new(),
            },
            Setting::EqualizerPreset(preset) => match self.profile.equalizer {
                Some(layout) => self.session.request(Request::SetEqualizerPreset(layout, preset), now),
                None => Vec::new(),
            },
            Setting::EqualizerBands(bands) if self.profile.equalizer.is_some() => {
                self.session.request(Request::SetEqualizerBands(bands), now)
            }
            Setting::PowerOff if self.device.power_off => self.session.request(Request::PowerOff, now),
            _ => Vec::new(),
        }
    }

    fn refresh(&mut self, now: Instant) -> Vec<Frame> {
        self.request_all(self.profile.battery_requests(), now)
    }

    fn tick(&mut self, now: Instant) -> Vec<Frame> {
        self.session.tick(now)
    }
}

fn older_protocol() -> Update {
    Update::Unsupported("This headset uses an older protocol that isn't supported yet.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{AutoOff, Battery, ListeningMode, NoiseButton, SpeakToChatEnd, VoiceSensitivity};
    use frame::{Message, kind};

    /// Feeds the driver what a WH-1000XM5 says: an ACK, then a message.
    fn headset_says(driver: &mut SonyDriver, payload: &[u8], now: Instant) -> Output {
        let mut bytes = Message { kind: kind::ACK, seq: 1, payload: Vec::new() }.encode();
        bytes.extend(Message::command(0, payload.to_vec()).encode());
        driver.receive(&bytes, now)
    }

    #[test]
    fn starts_by_describing_the_headset_and_asking_for_its_state() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        let output = driver.start(now);
        assert_eq!(output.writes, [Message::command(0, vec![0x00, 0x00]).encode()]);
        assert!(matches!(&output.updates[..], [Update::Device(device)] if device.model == "WH-1000XM5"));
    }

    #[test]
    fn turns_replies_into_updates() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        driver.start(now);
        let output = headset_says(&mut driver, &[0x67, 0x17, 0x01, 0x01, 0x01, 0x00, 0x14], now);
        assert_eq!(
            output.updates,
            [Update::Mode(ListeningMode::Ambient), Update::AmbientLevel(20), Update::FocusOnVoice(false)]
        );
        let output = headset_says(&mut driver, &[0x23, 0x00, 0x21, 0x00], now);
        assert_eq!(output.updates, [Update::Battery(Battery { level: 33, charging: false })]);
    }

    /// As a WF-1000XM6 (firmware 1.5.0) says it.
    #[test]
    fn offers_the_xm6_earbuds_only_what_they_take() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WF-1000XM6", Protocol::V2);
        driver.start(now);
        assert!(!driver.device().touch_functions.contains(&TouchFunction::Volume));
        let output = headset_says(&mut driver, &[0xfb, 0x0c, 0x01, 0x01], now);
        assert_eq!(output.updates, [Update::SpeakToChatEnd(SpeakToChatEnd::Standard)]);
        let output = headset_says(&mut driver, &[0x67, 0x19, 0x01, 0x01, 0x00, 0x00, 0x14, 0x00, 0x00], now);
        assert_eq!(output.updates[0], Update::Mode(ListeningMode::NoiseCancelling));
    }

    #[test]
    fn builds_noise_changes_on_the_reported_state() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        // Before the headset reports its state there's nothing to build on.
        assert!(driver.set(Setting::Mode(ListeningMode::NoiseCancelling), now).is_empty());

        headset_says(&mut driver, &[0x67, 0x17, 0x01, 0x01, 0x01, 0x01, 0x0e], now);
        let frames = driver.set(Setting::Mode(ListeningMode::NoiseCancelling), now);
        assert_eq!(frames, [Message::command(1, vec![0x68, 0x17, 0x01, 1, 0, 1, 14]).encode()]);
    }

    /// As Sony Device Center's users captured it from a WH-1000XM6 (firmware
    /// 3.1.5), which answers the usual type with zeros.
    #[test]
    fn reads_and_changes_noise_control_on_the_xm6_headphones() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM6", Protocol::V2);
        let output = headset_says(&mut driver, &[0x67, 0x19, 0x01, 0x01, 0x01, 0x00, 0x0a, 0x00, 0x00], now);
        assert_eq!(output.updates[0], Update::Mode(ListeningMode::Ambient));
        let frames = driver.set(Setting::Mode(ListeningMode::NoiseCancelling), now);
        assert_eq!(frames, [Message::command(1, vec![0x68, 0x19, 0x01, 1, 0, 0, 10, 0, 0]).encode()]);
    }

    #[test]
    fn turns_the_headset_off() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        assert_eq!(driver.set(Setting::PowerOff, now), [Message::command(0, vec![0x24, 0x03, 0x01]).encode()]);
    }

    #[test]
    fn ignores_settings_the_headset_does_not_have() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-CH720N", Protocol::V2);
        assert!(driver.set(Setting::Feature(Feature::SpeakToChat, true), now).is_empty());
        assert!(driver.set(Setting::Feature(Feature::TouchControls, true), now).is_empty());
        assert!(driver.set(Setting::Feature(Feature::PauseWhenTakenOff, true), now).is_empty());
        assert!(driver.set(Setting::OptimizeNoiseCancelling, now).is_empty());
        assert!(driver.set(Setting::AutoOff(AutoOff::Never), now).is_empty());
        assert!(driver.set(Setting::NoiseButton(NoiseButton::AmbientOff), now).is_empty());
    }

    /// Feeds the driver a second-table message: an ACK, then the message.
    fn headset_says_in_table_2(driver: &mut SonyDriver, payload: &[u8], now: Instant) -> Output {
        let mut bytes = Message { kind: kind::ACK, seq: 1, payload: Vec::new() }.encode();
        bytes.extend(Message::command_2(0, payload.to_vec()).encode());
        driver.receive(&bytes, now)
    }

    #[test]
    fn lists_connected_devices_and_switches_which_plays() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WF-1000XM5", Protocol::V2);
        // Before the headset says how it lists them, there's nothing to switch.
        assert!(driver.set(Setting::PlayFrom("AA:BB:CC:DD:EE:FF".into()), now).is_empty());

        let output = headset_says(&mut driver, &[0x01, 0x00, 0x03, 0x00, 0x20, 0x16, 0x00, 0x00], now);
        assert!(output.writes.ends_with(&[Message::command_2(1, vec![0x06, 0x00]).encode()]));
        let output = headset_says_in_table_2(&mut driver, &[0x07, 0x00, 0x02, 0x32, 0x04, 0x31, 0xff], now);
        assert!(output.writes.ends_with(&[Message::command_2(1, vec![0x36, 0x02]).encode()]));

        let mut list = vec![0x37, 0x02, 0x02];
        for (address, slot, name) in [(b"11:22:33:44:55:66", 1, &b"Laptop"[..]), (b"AA:BB:CC:DD:EE:FF", 2, b"Phone")] {
            list.extend(address);
            list.extend([slot, 0x5a, 0x02, 0x0c, u8::try_from(name.len()).unwrap()]);
            list.extend(name);
        }
        list.push(1);
        let output = headset_says_in_table_2(&mut driver, &list, now);
        let [Update::ConnectedDevices(devices)] = &output.updates[..] else { panic!("{:?}", output.updates) };
        assert_eq!(
            devices.iter().map(|device| (device.name.as_str(), device.playing)).collect::<Vec<_>>(),
            [("Laptop", true), ("Phone", false)]
        );

        let frames = driver.set(Setting::PlayFrom("AA:BB:CC:DD:EE:FF".into()), now);
        assert_eq!(frames, [Message::command_2(1, [&[0x3c, 0x01][..], b"AA:BB:CC:DD:EE:FF"].concat()).encode()]);
        assert!(driver.set(Setting::PlayFrom("not an address".into()), now).is_empty());
        // Once it has answered, the list is read again to show what happened.
        let output = headset_says_in_table_2(&mut driver, &[0x3d, 0x01, 0x00], now);
        assert!(output.writes.ends_with(&[Message::command_2(1, vec![0x36, 0x02]).encode()]));
    }

    #[test]
    fn changes_speak_to_chat_options_together() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        assert!(driver.set(Setting::SpeakToChatEnd(SpeakToChatEnd::Never), now).is_empty());

        let output = headset_says(&mut driver, &[0xfb, 0x0c, 0x01, 0x00], now);
        assert_eq!(
            output.updates,
            [Update::VoiceSensitivity(VoiceSensitivity::High), Update::SpeakToChatEnd(SpeakToChatEnd::Short)]
        );
        let frames = driver.set(Setting::SpeakToChatEnd(SpeakToChatEnd::Never), now);
        assert_eq!(frames, [Message::command(1, vec![0xfc, 0x0c, 0x01, 0x03]).encode()]);
    }

    #[test]
    fn turns_off_and_pauses_when_taken_off() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        let output = headset_says(&mut driver, &[0x27, 0x05, 0x10, 0x00], now);
        assert_eq!(output.updates, [Update::AutoOff(AutoOff::WhenTakenOff)]);
        let output = headset_says(&mut driver, &[0xf7, 0x01, 0x00], now);
        assert_eq!(output.updates, [Update::Feature(Feature::PauseWhenTakenOff, true)]);

        let frames = driver.set(Setting::AutoOff(AutoOff::Never), now);
        assert_eq!(frames, [Message::command(1, vec![0x28, 0x05, 0x11, 0x00]).encode()]);
        // Only the choices Sony's app offers on this model go out.
        assert!(driver.set(Setting::AutoOff(AutoOff::Minutes(30)), now).is_empty());
    }

    #[test]
    fn reports_older_headsets_without_a_profile_as_unsupported() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("MDR-1000X", Protocol::V1);
        let output = driver.start(now);
        assert!(output.writes.is_empty());
        assert!(matches!(&output.updates[..], [Update::Device(_), Update::Unsupported(_)]));

        // One on the newer service that answers in the older protocol.
        let mut driver = SonyDriver::new("Sony Headset", Protocol::V2);
        let output = headset_says(&mut driver, &[0x01, 0x00, 0x40, 0x10], now);
        assert!(matches!(&output.updates[..], [Update::Unsupported(_)]));
    }

    #[test]
    fn speaks_the_older_protocol_to_a_wh_1000xm4() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM4", Protocol::V1);
        let output = driver.start(now);
        assert_eq!(output.writes, [Message::command(0, vec![0x00, 0x00]).encode()]);
        assert!(matches!(&output.updates[..], [Update::Device(device)] if device.model == "WH-1000XM4"));
        // The handshake's answer starts nothing more.
        let output = headset_says(&mut driver, &[0x01, 0x00, 0x40, 0x10], now);
        assert!(output.updates.is_empty());
        assert_eq!(output.writes[1..], [Message::command(1, vec![0x04, 0x02]).encode()]);

        let output = headset_says(&mut driver, &[0x11, 0x00, 0x46, 0x00], now);
        assert_eq!(output.updates, [Update::Battery(Battery { level: 70, charging: false })]);
    }

    #[test]
    fn keeps_the_ambient_level_of_an_older_headset_outside_ambient_sound() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM4", Protocol::V1);
        // Noise cancelling, which reports level 0.
        let output = headset_says(&mut driver, &[0x67, 0x02, 0x01, 0x02, 0x02, 0x01, 0x00, 0x00], now);
        assert_eq!(
            output.updates,
            [Update::Mode(ListeningMode::NoiseCancelling), Update::AmbientLevel(20), Update::FocusOnVoice(false)]
        );
        let frames = driver.set(Setting::Mode(ListeningMode::Ambient), now);
        assert_eq!(frames, [Message::command(1, vec![0x68, 0x02, 0x11, 0x02, 0x00, 0x01, 0x00, 20]).encode()]);

        headset_says(&mut driver, &[0x69, 0x02, 0x01, 0x02, 0x00, 0x01, 0x00, 0x08], now);
        let output = headset_says(&mut driver, &[0x69, 0x02, 0x01, 0x02, 0x01, 0x01, 0x00, 0x00], now);
        assert_eq!(output.updates[..2], [Update::Mode(ListeningMode::WindReduction), Update::AmbientLevel(8)]);
        let frames = driver.set(Setting::Mode(ListeningMode::Ambient), now);
        assert_eq!(frames, [Message::command(1, vec![0x68, 0x02, 0x11, 0x02, 0x00, 0x01, 0x00, 8]).encode()]);
    }

    #[test]
    fn reads_older_earbuds_and_sets_older_timers() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WF-1000XM3", Protocol::V1);
        let output = driver.start(now);
        assert!(matches!(&output.updates[..], [Update::Device(device)] if device.model == "WF-1000XM3"));
        let output = headset_says(&mut driver, &[0x11, 0x01, 0x50, 0x00, 0x4b, 0x01], now);
        let level = |level, charging| Some(Battery { level, charging });
        assert_eq!(output.updates, [Update::Earbuds { left: level(80, false), right: level(75, true) }]);
        let output = headset_says(&mut driver, &[0x13, 0x02, 0x28, 0x00], now);
        assert_eq!(output.updates, [Update::CaseBattery(Battery { level: 40, charging: false })]);

        let mut driver = SonyDriver::new("WH-1000XM3", Protocol::V1);
        assert_eq!(
            driver.set(Setting::AutoOff(AutoOff::Minutes(180)), now),
            [Message::command(0, vec![0xf8, 0x04, 0x01, 0x03, 0x03]).encode()]
        );
        assert!(driver.set(Setting::AutoOff(AutoOff::WhenTakenOff), now).is_empty());
        // Gadgetbridge doesn't turn it off from the phone.
        assert!(driver.set(Setting::PowerOff, now).is_empty());
    }

    #[test]
    fn changes_what_each_earbud_does_when_touched() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WF-1000XM5", Protocol::V2);
        // Nothing to build on until the headset has reported both.
        assert!(driver.set(Setting::TouchFunction(Earbud::Left, TouchFunction::Volume), now).is_empty());

        let output = headset_says(&mut driver, &[0xf7, 0x03, 0x02, 0x35, 0x20], now);
        let (left, right) = (TouchFunction::NoiseControl, TouchFunction::Playback);
        assert_eq!(output.updates, [Update::TouchFunctions { left, right }]);
        // The WF-1000XM5 has wind noise reduction, so noise control is 0x35.
        let frames = driver.set(Setting::TouchFunction(Earbud::Right, TouchFunction::NoiseControl), now);
        assert_eq!(frames, [Message::command(1, vec![0xf8, 0x03, 0x02, 0x35, 0x35]).encode()]);
        // It has no Quick Access.
        assert!(driver.set(Setting::QuickAccess(Tap::Double, QuickAccess::Spotify), now).is_empty());
    }

    #[test]
    fn changes_quick_access_taps_together() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM5", Protocol::V2);
        headset_says(&mut driver, &[0xf9, 0x0d, 0x02, 0x00, 0x00], now);
        let frames = driver.set(Setting::QuickAccess(Tap::Triple, QuickAccess::Spotify), now);
        assert_eq!(frames, [Message::command(1, vec![0xf8, 0x0d, 0x02, 0x00, 0x01]).encode()]);
    }

    #[test]
    fn has_nothing_to_switch_on_open_earbuds() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("LinkBuds", Protocol::V2);
        assert!(driver.device().modes.is_empty());
        // Even if it reported a noise-control state, there'd be no mode to pick.
        headset_says(&mut driver, &[0x67, 0x17, 0x01, 0x01, 0x01, 0x00, 0x14], now);
        assert!(driver.set(Setting::Mode(ListeningMode::Off), now).is_empty());
    }

    #[test]
    fn keeps_speak_to_chat_voice_focus_of_an_older_headset() {
        let now = Instant::now();
        let mut driver = SonyDriver::new("WH-1000XM4", Protocol::V1);
        let output = headset_says(&mut driver, &[0xfb, 0x05, 0x00, 0x01, 0x01, 0x00], now);
        assert_eq!(
            output.updates,
            [Update::VoiceSensitivity(VoiceSensitivity::High), Update::SpeakToChatEnd(SpeakToChatEnd::Short)]
        );
        let frames = driver.set(Setting::SpeakToChatEnd(SpeakToChatEnd::Never), now);
        assert_eq!(frames, [Message::command(1, vec![0xfc, 0x05, 0x00, 0x01, 0x01, 0x03]).encode()]);
        // What the older protocol doesn't have isn't sent.
        assert!(driver.set(Setting::NoiseButton(NoiseButton::AmbientOff), now).is_empty());
    }
}
