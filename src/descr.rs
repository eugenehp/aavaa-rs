//! Board descriptors — the row layout every sample follows.
//! Regenerate rather than edit by hand.

/// Presets: which stream of the board a row belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Preset {
    Default,
    Auxiliary,
    Ancillary,
}

/// One preset's layout: which row of a sample holds what.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardDescr {
    pub name: &'static str,
    pub sampling_rate: u32,
    pub num_rows: usize,
    pub timestamp_channel: usize,
    pub marker_channel: usize,
    pub package_num_channel: Option<usize>,
    pub battery_channel: Option<usize>,
    pub eeg_channels: &'static [usize],
    pub emg_channels: &'static [usize],
    pub ecg_channels: &'static [usize],
    pub eog_channels: &'static [usize],
    pub eda_channels: &'static [usize],
    pub ppg_channels: &'static [usize],
    pub accel_channels: &'static [usize],
    pub rotation_channels: &'static [usize],
    pub gyro_channels: &'static [usize],
    pub magnetometer_channels: &'static [usize],
    pub temperature_channels: &'static [usize],
    pub resistance_channels: &'static [usize],
    pub analog_channels: &'static [usize],
    pub optical_channels: &'static [usize],
    pub other_channels: &'static [usize],
    /// Comma-separated electrode names, where known.
    pub eeg_names: Option<&'static str>,
}

/// Board id 53 (`AAVAA V3`).
pub const AAVAA_V3_ID: i32 = 53;

/// `AAVAA V3`'s presets.
pub static AAVAA_V3: &[(Preset, BoardDescr)] = &[(
    Preset::Default,
    BoardDescr {
        name: "AAVAA V3",
        sampling_rate: 50,
        num_rows: 17,
        timestamp_channel: 15,
        marker_channel: 16,
        package_num_channel: Some(0),
        battery_channel: Some(12),
        eeg_channels: &[1, 2, 3, 4, 5, 6, 7, 8],
        emg_channels: &[1, 2, 3, 4, 5, 6, 7, 8],
        ecg_channels: &[1, 2, 3, 4, 5, 6, 7, 8],
        eog_channels: &[1, 2, 3, 4, 5, 6, 7, 8],
        eda_channels: &[],
        ppg_channels: &[],
        accel_channels: &[],
        rotation_channels: &[9, 10, 11],
        gyro_channels: &[],
        magnetometer_channels: &[],
        temperature_channels: &[],
        resistance_channels: &[],
        analog_channels: &[],
        optical_channels: &[],
        other_channels: &[13, 14],
        eeg_names: Some("L1,L2,L3,L4,R1,R2,R3,R4"),
    },
)];
