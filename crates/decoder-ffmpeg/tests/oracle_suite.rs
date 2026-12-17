use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use mivio_core::index::{AnomalyFlag, StreamRateKind};
use mivio_core::ports::{DecodeError, FrameDecoder};
use mivio_core::time::Rational;
use mivio_decoder_ffmpeg::FfmpegDecoder;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("mivio_oracle_{tag}_{pid}_{nanos}"));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn encode_oracle_rgb24_frame(frame_index: usize) -> Vec<u8> {
    let w = 64usize;
    let h = 64usize;
    let mut rgb = vec![16u8; w * h * 3];
    let val = frame_index as u8;
    let parity = (val.count_ones() % 2) as u8;

    for bit in 0..9usize {
        let is_one = if bit < 8 {
            ((val >> bit) & 1) == 1
        } else {
            parity == 1
        };
        let level = if is_one { 235u8 } else { 16u8 };
        let bx = (bit % 4) * 16;
        let by = (bit / 4) * 16;
        for y in by..by + 16 {
            for x in bx..bx + 16 {
                let off = (y * w + x) * 3;
                rgb[off] = level;
                rgb[off + 1] = level;
                rgb[off + 2] = level;
            }
        }
    }
    rgb
}

fn decode_oracle_rgba_frame(rgba: &[u8], width: u32, height: u32) -> usize {
    assert_eq!(width, 64);
    assert_eq!(height, 64);
    let w = width as usize;
    let mut val = 0u8;
    let mut parity_bit = 0u8;

    for bit in 0..9usize {
        let bx = (bit % 4) * 16;
        let by = (bit / 4) * 16;
        let mut sum = 0u64;
        for y in (by + 4)..(by + 12) {
            for x in (bx + 4)..(bx + 12) {
                let off = (y * w + x) * 4;
                sum += u64::from(rgba[off]);
            }
        }
        let avg = sum / 64;
        let is_one = avg >= 128;
        if bit < 8 {
            if is_one {
                val |= 1 << bit;
            }
        } else if is_one {
            parity_bit = 1;
        }
    }
    assert_eq!(
        (val.count_ones() % 2) as u8,
        parity_bit,
        "Oracle parity mismatch for decoded value {val}"
    );
    val as usize
}

fn generate_oracle_video(output: &Path, frame_count: usize, extra_args: &[&str]) {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "64x64", "-r", "30", "-i", "-",
    ])
    .args(extra_args)
    .arg(output)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    let mut child = cmd
        .spawn()
        .expect("ffmpeg must be installed for oracle tests");
    {
        let stdin = child.stdin.as_mut().unwrap();
        for idx in 0..frame_count {
            stdin.write_all(&encode_oracle_rgb24_frame(idx)).unwrap();
        }
    }
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "ffmpeg failed generating {}",
        output.display()
    );
}

fn mux_with_rotation(src: &Path, dst: &Path, deg_str: &str) {
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-display_rotation",
            deg_str,
            "-i",
            src.to_str().unwrap(),
            "-c",
            "copy",
            dst.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    if st.success() {
        return;
    }
    let st_legacy = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-i",
            src.to_str().unwrap(),
            "-c",
            "copy",
            "-metadata:s:v:0",
            &format!("rotate={deg_str}"),
            dst.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st_legacy.success());
}

fn decode_single_index(
    decoder: &mut FfmpegDecoder,
    index: &mivio_core::index::FrameIndexTable,
    target: usize,
) -> mivio_core::cache::DecodedFrame {
    let cancel = AtomicBool::new(false);
    let kf = index.nearest_keyframe_at_or_before(target);
    let frames = decoder.decode_range(kf, target, index, &cancel).unwrap();
    frames
        .into_iter()
        .find(|f| f.index == target)
        .unwrap_or_else(|| panic!("target frame #{target} not returned"))
}

#[test]
fn oracle_cfr_h264_bframes_reversibility_path_independence_and_png_roundtrip() {
    let dir = TempDirGuard::new("cfr_h264");
    let video = dir.file("cfr_bframes.mp4");
    generate_oracle_video(
        &video,
        30,
        &[
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "10", "-bf", "2", "-crf", "12",
        ],
    );

    let cancel = AtomicBool::new(false);
    let mut decoder = FfmpegDecoder::open(&video).unwrap();
    let (_meta, index) = decoder.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(index.len(), 30);
    assert_eq!(index.rate_kind(), StreamRateKind::Cfr);

    let mut forward_rgba: HashMap<usize, Vec<u8>> = HashMap::new();
    for i in 0..30 {
        let f = decode_single_index(&mut decoder, &index, i);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), i);
        forward_rgba.insert(i, f.rgba);
    }

    for i in (0..30).rev() {
        let f = decode_single_index(&mut decoder, &index, i);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), i);
        assert_eq!(f.rgba, forward_rgba[&i]);
    }

    let random_seq = [29, 0, 17, 4, 28, 11, 22, 1, 15, 29];
    for &idx in &random_seq {
        let f = decode_single_index(&mut decoder, &index, idx);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), idx);
        assert_eq!(f.rgba, forward_rgba[&idx]);
    }

    let frame17 = decode_single_index(&mut decoder, &index, 17);
    let png_path = dir.file("frame_17.png");
    {
        let file = fs::File::create(&png_path).unwrap();
        let mut encoder = png::Encoder::new(file, frame17.width, frame17.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&frame17.rgba).unwrap();
    }
    {
        let file = fs::File::open(&png_path).unwrap();
        let decoder_png = png::Decoder::new(file);
        let mut reader = decoder_png.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.width, frame17.width);
        assert_eq!(info.height, frame17.height);
        assert_eq!(&buf[..info.buffer_size()], frame17.rgba.as_slice());
    }
}

#[test]
fn oracle_long_gop_backward_step_accuracy() {
    let dir = TempDirGuard::new("long_gop");
    let video = dir.file("long_gop.mp4");
    generate_oracle_video(
        &video,
        45,
        &[
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "60", "-bf", "2", "-crf", "12",
        ],
    );

    let cancel = AtomicBool::new(false);
    let mut decoder = FfmpegDecoder::open(&video).unwrap();
    let (_meta, index) = decoder.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(index.len(), 45);

    for i in [44, 43, 42, 20, 19, 0] {
        let f = decode_single_index(&mut decoder, &index, i);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), i);
    }
}

#[test]
fn oracle_mkv_30fps_is_cfr_and_vfr_with_drop_is_detected() {
    let dir = TempDirGuard::new("mkv_vfr");
    let cfr_mkv = dir.file("cfr_30.mkv");
    generate_oracle_video(
        &cfr_mkv,
        20,
        &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "14"],
    );

    let cancel = AtomicBool::new(false);
    let mut dec_cfr = FfmpegDecoder::open(&cfr_mkv).unwrap();
    let (_m, idx_cfr) = dec_cfr.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(idx_cfr.rate_kind(), StreamRateKind::Cfr);
    assert_eq!(idx_cfr.drop_count(), 0);

    let vfr_mkv = dir.file("vfr_drop.mkv");
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-i",
            cfr_mkv.to_str().unwrap(),
            "-vf",
            "select='not(eq(n,5)+eq(n,6)+eq(n,7))',setpts=PTS",
            "-vsync",
            "0",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "14",
            vfr_mkv.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    let mut dec_vfr = FfmpegDecoder::open(&vfr_mkv).unwrap();
    let (_m2, idx_vfr) = dec_vfr.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(idx_vfr.len(), 17);
    assert_eq!(idx_vfr.rate_kind(), StreamRateKind::Vfr);
    assert!(idx_vfr.drop_count() >= 1);
    assert!(idx_vfr
        .entry(5)
        .unwrap()
        .anomalies
        .contains(&AnomalyFlag::Drop));
    let f5 = decode_single_index(&mut dec_vfr, &idx_vfr, 5);
    assert_eq!(decode_oracle_rgba_frame(&f5.rgba, f5.width, f5.height), 8);
}

#[test]
fn oracle_non_zero_start_pts_normalizes_frame_zero() {
    let dir = TempDirGuard::new("nonzero_pts");
    let video = dir.file("offset.ts");
    generate_oracle_video(
        &video,
        12,
        &[
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "14",
            "-output_ts_offset",
            "5.5",
        ],
    );

    let cancel = AtomicBool::new(false);
    let mut decoder = FfmpegDecoder::open(&video).unwrap();
    let (_meta, index) = decoder.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(index.len(), 12);
    assert!(index.first_pts() > 0);
    assert_eq!(index.relative_time(0), Rational::new(0, 1));
    let f0 = decode_single_index(&mut decoder, &index, 0);
    assert_eq!(decode_oracle_rgba_frame(&f0.rgba, f0.width, f0.height), 0);
}

#[test]
fn oracle_rotated_odd_sar_cover_art_and_negative_cases() {
    let dir = TempDirGuard::new("edges");

    let rot_src = dir.file("rot_src.mp4");
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=64x32:r=30:d=0.2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            rot_src.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());
    let rot_mp4 = dir.file("rotated_90.mp4");
    mux_with_rotation(&rot_src, &rot_mp4, "90");

    let cancel = AtomicBool::new(false);
    let mut dec_rot = FfmpegDecoder::open(&rot_mp4).unwrap();
    let (meta_rot, idx_rot) = dec_rot.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(meta_rot.rotation_degrees, 90);
    assert_eq!((meta_rot.width, meta_rot.height), (32, 64));
    let f_rot = decode_single_index(&mut dec_rot, &idx_rot, 0);
    assert_eq!((f_rot.width, f_rot.height), (32, 64));

    let odd_mkv = dir.file("odd_sar.mkv");
    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "33x25",
            "-r",
            "25",
            "-i",
            "-",
            "-vf",
            "setsar=2/1",
            "-c:v",
            "ffv1",
            "-pix_fmt",
            "yuv444p",
            odd_mkv.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let stdin = child.stdin.as_mut().unwrap();
        let raw_odd = vec![120u8; 33 * 25 * 3];
        for _ in 0..3 {
            stdin.write_all(&raw_odd).unwrap();
        }
    }
    assert!(child.wait().unwrap().success());
    let mut dec_odd = FfmpegDecoder::open(&odd_mkv).unwrap();
    let (meta_odd, idx_odd) = dec_odd.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!((meta_odd.width, meta_odd.height), (33, 25));
    assert_eq!((meta_odd.sar_num, meta_odd.sar_den), (2, 1));
    let f_odd = decode_single_index(&mut dec_odd, &idx_odd, 0);
    assert_eq!(f_odd.rgba.len(), 33 * 25 * 4);

    let cover_png = dir.file("cover.png");
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=32x32:d=0.04",
            "-frames:v",
            "1",
            cover_png.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());

    let main_mp4 = dir.file("main.mp4");
    generate_oracle_video(
        &main_mp4,
        6,
        &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "14"],
    );
    let with_cover = dir.file("with_cover.mp4");
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-i",
            cover_png.to_str().unwrap(),
            "-i",
            main_mp4.to_str().unwrap(),
            "-map",
            "0:v",
            "-map",
            "1:v",
            "-c",
            "copy",
            "-disposition:v:0",
            "attached_pic",
            with_cover.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());
    let mut dec_cov = FfmpegDecoder::open(&with_cover).unwrap();
    let (meta_cov, idx_cov) = dec_cov.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(idx_cov.len(), 6);
    assert_eq!((meta_cov.width, meta_cov.height), (64, 64));

    let jp_mp4 = dir.file("計測テスト動画.mp4");
    fs::copy(&main_mp4, &jp_mp4).unwrap();
    let mut dec_jp = FfmpegDecoder::open(&jp_mp4).unwrap();
    let (_m_jp, idx_jp) = dec_jp.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(idx_jp.len(), 6);

    let single_mp4 = dir.file("single.mp4");
    generate_oracle_video(
        &single_mp4,
        1,
        &["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "14"],
    );
    let mut dec_1 = FfmpegDecoder::open(&single_mp4).unwrap();
    let (_m1, idx_1) = dec_1.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(idx_1.len(), 1);
    let f0 = decode_single_index(&mut dec_1, &idx_1, 0);
    assert_eq!(decode_oracle_rgba_frame(&f0.rgba, f0.width, f0.height), 0);

    let audio_only = dir.file("audio.wav");
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=0.2",
            audio_only.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success());
    assert!(matches!(
        FfmpegDecoder::open(&audio_only),
        Err(DecodeError::NoVideoStream)
    ));

    let zero_file = dir.file("empty.mp4");
    fs::write(&zero_file, b"").unwrap();
    assert!(matches!(
        FfmpegDecoder::open(&zero_file),
        Err(DecodeError::EmptyFile(_))
    ));
    assert!(matches!(
        FfmpegDecoder::open(&dir.file("missing.mp4")),
        Err(DecodeError::FileNotFound(_))
    ));

    for _ in 0..30 {
        let mut d = FfmpegDecoder::open(&main_mp4).unwrap();
        let (_m, idx) = d.scan_index(&cancel, &mut |_, _| {}).unwrap();
        let f = decode_single_index(&mut d, &idx, 5);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), 5);
    }
}

#[test]
fn oracle_rotation_quadrant_orientation_corrupt_and_cancel() {
    let dir = TempDirGuard::new("rot_corrupt_cancel");
    let cancel = AtomicBool::new(false);

    let w: usize = 32;
    let h: usize = 16;
    let mut raw = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let off = (y * w + x) * 3;
            let (r, g, b) = match (x < w / 2, y < h / 2) {
                (true, true) => (240u8, 20u8, 20u8),
                (false, true) => (20u8, 240u8, 20u8),
                (true, false) => (20u8, 20u8, 240u8),
                (false, false) => (240u8, 240u8, 20u8),
            };
            raw[off] = r;
            raw[off + 1] = g;
            raw[off + 2] = b;
        }
    }
    let raw_path = dir.file("quad.rgb");
    fs::write(&raw_path, &raw).unwrap();

    let base_mp4 = dir.file("quad_base.mp4");
    let st = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "32x16",
            "-r",
            "30",
            "-i",
            raw_path.to_str().unwrap(),
            "-frames:v",
            "1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv444p",
            "-crf",
            "0",
            base_mp4.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(st.success());

    let sample_corner = |f: &mivio_core::cache::DecodedFrame, cx: u32, cy: u32| -> (u8, u8, u8) {
        let off = ((cy * f.width + cx) * 4) as usize;
        (f.rgba[off], f.rgba[off + 1], f.rgba[off + 2])
    };
    let is_red = |(r, g, b): (u8, u8, u8)| r > 180 && g < 80 && b < 80;
    let is_green = |(r, g, b): (u8, u8, u8)| g > 180 && r < 80 && b < 80;
    let is_blue = |(r, g, b): (u8, u8, u8)| b > 180 && r < 80 && g < 80;

    for (deg_str, exp_w, exp_h) in [("90", 16u32, 32u32), ("180", 32, 16), ("270", 16, 32)] {
        let out_mp4 = dir.file(&format!("quad_rot_{deg_str}.mp4"));
        mux_with_rotation(&base_mp4, &out_mp4, deg_str);

        let mut d = FfmpegDecoder::open(&out_mp4).unwrap();
        let (meta, idx) = d.scan_index(&cancel, &mut |_, _| {}).unwrap();
        assert_eq!((meta.width, meta.height), (exp_w, exp_h));
        let f = decode_single_index(&mut d, &idx, 0);
        assert_eq!((f.width, f.height), (exp_w, exp_h));
        let tl = sample_corner(&f, 3, 3);
        let tr = sample_corner(&f, exp_w - 4, 3);
        let bl = sample_corner(&f, 3, exp_h - 4);
        let br = sample_corner(&f, exp_w - 4, exp_h - 4);
        match deg_str {
            "90" => {
                assert!(is_blue(tl), "rot90 TL expected blue, got {tl:?}");
                assert!(is_red(tr), "rot90 TR expected red, got {tr:?}");
                assert!(is_green(br), "rot90 BR expected green, got {br:?}");
            }
            "180" => {
                assert!(is_red(br), "rot180 BR expected red, got {br:?}");
                assert!(is_green(bl), "rot180 BL expected green, got {bl:?}");
                assert!(is_blue(tr), "rot180 TR expected blue, got {tr:?}");
            }
            "270" => {
                assert!(is_green(tl), "rot270 TL expected green, got {tl:?}");
                assert!(is_red(bl), "rot270 BL expected red, got {bl:?}");
                assert!(is_blue(br), "rot270 BR expected blue, got {br:?}");
            }
            _ => unreachable!(),
        }
    }

    let corrupt = dir.file("corrupt.mp4");
    fs::write(&corrupt, b"not a valid mp4 header truncated bytes").unwrap();
    assert!(FfmpegDecoder::open(&corrupt).is_err());

    let mut d_cancel = FfmpegDecoder::open(&base_mp4).unwrap();
    let cancelled = AtomicBool::new(true);
    let scan_res = d_cancel.scan_index(&cancelled, &mut |_, _| {});
    assert!(matches!(scan_res, Err(DecodeError::Cancelled)));
}

#[test]
fn oracle_long_gop_sequential_forward_avoids_repeated_seeks() {
    let dir = TempDirGuard::new("long_gop_seq");
    let video = dir.file("long_gop_seq.mp4");
    generate_oracle_video(
        &video,
        40,
        &[
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "60", "-bf", "2", "-crf", "12",
        ],
    );

    let cancel = AtomicBool::new(false);
    let mut decoder = FfmpegDecoder::open(&video).unwrap();
    let (_meta, index) = decoder.scan_index(&cancel, &mut |_, _| {}).unwrap();
    assert_eq!(index.len(), 40);

    for i in 0..40 {
        let f = decode_single_index(&mut decoder, &index, i);
        assert_eq!(decode_oracle_rgba_frame(&f.rgba, f.width, f.height), i);
    }
    assert!(
        decoder.seek_count() <= 1,
        "expected at most 1 seek for sequential forward decode, got {}",
        decoder.seek_count()
    );
}
