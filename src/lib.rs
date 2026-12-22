//! # aavaa
//!
//! A Rust driver for the **AAVAA v3** 8-channel EEG headset over Bluetooth LE,
//! with device matching, start / stop and impedance commands, status
//! messages, frame reassembly and row layout (board id 53). BLE goes through
//! `webbluetooth`, isolated in one module whose version the `wb-006` feature
//! picks.
//!
//! The API is the [`core::Board`] trait:
//! `prepare_session`, `start_stream`, `get_board_data` /
//! `get_current_board_data`, `insert_marker`, `stop_stream`,
//! `release_session`. Data comes back as one `Vec<f64>` per row of the board
//! descriptor ([`descr`]).
//!
//! ```no_run
//! use aavaa::prelude::*;
//!
//! # fn main() -> aavaa::Result<()> {
//! let mut board = AavaaV3::new(InputParams { timeout: 10, ..Default::default() });
//! board.prepare_session()?;
//! board.start_stream(DEFAULT_BUFFER_SIZE, "")?;
//! std::thread::sleep(std::time::Duration::from_secs(1));
//! let data = board.get_board_data(None, Preset::Default)?;
//! board.release_session()?;
//! # Ok(())
//! # }
//! ```

mod ble;
pub mod board;
pub mod core;
pub mod descr;
#[cfg(feature = "lsl")]
mod lsl;

pub use crate::core::{Error, Result};

/// The `rlsl` the LSL outlets are built on (feature `rlsl-013`). Use it from
/// here rather than depending on `rlsl` yourself, so both stay one version.
#[cfg(feature = "rlsl-013")]
pub use rlsl;

/// The `webbluetooth` this crate is built against. Use it from here rather than
/// depending on `webbluetooth` yourself: Cargo treats each 0.0.x as
/// incompatible with the next, and two copies are two BLE sessions.
#[cfg(feature = "wb-006")]
pub use webbluetooth;

pub mod prelude {
    pub use crate::board::AavaaV3;
    pub use crate::core::{Board, InputParams, DEFAULT_BUFFER_SIZE};
    pub use crate::descr::{BoardDescr, Preset};
}
