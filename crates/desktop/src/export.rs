// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded, no-clobber PNG export of a completed desktop CPU preview.
//!
//! The desktop shares this module on Linux and Windows. It writes exactly the
//! preview frame the editor accepted, never a re-rendered, upscaled, or
//! full-production image. A staged temporary file plus a no-clobber persist
//! keeps a failed or repeated export from touching an existing path.

use crate::preview::Frame;
use std::io::{self, Write};
use std::path::Path;

/// Preview-scale bound. Ordinary frames are at most 320 px on their longest
/// edge and the solid slice is 160 x 120, so these limits reject malformed or
/// accidentally full-resolution frames before any file is created.
pub(crate) const MAX_EXPORT_EDGE: usize = 1024;
pub(crate) const MAX_EXPORT_PIXELS: usize = MAX_EXPORT_EDGE * MAX_EXPORT_EDGE;
/// Encoded PNGs for a bounded RGB preview are far smaller than this; the cap
/// keeps a pathological encoder input from producing an unbounded write.
pub(crate) const MAX_EXPORT_BYTES: u64 = 8 * 1024 * 1024;

/// A preview frame accepted for one editor revision. The editor invalidates
/// the revision whenever the document, drag, request, or cancellation changes,
/// so an export dialog opened against an older frame cannot write stale pixels.
pub(crate) struct ReadyPreview {
    revision: u64,
    frame: Frame,
}

impl ReadyPreview {
    pub(crate) fn new(revision: u64, frame: Frame) -> Self {
        Self { revision, frame }
    }

    /// Returns the frame only while it still belongs to the editor's current
    /// preview revision.
    pub(crate) fn frame_if_current(&self, revision: u64) -> Option<&Frame> {
        (self.revision == revision).then_some(&self.frame)
    }
}

/// Writes an RGB8 PNG of the ready preview to a new destination.
///
/// The destination is never overwritten, including when it is the opened flame
/// document or a symlink. The image is written to a temporary file in the
/// destination directory and persisted only after it is complete and synced.
pub(crate) fn write_preview_png(destination: &Path, frame: &Frame) -> io::Result<()> {
    validate(frame)?;

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut limited = LimitedWriter::new(staged.as_file_mut(), MAX_EXPORT_BYTES);
        let width = u32::try_from(frame.size[0]).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "preview width is too large")
        })?;
        let height = u32::try_from(frame.size[1]).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "preview height is too large")
        })?;
        let mut encoder = png::Encoder::new(&mut limited, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(encode_error)?;
        writer.write_image_data(&frame.rgb).map_err(encode_error)?;
        writer.finish().map_err(encode_error)?;
    }
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

fn validate(frame: &Frame) -> io::Result<()> {
    let [width, height] = frame.size;
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preview frame has a zero dimension",
        ));
    }
    if width > MAX_EXPORT_EDGE || height > MAX_EXPORT_EDGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "preview frame {width} x {height} exceeds the {MAX_EXPORT_EDGE} px export bound"
            ),
        ));
    }
    let pixels = width.checked_mul(height).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "preview dimensions overflow")
    })?;
    if pixels > MAX_EXPORT_PIXELS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "preview frame exceeds the export pixel bound",
        ));
    }
    let expected = pixels.checked_mul(3).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "preview RGB length overflows")
    })?;
    if frame.rgb.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "preview frame has {} RGB bytes, expected {expected} for {} x {}",
                frame.rgb.len(),
                width,
                height
            ),
        ));
    }
    Ok(())
}

fn encode_error(error: png::EncodingError) -> io::Error {
    io::Error::other(error.to_string())
}

/// Counts compressed output so the export has a hard size bound even if the
/// encoder is given an unexpected frame.
struct LimitedWriter<W> {
    inner: W,
    written: u64,
    limit: u64,
}

impl<W> LimitedWriter<W> {
    fn new(inner: W, limit: u64) -> Self {
        Self {
            inner,
            written: 0,
            limit,
        }
    }
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let next = self.written.saturating_add(buffer.len() as u64);
        if next > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("encoded preview PNG exceeds {} bytes", self.limit),
            ));
        }
        let written = self.inner.write(buffer)?;
        self.written += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::ErrorKind;

    fn sample_frame([width, height]: [usize; 2]) -> Frame {
        let mut rgb = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            for x in 0..width {
                rgb.push((x * 17 + y * 3) as u8);
                rgb.push((x * 5 + y * 11) as u8);
                rgb.push((x * 7 + y * 13) as u8);
            }
        }
        Frame {
            size: [width, height],
            rgb,
        }
    }

    fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
        let bytes = fs::read(path).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Rgb);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
        let (width, height) = (reader.info().width, reader.info().height);
        let mut pixels = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        pixels.truncate(frame.buffer_size());
        (width, height, pixels)
    }

    #[test]
    fn ready_preview_only_exports_the_matching_revision() {
        let ready = ReadyPreview::new(7, sample_frame([2, 2]));
        assert!(ready.frame_if_current(6).is_none());
        assert!(ready.frame_if_current(8).is_none());
        assert_eq!(ready.frame_if_current(7).unwrap().size, [2, 2]);
    }

    #[test]
    fn export_writes_the_ready_preview_and_never_clobbers() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        let source = dir.path().join("source.flame");
        let existing = dir.path().join("existing.png");
        fs::write(&source, b"<flame/>").unwrap();
        fs::write(&existing, b"unrelated").unwrap();

        let ready = ReadyPreview::new(11, sample_frame([5, 3]));
        let frame = ready.frame_if_current(11).unwrap();
        write_preview_png(&destination, frame).unwrap();
        let first = fs::read(&destination).unwrap();
        assert_eq!(decode(&destination), (5, 3, frame.rgb.clone()));

        for path in [&destination, &source, &existing] {
            assert_eq!(
                write_preview_png(path, frame).unwrap_err().kind(),
                ErrorKind::AlreadyExists
            );
        }
        assert_eq!(fs::read(&destination).unwrap(), first);
        assert_eq!(fs::read(&source).unwrap(), b"<flame/>");
        assert_eq!(fs::read(&existing).unwrap(), b"unrelated");

        #[cfg(unix)]
        {
            let alias = dir.path().join("alias.png");
            std::os::unix::fs::symlink(&existing, &alias).unwrap();
            assert_eq!(
                write_preview_png(&alias, frame).unwrap_err().kind(),
                ErrorKind::AlreadyExists
            );
            assert!(alias.is_symlink());
            assert_eq!(fs::read(&existing).unwrap(), b"unrelated");
        }
    }

    #[test]
    fn export_rejects_invalid_or_oversized_frames_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        for (size, rgb) in [
            ([0, 3], Vec::new()),
            ([3, 0], Vec::new()),
            ([2, 2], vec![0; 11]),
            ([MAX_EXPORT_EDGE + 1, 1], vec![0; (MAX_EXPORT_EDGE + 1) * 3]),
        ] {
            let error = write_preview_png(&destination, &Frame { size, rgb }).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput, "{size:?}");
            assert!(!destination.exists());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rendered_cpu_preview_exports_at_preview_size() {
        let xml = include_str!("../../../fixtures/translation-only.flame");
        let document = rwildfire_flame_document::FlameDocument::open(xml).unwrap();
        let frame = crate::preview::render(
            crate::preview::Snapshot::new(&document, Path::new("demo.flame")),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("preview.png");
        write_preview_png(&destination, &frame).unwrap();
        let (width, height, pixels) = decode(&destination);
        assert_eq!((width, height), (320, 240));
        assert_eq!(pixels, frame.rgb);
    }

    #[test]
    fn encoded_output_is_size_bounded() {
        let mut limited = LimitedWriter::new(Vec::new(), 4);
        limited.write_all(&[1, 2, 3, 4]).unwrap();
        assert_eq!(limited.written, 4);
        assert_eq!(
            limited.write(&[5]).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert_eq!(limited.written, 4);
    }

    #[test]
    fn limited_writer_forwards_flush_and_errors() {
        struct FlushProbe {
            flushes: usize,
            fail_flush: bool,
        }
        impl Write for FlushProbe {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                self.flushes += 1;
                if self.fail_flush {
                    Err(io::Error::new(ErrorKind::BrokenPipe, "flush failed"))
                } else {
                    Ok(())
                }
            }
        }

        let mut ok_writer = LimitedWriter::new(
            FlushProbe {
                flushes: 0,
                fail_flush: false,
            },
            16,
        );
        ok_writer.flush().unwrap();
        assert_eq!(ok_writer.inner.flushes, 1);

        let mut err_writer = LimitedWriter::new(
            FlushProbe {
                flushes: 0,
                fail_flush: true,
            },
            16,
        );
        assert_eq!(
            err_writer.flush().unwrap_err().kind(),
            ErrorKind::BrokenPipe
        );
        assert_eq!(err_writer.inner.flushes, 1);
    }

    #[test]
    fn export_accepts_maximum_edge_and_pixel_bounds_above_small_byte_cap() {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in [
            ("max-width.png", [MAX_EXPORT_EDGE, 1]),
            ("max-height.png", [1, MAX_EXPORT_EDGE]),
        ] {
            let dest = dir.path().join(name);
            let frame = sample_frame(size);
            write_preview_png(&dest, &frame).unwrap();
            assert_eq!(decode(&dest), (size[0] as u32, size[1] as u32, frame.rgb));
        }

        // Exact maximum pixel bound (1024 x 1024) with an incompressible half
        // so the valid PNG exceeds 8 + 1024 * 1024 bytes (~1 MiB) while staying
        // fast to encode and well below MAX_EXPORT_BYTES (8 MiB).
        let mut rgb = vec![0u8; MAX_EXPORT_PIXELS * 3];
        let mut state: u32 = 0x1234_5678;
        for byte in &mut rgb[..(MAX_EXPORT_EDGE * 512 * 3)] {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        let max_frame = Frame {
            size: [MAX_EXPORT_EDGE, MAX_EXPORT_EDGE],
            rgb,
        };
        let dest = dir.path().join("max-square.png");
        write_preview_png(&dest, &max_frame).unwrap();
        assert!(
            fs::metadata(&dest).unwrap().len() > 8 + 1024 * 1024,
            "encoded PNG should exceed 1 MiB + 8 so MAX_EXPORT_BYTES regressions fail"
        );
        let (dw, dh, decoded) = decode(&dest);
        assert_eq!(
            (dw as usize, dh as usize),
            (MAX_EXPORT_EDGE, MAX_EXPORT_EDGE)
        );
        assert_eq!(decoded, max_frame.rgb);
    }

    mod proptest_specs {
        use super::*;
        use proptest::prelude::*;

        fn config() -> ProptestConfig {
            ProptestConfig {
                cases: 48,
                failure_persistence: None,
                ..ProptestConfig::default()
            }
        }

        proptest! {
            #![proptest_config(config())]

            #[test]
            fn ready_preview_only_yields_frame_for_matching_revision(
                stored in any::<u64>(),
                delta in 1u64..=1024u64,
            ) {
                let ready = ReadyPreview::new(stored, sample_frame([2, 2]));
                prop_assert!(ready.frame_if_current(stored).is_some());
                prop_assert!(ready.frame_if_current(stored.wrapping_add(delta)).is_none());
                prop_assert!(ready.frame_if_current(stored.wrapping_sub(delta)).is_none());
            }

            #[test]
            fn valid_preview_frames_roundtrip_through_png_without_clobber(
                width in 1usize..=24usize,
                height in 1usize..=24usize,
                seed in any::<u8>(),
            ) {
                let rgb: Vec<u8> = (0..(width * height * 3))
                    .map(|i| seed.wrapping_add((i * 31) as u8))
                    .collect();
                let frame = Frame { size: [width, height], rgb: rgb.clone() };
                let dir = tempfile::tempdir().unwrap();
                let dest = dir.path().join("out.png");
                write_preview_png(&dest, &frame).unwrap();
                let first_bytes = fs::read(&dest).unwrap();
                let (dw, dh, decoded) = decode(&dest);
                prop_assert_eq!((dw as usize, dh as usize), (width, height));
                prop_assert_eq!(decoded, rgb);
                prop_assert_eq!(
                    write_preview_png(&dest, &frame).unwrap_err().kind(),
                    ErrorKind::AlreadyExists
                );
                prop_assert_eq!(fs::read(&dest).unwrap(), first_bytes);
            }

            #[test]
            fn invalid_or_oversized_frames_fail_before_creating_output(
                good in 1usize..=16usize,
                oversized in prop_oneof![Just(1025usize), 1025usize..=1088usize],
                delta in 1usize..=16usize,
            ) {
                prop_assert_eq!(MAX_EXPORT_EDGE, 1024);
                let dir = tempfile::tempdir().unwrap();
                let dest = dir.path().join("bad.png");
                for frame in [
                    Frame { size: [0, good], rgb: Vec::new() },
                    Frame { size: [good, 0], rgb: Vec::new() },
                    // Oversized width and height carry exact expected RGB lengths so
                    // the edge bound itself must reject them (not the length check).
                    Frame { size: [oversized, 1], rgb: vec![0; oversized * 3] },
                    Frame { size: [1, oversized], rgb: vec![0; oversized * 3] },
                    Frame { size: [good, good], rgb: vec![0; good * good * 3 - 1] },
                    Frame { size: [good, good], rgb: vec![0; good * good * 3 + delta] },
                ] {
                    prop_assert_eq!(
                        write_preview_png(&dest, &frame).unwrap_err().kind(),
                        ErrorKind::InvalidInput
                    );
                    prop_assert!(!dest.exists());
                }
            }

            #[test]
            fn limited_writer_never_exceeds_byte_limit(
                limit in 0u64..=64u64,
                chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=24), 1..=12),
            ) {
                let mut writer = LimitedWriter::new(Vec::new(), limit);
                let mut expected_bytes = Vec::new();
                for chunk in chunks {
                    let next = expected_bytes.len() as u64 + chunk.len() as u64;
                    let result = writer.write(&chunk);
                    if next > limit {
                        prop_assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
                        prop_assert_eq!(writer.written, expected_bytes.len() as u64);
                    } else {
                        prop_assert_eq!(result.unwrap(), chunk.len());
                        expected_bytes.extend_from_slice(&chunk);
                        prop_assert_eq!(writer.written, expected_bytes.len() as u64);
                    }
                    prop_assert!(writer.written <= limit);
                }
                prop_assert_eq!(writer.inner, expected_bytes);
            }
        }
    }
}
