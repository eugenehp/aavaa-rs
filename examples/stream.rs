//! cargo run --example stream

use aavaa::prelude::*;

fn main() -> aavaa::Result<()> {
    let mut board = AavaaV3::new(InputParams {
        timeout: 10,
        ..Default::default()
    });
    board.prepare_session()?;
    println!("status: {:?}", board.config_board("w")?);
    board.start_stream(DEFAULT_BUFFER_SIZE, "")?;
    std::thread::sleep(std::time::Duration::from_secs(5));
    board.stop_stream()?;
    let d = board.descr(Preset::Default).expect("default preset");
    let data = board.get_board_data(None, Preset::Default)?;
    println!("{}: {} samples", d.name, data[d.timestamp_channel].len());
    board.release_session()
}
