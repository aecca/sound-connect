//! Bose headphones, over BMAP, the protocol of the Bose Connect and Bose
//! Music apps.
//!
//! Supported: QuietComfort 35 and 35 II, Noise Cancelling Headphones 700,
//! QuietComfort 45, QuietComfort Headphones and QuietComfort Earbuds on the
//! Serial Port channel, and the QuietComfort Ultra Headphones (2nd Gen),
//! QuietComfort Headphones (2nd Gen) and QuietComfort Ultra Earbuds (2nd Gen)
//! on a channel of their own, which transports find with [`fixed_channel`].
//! The first QuietComfort Ultra models and other Bose headsets haven't been
//! checked, so they aren't supported yet.

mod packet;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use packet::{Function, Operator, Packet, PacketReader};

use crate::device::{
    Ambient, AutoOff, Battery, BatteryLayout, Brand, Device, Feature, ListeningMode, Mode, PairedDevice, Setting,
    Update,
};
use crate::driver::{Driver, Frame, Output};
use crate::queue::StopAndWait;

/// Apple's Wireless iAP service, which Bose headsets advertise and are recognized by; BMAP isn't on its channel.
pub const SERVICE: &str = "00000000-DECA-FADE-DECA-DEAFDECACAFF";
/// Serial Port, whose channel carries BMAP on the models without a [`fixed_channel`].
pub const CHANNEL_SERVICE: &str = "00001101-0000-1000-8000-00805F9B34FB";

/// The RFCOMM channel carrying BMAP on the model with this product ID, as
/// its Device ID record gives it, when that isn't Serial Port's channel.
pub fn fixed_channel(product_id: u16) -> Option<u8> {
    MODELS.iter().find(|model| model.product_id == product_id)?.channel
}

/// How a model's noise cancelling is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoiseControl {
    /// Off, low and high, like the QuietComfort 35.
    Levels,
    /// In steps, from the most cancelling to the most outside sound, like
    /// the Noise Cancelling Headphones 700.
    Steps,
    /// By switching between modes: Quiet, Aware and, on some models, others.
    AudioModes,
}

/// A model this driver knows, by the product ID the headset reports.
#[derive(Clone, Copy, Debug)]
struct Model {
    product_id: u16,
    name: &'static str,
    noise: NoiseControl,
    voice_prompts: bool,
    auto_off: bool,
    action_button: bool,
    /// Lists the devices it's paired with, and connects or disconnects them.
    paired_devices: bool,
    /// Answers changes only once it's been asked to report them.
    notifications: bool,
    /// The RFCOMM channel carrying BMAP, when it isn't Serial Port's.
    channel: Option<u8>,
    /// Reports each earbud's and the case's battery.
    earbuds: bool,
    /// Can pause what's playing when taken off.
    auto_pause: bool,
    /// Lists its audio modes: the ones it comes with and the wearer's own.
    lists_modes: bool,
}

/// The QuietComfort 35, whose layouts the other models start from.
const QC35: Model = Model {
    product_id: 0x400c,
    name: "QuietComfort 35",
    noise: NoiseControl::Levels,
    voice_prompts: true,
    auto_off: true,
    action_button: false,
    paired_devices: true,
    notifications: false,
    channel: None,
    earbuds: false,
    auto_pause: false,
    lists_modes: false,
};

/// Newer models, as bosectl's users checked them: their noise cancelling
/// and voice prompts. Bose's app changes more on them, but those layouts
/// haven't been checked yet.
const fn newer(product_id: u16, name: &'static str, noise: NoiseControl, voice_prompts: bool) -> Model {
    Model { product_id, name, noise, voice_prompts, auto_off: false, paired_devices: false, ..QC35 }
}

/// The QuietComfort Ultra (2nd Gen) family, as bosectl's users checked them:
/// on a channel of their own, switching between the modes they list, with
/// voice prompts and pausing when taken off.
const fn ultra(product_id: u16, name: &'static str, earbuds: bool) -> Model {
    Model {
        channel: Some(ULTRA_CHANNEL),
        earbuds,
        auto_pause: true,
        lists_modes: true,
        ..newer(product_id, name, NoiseControl::AudioModes, true)
    }
}

const MODELS: [Model; 9] = [
    QC35,
    Model { product_id: 0x4020, name: "QuietComfort 35 II", action_button: true, ..QC35 },
    // It answers changes only once asked to report them, per bosectl.
    Model { notifications: true, ..newer(0x4024, "Noise Cancelling Headphones 700", NoiseControl::Steps, false) },
    Model { lists_modes: true, ..newer(0x4039, "QuietComfort 45", NoiseControl::AudioModes, true) },
    Model { lists_modes: true, ..newer(0x4075, "QuietComfort Headphones", NoiseControl::AudioModes, true) },
    // Its list has another layout, which nobody has worked out.
    newer(0x402f, "QuietComfort Earbuds", NoiseControl::AudioModes, true),
    ultra(0x4082, "QuietComfort Ultra Headphones (2nd Gen)", false),
    ultra(0x4083, "QuietComfort Headphones (2nd Gen)", false),
    ultra(0x4062, "QuietComfort Ultra Earbuds (2nd Gen)", true),
];

/// The channel the QuietComfort Ultra (2nd Gen) family carries BMAP on, per
/// bosectl. Their Serial Port channel refuses connections.
const ULTRA_CHANNEL: u8 = 2;

/// What the Noise Cancelling Headphones 700 is asked to report: a mask,
/// then a big-endian bitmap of blocks 0, 1, 2, 4, 5, 9, 16 and 18, as Bose's
/// app sends it.
const NOTIFY_BLOCKS: [u8; 5] = [0x01, 0x00, 0x05, 0x02, 0x37];
/// Its steps, as it reports them: eleven, so step 10 lets in the most
/// outside sound.
const MOST_OUTSIDE_SOUND: u8 = 10;
/// A noise cancelling step's flags: on.
const STEP_ON: u8 = 0x01;

/// The audio modes every model with audio modes has, by their indexes.
const AUDIO_MODES: [(u8, ListeningMode, &str); 2] =
    [(0, ListeningMode::NoiseCancelling, "Quiet"), (1, ListeningMode::Ambient, "Aware")];
/// The modes some models add to those.
const IMMERSION: u8 = 2;
const CINEMA: u8 = 3;
/// How many bytes an audio mode's name takes, with zeros after it.
const MODE_NAME_LENGTH: usize = 32;
/// Switching modes silently, without the headset saying the mode's name.
const SILENTLY: u8 = 0x00;

/// Noise cancelling levels, as the QuietComfort 35 encodes them.
const NOISE_LEVELS: [(ListeningMode, u8); 4] = [
    (ListeningMode::Off, 0),
    (ListeningMode::NoiseCancelling, 1),
    (ListeningMode::WindReduction, 2),
    (ListeningMode::NoiseCancellingLow, 3),
];

const AUTO_OFF: [AutoOff; 6] = [
    AutoOff::Never,
    AutoOff::Minutes(5),
    AutoOff::Minutes(20),
    AutoOff::Minutes(40),
    AutoOff::Minutes(60),
    AutoOff::Minutes(180),
];

/// The parts of the QuietComfort Ultra Earbuds (2nd Gen) in their battery
/// records, per bosectl, and the level of a part that isn't reporting.
const RIGHT_EARBUD: u8 = 1;
const LEFT_EARBUD: u8 = 2;
const CASE: u8 = 3;
const NO_LEVEL: u8 = 0xff;

const VOICE_PROMPTS_ON: u8 = 1 << 5;
const LANGUAGE_MASK: u8 = 0x1f;

/// The QuietComfort 35 II's Action button, on a single press, and the two
/// things it can do, per bosectl.
const ACTION_BUTTON: [u8; 2] = [0x10, 0x04];
const ACTION_VOICE_ASSISTANT: u8 = 0x01;
const ACTION_NOISE_CANCELLING: u8 = 0x02;

/// A paired device's state, as bits: connected, and the device asking, which
/// is this computer.
const DEVICE_CONNECTED: u8 = 0x01;
const DEVICE_THIS: u8 = 0x02;
/// Connecting or disconnecting a device takes a few seconds; the list is
/// read again after that.
const READ_DEVICES_AFTER: Duration = Duration::from_secs(4);

impl Model {
    fn device(self) -> Device {
        let mode = |mode, name: &str| Mode { mode, name: name.into() };
        let (modes, ambient) = match self.noise {
            NoiseControl::Levels => (
                vec![
                    mode(ListeningMode::Off, "Off"),
                    mode(ListeningMode::NoiseCancellingLow, "Low"),
                    mode(ListeningMode::NoiseCancelling, "High"),
                ],
                None,
            ),
            NoiseControl::Steps => (
                vec![mode(ListeningMode::NoiseCancelling, "Noise Cancelling"), mode(ListeningMode::Ambient, "Aware")],
                Some(Ambient { levels: 1..=MOST_OUTSIDE_SOUND, focus_on_voice: false }),
            ),
            NoiseControl::AudioModes => (AUDIO_MODES.map(|(_, listed, name)| mode(listed, name)).to_vec(), None),
        };
        let features = [
            (self.voice_prompts, Feature::VoicePrompts),
            (self.auto_pause, Feature::PauseWhenTakenOff),
            (self.action_button, Feature::ActionButtonNoiseCancelling),
        ];
        Device {
            brand: Brand::Bose,
            model: self.name.to_owned(),
            battery: if self.earbuds { BatteryLayout::Earbuds } else { BatteryLayout::Single },
            modes,
            ambient,
            features: features.into_iter().filter_map(|(has, feature)| has.then_some(feature)).collect(),
            auto_off: if self.auto_off { AUTO_OFF.to_vec() } else { Vec::new() },
            noise_button: Vec::new(),
            speak_to_chat_options: false,
            equalizer: None,
            power_off: false,
            touch_functions: Vec::new(),
            quick_access: Vec::new(),
            noise_optimizer: false,
        }
    }

    /// What to read once the model is known.
    fn reads(self) -> Vec<Function> {
        let noise = match self.noise {
            NoiseControl::Levels => Function::NOISE_CANCELLING,
            NoiseControl::Steps => Function::NOISE_STEPS,
            NoiseControl::AudioModes => Function::AUDIO_MODE,
        };
        let others = [
            (self.voice_prompts, Function::VOICE_PROMPTS),
            (self.auto_pause, Function::AUTO_PAUSE),
            (self.auto_off, Function::AUTO_OFF),
            (self.action_button, Function::BUTTONS),
        ];
        std::iter::once(noise).chain(others.into_iter().filter_map(|(has, function)| has.then_some(function))).collect()
    }
}

pub struct BoseDriver {
    device: Device,
    /// The model, once the headset has said which it is.
    model: Option<Model>,
    reader: PacketReader,
    requests: StopAndWait<Packet>,
    /// Voice prompts share a byte with their language, which must be sent
    /// back unchanged when turning them on or off.
    language: Option<u8>,
    /// The paired devices' addresses, as the headset lists them.
    listed: Vec<[u8; 6]>,
    /// The listed devices whose details have come in, in the same order.
    paired: Vec<PairedDevice>,
    /// When to read the paired devices again, after connecting or
    /// disconnecting one.
    read_devices_at: Option<Instant>,
    /// The noise cancelling step to go back to for ambient sound.
    ambient_step: u8,
    /// The audio modes to choose from, by their indexes.
    audio_modes: BTreeMap<u8, Mode>,
    /// The index of the audio mode it's in.
    audio_mode: Option<u8>,
}

impl BoseDriver {
    pub fn new(name: &str) -> Self {
        Self {
            device: Device::unidentified(Brand::Bose, name),
            model: None,
            reader: PacketReader::default(),
            requests: StopAndWait::default(),
            language: None,
            listed: Vec::new(),
            paired: Vec::new(),
            read_devices_at: None,
            ambient_step: MOST_OUTSIDE_SOUND,
            audio_modes: BTreeMap::new(),
            audio_mode: None,
        }
    }

    fn request(&mut self, packet: Packet, now: Instant) -> Vec<Frame> {
        let function = packet.function;
        let is_change = packet.operator == Operator::SetGet;
        self.requests.push(packet, |queued| is_change && queued.function == function);
        self.send_next(now)
    }

    fn send_next(&mut self, now: Instant) -> Vec<Frame> {
        self.requests.next(now).map(|packet| packet.encode()).into_iter().collect()
    }

    /// The device as apps see it, once the headset has said what it is.
    fn identify(&mut self, product_id: u16) -> Update {
        let Some(&model) = MODELS.iter().find(|model| model.product_id == product_id) else {
            return Update::Unsupported(format!("This Bose model (product 0x{product_id:04x}) isn't supported yet."));
        };
        self.model = Some(model);
        self.device = model.device();
        // These go out after the other start-up reads, and before any change.
        if model.notifications {
            self.requests.push(Packet::set_get(Function::NOTIFICATIONS, NOTIFY_BLOCKS.to_vec()), |_| false);
        }
        for function in model.reads() {
            self.requests.push(Packet::get(function), |_| false);
        }
        if model.paired_devices {
            self.read_devices();
        }
        if model.noise == NoiseControl::AudioModes {
            self.audio_modes = AUDIO_MODES.map(|(index, mode, name)| (index, Mode { mode, name: name.into() })).into();
        }
        if model.lists_modes {
            self.requests.push(Packet::start(Function::AUDIO_MODES, Vec::new()), |_| false);
        }
        Update::Device(self.device.clone())
    }

    /// Whether the model has this way of changing noise cancelling.
    fn noise_control(&self, noise: NoiseControl) -> bool {
        self.model.is_some_and(|model| model.noise == noise)
    }

    /// The mode a noise cancelling step stands for, and how much outside
    /// sound it lets in.
    fn noise_step(&mut self, payload: &[u8]) -> Vec<Update> {
        match payload[..] {
            [_, 0, ..] => vec![Update::Mode(ListeningMode::NoiseCancelling)],
            [_, step, ..] => {
                self.ambient_step = step.min(MOST_OUTSIDE_SOUND);
                vec![Update::Mode(ListeningMode::Ambient), Update::AmbientLevel(self.ambient_step)]
            }
            _ => Vec::new(),
        }
    }

    fn set_noise_step(&mut self, step: u8, now: Instant) -> Vec<Frame> {
        self.request(Packet::set_get(Function::NOISE_STEPS, vec![step, STEP_ON]), now)
    }

    /// The mode it's in, of the ones it lists. Others are a mode deleted while
    /// it was on, or none at all.
    fn current_mode(&self) -> Option<Update> {
        let mode = self.audio_modes.get(&self.audio_mode?);
        Some(mode.map_or(Update::OtherMode, |mode| Update::Mode(mode.mode)))
    }

    /// Adds a mode the headset listed to the ones to choose from, or removes
    /// it when it's an empty place for one of the wearer's own.
    fn list_mode(&mut self, payload: &[u8]) -> Vec<Update> {
        let &[index, _, _, editable, edited, _, ref rest @ ..] = payload else { return Vec::new() };
        let Some(name) = rest.get(..MODE_NAME_LENGTH) else { return Vec::new() };
        let mode = match index {
            _ if editable != 0 => (edited != 0).then_some(ListeningMode::Custom { index }),
            IMMERSION => Some(ListeningMode::Immersion),
            CINEMA => Some(ListeningMode::Cinema),
            _ => AUDIO_MODES.iter().find(|(known, ..)| *known == index).map(|(_, mode, _)| *mode),
        };
        let name = String::from_utf8_lossy(name).trim_end_matches('\0').to_owned();
        let listed = mode.map(|mode| Mode { mode, name });
        if self.audio_modes.get(&index) == listed.as_ref() {
            return Vec::new();
        }
        match listed {
            Some(mode) => self.audio_modes.insert(index, mode),
            None => self.audio_modes.remove(&index),
        };
        self.device.modes = self.audio_modes.values().cloned().collect();
        let current = self.current_mode().filter(|_| self.audio_mode == Some(index));
        std::iter::once(Update::Device(self.device.clone())).chain(current).collect()
    }

    fn read_devices(&mut self) {
        self.requests.push(Packet::get(Function::PAIRED_DEVICES), |queued| queued.function == Function::PAIRED_DEVICES);
    }

    /// Asks about each listed device, and forgets the ones no longer listed.
    fn list_devices(&mut self, payload: &[u8]) -> Update {
        let (addresses, _) = payload.get(1..).unwrap_or_default().as_chunks::<6>();
        self.listed = addresses.to_vec();
        self.paired.retain(|device| addresses.iter().any(|address| device.id == address_text(address)));
        for address in addresses {
            self.requests.push(Packet::get_about(Function::DEVICE_INFO, address.to_vec()), |_| false);
        }
        Update::PairedDevices(self.paired.clone())
    }

    /// Fills in a listed device's details, keeping the headset's order.
    fn describe_device(&mut self, payload: &[u8]) -> Option<Update> {
        let (address, rest) = payload.split_first_chunk::<6>()?;
        let (&state, rest) = rest.split_first()?;
        let position = self.listed.iter().position(|listed| listed == address)?;
        let id = address_text(address);
        let name = String::from_utf8_lossy(rest.get(2..).unwrap_or_default()).trim_end_matches('\0').to_owned();
        let device = PairedDevice {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            connected: state & DEVICE_CONNECTED != 0,
            this_device: state & DEVICE_THIS != 0,
        };
        self.paired.retain(|known| known.id != device.id);
        let index = self.paired.iter().take_while(|known| self.position(known) < position).count();
        self.paired.insert(index, device);
        Some(Update::PairedDevices(self.paired.clone()))
    }

    fn position(&self, device: &PairedDevice) -> usize {
        self.listed.iter().position(|address| device.id == address_text(address)).unwrap_or(usize::MAX)
    }

    /// The address of a paired device, if it's one the headset listed.
    fn paired_address(&self, id: &str) -> Option<[u8; 6]> {
        self.listed.iter().find(|address| address_text(address) == id).copied()
    }

    fn update(&mut self, packet: &Packet) -> Vec<Update> {
        if packet.operator != Operator::Status {
            return Vec::new();
        }
        match packet.function {
            Function::NOISE_STEPS if self.noise_control(NoiseControl::Steps) => self.noise_step(&packet.payload),
            Function::BATTERY if self.model.is_some_and(|model| model.earbuds) => earbud_batteries(&packet.payload),
            Function::AUDIO_MODE_CONFIG if self.model.is_some_and(|model| model.lists_modes) => {
                self.list_mode(&packet.payload)
            }
            _ => self.update_value(packet).into_iter().collect(),
        }
    }

    fn update_value(&mut self, packet: &Packet) -> Option<Update> {
        let payload = &packet.payload;
        match packet.function {
            Function::PRODUCT => match payload[..] {
                [high, low, ..] => Some(self.identify(u16::from_be_bytes([high, low]))),
                _ => None,
            },
            Function::FIRMWARE => Some(Update::Firmware(String::from_utf8_lossy(payload).into_owned())),
            Function::BATTERY => payload.first().map(|&level| Update::Battery(Battery { level, charging: false })),
            Function::NOISE_CANCELLING if self.noise_control(NoiseControl::Levels) => {
                let level = *payload.first()?;
                NOISE_LEVELS.iter().find(|(_, code)| *code == level).map(|(mode, _)| Update::Mode(*mode))
            }
            Function::AUDIO_MODE if self.noise_control(NoiseControl::AudioModes) => {
                self.audio_mode = Some(*payload.first()?);
                self.current_mode()
            }
            Function::VOICE_PROMPTS => {
                let byte = *payload.first()?;
                self.language = Some(byte & LANGUAGE_MASK);
                Some(Update::Feature(Feature::VoicePrompts, byte & VOICE_PROMPTS_ON != 0))
            }
            Function::AUTO_PAUSE => payload.first().map(|&on| Update::Feature(Feature::PauseWhenTakenOff, on != 0)),
            Function::AUTO_OFF => {
                let minutes = *payload.first()?;
                Some(Update::AutoOff(if minutes == 0 { AutoOff::Never } else { AutoOff::Minutes(minutes.into()) }))
            }
            Function::PAIRED_DEVICES => Some(self.list_devices(payload)),
            Function::DEVICE_INFO => self.describe_device(payload),
            Function::BUTTONS => match payload[..] {
                [button, press, action, ..] if [button, press] == ACTION_BUTTON => match action {
                    ACTION_NOISE_CANCELLING => Some(Update::Feature(Feature::ActionButtonNoiseCancelling, true)),
                    ACTION_VOICE_ASSISTANT => Some(Update::Feature(Feature::ActionButtonNoiseCancelling, false)),
                    // Set to something else, e.g. turned off, by another app.
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }
}

impl Driver for BoseDriver {
    fn device(&self) -> &Device {
        &self.device
    }

    /// What every model is asked; the rest once it's known which it is.
    fn start(&mut self, now: Instant) -> Output {
        let functions = [Function::INIT, Function::PRODUCT, Function::FIRMWARE, Function::BATTERY];
        let writes = functions.into_iter().flat_map(|function| self.request(Packet::get(function), now)).collect();
        Output::from_writes(writes)
    }

    fn receive(&mut self, bytes: &[u8], now: Instant) -> Output {
        let mut updates = Vec::new();
        for packet in self.reader.push(bytes) {
            let answers_request = self.requests.in_flight().is_some_and(|request| request.function == packet.function);
            if answers_request && packet.operator.is_answer() {
                self.requests.complete();
            }
            updates.extend(self.update(&packet));
        }
        Output { writes: self.send_next(now), updates }
    }

    fn set(&mut self, setting: Setting, now: Instant) -> Vec<Frame> {
        match setting {
            Setting::Mode(mode) if self.device.modes.iter().any(|offered| offered.mode == mode) => {
                match self.model.map(|model| model.noise) {
                    Some(NoiseControl::Levels) => match NOISE_LEVELS.iter().find(|(level_mode, _)| *level_mode == mode)
                    {
                        Some((_, code)) => self.request(Packet::set_get(Function::NOISE_CANCELLING, vec![*code]), now),
                        None => Vec::new(),
                    },
                    Some(NoiseControl::Steps) => {
                        let step = if mode == ListeningMode::Ambient { self.ambient_step } else { 0 };
                        self.set_noise_step(step, now)
                    }
                    Some(NoiseControl::AudioModes) => {
                        let Some(index) =
                            self.audio_modes.iter().find(|(_, listed)| listed.mode == mode).map(|(index, _)| *index)
                        else {
                            return Vec::new();
                        };
                        let frames = self.request(Packet::start(Function::AUDIO_MODE, vec![index, SILENTLY]), now);
                        // The switch is answered before it's done; read it back after.
                        self.requests.push(Packet::get(Function::AUDIO_MODE), |_| false);
                        frames
                    }
                    None => Vec::new(),
                }
            }
            Setting::AmbientLevel(level)
                if self.noise_control(NoiseControl::Steps) && (1..=MOST_OUTSIDE_SOUND).contains(&level) =>
            {
                self.ambient_step = level;
                self.set_noise_step(level, now)
            }
            Setting::Feature(Feature::VoicePrompts, on) if self.device.features.contains(&Feature::VoicePrompts) => {
                // Without the language, the change would also reset it.
                let Some(language) = self.language else { return Vec::new() };
                let byte = language | if on { VOICE_PROMPTS_ON } else { 0 };
                self.request(Packet::set_get(Function::VOICE_PROMPTS, vec![byte]), now)
            }
            Setting::Feature(Feature::PauseWhenTakenOff, on)
                if self.device.features.contains(&Feature::PauseWhenTakenOff) =>
            {
                self.request(Packet::set_get(Function::AUTO_PAUSE, vec![u8::from(on)]), now)
            }
            Setting::Feature(Feature::ActionButtonNoiseCancelling, on)
                if self.device.features.contains(&Feature::ActionButtonNoiseCancelling) =>
            {
                let action = if on { ACTION_NOISE_CANCELLING } else { ACTION_VOICE_ASSISTANT };
                self.request(
                    Packet::set_get(Function::BUTTONS, [ACTION_BUTTON[0], ACTION_BUTTON[1], action].to_vec()),
                    now,
                )
            }
            Setting::AutoOff(auto_off) if self.device.auto_off.contains(&auto_off) => {
                let minutes = match auto_off {
                    AutoOff::Never => 0,
                    AutoOff::Minutes(minutes) => u8::try_from(minutes).expect("the offered choices fit in a byte"),
                    // Not one of the choices this headset offers.
                    AutoOff::WhenTakenOff => return Vec::new(),
                };
                self.request(Packet::set_get(Function::AUTO_OFF, vec![minutes]), now)
            }
            Setting::ConnectDevice(id) if self.paired.iter().any(|device| device.id == id && !device.connected) => {
                let Some(address) = self.paired_address(&id) else { return Vec::new() };
                self.read_devices_at = Some(now + READ_DEVICES_AFTER);
                self.request(Packet::start(Function::CONNECT, [&[0x00][..], &address].concat()), now)
            }
            // Not this computer: Sound Connect talks to the headset over that connection.
            Setting::DisconnectDevice(id)
                if self.paired.iter().any(|device| device.id == id && device.connected && !device.this_device) =>
            {
                let Some(address) = self.paired_address(&id) else { return Vec::new() };
                self.read_devices_at = Some(now + READ_DEVICES_AFTER);
                self.request(Packet::start(Function::DISCONNECT, address.to_vec()), now)
            }
            _ => Vec::new(),
        }
    }

    /// The battery, and the paired devices, which connect and disconnect on
    /// their own.
    fn refresh(&mut self, now: Instant) -> Vec<Frame> {
        if self.model.is_some_and(|model| model.paired_devices) {
            self.read_devices();
        }
        self.request(Packet::get(Function::BATTERY), now)
    }

    fn tick(&mut self, now: Instant) -> Vec<Frame> {
        if self.read_devices_at.is_some_and(|at| now >= at) {
            self.read_devices_at = None;
            self.read_devices();
        }
        self.requests.tick(now).map(|packet| packet.encode()).into_iter().collect()
    }
}

/// Each earbud's and the case's battery, from records that may come in any
/// order.
fn earbud_batteries(payload: &[u8]) -> Vec<Update> {
    let (records, _) = payload.as_chunks::<4>();
    let level = |part| {
        let &[level, _, _, _] = records.iter().find(|record| record[3] == part)?;
        (level != NO_LEVEL).then_some(Battery { level, charging: false })
    };
    let earbuds = Update::Earbuds { left: level(LEFT_EARBUD), right: level(RIGHT_EARBUD) };
    std::iter::once(earbuds).chain(level(CASE).map(Update::CaseBattery)).collect()
}

/// An address as people write it, the way the headset sends it: "AA:BB:CC:DD:EE:FF".
fn address_text(address: &[u8; 6]) -> String {
    address.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A QuietComfort 35 II's answer to a get, as bosectl and based-connect
    /// record it.
    fn status(function: Function, payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![function.block, function.id, 0x03, u8::try_from(payload.len()).unwrap()];
        bytes.extend_from_slice(payload);
        bytes
    }

    fn identified(now: Instant) -> BoseDriver {
        let mut driver = BoseDriver::new("Bose QC35 II");
        driver.start(now);
        driver.receive(&status(Function::INIT, &[1, 0, 0, 0, 0]), now);
        driver.receive(&status(Function::PRODUCT, &[0x40, 0x20, 0x02]), now);
        driver
    }

    #[test]
    fn starts_with_the_init_read_alone() {
        let mut driver = BoseDriver::new("Bose QC35 II");
        let output = driver.start(Instant::now());
        assert_eq!(output.writes, [vec![0x00, 0x01, 0x01, 0x00]]);
    }

    #[test]
    fn asks_for_the_next_value_once_one_is_answered() {
        let now = Instant::now();
        let mut driver = BoseDriver::new("Bose QC35 II");
        driver.start(now);
        let output = driver.receive(&status(Function::INIT, &[1, 0, 0, 0, 0]), now);
        assert_eq!(output.writes, [vec![0x00, 0x03, 0x01, 0x00]]);
    }

    #[test]
    fn identifies_the_model_by_its_product_id() {
        let now = Instant::now();
        let mut driver = BoseDriver::new("Living room headphones");
        driver.start(now);
        driver.receive(&status(Function::INIT, &[1, 0, 0, 0, 0]), now);
        let output = driver.receive(&status(Function::PRODUCT, &[0x40, 0x20, 0x02]), now);
        let [Update::Device(device)] = &output.updates[..] else { panic!("{:?}", output.updates) };
        assert_eq!(device.model, "QuietComfort 35 II");
        assert_eq!(device.features, [Feature::VoicePrompts, Feature::ActionButtonNoiseCancelling]);
    }

    #[test]
    fn leaves_the_action_button_out_on_the_first_quietcomfort_35() {
        let now = Instant::now();
        let mut driver = BoseDriver::new("Bose QC35");
        driver.start(now);
        driver.receive(&status(Function::INIT, &[1, 0, 0, 0, 0]), now);
        let output = driver.receive(&status(Function::PRODUCT, &[0x40, 0x0c, 0x00]), now);
        let [Update::Device(device)] = &output.updates[..] else { panic!("{:?}", output.updates) };
        assert_eq!(device.features, [Feature::VoicePrompts]);
        assert!(driver.set(Setting::Feature(Feature::ActionButtonNoiseCancelling, true), now).is_empty());
    }

    #[test]
    fn switches_the_action_button_between_assistant_and_noise_cancelling() {
        let now = Instant::now();
        let mut driver = identified(now);
        for (function, payload) in [
            (Function::FIRMWARE, &b"4.8.1"[..]),
            (Function::BATTERY, &[80]),
            (Function::NOISE_CANCELLING, &[0, 0x0b]),
            (Function::VOICE_PROMPTS, &[0x21]),
        ] {
            driver.receive(&status(function, payload), now);
        }
        // The Action button is read last, once the model is known.
        let output = driver.receive(&status(Function::AUTO_OFF, &[20]), now);
        assert_eq!(output.writes, [vec![0x01, 0x09, 0x01, 0x00]]);
        // A QuietComfort 35's answer, as bosectl recorded it: the voice assistant.
        let output = driver.receive(&status(Function::BUTTONS, &[0x10, 0x04, 0x01, 0x07]), now);
        assert_eq!(output.updates, [Update::Feature(Feature::ActionButtonNoiseCancelling, false)]);
        // Then the paired devices: none.
        driver.receive(&status(Function::PAIRED_DEVICES, &[0x00]), now);

        assert_eq!(
            driver.set(Setting::Feature(Feature::ActionButtonNoiseCancelling, true), now),
            [vec![0x01, 0x09, 0x02, 0x03, 0x10, 0x04, 0x02]]
        );
    }

    const LAPTOP: [u8; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    const PHONE: [u8; 6] = [0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];

    /// A QuietComfort 35 II that has answered its start-up reads, and has
    /// just asked for its paired devices.
    fn listing(now: Instant) -> BoseDriver {
        let mut driver = identified(now);
        for (function, payload) in [
            (Function::FIRMWARE, &b"4.8.1"[..]),
            (Function::BATTERY, &[80]),
            (Function::NOISE_CANCELLING, &[1, 0x0b]),
            (Function::VOICE_PROMPTS, &[0x21]),
            (Function::AUTO_OFF, &[20]),
        ] {
            driver.receive(&status(function, payload), now);
        }
        let output = driver.receive(&status(Function::BUTTONS, &[0x10, 0x04, 0x01, 0x07]), now);
        assert_eq!(output.writes, [vec![0x04, 0x04, 0x01, 0x00]]);
        driver
    }

    /// A paired device's details as based-connect reads them: its address,
    /// its state, two unknown bytes, then its name.
    fn info(address: [u8; 6], state: u8, name: &str) -> Vec<u8> {
        status(Function::DEVICE_INFO, &[&address[..], &[state, 0x00, 0x00], name.as_bytes()].concat())
    }

    fn paired(id: &str, name: &str, connected: bool, this_device: bool) -> PairedDevice {
        PairedDevice { id: id.into(), name: name.into(), connected, this_device }
    }

    /// The headset lists a laptop, the one asking, and a phone it isn't
    /// connected to.
    fn with_a_laptop_and_a_phone(now: Instant) -> BoseDriver {
        let mut driver = listing(now);
        driver.receive(&status(Function::PAIRED_DEVICES, &[&[0x01][..], &LAPTOP, &PHONE].concat()), now);
        driver.receive(&info(LAPTOP, 0x03, "MacBook Air"), now);
        driver.receive(&info(PHONE, 0x00, "iPhone"), now);
        driver
    }

    #[test]
    fn lists_the_paired_devices_with_their_names() {
        let now = Instant::now();
        let mut driver = listing(now);
        let output = driver.receive(&status(Function::PAIRED_DEVICES, &[&[0x03][..], &LAPTOP, &PHONE].concat()), now);
        assert_eq!(output.writes, [vec![0x04, 0x05, 0x01, 0x06, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]]);

        let output = driver.receive(&info(LAPTOP, 0x03, "MacBook Air"), now);
        assert_eq!(output.writes, [vec![0x04, 0x05, 0x01, 0x06, 0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6]]);
        let laptop = paired("11:22:33:44:55:66", "MacBook Air", true, true);
        assert_eq!(output.updates, [Update::PairedDevices(vec![laptop.clone()])]);

        let output = driver.receive(&info(PHONE, 0x01, "iPhone"), now);
        let phone = paired("A1:B2:C3:D4:E5:F6", "iPhone", true, false);
        assert_eq!(output.updates, [Update::PairedDevices(vec![laptop, phone])]);
    }

    #[test]
    fn forgets_devices_no_longer_listed() {
        let now = Instant::now();
        let mut driver = with_a_laptop_and_a_phone(now);
        let output = driver.receive(&status(Function::PAIRED_DEVICES, &[&[0x01][..], &LAPTOP].concat()), now);
        let laptop = paired("11:22:33:44:55:66", "MacBook Air", true, true);
        assert_eq!(output.updates, [Update::PairedDevices(vec![laptop])]);
    }

    #[test]
    fn connects_a_paired_device_and_reads_the_list_again_later() {
        let now = Instant::now();
        let mut driver = with_a_laptop_and_a_phone(now);
        assert_eq!(
            driver.set(Setting::ConnectDevice("A1:B2:C3:D4:E5:F6".into()), now),
            [vec![0x04, 0x01, 0x05, 0x07, 0x00, 0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6]]
        );
        // Under way: that answers it, and nothing is sent again meanwhile.
        driver.receive(&[&[0x04, 0x01, 0x07, 0x06][..], &PHONE].concat(), now);
        assert!(driver.tick(now + Duration::from_secs(2)).is_empty());
        assert_eq!(driver.tick(now + READ_DEVICES_AFTER), [vec![0x04, 0x04, 0x01, 0x00]]);
    }

    #[test]
    fn disconnects_other_devices_but_not_this_one() {
        let now = Instant::now();
        let mut driver = with_a_laptop_and_a_phone(now);
        driver.receive(&info(PHONE, 0x01, "iPhone"), now);
        assert!(driver.set(Setting::DisconnectDevice("11:22:33:44:55:66".into()), now).is_empty());
        assert_eq!(
            driver.set(Setting::DisconnectDevice("A1:B2:C3:D4:E5:F6".into()), now),
            [vec![0x04, 0x02, 0x05, 0x06, 0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6]]
        );
    }

    #[test]
    fn ignores_devices_it_does_not_know_or_already_connected() {
        let now = Instant::now();
        let mut driver = with_a_laptop_and_a_phone(now);
        assert!(driver.set(Setting::ConnectDevice("00:00:00:00:00:01".into()), now).is_empty());
        assert!(driver.set(Setting::ConnectDevice("11:22:33:44:55:66".into()), now).is_empty());
        assert!(driver.set(Setting::DisconnectDevice("A1:B2:C3:D4:E5:F6".into()), now).is_empty());
    }

    /// A newer model once it's said which it is and answered the firmware and
    /// battery reads.
    fn newer_model(product: [u8; 2], now: Instant) -> (BoseDriver, Device, Output) {
        let mut driver = BoseDriver::new("Bose");
        driver.start(now);
        driver.receive(&status(Function::INIT, &[1, 0, 0, 0, 0]), now);
        let output = driver.receive(&status(Function::PRODUCT, &[product[0], product[1], 0x01]), now);
        let [Update::Device(device)] = &output.updates[..] else { panic!("{:?}", output.updates) };
        let device = device.clone();
        driver.receive(&status(Function::FIRMWARE, b"1.8.2"), now);
        let output = driver.receive(&status(Function::BATTERY, &[60, 0xff, 0xff, 0x00]), now);
        (driver, device, output)
    }

    // Layouts per bosectl, checked on a Noise Cancelling Headphones 700 on
    // firmware 1.8.2.
    #[test]
    fn changes_noise_cancelling_in_steps_on_the_700() {
        let now = Instant::now();
        let (mut driver, device, output) = newer_model([0x40, 0x24], now);
        assert_eq!(device.model, "Noise Cancelling Headphones 700");
        assert_eq!(
            device.modes.iter().map(|mode| mode.mode).collect::<Vec<_>>(),
            [ListeningMode::NoiseCancelling, ListeningMode::Ambient]
        );
        assert_eq!(device.ambient, Some(Ambient { levels: 1..=10, focus_on_voice: false }));
        assert!(device.features.is_empty() && device.auto_off.is_empty());
        // It answers changes only once asked to report them.
        assert_eq!(output.writes, [vec![0x09, 0x02, 0x02, 0x05, 0x01, 0x00, 0x05, 0x02, 0x37]]);
        let output = driver.receive(&status(Function::NOTIFICATIONS, &[0x00, 0x05, 0x02, 0x37]), now);
        assert_eq!(output.writes, [vec![0x01, 0x05, 0x01, 0x00]]);

        // Eleven steps, on step 4: some outside sound.
        let output = driver.receive(&status(Function::NOISE_STEPS, &[0x0b, 0x04, 0x01]), now);
        assert_eq!(output.updates, [Update::Mode(ListeningMode::Ambient), Update::AmbientLevel(4)]);
        assert_eq!(
            driver.set(Setting::Mode(ListeningMode::NoiseCancelling), now),
            [vec![0x01, 0x05, 0x02, 0x02, 0x00, 0x01]]
        );
        let output = driver.receive(&status(Function::NOISE_STEPS, &[0x0b, 0x00, 0x01]), now);
        assert_eq!(output.updates, [Update::Mode(ListeningMode::NoiseCancelling)]);
        // Back to the step it was on.
        assert_eq!(driver.set(Setting::Mode(ListeningMode::Ambient), now), [vec![0x01, 0x05, 0x02, 0x02, 0x04, 0x01]]);
        driver.receive(&status(Function::NOISE_STEPS, &[0x0b, 0x04, 0x01]), now);
        assert_eq!(driver.set(Setting::AmbientLevel(10), now), [vec![0x01, 0x05, 0x02, 0x02, 0x0a, 0x01]]);
        driver.receive(&status(Function::NOISE_STEPS, &[0x0b, 0x0a, 0x01]), now);
        assert!(driver.set(Setting::AmbientLevel(11), now).is_empty());
        assert!(driver.set(Setting::Mode(ListeningMode::Off), now).is_empty());
        // Only the QuietComfort 35 lists its paired devices.
        assert_eq!(driver.refresh(now), [vec![0x02, 0x02, 0x01, 0x00]]);
    }

    fn mode_names(device: &Device) -> Vec<&str> {
        device.modes.iter().map(|mode| mode.name.as_str()).collect()
    }

    /// An audio mode as the headset lists it: what comes before its name, the
    /// name, and what comes after.
    fn listed_mode(start: [u8; 6], name: &str, end: &[u8]) -> Vec<u8> {
        let mut padded = [0; MODE_NAME_LENGTH];
        padded[..name.len()].copy_from_slice(name.as_bytes());
        status(Function::AUDIO_MODE_CONFIG, &[&start[..], &padded, end].concat())
    }

    // Per bosectl, checked on a QuietComfort 45 on firmware 4.0.4: "Quiet" is
    // mode 0 and "Aware" mode 1.
    #[test]
    fn switches_between_quiet_and_aware_on_the_quietcomfort_45() {
        let now = Instant::now();
        let (mut driver, device, output) = newer_model([0x40, 0x39], now);
        assert_eq!(device.model, "QuietComfort 45");
        assert_eq!(mode_names(&device), ["Quiet", "Aware"]);
        assert_eq!(device.features, [Feature::VoicePrompts]);
        assert!(device.ambient.is_none());
        assert_eq!(output.writes, [vec![0x1f, 0x03, 0x01, 0x00]]);
        let output = driver.receive(&status(Function::AUDIO_MODE, &[0x00]), now);
        assert_eq!(output.updates, [Update::Mode(ListeningMode::NoiseCancelling)]);
        assert_eq!(output.writes, [vec![0x01, 0x03, 0x01, 0x00]]);
        let output = driver.receive(&status(Function::VOICE_PROMPTS, &[0x21]), now);
        assert_eq!(output.writes, [vec![0x1f, 0x01, 0x05, 0x00]]);
        driver.receive(&[0x1f, 0x01, 0x07, 0x00], now);

        // Silently, then read back once the switch is under way.
        assert_eq!(driver.set(Setting::Mode(ListeningMode::Ambient), now), [vec![0x1f, 0x03, 0x05, 0x02, 0x01, 0x00]]);
        let output = driver.receive(&[0x1f, 0x03, 0x07, 0x00], now);
        assert_eq!(output.writes, [vec![0x1f, 0x03, 0x01, 0x00]]);
        let output = driver.receive(&status(Function::AUDIO_MODE, &[0x01]), now);
        assert_eq!(output.updates, [Update::Mode(ListeningMode::Ambient)]);
        // One that isn't listed.
        assert_eq!(driver.receive(&status(Function::AUDIO_MODE, &[0x02]), now).updates, [Update::OtherMode]);
        assert!(driver.set(Setting::AmbientLevel(5), now).is_empty());
    }

    // What a QuietComfort Ultra Headphones (2nd Gen) on firmware 10.12.14
    // lists: four modes and seven empty places for the wearer's own.
    #[test]
    fn lists_the_modes_of_the_quietcomfort_ultra() {
        let now = Instant::now();
        let (mut driver, _, _) = newer_model([0x40, 0x82], now);
        // It's in Cinema, which it hasn't listed yet.
        let output = driver.receive(&status(Function::AUDIO_MODE, &[0x03]), now);
        assert_eq!(output.updates, [Update::OtherMode]);
        driver.receive(&status(Function::VOICE_PROMPTS, &[0x41, 0x00, 0x00, 0x81, 0x02, 0x00, 0x00]), now);
        let output = driver.receive(&status(Function::AUTO_PAUSE, &[0x01]), now);
        assert_eq!(output.writes, [vec![0x1f, 0x01, 0x05, 0x00]]);
        driver.receive(&[0x1f, 0x01, 0x07, 0x00], now);

        let quiet = listed_mode([0, 0, 0x01, 0, 0, 1], "Quiet", &[0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        let aware = listed_mode([1, 0, 0x02, 0, 0, 1], "Aware", &[0, 0, 0, 2, 0x0a, 0, 0, 0, 0, 1]);
        assert!(driver.receive(&[quiet, aware].concat(), now).updates.is_empty());
        let immersion = listed_mode([2, 0, 0x22, 0, 0, 1], "Immersion", &[0, 0, 0, 0, 0, 0, 2, 0, 0, 1]);
        assert!(matches!(&driver.receive(&immersion, now).updates[..], [Update::Device(_)]));
        let cinema = listed_mode([3, 0, 0x24, 0, 0, 0], "Cinema", &[0, 0, 0, 0, 0, 0, 1, 0, 0, 1]);
        let updates = driver.receive(&cinema, now).updates;
        let [Update::Device(device), Update::Mode(ListeningMode::Cinema)] = &updates[..] else { panic!("{updates:?}") };
        assert_eq!(mode_names(device), ["Quiet", "Aware", "Immersion", "Cinema"]);
        for index in 4..=10 {
            let empty = listed_mode([index, 0, 0, 1, 0, 0], "None", &[0, 0, 0, 0x1d, 0x0a, 0, 0, 1, 0, 1]);
            assert!(driver.receive(&empty, now).updates.is_empty());
        }

        assert_eq!(
            driver.set(Setting::Mode(ListeningMode::Immersion), now),
            [vec![0x1f, 0x03, 0x05, 0x02, 0x02, 0x00]]
        );
    }

    // Two modes a wearer made on a QuietComfort Headphones, as bosectl
    // recorded them.
    #[test]
    fn offers_the_wearers_own_modes() {
        let now = Instant::now();
        let (mut driver, _, _) = newer_model([0x40, 0x75], now);
        driver.receive(&status(Function::AUDIO_MODE, &[0x03]), now);
        driver.receive(&status(Function::VOICE_PROMPTS, &[0x21]), now);
        driver.receive(&[0x1f, 0x01, 0x07, 0x00], now);

        driver.receive(&listed_mode([2, 0, 0x07, 1, 1, 0], "Commute", &[0, 0, 0, 9, 0, 0, 0, 0, 1]), now);
        let updates =
            driver.receive(&listed_mode([3, 0, 0x0c, 1, 1, 0], "Music", &[0, 0, 0, 9, 5, 0, 0, 0, 0]), now).updates;
        let [Update::Device(device), Update::Mode(ListeningMode::Custom { index: 3 })] = &updates[..] else {
            panic!("{updates:?}")
        };
        assert_eq!(mode_names(device), ["Quiet", "Aware", "Commute", "Music"]);
        assert_eq!(
            driver.set(Setting::Mode(ListeningMode::Custom { index: 2 }), now),
            [vec![0x1f, 0x03, 0x05, 0x02, 0x02, 0x00]]
        );

        // Deleted while it's on.
        let updates = driver.receive(&listed_mode([3, 0, 0, 1, 0, 0], "None", &[0; 9]), now).updates;
        let [Update::Device(device), Update::OtherMode] = &updates[..] else { panic!("{updates:?}") };
        assert_eq!(mode_names(device), ["Quiet", "Aware", "Commute"]);
        assert!(driver.set(Setting::Mode(ListeningMode::Custom { index: 3 }), now).is_empty());
    }

    #[test]
    fn knows_the_quietcomfort_earbuds_and_headphones() {
        let now = Instant::now();
        let (_, device, _) = newer_model([0x40, 0x2f], now);
        assert_eq!(device.model, "QuietComfort Earbuds");
        assert_eq!(mode_names(&device), ["Quiet", "Aware"]);
        assert!(!device.power_off);
        let (_, device, _) = newer_model([0x40, 0x75], now);
        assert_eq!(device.model, "QuietComfort Headphones");
    }

    // Per bosectl, checked on a QuietComfort Ultra Headphones (2nd Gen) on
    // firmware 8.2.20.
    #[test]
    fn switches_modes_and_pauses_when_taken_off_on_the_quietcomfort_ultra() {
        let now = Instant::now();
        let (mut driver, device, output) = newer_model([0x40, 0x82], now);
        assert_eq!(device.model, "QuietComfort Ultra Headphones (2nd Gen)");
        assert_eq!(mode_names(&device), ["Quiet", "Aware"]);
        assert_eq!(device.features, [Feature::VoicePrompts, Feature::PauseWhenTakenOff]);
        assert_eq!(device.battery, BatteryLayout::Single);
        assert_eq!(output.updates, [Update::Battery(Battery { level: 60, charging: false })]);
        assert_eq!(output.writes, [vec![0x1f, 0x03, 0x01, 0x00]]);
        let output = driver.receive(&status(Function::AUDIO_MODE, &[0x00]), now);
        assert_eq!(output.updates, [Update::Mode(ListeningMode::NoiseCancelling)]);
        assert_eq!(output.writes, [vec![0x01, 0x03, 0x01, 0x00]]);
        let output = driver.receive(&status(Function::VOICE_PROMPTS, &[0x41, 0x00, 0x00, 0x81, 0x02, 0x00, 0x00]), now);
        assert_eq!(output.updates, [Update::Feature(Feature::VoicePrompts, false)]);
        assert_eq!(output.writes, [vec![0x01, 0x18, 0x01, 0x00]]);
        let output = driver.receive(&[0x01, 0x18, 0x03, 0x01, 0x01], now);
        assert_eq!(output.updates, [Update::Feature(Feature::PauseWhenTakenOff, true)]);
        assert_eq!(output.writes, [vec![0x1f, 0x01, 0x05, 0x00]]);
        driver.receive(&[0x1f, 0x01, 0x07, 0x00], now);

        assert_eq!(
            driver.set(Setting::Feature(Feature::PauseWhenTakenOff, false), now),
            [vec![0x01, 0x18, 0x02, 0x01, 0x00]]
        );
        driver.receive(&status(Function::AUTO_PAUSE, &[0x00]), now);
        assert_eq!(driver.set(Setting::Mode(ListeningMode::Ambient), now), [vec![0x1f, 0x03, 0x05, 0x02, 0x01, 0x00]]);
        driver.receive(&[0x1f, 0x03, 0x07, 0x00], now);
        driver.receive(&status(Function::AUDIO_MODE, &[0x01]), now);
        assert_eq!(driver.refresh(now), [vec![0x02, 0x02, 0x01, 0x00]]);

        let (_, device, _) = newer_model([0x40, 0x83], now);
        assert_eq!(device.model, "QuietComfort Headphones (2nd Gen)");
    }

    // Per bosectl, checked on a QuietComfort Ultra Earbuds (2nd Gen): a record
    // for each part, in any order, and one for both earbuds that isn't shown.
    #[test]
    fn reports_each_earbud_and_the_case_on_the_quietcomfort_ultra_earbuds() {
        let now = Instant::now();
        let (mut driver, device, _) = newer_model([0x40, 0x62], now);
        assert_eq!(device.model, "QuietComfort Ultra Earbuds (2nd Gen)");
        assert_eq!(device.battery, BatteryLayout::Earbuds);
        let level = |level| Some(Battery { level, charging: false });
        let records = [0x3c, 0xff, 0xff, 0x01, 0x3c, 0xff, 0xff, 0x02, 0x3c, 0xff, 0xff, 0x04, 0x50, 0xff, 0xff, 0x03];
        assert_eq!(
            driver.receive(&status(Function::BATTERY, &records), now).updates,
            [
                Update::Earbuds { left: level(60), right: level(60) },
                Update::CaseBattery(Battery { level: 80, charging: false })
            ]
        );
        // The left earbud isn't reporting, and the case isn't listed.
        let records = [0x2d, 0xff, 0xff, 0x01, 0xff, 0xff, 0xff, 0x02];
        assert_eq!(
            driver.receive(&status(Function::BATTERY, &records), now).updates,
            [Update::Earbuds { left: None, right: level(45) }]
        );
    }

    #[test]
    fn reports_other_bose_models_as_unsupported() {
        let now = Instant::now();
        let mut driver = BoseDriver::new("Bose QC Ultra Headphones");
        driver.start(now);
        let output = driver.receive(&status(Function::PRODUCT, &[0x40, 0x66, 0x00]), now);
        assert!(matches!(&output.updates[..], [Update::Unsupported(_)]));
    }

    #[test]
    fn reads_the_state() {
        let now = Instant::now();
        let mut driver = identified(now);
        let mut bytes = status(Function::FIRMWARE, b"4.8.1");
        bytes.extend(status(Function::BATTERY, &[80]));
        bytes.extend(status(Function::NOISE_CANCELLING, &[3, 0x0b]));
        bytes.extend(status(Function::VOICE_PROMPTS, &[0x21]));
        bytes.extend(status(Function::AUTO_OFF, &[20]));
        assert_eq!(
            driver.receive(&bytes, now).updates,
            [
                Update::Firmware("4.8.1".into()),
                Update::Battery(Battery { level: 80, charging: false }),
                Update::Mode(ListeningMode::NoiseCancellingLow),
                Update::Feature(Feature::VoicePrompts, true),
                Update::AutoOff(AutoOff::Minutes(20)),
            ]
        );
    }

    #[test]
    fn changes_settings_with_set_get() {
        let now = Instant::now();
        let mut driver = identified(now);
        // Answer the remaining start-up reads, in the order they go out.
        driver.receive(&status(Function::FIRMWARE, b"4.8.1"), now);
        driver.receive(&status(Function::BATTERY, &[80]), now);
        driver.receive(&status(Function::NOISE_CANCELLING, &[0, 0x0b]), now);
        driver.receive(&status(Function::VOICE_PROMPTS, &[0x21]), now);
        driver.receive(&status(Function::AUTO_OFF, &[20]), now);
        driver.receive(&status(Function::BUTTONS, &[0x10, 0x04, 0x01, 0x07]), now);
        driver.receive(&status(Function::PAIRED_DEVICES, &[0x00]), now);

        assert_eq!(
            driver.set(Setting::Mode(ListeningMode::NoiseCancelling), now),
            [vec![0x01, 0x06, 0x02, 0x01, 0x01]]
        );
        driver.receive(&status(Function::NOISE_CANCELLING, &[1, 0x0b]), now);
        assert_eq!(
            driver.set(Setting::Feature(Feature::VoicePrompts, false), now),
            [vec![0x01, 0x03, 0x02, 0x01, 0x01]]
        );
        driver.receive(&status(Function::VOICE_PROMPTS, &[0x01]), now);
        assert_eq!(driver.set(Setting::AutoOff(AutoOff::Never), now), [vec![0x01, 0x04, 0x02, 0x01, 0x00]]);
    }

    #[test]
    fn ignores_what_the_model_does_not_have() {
        let now = Instant::now();
        let mut driver = identified(now);
        assert!(driver.set(Setting::Mode(ListeningMode::Ambient), now).is_empty());
        assert!(driver.set(Setting::AutoOff(AutoOff::Minutes(7)), now).is_empty());
        assert!(driver.set(Setting::Feature(Feature::SpeakToChat, true), now).is_empty());
    }
}
