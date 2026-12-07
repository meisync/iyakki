//! `iyakki-usbwrite list` and `iyakki-usbwrite write IMAGE DISK`. Person-run only (F-SDK-9935, F-SDK-9981).
//! There is no -y flag. The only way to skip the typed confirmation is the environment variable
//! IYAKKI_USBWRITE_TEST_YES=1, which the tests set; it is not documented for people.
//! `--test-only-allow-disk-image` (macOS) offers a disk image made with hdiutil instead of a real disk.

use iyakki_usbwrite::cli::*;
use iyakki_usbwrite::*;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let image_door = args.iter().any(|a| a == "--test-only-allow-disk-image");
    args.retain(|a| a != "--test-only-allow-disk-image");
    let code = match args.first().map(String::as_str) {
        Some(c @ ("list" | "write")) => {
            let p = match real_platform(image_door) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            if image_door {
                eprintln!("WARNING: --test-only-allow-disk-image is on: a disk image will be treated like a USB stick. Never use this with a real disk.");
            }
            if c == "list" {
                list_command(p.as_ref(), &mut std::io::stdout())
            } else {
                let mut io = Io {
                    input: &mut std::io::stdin().lock(),
                    out: &mut std::io::stdout(),
                    err: &mut std::io::stderr(),
                    test_yes: std::env::var("IYAKKI_USBWRITE_TEST_YES").as_deref() == Ok("1"),
                    is_admin: is_admin(),
                };
                write_command(p.as_ref(), &args[1..], &mut io)
            }
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}
