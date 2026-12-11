//! Fast stand-ins for PNG images in live builds.
//!
//! pdfTeX copies the compressed data of a plain 8-bit PNG straight into the PDF, but has to
//! decode and re-encode PNGs with an alpha channel, 16-bit samples or interlacing. For
//! documents full of screenshots that costs most of a build (a 144-page thesis with ~50
//! screenshots: 13 s instead of 5 s per run). Live builds therefore read flattened copies
//! from the cache: alpha composed onto white, 8 bits, not interlaced, at most
//! [`MAX_SIDE`] pixels on the long side, lightly compressed. They are put on `TEXINPUTS`
//! before the project folder, so `\includegraphics{img/shot.png}` finds them; full builds
//! always use the originals.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Longest side of a stand-in, in pixels: enough for a page-wide image at 200 % zoom on a
/// HiDPI screen.
pub const MAX_SIDE: u32 = 2400;
const MAX_DEPTH: usize = 6;

fn collect(dir: &Path, rel: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        let rel = rel.join(&name);
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                collect(&e.path(), &rel, depth + 1, out);
            }
        } else if rel
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("png"))
        {
            out.push(rel);
        }
    }
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Whether pdfTeX has to re-encode `info`'s image (and so whether a stand-in pays off).
fn is_slow(info: &png::Info) -> bool {
    use png::ColorType::*;
    matches!(info.color_type, GrayscaleAlpha | Rgba)
        || info.trns.is_some()
        || info.bit_depth == png::BitDepth::Sixteen
        || info.interlaced
        || info.width.max(info.height) > MAX_SIDE
}

/// Writes the stand-in for `src` to `dst`. Returns `Ok(false)` when the original is
/// already fast and needs none.
fn make_proxy(src: &Path, dst: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(src)?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    if !is_slow(reader.info()) {
        return Ok(false);
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let frame = reader.next_frame(&mut buf)?;
    let (w, h) = (frame.width as usize, frame.height as usize);
    let channels = frame.color_type.samples();
    let gray = matches!(
        frame.color_type,
        png::ColorType::Grayscale | png::ColorType::GrayscaleAlpha
    );
    let out_channels = if gray { 1 } else { 3 };
    let has_alpha = matches!(
        frame.color_type,
        png::ColorType::GrayscaleAlpha | png::ColorType::Rgba
    );

    // compose onto white
    let mut flat = Vec::with_capacity(w * h * out_channels);
    for px in buf[..w * h * channels].chunks_exact(channels) {
        let alpha = if has_alpha {
            u32::from(px[channels - 1])
        } else {
            255
        };
        for &c in &px[..out_channels] {
            let v = (u32::from(c) * alpha + 255 * (255 - alpha) + 127) / 255;
            flat.push(v as u8);
        }
    }

    // shrink by a whole factor (box filter)
    let factor = (w.max(h)).div_ceil(MAX_SIDE as usize).max(1);
    let (ow, oh) = (w.div_ceil(factor), h.div_ceil(factor));
    let data = if factor == 1 {
        flat
    } else {
        let mut out = vec![0u8; ow * oh * out_channels];
        for oy in 0..oh {
            for ox in 0..ow {
                for c in 0..out_channels {
                    let (mut sum, mut n) = (0u32, 0u32);
                    for y in oy * factor..((oy + 1) * factor).min(h) {
                        for x in ox * factor..((ox + 1) * factor).min(w) {
                            sum += u32::from(flat[(y * w + x) * out_channels + c]);
                            n += 1;
                        }
                    }
                    out[(oy * ow + ox) * out_channels + c] = ((sum + n / 2) / n) as u8;
                }
            }
        }
        out
    };

    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_extension("png.part");
    {
        let mut enc = png::Encoder::new(BufWriter::new(File::create(&tmp)?), ow as u32, oh as u32);
        enc.set_color(if gray {
            png::ColorType::Grayscale
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        enc.write_header()?.write_image_data(&data)?;
    }
    std::fs::rename(&tmp, dst)?;
    Ok(true)
}

/// Brings the stand-ins in `proxy_dir` up to date with the PNGs under `base`: makes missing
/// or outdated ones and removes those whose original is gone or no longer slow. Work is
/// spread over the available cores; images that are up to date cost one `stat` each.
pub fn update(base: &Path, proxy_dir: &Path) {
    let mut images = Vec::new();
    collect(base, Path::new(""), 0, &mut images);
    // Originals that need no stand-in are remembered in a marker file, so their headers are
    // not read again on every keystroke.
    let todo: Vec<&PathBuf> = images
        .iter()
        .filter(|rel| {
            let src = modified(&base.join(rel));
            let done = [
                proxy_dir.join(rel),
                proxy_dir.join(rel).with_extension("png.fast"),
            ]
            .iter()
            .filter_map(|p| modified(p))
            .max();
            !matches!((src, done), (Some(s), Some(d)) if d >= s)
        })
        .collect();
    if !todo.is_empty() {
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .min(todo.len());
        let chunk = todo.len().div_ceil(threads);
        std::thread::scope(|s| {
            for part in todo.chunks(chunk) {
                s.spawn(move || {
                    for rel in part {
                        let dst = proxy_dir.join(rel);
                        let marker = dst.with_extension("png.fast");
                        match make_proxy(&base.join(rel), &dst) {
                            Ok(true) => {
                                let _ = std::fs::remove_file(&marker);
                            }
                            Ok(false) => {
                                let _ = std::fs::remove_file(&dst);
                                if let Some(parent) = marker.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                }
                                let _ = std::fs::write(&marker, b"");
                            }
                            // unreadable: let TeX report it on the original
                            Err(_) => {
                                let _ = std::fs::remove_file(&dst);
                            }
                        }
                    }
                });
            }
        });
    }
    remove_orphans(base, proxy_dir, proxy_dir, 0);
}

fn remove_orphans(base: &Path, root: &Path, dir: &Path, depth: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            if depth < MAX_DEPTH {
                remove_orphans(base, root, &path, depth + 1);
            }
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let original = match rel.to_string_lossy().strip_suffix(".fast") {
            Some(stripped) => base.join(stripped),
            None => base.join(rel),
        };
        if !original.is_file() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, w: u32, h: u32, color: png::ColorType, px: &[u8]) {
        let mut enc = png::Encoder::new(BufWriter::new(File::create(path).unwrap()), w, h);
        enc.set_color(color);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(px).unwrap();
    }

    fn read_png(path: &Path) -> (png::ColorType, u32, u32, Vec<u8>) {
        let mut r = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
            .read_info()
            .unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let f = r.next_frame(&mut buf).unwrap();
        buf.truncate(f.buffer_size());
        (f.color_type, f.width, f.height, buf)
    }

    #[test]
    fn flattens_alpha_and_skips_fast_images() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("proj");
        std::fs::create_dir_all(base.join("img/sub")).unwrap();
        // 2×1 RGBA: opaque red, fully transparent black
        write_png(
            &base.join("img/sub/a.png"),
            2,
            1,
            png::ColorType::Rgba,
            &[255, 0, 0, 255, 0, 0, 0, 0],
        );
        write_png(
            &base.join("img/fast.png"),
            1,
            1,
            png::ColorType::Rgb,
            &[1, 2, 3],
        );
        let proxies = dir.path().join("proxies");
        update(&base, &proxies);

        let (color, w, h, px) = read_png(&proxies.join("img/sub/a.png"));
        assert_eq!((color, w, h), (png::ColorType::Rgb, 2, 1));
        assert_eq!(px, vec![255, 0, 0, 255, 255, 255]);
        assert!(!proxies.join("img/fast.png").exists());
        assert!(proxies.join("img/fast.png.fast").exists());

        // a removed original takes its stand-in with it
        std::fs::remove_file(base.join("img/sub/a.png")).unwrap();
        update(&base, &proxies);
        assert!(!proxies.join("img/sub/a.png").exists());
    }

    #[test]
    fn shrinks_huge_images() {
        let dir = tempfile::tempdir().unwrap();
        let w = MAX_SIDE * 2 + 2;
        let px = vec![128u8; w as usize * 2];
        write_png(
            &dir.path().join("wide.png"),
            w,
            2,
            png::ColorType::Grayscale,
            &px,
        );
        let proxies = dir.path().join("p");
        update(dir.path(), &proxies);
        let (color, pw, ph, data) = read_png(&proxies.join("wide.png"));
        assert_eq!(color, png::ColorType::Grayscale);
        assert!(pw <= MAX_SIDE, "{pw}");
        assert_eq!(ph, 1);
        assert!(data.iter().all(|&v| v == 128));
    }
}
