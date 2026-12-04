//! Probe: measures the editor/export hot paths so before/after numbers stay comparable.
//! Test-only (`#[cfg(test)] mod perf_probe` in `main.rs`), no runtime cost.
//!
//! Run with:
//!   cargo test --release -p krono-desktop perf_probe -- --ignored --nocapture

use std::time::{Duration, Instant};

use krono_core::markdown::{extract_embedded_boards, extract_headings};

const FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Bold.ttf");

fn sample_body(blocks: usize) -> String {
    let mut b = String::with_capacity(blocks * 60);
    for i in 0..blocks {
        match i % 7 {
            0 => b.push_str(&format!("## Раздел {i}\n\n")),
            1 => b.push_str(&format!(
                "Абзац номер {i}: довольно длинный текст, который переносится по ширине.\n\n"
            )),
            2 => b.push_str("- пункт списка\n- второй пункт\n\n"),
            3 => b.push_str("| Поле | Значение |\n| --- | --- |\n| Статус | Готово |\n\n"),
            4 => b.push_str("![[assets/board.board.json]]\n\n"),
            5 => b.push_str("```rust\nfn demo() { let x = 1; }\n```\n\n"),
            _ => b.push_str("Обычная строка текста без разметки.\n\n"),
        }
    }
    b
}

fn per_call(iters: u32, mut f: impl FnMut()) -> f64 {
    f();
    let t = Instant::now();
    for _ in 0..iters {
        f();
    }
    t.elapsed().as_secs_f64() * 1e6 / f64::from(iters)
}

fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}

fn report(label: &str, micros: f64) {
    println!("{label:<46} {micros:>10.2} µs");
}

const THUMB_W: u32 = 1027;
const THUMB_H: u32 = 771;

fn big_rgb() -> image::RgbImage {
    image::RgbImage::from_fn(4000, 3000, |x, y| {
        image::Rgb([(x % 251) as u8, (y % 241) as u8, 140])
    })
}

fn encoded(img: image::DynamicImage, format: image::ImageFormat) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), format)
        .expect("encode");
    out
}

/// The current export path: full-size decode, full-size RGB copy, then box downscale.
fn decode_full_then_thumbnail(bytes: &[u8]) -> image::RgbImage {
    let rgb = image::load_from_memory(bytes).expect("decode").to_rgb8();
    image::imageops::thumbnail(&rgb, THUMB_W, THUMB_H)
}

/// JPEG only: ask the decoder for the reduced image directly.
fn decode_scaled_jpeg(bytes: &[u8]) -> Option<image::RgbImage> {
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    dec.read_info().ok()?;
    dec.scale(THUMB_W as u16, THUMB_H as u16).ok()?;
    let pixels = dec.decode().ok()?;
    let info = dec.info()?;
    let (w, h, fmt) = (info.width, info.height, info.pixel_format);
    let rgb = match fmt {
        jpeg_decoder::PixelFormat::RGB24 => image::RgbImage::from_raw(w as u32, h as u32, pixels)?,
        jpeg_decoder::PixelFormat::L8 => {
            let mut out = image::RgbImage::new(w as u32, h as u32);
            for (i, px) in out.pixels_mut().enumerate() {
                let v = *pixels.get(i)?;
                *px = image::Rgb([v, v, v]);
            }
            out
        }
        _ => return None,
    };
    Some(rgb)
}

#[test]
#[ignore]
fn perf_probe() {
    for blocks in [700usize, 4400] {
        let body = sample_body(blocks);
        println!(
            "\n== body: {} KB, {} lines, {} chars ==",
            body.len() / 1024,
            body.lines().count(),
            body.chars().count()
        );

        report(
            "extract_headings",
            per_call(100, || {
                std::hint::black_box(extract_headings(&body));
            }),
        );
        report(
            "extract_embedded_boards",
            per_call(100, || {
                std::hint::black_box(extract_embedded_boards(&body));
            }),
        );
        report(
            "MarkDirty pair (headings + boards)",
            per_call(100, || {
                std::hint::black_box(extract_headings(&body));
                std::hint::black_box(extract_embedded_boards(&body));
            }),
        );
        report(
            "MarkDirty guard (contains # / ![[)",
            per_call(500, || {
                std::hint::black_box(body.contains('#') || body.contains("![["));
            }),
        );

        report(
            "body.clone()",
            per_call(200, || {
                std::hint::black_box(body.clone());
            }),
        );

        let pos = body.len() / 2;
        report(
            "keypress: clone + replace_range",
            per_call(200, || {
                let mut b = body.clone();
                b.replace_range(pos..pos, "ж");
                std::hint::black_box(&b);
            }),
        );

        report(
            "reassemble_chunk (whole body)",
            per_call(200, || {
                std::hint::black_box(crate::ui::live_table::reassemble_chunk(
                    &body, "", "", false, false,
                ));
            }),
        );

        report(
            "char_to_byte (caret at end)",
            per_call(500, || {
                std::hint::black_box(crate::ui::markdown_assist::char_to_byte(
                    &body,
                    body.chars().count() - 1,
                ));
            }),
        );
        report(
            "char_to_byte (caret at middle)",
            per_call(500, || {
                std::hint::black_box(crate::ui::markdown_assist::char_to_byte(
                    &body,
                    body.chars().count() / 2,
                ));
            }),
        );
        report(
            "char_to_byte (caret at start)",
            per_call(500, || {
                std::hint::black_box(crate::ui::markdown_assist::char_to_byte(&body, 1));
            }),
        );

        let segs = crate::ui::live_table::split_body_segments(&body);
        let text_chunks = segs
            .iter()
            .filter(|s| matches!(s, crate::ui::live_table::BodySegment::Text { .. }))
            .count();
        println!("   ({} segments, {} text chunks)", segs.len(), text_chunks);
        report(
            "chunk char offsets, per-chunk scan (old)",
            per_call(5, || {
                let mut acc = 0usize;
                for seg in &segs {
                    if let crate::ui::live_table::BodySegment::Text { start, .. } = seg {
                        acc += body.get(..*start).map_or(0, |s| s.chars().count());
                    }
                }
                std::hint::black_box(acc);
            }),
        );
        report(
            "chunk char offsets, one pass (new)",
            per_call(5, || {
                std::hint::black_box(crate::ui::live_table::segment_char_starts(&body, &segs));
            }),
        );
        let seg_starts = crate::ui::live_table::segment_char_starts(&body, &segs);
        let last_char = body.chars().count() - 1;
        report(
            "caret byte via segments (new, caret at end)",
            per_call(200, || {
                std::hint::black_box(crate::ui::live_table::caret_byte_in_segments(
                    &body,
                    &segs,
                    &seg_starts,
                    last_char,
                ));
            }),
        );
        report(
            "caret byte via segments (new, caret at middle)",
            per_call(200, || {
                std::hint::black_box(crate::ui::live_table::caret_byte_in_segments(
                    &body,
                    &segs,
                    &seg_starts,
                    last_char / 2,
                ));
            }),
        );

        report(
            "spell cache hash of chunk",
            per_call(200, || {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                body.hash(&mut h);
                std::hint::black_box(h.finish());
            }),
        );
    }

    println!("\n== pdf / image pipeline ==");
    report(
        "ParsedFont::from_bytes (one font)",
        per_call(20, || {
            let mut w = Vec::new();
            std::hint::black_box(
                printpdf::ParsedFont::from_bytes(FONT_REGULAR, 0, &mut w).is_some(),
            );
        }),
    );
    let _ = FONT_BOLD;

    let png = encoded(
        image::DynamicImage::ImageRgb8(big_rgb()),
        image::ImageFormat::Png,
    );
    let jpg = encoded(
        image::DynamicImage::ImageRgb8(big_rgb()),
        image::ImageFormat::Jpeg,
    );
    println!(
        "-- source 4000x3000: png {} KB, jpeg {} KB --",
        png.len() / 1024,
        jpg.len() / 1024
    );

    let md = format!(
        "## Смета\n\n{}\n\n![](assets/big.jpg)\n\n| Поле | Значение |\n| --- | --- |\n| Итог | 42 |\n",
        "Длинный абзац на русском языке. ".repeat(40)
    );
    let t = Instant::now();
    let text_only = crate::export_pdf::render_markdown_to_pdf_bytes(
        "Перф-тест",
        &md.replace("![](assets/big.jpg)\n\n", ""),
        |_| None,
        |_| None,
    )
    .expect("pdf");
    println!(
        "{:<46} {:>10.2} ms   (pdf {} KB)",
        "PDF render, text/table only",
        us(t.elapsed()) / 1000.0,
        text_only.len() / 1024
    );

    let render = |bytes: Vec<u8>| {
        let t = Instant::now();
        let pdf = crate::export_pdf::render_markdown_to_pdf_bytes(
            "Перф-тест",
            &md,
            |_| None,
            |_| Some(bytes.clone()),
        )
        .expect("pdf");
        (us(t.elapsed()) / 1000.0, pdf.len() / 1024)
    };
    let (png_ms, png_kb) = render(png.clone());
    println!(
        "{:<46} {:>10.2} ms   (pdf {} KB)",
        "PDF export, 12 Mpx PNG", png_ms, png_kb
    );
    let (jpg_ms, jpg_kb) = render(jpg.clone());
    println!(
        "{:<46} {:>10.2} ms   (pdf {} KB)",
        "PDF export, 12 Mpx JPEG", jpg_ms, jpg_kb
    );

    report(
        "decode+thumbnail PNG (current path)",
        per_call(3, || {
            std::hint::black_box(decode_full_then_thumbnail(&png));
        }),
    );
    report(
        "decode+thumbnail JPEG (current path)",
        per_call(3, || {
            std::hint::black_box(decode_full_then_thumbnail(&jpg));
        }),
    );
    report(
        "decode JPEG at 1/4 scale (jpeg-decoder)",
        per_call(3, || {
            std::hint::black_box(decode_scaled_jpeg(&jpg));
        }),
    );
    let scaled = decode_scaled_jpeg(&jpg).expect("scaled jpeg");
    println!(
        "{:<46} {}x{}",
        "scaled jpeg output size",
        scaled.width(),
        scaled.height()
    );
}
