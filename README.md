# aavaa

Rust driver for the **AAVAA v3** 8-channel EEG headset over Bluetooth LE
(board id 53): the device is
found by name (exactly `AAVAAv3`, or `serial_number`, or `mac_address` as the
platform's device id), started and stopped with `\x01b` / `\x019`, switched to
impedance and back with `config_board("z")` / `("Z")`, and `config_board("w")`
returns its last `@` status message. Notifications are reassembled into
47-byte frames: 8 `f32` EEG channels scaled by `4.5 / (2^23 - 1) / 12 * 1e6`,
rotation × 0.01, battery, IMU status and the device clock (× 10 µs).

BLE goes through [`webbluetooth`](https://crates.io/crates/webbluetooth), all of
it in `src/ble/`; the version is the `wb-006` feature (on by default), and the
crate re-exports it as `aavaa::webbluetooth`.

```rust
use aavaa::prelude::*;

fn main() -> aavaa::Result<()> {
    let mut board = AavaaV3::new(InputParams { timeout: 10, ..Default::default() });
    board.prepare_session()?;
    board.start_stream(DEFAULT_BUFFER_SIZE, "")?;
    std::thread::sleep(std::time::Duration::from_secs(1));
    let data = board.get_board_data(None, Preset::Default)?;
    board.release_session()?;
    Ok(())
}
```

The API is one `Board` trait: `prepare_session`, `start_stream`,
`get_board_data` / `get_current_board_data`, `insert_marker`, `stop_stream`,
`release_session`. Data comes back as one `Vec<f64>` per row of the board
descriptor (`descr`).

Streamers: pass `file://<path>:w`,
`streaming_board://<multicast ip>:<port>` or `plotjuggler_udp://<ip>:<port>` to
`start_stream`, or add and remove them with `add_streamer` / `delete_streamer`.

With the `rlsl-013` feature, `lsl://<name>:<group>` streams a preset to a Lab
Streaming Layer outlet (through [`rlsl`](https://crates.io/crates/rlsl), re-exported
as `aavaa::rlsl`). `rlsl` is GPL-3.0, so a build with that feature is GPL-3.0.

MIT licensed.
