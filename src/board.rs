//! The AAVAA v3 driver.
//!
//! BLE, through `crate::ble` (the one module that names a `webbluetooth`
//! version), over a Nordic-UART-style pair of characteristics. The device is
//! found by name (exactly `AAVAAv3`, or `params.serial_number`, or
//! `params.mac_address` as the platform's device id).
//!
//! Commands are raw strings written to the RX characteristic: `\x01b` starts
//! streaming and `\x019` stops it, until a `z` / `Z` config switches to
//! impedance (`z` / `Z`) or back to EEG (`b` / `s`). While not streaming, a
//! notification whose second byte is `@` is a status message, which
//! `config_board("w")` returns. While streaming, notifications carry 47-byte
//! frames between `0xA0` and `0xC0`:
//!
//! | Bytes | |
//! |---|---|
//! | 0 | `0xA0` |
//! | 1 | package number |
//! | 2–33 | 8 × EEG, `f32` little-endian |
//! | 34–39 | 3 × rotation, 16-bit big-endian, × 0.01 |
//! | 40 | battery |
//! | 41 | IMU status |
//! | 42–45 | device time, `u32` little-endian, × 10 µs |
//! | 46 | `0xC0` |

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use uuid::Uuid;

use crate::ble::{self, Char, Sighting};
use crate::core::{cast_16bit_to_int32, timestamp, Board, Buffers, Error, InputParams, Result};
use crate::descr::{self, BoardDescr, Preset};

pub const WRITE_CHAR: Uuid = Uuid::from_u128(0x6e400002_c352_11e5_953d_0002a5d5c51b);
pub const NOTIFY_CHAR: Uuid = Uuid::from_u128(0x6e400003_c352_11e5_953d_0002a5d5c51b);

pub const START_BYTE: u8 = 0xA0;
pub const END_BYTE: u8 = 0xC0;
pub const FRAME_SIZE: usize = 47;
/// The name AAVAA v3 devices advertise (matched exactly).
pub const DEVICE_NAME: &str = "AAVAAv3";

/// 10 µs per tick of the device clock.
pub const TIMESTAMP_SCALE: f64 = 10.0 / 1_000_000.0;
pub const IMU_SCALE: f64 = 1.0 / 100.0;
const ADS1299_VREF: f64 = 4.5;
const ADS1299_GAIN: f64 = 12.0;

/// `Vref / (2^23 - 1) / gain * 1e6`, the `2^23 - 1` computed in `f32`.
pub fn eeg_scale() -> f64 {
    ADS1299_VREF / f64::from((2f64.powi(23) - 1.0) as f32) / ADS1299_GAIN * 1_000_000.0
}

/// The default start and stop commands (EEG streaming).
pub const DEFAULT_START: &[u8] = b"\x01\x62";
pub const DEFAULT_STOP: &[u8] = b"\x01\x39";

/// Reassembles frames from notifications and decodes them.
#[derive(Debug, Default)]
pub struct Decoder {
    incoming: VecDeque<u8>,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Rows from one streaming notification (timestamps left at 0). A
    /// 244-byte notification has a 3-byte header, any other a 1-byte one.
    pub fn push(&mut self, data: &[u8], d: &BoardDescr) -> Vec<Vec<f64>> {
        let body = match data.len() {
            244 => &data[3..],
            n if n > 1 => &data[1..],
            _ => &[][..],
        };
        self.incoming.extend(body);
        let mut rows = Vec::new();
        while self.incoming.len() >= FRAME_SIZE {
            if self.incoming[0] != START_BYTE {
                self.incoming.pop_front(); // half a frame
                continue;
            }
            let frame: Vec<u8> = self.incoming.drain(..FRAME_SIZE).collect();
            if frame[FRAME_SIZE - 1] != END_BYTE {
                log::warn!("Wrong End Byte: {}", frame[FRAME_SIZE - 1]);
                continue;
            }
            rows.push(decode_frame(&frame, d));
        }
        rows
    }
}

/// One 47-byte frame as a row (timestamp left at 0).
pub fn decode_frame(f: &[u8], d: &BoardDescr) -> Vec<f64> {
    let mut row = vec![0.0; d.num_rows];
    row[d.package_num_channel.expect("package_num_channel")] = f64::from(f[1]);
    let scale = eeg_scale();
    for (i, &ch) in d.eeg_channels.iter().enumerate() {
        let o = 2 + 4 * i;
        let v = f32::from_le_bytes([f[o], f[o + 1], f[o + 2], f[o + 3]]);
        row[ch] = scale * f64::from(v);
    }
    for i in 0..3 {
        row[d.rotation_channels[i]] = IMU_SCALE * f64::from(cast_16bit_to_int32(&f[34 + 2 * i..]));
    }
    row[d.battery_channel.expect("battery_channel")] = f64::from(f[40]);
    row[d.other_channels[0]] = f64::from(f[41]);
    row[d.other_channels[1]] =
        f64::from(u32::from_le_bytes([f[42], f[43], f[44], f[45]])) * TIMESTAMP_SCALE;
    row
}

/// Whether a scanned device is the one asked for.
pub(crate) fn matches(sighting: &Sighting, params: &InputParams) -> bool {
    let name = sighting.name.as_deref().unwrap_or("");
    if !params.mac_address.is_empty() {
        sighting.id.eq_ignore_ascii_case(&params.mac_address)
    } else if !params.serial_number.is_empty() {
        name == params.serial_number
    } else {
        name == DEVICE_NAME
    }
}

#[derive(Debug, Default)]
struct Shared {
    streaming: bool,
    device_status: String,
}

/// An AAVAA v3. `params.timeout` is the scan timeout in seconds (5 by
/// default).
pub struct AavaaV3 {
    params: InputParams,
    buffers: Buffers,
    rt: tokio::runtime::Runtime,
    device: Option<ble::Device>,
    write: Option<Char>,
    notify: Option<Char>,
    task: Option<tokio::task::JoinHandle<()>>,
    shared: Arc<Mutex<Shared>>,
    start_command: Vec<u8>,
    stop_command: Vec<u8>,
}

impl AavaaV3 {
    pub fn new(params: InputParams) -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        Self {
            params,
            buffers: Buffers::new(descr::AAVAA_V3),
            rt,
            device: None,
            write: None,
            notify: None,
            task: None,
            shared: Arc::default(),
            start_command: DEFAULT_START.to_vec(),
            stop_command: DEFAULT_STOP.to_vec(),
        }
    }

    fn is_streaming(&self) -> bool {
        self.shared.lock().expect("state lock").streaming
    }

    fn set_streaming(&self, on: bool) {
        self.shared.lock().expect("state lock").streaming = on;
    }

    fn send_command(&self, command: &[u8]) -> Result<()> {
        if command.is_empty() {
            return Err(Error::InvalidArguments("empty command".into()));
        }
        let write = self.write.as_ref().ok_or(Error::BoardNotCreated)?;
        self.rt
            .block_on(write.write_without_response(command))
            .map_err(|e| {
                Error::BoardWrite(format!(
                    "failed to send command {:?} to device: {e}",
                    String::from_utf8_lossy(command)
                ))
            })
    }

    fn connect(&mut self) -> Result<()> {
        let timeout = Duration::from_secs(self.params.timeout as u64);
        let params = self.params.clone();
        let device = self.rt.block_on(async {
            ble::ready()
                .await
                .map_err(|e| Error::UnableToOpenPort(format!("{e:#}")))?;
            let found = ble::first_sighting(&[], timeout, |s, _| matches(s, &params))
                .await
                .map_err(|e| Error::UnableToOpenPort(format!("{e:#}")))?
                .ok_or_else(|| Error::BoardNotReady("Failed to find AAVAAv3 Device".into()))?;
            let device = ble::adopt_unrestricted(&found.id)
                .await
                .map_err(|e| Error::BoardNotReady(format!("{e:#}")))?;
            tokio::time::sleep(Duration::from_secs(1)).await;
            for _ in 0..3 {
                match tokio::time::timeout(Duration::from_secs(10), device.connect()).await {
                    Ok(Ok(())) => {
                        log::info!("Connected to AAVAAv3 Device");
                        return Ok(device);
                    }
                    _ => {
                        log::error!("Failed to connect to AAVAAv3 Device");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
            }
            device.disconnect();
            Err(Error::BoardNotReady(
                "Failed to connect to AAVAAv3 Device".into(),
            ))
        })?;

        let chars = self
            .rt
            .block_on(device.link().characteristics())
            .map_err(|e| Error::BoardNotReady(format!("service discovery failed: {e:#}")))?;
        let write = chars.iter().find(|c| c.uuid() == WRITE_CHAR).cloned();
        let notify = chars.iter().find(|c| c.uuid() == NOTIFY_CHAR).cloned();
        self.device = Some(device);
        let (Some(write), Some(notify)) = (write, notify) else {
            return Err(Error::BoardNotReady(
                "AAVAAv3 characteristics not found".into(),
            ));
        };
        let mut notifications = self
            .rt
            .block_on(notify.notifications())
            .map_err(|e| Error::General(format!("Failed to notify: {e:#}")))?;
        let shared = Arc::clone(&self.shared);
        let buffers = self.buffers.clone();
        let d = self.buffers.descr(Preset::Default).expect("default preset");
        self.task = Some(self.rt.spawn(async move {
            let mut decoder = Decoder::new();
            while let Some((_, data)) = notifications.next().await {
                let streaming = shared.lock().expect("state lock").streaming;
                if !streaming {
                    if data.get(1) == Some(&b'@') {
                        shared.lock().expect("state lock").device_status =
                            String::from_utf8_lossy(&data[1..]).into_owned();
                    }
                    continue;
                }
                for mut row in decoder.push(&data, d) {
                    row[d.timestamp_channel] = timestamp();
                    buffers.push_package(&mut row, Preset::Default);
                }
            }
        }));
        self.write = Some(write);
        self.notify = Some(notify);
        Ok(())
    }
}

impl Board for AavaaV3 {
    fn board_id(&self) -> i32 {
        descr::AAVAA_V3_ID
    }

    fn buffers(&self) -> &Buffers {
        &self.buffers
    }

    fn is_prepared(&self) -> bool {
        self.write.is_some()
    }

    fn prepare_session(&mut self) -> Result<()> {
        if self.is_prepared() {
            log::info!("Session is already prepared");
            return Ok(());
        }
        if self.params.timeout < 1 {
            self.params.timeout = 5;
        }
        if let Err(e) = self.connect() {
            let _ = self.release_session();
            return Err(e);
        }
        Ok(())
    }

    fn start_stream(&mut self, buffer_size: usize, streamer_params: &str) -> Result<()> {
        if !self.is_prepared() {
            return Err(Error::BoardNotCreated);
        }
        if self.is_streaming() {
            return Err(Error::StreamAlreadyRunning);
        }
        self.buffers.prepare(buffer_size, streamer_params)?;
        self.send_command(&self.start_command)?;
        self.set_streaming(true);
        Ok(())
    }

    fn stop_stream(&mut self) -> Result<()> {
        if self.device.is_none() {
            return Err(Error::BoardNotCreated);
        }
        let res = if self.is_streaming() {
            self.send_command(&self.stop_command)
        } else {
            Err(Error::StreamThreadNotRunning)
        };
        self.set_streaming(false);
        res
    }

    fn release_session(&mut self) -> Result<()> {
        if self.is_prepared() {
            // Stop, let in-flight notifications drain, then
            // unsubscribe, twice if the first unsubscribe fails.
            for _ in 0..2 {
                let _ = self.stop_stream();
                std::thread::sleep(Duration::from_secs(1));
                let Some(notify) = &self.notify else { break };
                match self.rt.block_on(notify.stop_notifications()) {
                    Ok(()) => break,
                    Err(e) => log::error!("failed to unsubscribe: {e:#}"),
                }
            }
            self.buffers.free();
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(device) = self.device.take() {
            if device.connected() {
                device.disconnect();
            }
        }
        self.write = None;
        self.notify = None;
        Ok(())
    }

    /// `w` returns the last status message; `z` / `Z` switch impedance mode
    /// on / off (restarting the stream if it runs); anything else is written
    /// to the device as is.
    fn config_board(&mut self, config: &str) -> Result<String> {
        if !self.is_prepared() {
            return Err(Error::BoardNotCreated);
        }
        if config.is_empty() {
            return Err(Error::InvalidArguments("empty config".into()));
        }
        if config == "w" {
            return Ok(std::mem::take(
                &mut self.shared.lock().expect("state lock").device_status,
            ));
        }
        match config.as_bytes()[0] {
            mode @ (b'z' | b'Z') => {
                let was_streaming = self.is_streaming();
                let mut res = Ok(());
                if was_streaming {
                    res = self.send_command(&self.stop_command);
                    if res.is_ok() {
                        self.set_streaming(false);
                    }
                }
                (self.start_command, self.stop_command) = if mode == b'z' {
                    (b"z".to_vec(), b"Z".to_vec())
                } else {
                    (b"b".to_vec(), b"s".to_vec())
                };
                if was_streaming && res.is_ok() {
                    res = self.send_command(&self.start_command);
                    if res.is_ok() {
                        self.set_streaming(true);
                    }
                }
                res.map(|()| String::new())
            }
            _ => self.send_command(config.as_bytes()).map(|()| String::new()),
        }
    }
}

impl Drop for AavaaV3 {
    fn drop(&mut self) {
        let _ = self.release_session();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(n: u8) -> Vec<u8> {
        let mut f = vec![0u8; FRAME_SIZE];
        f[0] = START_BYTE;
        f[1] = n;
        f[2..6].copy_from_slice(&1.5f32.to_le_bytes());
        f[34..36].copy_from_slice(&[0xFF, 0x9C]); // -100
        f[40] = 87;
        f[41] = 3;
        f[42..46].copy_from_slice(&100_000u32.to_le_bytes());
        f[46] = END_BYTE;
        f
    }

    #[test]
    fn frame_decodes() {
        let d = &descr::AAVAA_V3[0].1;
        let row = decode_frame(&frame(4), d);
        assert_eq!(row[0], 4.0);
        assert_eq!(row[1], eeg_scale() * 1.5);
        assert_eq!(row[9], -1.0);
        assert_eq!(row[12], 87.0);
        assert_eq!(row[13], 3.0);
        assert_eq!(row[14], 1.0);
    }

    #[test]
    fn reassembly_strips_headers_and_skips_junk() {
        let d = &descr::AAVAA_V3[0].1;
        let mut dec = Decoder::new();
        // 1-byte header, junk, a frame split over two notifications.
        let f = frame(1);
        let mut first = vec![0xEE, 0x11, 0x22];
        first.extend_from_slice(&f[..20]);
        assert!(dec.push(&first, d).is_empty());
        let mut second = vec![0xEE];
        second.extend_from_slice(&f[20..]);
        let rows = dec.push(&second, d);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0], 1.0);
        // A 244-byte notification drops 3 header bytes.
        let mut big = vec![0u8; 3];
        for n in 0..5 {
            big.extend_from_slice(&frame(n));
        }
        big.resize(244, 0);
        assert_eq!(dec.push(&big, d).len(), 5);
    }

    #[test]
    fn exact_name() {
        let s = |name: &str| Sighting {
            id: "x".into(),
            name: Some(name.into()),
        };
        assert!(matches(&s("AAVAAv3"), &InputParams::default()));
        assert!(!matches(&s("AAVAAv3-1"), &InputParams::default()));
    }
}
