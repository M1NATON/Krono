use krono_core::export::{
    parse_markdown_to_export_blocks, resolve_transclusions, wrap_text_chars, ExportBlock,
};
use printpdf::{
    Color, FontId, Line, LinePoint, Mm, Op, PaintMode, ParsedFont, PdfDocument, PdfFontHandle,
    PdfPage, PdfSaveOptions, Point, Pt, RawImage, RawImageData, RawImageFormat, Rect, Rgb,
    TextItem, WindingOrder, XObjectTransform,
};

use std::sync::OnceLock;

const FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Regular.ttf");
const FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/IBMPlexSans-Bold.ttf");

static PARSED_FONT_REGULAR: OnceLock<Option<ParsedFont>> = OnceLock::new();
static PARSED_FONT_BOLD: OnceLock<Option<ParsedFont>> = OnceLock::new();

const PAGE_W_MM: f32 = 210.0;
const PAGE_H_MM: f32 = 297.0;
const MARGIN_MM: f32 = 18.0;
const USABLE_W_MM: f32 = PAGE_W_MM - 2.0 * MARGIN_MM;

struct PdfCursor {
    pages: Vec<PdfPage>,
    ops: Vec<Op>,
    y_mm: f32,
    font_reg: FontId,
    font_bold: FontId,
}

impl PdfCursor {
    fn ensure_space(&mut self, needed_mm: f32) {
        if self.y_mm - needed_mm < MARGIN_MM {
            let finished = std::mem::take(&mut self.ops);
            self.pages
                .push(PdfPage::new(Mm(PAGE_W_MM), Mm(PAGE_H_MM), finished));
            self.y_mm = PAGE_H_MM - MARGIN_MM;
        }
    }

    fn write_wrapped_lines(
        &mut self,
        text: &str,
        x_mm: f32,
        avail_w_mm: f32,
        font_pt: f32,
        bold: bool,
        rgb: (f32, f32, f32),
    ) {
        let max_chars = ((avail_w_mm / (font_pt * 0.3527 * 0.56)).floor() as usize).max(12);
        let line_h_mm = (font_pt * 0.3527 * 1.42).max(4.2);
        let lines = wrap_text_chars(text, max_chars);
        let font = if bold {
            self.font_bold.clone()
        } else {
            self.font_reg.clone()
        };
        for line in lines {
            self.ensure_space(line_h_mm);
            self.ops.push(Op::SetFillColor {
                col: Color::Rgb(Rgb::new(rgb.0, rgb.1, rgb.2, None)),
            });
            self.ops.push(Op::StartTextSection);
            self.ops.push(Op::SetTextCursor {
                pos: Point::new(Mm(x_mm), Mm(self.y_mm)),
            });
            self.ops.push(Op::SetFont {
                font: PdfFontHandle::External(font.clone()),
                size: Pt(font_pt),
            });
            self.ops.push(Op::ShowText {
                items: vec![TextItem::Text(line)],
            });
            self.ops.push(Op::EndTextSection);
            self.y_mm -= line_h_mm;
        }
    }

    fn write_quote_lines(&mut self, text: &str) {
        let max_chars = (((USABLE_W_MM - 5.0) / (10.0 * 0.3527 * 0.56)).floor() as usize).max(12);
        let line_h_mm = (10.0_f32 * 0.3527 * 1.42).max(4.2);
        for line in wrap_text_chars(text, max_chars) {
            self.ensure_space(line_h_mm);
            let line_top = self.y_mm + 2.5;
            let line_bot = self.y_mm - line_h_mm + 1.5;
            self.ops.push(Op::SetOutlineColor {
                col: Color::Rgb(Rgb::new(0.28, 0.50, 0.85, None)),
            });
            self.ops.push(Op::SetOutlineThickness { pt: Pt(1.5) });
            self.ops.push(Op::DrawLine {
                line: Line {
                    points: vec![
                        LinePoint {
                            p: Point::new(Mm(MARGIN_MM + 1.5), Mm(line_top)),
                            bezier: false,
                        },
                        LinePoint {
                            p: Point::new(Mm(MARGIN_MM + 1.5), Mm(line_bot)),
                            bezier: false,
                        },
                    ],
                    is_closed: false,
                },
            });
            self.ops.push(Op::SetFillColor {
                col: Color::Rgb(Rgb::new(0.35, 0.39, 0.46, None)),
            });
            self.ops.push(Op::StartTextSection);
            self.ops.push(Op::SetTextCursor {
                pos: Point::new(Mm(MARGIN_MM + 5.0), Mm(self.y_mm)),
            });
            self.ops.push(Op::SetFont {
                font: PdfFontHandle::External(self.font_reg.clone()),
                size: Pt(10.0),
            });
            self.ops.push(Op::ShowText {
                items: vec![TextItem::Text(line)],
            });
            self.ops.push(Op::EndTextSection);
            self.y_mm -= line_h_mm;
        }
    }
}

/// JPEG can be decoded straight into a reduced image, which skips both the full-size RGB buffer
/// and most of the IDCT work; every other format goes through `image`.
fn decode_image_for_pdf(bytes: &[u8], max_px_w: u32) -> Option<image::RgbImage> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        if let Some(rgb) = decode_scaled_jpeg(bytes, max_px_w) {
            return Some(rgb);
        }
    }
    image::load_from_memory(bytes).ok().map(|img| img.to_rgb8())
}

fn decode_scaled_jpeg(bytes: &[u8], max_px_w: u32) -> Option<image::RgbImage> {
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(bytes));
    dec.read_info().ok()?;
    let info = dec.info()?;
    let (src_w, src_h) = (info.width as u32, info.height as u32);
    if src_w > max_px_w {
        let target_h = ((max_px_w as f64 * src_h as f64 / src_w as f64).round() as u32).max(1);
        let target_w = max_px_w.min(u16::MAX as u32) as u16;
        dec.scale(target_w, target_h.min(u16::MAX as u32) as u16)
            .ok()?;
    }
    let pixels = dec.decode().ok()?;
    let done = dec.info()?;
    let (w, h) = (done.width as u32, done.height as u32);
    match done.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => image::RgbImage::from_raw(w, h, pixels),
        jpeg_decoder::PixelFormat::L8 => {
            let mut out = image::RgbImage::new(w, h);
            for (px, v) in out.pixels_mut().zip(pixels) {
                *px = image::Rgb([v, v, v]);
            }
            Some(out)
        }
        // CMYK and friends go back through `image`, which converts them for us.
        _ => None,
    }
}

pub fn render_markdown_to_pdf_bytes<F, I>(
    title: &str,
    body_md: &str,
    resolve_note: F,
    mut resolve_image: I,
) -> Result<Vec<u8>, String>
where
    F: FnMut(&str) -> Option<String>,
    I: FnMut(&str) -> Option<Vec<u8>>,
{
    let expanded = resolve_transclusions(body_md, 3, resolve_note);
    let blocks = parse_markdown_to_export_blocks(&expanded);

    let mut doc = PdfDocument::new(title);
    let parsed_reg = PARSED_FONT_REGULAR
        .get_or_init(|| {
            let mut font_warnings = Vec::new();
            ParsedFont::from_bytes(FONT_REGULAR, 0, &mut font_warnings)
        })
        .as_ref()
        .ok_or_else(|| "PDF font parse error (regular)".to_string())?;
    let font_reg = doc.add_font(parsed_reg);
    let parsed_bold = PARSED_FONT_BOLD
        .get_or_init(|| {
            let mut font_warnings = Vec::new();
            ParsedFont::from_bytes(FONT_BOLD, 0, &mut font_warnings)
        })
        .as_ref()
        .ok_or_else(|| "PDF font parse error (bold)".to_string())?;
    let font_bold = doc.add_font(parsed_bold);

    let mut cur = PdfCursor {
        pages: Vec::new(),
        ops: Vec::new(),
        y_mm: PAGE_H_MM - MARGIN_MM,
        font_reg,
        font_bold,
    };

    if !title.trim().is_empty() {
        cur.write_wrapped_lines(
            title.trim(),
            MARGIN_MM,
            USABLE_W_MM,
            20.0,
            true,
            (0.08, 0.09, 0.12),
        );
        cur.y_mm -= 3.0;
    }

    for block in blocks {
        match block {
            ExportBlock::Heading { level, text } => {
                cur.y_mm -= 2.5;
                let pt = match level {
                    1 => 16.0,
                    2 => 13.5,
                    3 => 11.5,
                    _ => 10.5,
                };
                cur.write_wrapped_lines(
                    &text,
                    MARGIN_MM,
                    USABLE_W_MM,
                    pt,
                    true,
                    (0.10, 0.12, 0.16),
                );
                cur.y_mm -= 1.5;
            }
            ExportBlock::Paragraph(text) => {
                cur.write_wrapped_lines(
                    &text,
                    MARGIN_MM,
                    USABLE_W_MM,
                    10.5,
                    false,
                    (0.16, 0.18, 0.22),
                );
                cur.y_mm -= 2.2;
            }
            ExportBlock::ListItem {
                ordered,
                index,
                checked,
                text,
            } => {
                let prefix = match checked {
                    Some(true) => "[x] ".to_string(),
                    Some(false) => "[ ] ".to_string(),
                    None if ordered => format!("{index}. "),
                    None => "• ".to_string(),
                };
                let full = format!("{prefix}{text}");
                cur.write_wrapped_lines(
                    &full,
                    MARGIN_MM + 4.0,
                    USABLE_W_MM - 4.0,
                    10.5,
                    false,
                    (0.16, 0.18, 0.22),
                );
                cur.y_mm -= 1.2;
            }
            ExportBlock::Quote(text) => {
                cur.write_quote_lines(&text);
                cur.y_mm -= 2.0;
            }
            ExportBlock::CodeBlock { code, .. } => {
                cur.y_mm -= 1.5;
                cur.write_wrapped_lines(
                    &code,
                    MARGIN_MM + 3.0,
                    USABLE_W_MM - 6.0,
                    9.0,
                    false,
                    (0.20, 0.24, 0.30),
                );
                cur.y_mm -= 2.5;
            }
            ExportBlock::Table { headers, rows } => {
                let cols = headers
                    .len()
                    .max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
                if cols == 0 {
                    continue;
                }
                let col_w = USABLE_W_MM / (cols as f32);
                let row_h = 6.5_f32;
                let draw_row = |cur: &mut PdfCursor, cells: &[String], is_header: bool| {
                    cur.ensure_space(row_h + 1.0);
                    let top = cur.y_mm + 2.0;
                    let bot = top - row_h;
                    if is_header {
                        cur.ops.push(Op::SetFillColor {
                            col: Color::Rgb(Rgb::new(0.93, 0.94, 0.96, None)),
                        });
                        cur.ops.push(Op::DrawRectangle {
                            rectangle: Rect {
                                x: Mm(MARGIN_MM).into(),
                                y: Mm(bot).into(),
                                width: Mm(USABLE_W_MM).into(),
                                height: Mm(row_h).into(),
                                mode: Some(PaintMode::Fill),
                                winding_order: Some(WindingOrder::NonZero),
                            },
                        });
                    }
                    cur.ops.push(Op::SetOutlineColor {
                        col: Color::Rgb(Rgb::new(0.80, 0.82, 0.86, None)),
                    });
                    cur.ops.push(Op::SetOutlineThickness { pt: Pt(0.5) });
                    cur.ops.push(Op::DrawLine {
                        line: Line {
                            points: vec![
                                LinePoint {
                                    p: Point::new(Mm(MARGIN_MM), Mm(bot)),
                                    bezier: false,
                                },
                                LinePoint {
                                    p: Point::new(Mm(MARGIN_MM + USABLE_W_MM), Mm(bot)),
                                    bezier: false,
                                },
                            ],
                            is_closed: false,
                        },
                    });

                    let max_cell_chars = ((col_w / (9.0 * 0.3527 * 0.58)).floor() as usize).max(6);
                    let font = if is_header {
                        cur.font_bold.clone()
                    } else {
                        cur.font_reg.clone()
                    };
                    cur.ops.push(Op::SetFillColor {
                        col: Color::Rgb(Rgb::new(0.12, 0.14, 0.18, None)),
                    });
                    for (ci, cell) in cells.iter().take(cols).enumerate() {
                        let clipped: String = cell.chars().take(max_cell_chars).collect();
                        cur.ops.push(Op::StartTextSection);
                        cur.ops.push(Op::SetTextCursor {
                            pos: Point::new(Mm(MARGIN_MM + ci as f32 * col_w + 1.5), Mm(bot + 2.0)),
                        });
                        cur.ops.push(Op::SetFont {
                            font: PdfFontHandle::External(font.clone()),
                            size: Pt(9.0),
                        });
                        cur.ops.push(Op::ShowText {
                            items: vec![TextItem::Text(clipped)],
                        });
                        cur.ops.push(Op::EndTextSection);
                    }
                    cur.y_mm -= row_h;
                };
                if !headers.is_empty() {
                    draw_row(&mut cur, &headers, true);
                }
                for r in &rows {
                    draw_row(&mut cur, r, false);
                }
                cur.y_mm -= 3.0;
            }
            ExportBlock::Image { path, .. } => {
                if let Some(raw_bytes) = resolve_image(&path) {
                    let max_px_w = ((USABLE_W_MM * 150.0 / 25.4).round() as u32).max(1);
                    if let Some(rgb) = decode_image_for_pdf(&raw_bytes, max_px_w) {
                        let (w, h) = rgb.dimensions();
                        if w > 0 && h > 0 {
                            let target_w_mm = (w as f32 * 0.264583).min(USABLE_W_MM);
                            let mut target_h_mm = target_w_mm * (h as f32 / w as f32);
                            let max_h = PAGE_H_MM - 2.0 * MARGIN_MM - 4.0;
                            let mut final_w_mm = target_w_mm;
                            if target_h_mm > max_h {
                                let ratio = max_h / target_h_mm;
                                target_h_mm = max_h;
                                final_w_mm *= ratio;
                            }
                            // The page cannot show more than ~150 dpi, so a 12 Mpx photo only
                            // made the PDF big and the export slow.
                            let target_px_w = ((final_w_mm * 150.0 / 25.4).round() as u32).max(1);
                            let rgb = if rgb.width() > target_px_w {
                                let target_px_h = ((target_px_w as f32
                                    * (rgb.height() as f32 / rgb.width() as f32))
                                    .round()
                                    as u32)
                                    .max(1);
                                image::imageops::thumbnail(&rgb, target_px_w, target_px_h)
                            } else {
                                rgb
                            };
                            let (w, h) = rgb.dimensions();
                            cur.ensure_space(target_h_mm + 2.0);
                            let dpi_x = (w as f32) / (final_w_mm / 25.4);
                            let raw_img = RawImage {
                                pixels: RawImageData::U8(rgb.into_raw()),
                                width: w as usize,
                                height: h as usize,
                                data_format: RawImageFormat::RGB8,
                                tag: Vec::new(),
                            };
                            let img_id = doc.add_image(&raw_img);
                            cur.ops.push(Op::UseXobject {
                                id: img_id,
                                transform: XObjectTransform {
                                    translate_x: Some(Mm(MARGIN_MM).into()),
                                    translate_y: Some(Mm(cur.y_mm - target_h_mm).into()),
                                    dpi: Some(dpi_x),
                                    ..Default::default()
                                },
                            });
                            cur.y_mm -= target_h_mm + 4.0;
                        }
                    }
                }
            }
            ExportBlock::Rule => {
                cur.ensure_space(4.0);
                cur.ops.push(Op::SetOutlineColor {
                    col: Color::Rgb(Rgb::new(0.82, 0.84, 0.88, None)),
                });
                cur.ops.push(Op::SetOutlineThickness { pt: Pt(0.6) });
                cur.ops.push(Op::DrawLine {
                    line: Line {
                        points: vec![
                            LinePoint {
                                p: Point::new(Mm(MARGIN_MM), Mm(cur.y_mm)),
                                bezier: false,
                            },
                            LinePoint {
                                p: Point::new(Mm(MARGIN_MM + USABLE_W_MM), Mm(cur.y_mm)),
                                bezier: false,
                            },
                        ],
                        is_closed: false,
                    },
                });
                cur.y_mm -= 4.0;
            }
        }
    }

    if !cur.ops.is_empty() || cur.pages.is_empty() {
        cur.pages
            .push(PdfPage::new(Mm(PAGE_W_MM), Mm(PAGE_H_MM), cur.ops));
    }
    let mut save_warnings = Vec::new();
    let out = doc
        .with_pages(cur.pages)
        .save(&PdfSaveOptions::default(), &mut save_warnings);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_cyrillic_pdf_bytes() {
        let md = "## План проекта\n\nОчень длинный абзац на русском языке, который должен аккуратно переноситься по ширине страницы формата A4 без обрезания символов и без паник.\n\n- [x] Первый пункт\n- [ ] Второй пункт\n\n| Поле | Значение |\n|---|---|\n| Статус | Готово |\n";
        let bytes = render_markdown_to_pdf_bytes("Тестовый документ", md, |_| None, |_| None)
            .expect("pdf render");
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.len() > 1000);
    }
}
