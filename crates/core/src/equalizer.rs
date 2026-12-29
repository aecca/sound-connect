//! Equalizer settings as apps show them. How each brand encodes them lives
//! in its driver.

/// Sound presets, as named in Sony's app. `Manual` uses the custom bands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EqPreset {
    Off,
    Bright,
    Excited,
    Mellow,
    Relaxed,
    Vocal,
    TrebleBoost,
    BassBoost,
    Speech,
    /// The next four are the ten-band equalizer's own.
    Heavy,
    Clear,
    Hard,
    Soft,
    Manual,
    Custom1,
    Custom2,
    /// A preset this app doesn't know, by the headset's own code.
    Unknown(u8),
}

impl EqPreset {
    /// Every known preset. What a headset has depends on its layout, see
    /// [`EqLayout::presets`].
    pub const ALL: [EqPreset; 16] = [
        Self::Off,
        Self::Bright,
        Self::Excited,
        Self::Mellow,
        Self::Relaxed,
        Self::Vocal,
        Self::TrebleBoost,
        Self::BassBoost,
        Self::Speech,
        Self::Heavy,
        Self::Clear,
        Self::Hard,
        Self::Soft,
        Self::Manual,
        Self::Custom1,
        Self::Custom2,
    ];

    pub fn name(self) -> String {
        match self {
            Self::Off => "Off".into(),
            Self::Bright => "Bright".into(),
            Self::Excited => "Excited".into(),
            Self::Mellow => "Mellow".into(),
            Self::Relaxed => "Relaxed".into(),
            Self::Vocal => "Vocal".into(),
            Self::TrebleBoost => "Treble Boost".into(),
            Self::BassBoost => "Bass Boost".into(),
            Self::Speech => "Speech".into(),
            Self::Heavy => "Heavy".into(),
            Self::Clear => "Clear".into(),
            Self::Hard => "Hard".into(),
            Self::Soft => "Soft".into(),
            Self::Manual => "Manual".into(),
            Self::Custom1 => "Custom 1".into(),
            Self::Custom2 => "Custom 2".into(),
            Self::Unknown(code) => format!("Preset 0x{code:02x}"),
        }
    }
}

/// Which equalizer a headset has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqLayout {
    /// Five bands plus Clear Bass (WH-1000XM5 and most Sony models).
    FiveBands,
    /// Ten bands, no Clear Bass (WH-1000XM6 and WF-1000XM6).
    TenBands,
}

impl EqLayout {
    /// The presets headsets with this equalizer take, in the order Sony's
    /// app lists them.
    pub fn presets(self) -> &'static [EqPreset] {
        use EqPreset::*;
        match self {
            Self::FiveBands => &[
                Off,
                Bright,
                Excited,
                Mellow,
                Relaxed,
                Vocal,
                TrebleBoost,
                BassBoost,
                Speech,
                Manual,
                Custom1,
                Custom2,
            ],
            // Per SonyHeadphonesClient, from what such headsets say they have.
            Self::TenBands => &[Off, Heavy, Clear, Hard, Soft, Manual, Custom1, Custom2],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqBands {
    /// Steps from -10 to +10. Bands are 400 Hz, 1 kHz, 2.5 kHz, 6.3 kHz and
    /// 16 kHz.
    Five { clear_bass: i8, bands: [i8; 5] },
    /// Raw device values from 0 to 12. How they map to dB isn't known yet.
    Ten([u8; 10]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Equalizer {
    pub preset: EqPreset,
    pub bands: EqBands,
}

impl EqBands {
    pub fn layout(&self) -> EqLayout {
        match self {
            Self::Five { .. } => EqLayout::FiveBands,
            Self::Ten(_) => EqLayout::TenBands,
        }
    }
}
