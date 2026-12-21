//! F-SDK-142: long files that ffmpeg makes and ffmpeg decodes, compared sample for sample with the in-house decoder (ignored by default:
//! needs `ffmpeg` on the machine, a build-machine tool that is never shipped). Run:
//! `cargo test -p iyakki-audiodec --test flac_long -- --ignored --nocapture`. Each file is minutes long (not a fixture of 0.2 s), made
//! of pink noise and sines at real rates and bit depths, coded at several compression levels; the decoder is fed whole, in 4096-byte
//! pieces (a file read in blocks) and, for the 10 second file, in 13-byte pieces.

use iyakki_audiodec::StreamDecoder;
use std::process::Command;

fn ffmpeg(args: &[&str]) {
    let o = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).output().expect("ffmpeg is needed");
    assert!(o.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn decode(bytes: &[u8], chunk: usize) -> (Vec<i16>, u32, u16) {
    let mut d = StreamDecoder::new();
    let mut out = Vec::new();
    for c in bytes.chunks(chunk) {
        out.extend(d.push(c).unwrap());
    }
    (out, d.rate, d.channels as u16)
}

#[test]
#[ignore]
fn minutes_long_real_rate_files_decode_like_ffmpeg() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("flac-long-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // (name, rate, channels, 24 bit, compression level, seconds)
    let cases: [(&str, u32, u16, bool, u32, u32); 7] = [
        ("cd-short-in-13-byte-pieces", 44100, 2, false, 5, 10),
        ("cd-level0", 44100, 2, false, 0, 240),
        ("cd-level5", 44100, 2, false, 5, 240),
        ("cd-level8", 44100, 2, false, 8, 240),
        ("hires-96k-24bit", 96000, 2, true, 8, 60),
        ("speech-mono-48k", 48000, 1, false, 5, 300),
        ("lofi-8k-level12", 8000, 2, false, 12, 600),
    ];
    for (name, rate, ch, deep, level, secs) in cases {
        let flac = dir.join(format!("{name}.flac"));
        let src = if ch == 2 {
            format!("aevalsrc=0.3*sin(2*PI*(220+30*sin(2*PI*0.1*t))*t)+0.2*sin(2*PI*1331*t)+0.1*(random(0)-0.5)|0.3*sin(2*PI*330*t)+0.15*sin(2*PI*2203*t)+0.1*(random(1)-0.5):s={rate}:d={secs}")
        } else {
            format!("aevalsrc=0.3*sin(2*PI*(220+30*sin(2*PI*0.1*t))*t)+0.2*sin(2*PI*1331*t)+0.1*(random(0)-0.5):s={rate}:d={secs}")
        };
        let lvl = level.to_string();
        let mut args: Vec<&str> = vec!["-f", "lavfi", "-i", &src, "-map_metadata", "-1", "-compression_level", &lvl];
        if deep {
            args.extend(["-sample_fmt", "s32", "-bits_per_raw_sample", "24"]);
        }
        args.push(flac.to_str().unwrap());
        ffmpeg(&args);
        let raw = dir.join(format!("{name}.raw"));
        ffmpeg(&["-i", flac.to_str().unwrap(), "-f", if deep { "s32le" } else { "s16le" }, raw.to_str().unwrap()]);
        let b = std::fs::read(&raw).unwrap();
        let want: Vec<i16> = if deep {
            b.chunks_exact(4).map(|c| (i32::from_le_bytes([c[0], c[1], c[2], c[3]]) >> 16) as i16).collect()
        } else {
            b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect()
        };
        let bytes = std::fs::read(&flac).unwrap();
        // pieces of 13 bytes only for the 10 second file: a frame is parsed again at every push, which is the price of small pieces
        let pieces: Vec<usize> = if secs <= 10 { vec![bytes.len(), 4096, 13] } else { vec![bytes.len(), 4096] };
        for chunk in pieces {
            let t = std::time::Instant::now();
            let (got, r, c) = decode(&bytes, chunk);
            eprintln!("{name}: {} bytes flac, {} samples, pieces of {chunk}, {:?}", bytes.len(), got.len(), t.elapsed());
            assert_eq!((r, c), (rate, ch), "{name} format");
            assert_eq!(got.len(), want.len(), "{name} pieces of {chunk}: sample count");
            if let Some(i) = got.iter().zip(&want).position(|(a, b)| a != b) {
                panic!("{name} pieces of {chunk}: sample {i} is {} but ffmpeg says {}", got[i], want[i]);
            }
        }
        let _ = std::fs::remove_file(&raw);
        let _ = std::fs::remove_file(&flac);
    }
    let _ = std::fs::remove_dir(&dir);
}
