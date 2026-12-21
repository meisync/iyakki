fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match iyakki_stereo_calib::run(&args) {
        Ok(text) => print!("{text}"),
        Err(e) => {
            eprintln!("stereo-calib: {e}");
            std::process::exit(1);
        }
    }
}
