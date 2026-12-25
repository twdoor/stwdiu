use std::{
    collections::{BTreeMap, HashMap},
    io::Write,
    path::PathBuf,
};

use anyhow::Result;
use flate2::{Compression, write::ZlibEncoder};
use pdf_writer::{
    Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr,
    types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap},
};
use ttf_parser::Face;

use super::{
    fonts::{FontFaceData, FontRole, ResolvedFontFamily},
    layout::LayoutDocument,
};

struct EmbeddedFont {
    resource_name: String,
    font_ref: Ref,
    face: Option<FontFaceData>,
    used_glyphs: BTreeMap<u16, (char, f32)>, // gid -> (char, width in 1000-unit space)
}

impl EmbeddedFont {
    fn encode_text(&mut self, text: &str) -> Vec<u8> {
        let Some(face_data) = &self.face else {
            return text
                .chars()
                .map(|ch| {
                    let cp = ch as u32;
                    if (0x20..=0x7e).contains(&cp) {
                        cp as u8
                    } else {
                        b'?'
                    }
                })
                .collect();
        };
        let Ok(face) = Face::parse(&face_data.bytes, face_data.face_index) else {
            return Vec::new();
        };
        let scale = 1000.0 / f32::from(face_data.units_per_em);
        let mut bytes = Vec::with_capacity(text.len() * 2);
        for ch in text.chars() {
            let gid = face.glyph_index(ch).map_or(0u16, |id| id.0);
            let adv = face
                .glyph_hor_advance(ttf_parser::GlyphId(gid))
                .map_or(500.0, |a| f32::from(a) * scale);
            self.used_glyphs.entry(gid).or_insert((ch, adv));
            bytes.extend_from_slice(&gid.to_be_bytes());
        }
        bytes
    }
}

pub fn render_pdf(
    title: &str,
    author: &str,
    layout: &LayoutDocument,
    fonts: &ResolvedFontFamily,
) -> Result<Vec<u8>> {
    let mut pdf = Pdf::new();
    let mut next_id = 1i32;
    let mut alloc = || {
        let r = Ref::new(next_id);
        next_id += 1;
        r
    };

    let catalog_id = alloc();
    let pages_id = alloc();
    let info_id = alloc();

    let roles = [
        FontRole::Regular,
        FontRole::Bold,
        FontRole::Italic,
        FontRole::BoldItalic,
        FontRole::Mono,
    ];
    let mut font_map: HashMap<FontRole, EmbeddedFont> = HashMap::new();
    for (i, role) in roles.into_iter().enumerate() {
        let face = fonts.face(role).cloned();
        font_map.insert(
            role,
            EmbeddedFont {
                resource_name: format!("F{}", i + 1),
                font_ref: alloc(),
                face,
                used_glyphs: BTreeMap::new(),
            },
        );
    }

    // Collect unique images across all pages.
    type PdfImageEntry = (String, Ref, Option<Ref>, u32, u32, Vec<u8>, Option<Vec<u8>>);
    let mut image_refs: HashMap<PathBuf, PdfImageEntry> = HashMap::new();
    let mut image_order: Vec<PathBuf> = Vec::new();
    for page in &layout.pages {
        for img in &page.images {
            if image_refs.contains_key(&img.path) {
                continue;
            }
            if let Ok(decoded) = image::open(&img.path) {
                let rgba = decoded.to_rgba8();
                let (w, h) = rgba.dimensions();
                let mut rgb = Vec::with_capacity((w * h * 3) as usize);
                let mut alpha = Vec::with_capacity((w * h) as usize);
                let mut has_alpha = false;
                for px in rgba.pixels() {
                    rgb.push(px[0]);
                    rgb.push(px[1]);
                    rgb.push(px[2]);
                    alpha.push(px[3]);
                    if px[3] < 255 {
                        has_alpha = true;
                    }
                }
                let rgb_z = deflate_zlib(&rgb)?;
                let smask = if has_alpha {
                    Some((alloc(), deflate_zlib(&alpha)?))
                } else {
                    None
                };
                let name = format!("Im{}", image_order.len() + 1);
                let obj_ref = alloc();
                image_order.push(img.path.clone());
                image_refs.insert(
                    img.path.clone(),
                    (
                        name,
                        obj_ref,
                        smask.as_ref().map(|(r, _)| *r),
                        w,
                        h,
                        rgb_z,
                        smask.map(|(_, b)| b),
                    ),
                );
            }
        }
    }

    // Allocate page and content refs.
    let page_refs: Vec<(Ref, Ref)> = layout.pages.iter().map(|_| (alloc(), alloc())).collect();

    // Build page content streams first so font_map records all used glyphs.
    let mut page_streams: Vec<Vec<u8>> = Vec::with_capacity(layout.pages.len());
    for page in &layout.pages {
        let mut content = Content::new();
        let h = layout.page_height;

        for rect in &page.rects {
            content.save_state();
            content.set_fill_gray(rect.gray);
            content.rect(rect.x, h - rect.y - rect.height, rect.width, rect.height);
            content.fill_nonzero();
            content.restore_state();
        }

        for rule in &page.rules {
            content.save_state();
            content.set_stroke_gray(rule.gray);
            content.set_line_width(rule.thickness);
            content.move_to(rule.x1, h - rule.y1);
            content.line_to(rule.x2, h - rule.y2);
            content.stroke();
            content.restore_state();
        }

        for img in &page.images {
            if let Some((res_name, ..)) = image_refs.get(&img.path) {
                content.save_state();
                content.transform([img.width, 0.0, 0.0, img.height, img.x, h - img.y - img.height]);
                content.x_object(Name(res_name.as_bytes()));
                content.restore_state();
            }
        }

        for line in &page.lines {
            for run in &line.runs {
                let Some(ef) = font_map.get_mut(&run.face) else {
                    continue;
                };
                let encoded = ef.encode_text(&run.text);
                if encoded.is_empty() {
                    continue;
                }
                let res_name = ef.resource_name.clone();
                let baseline_y = h - (line.y + run.y_offset);
                content.save_state();
                content.set_fill_gray(if run.muted { 0.36 } else { 0.08 });
                content.begin_text();
                content.set_font(Name(res_name.as_bytes()), run.font_size);
                content.next_line(run.x, baseline_y);
                content.show(Str(&encoded));
                content.end_text();
                if run.strike {
                    let sy = baseline_y + run.font_size * 0.28;
                    content.set_stroke_gray(0.35);
                    content.set_line_width(0.6);
                    content.move_to(run.x, sy);
                    content.line_to(run.x + run.width, sy);
                    content.stroke();
                }
                content.restore_state();
            }
        }

        page_streams.push(deflate_zlib(&content.finish())?);
    }

    // Write Catalog, Info, and Pages tree.
    pdf.catalog(catalog_id).pages(pages_id);
    {
        let mut info = pdf.document_info(info_id);
        if !title.is_empty() {
            info.title(TextStr(title));
        }
        if !author.is_empty() {
            info.author(TextStr(author));
        }
        info.creator(TextStr("Stwdiu"));
    }
    pdf.pages(pages_id)
        .kids(page_refs.iter().map(|(page_ref, _)| *page_ref))
        .count(page_refs.len() as i32);

    // Write Page objects and compressed content streams.
    for ((page_ref, content_ref), stream_bytes) in page_refs.iter().zip(page_streams.iter()) {
        let mut page = pdf.page(*page_ref);
        page.parent(pages_id);
        page.media_box(Rect::new(0.0, 0.0, layout.page_width, layout.page_height));
        page.contents(*content_ref);
        let mut resources = page.resources();
        {
            let mut font_res = resources.fonts();
            for role in [
                FontRole::Regular,
                FontRole::Bold,
                FontRole::Italic,
                FontRole::BoldItalic,
                FontRole::Mono,
            ] {
                if let Some(ef) = font_map.get(&role) {
                    font_res.pair(Name(ef.resource_name.as_bytes()), ef.font_ref);
                }
            }
        }
        if !image_order.is_empty() {
            let mut xobjs = resources.x_objects();
            for path in &image_order {
                if let Some((name, obj_ref, ..)) = image_refs.get(path) {
                    xobjs.pair(Name(name.as_bytes()), *obj_ref);
                }
            }
        }
        resources.finish();
        page.finish();

        pdf.stream(*content_ref, stream_bytes)
            .filter(Filter::FlateDecode);
    }

    // Write Image XObjects.
    for path in &image_order {
        if let Some((_, obj_ref, smask_ref, w, h, rgb_z, alpha_z)) = image_refs.get(path) {
            if let (Some(mask_ref), Some(mask_bytes)) = (smask_ref, alpha_z) {
                let mut mask = pdf.image_xobject(*mask_ref, mask_bytes);
                mask.filter(Filter::FlateDecode);
                mask.width(*w as i32);
                mask.height(*h as i32);
                mask.color_space().device_gray();
                mask.bits_per_component(8);
            }
            let mut img = pdf.image_xobject(*obj_ref, rgb_z);
            img.filter(Filter::FlateDecode);
            img.width(*w as i32);
            img.height(*h as i32);
            img.color_space().device_rgb();
            img.bits_per_component(8);
            if let Some(mask_ref) = smask_ref {
                img.s_mask(*mask_ref);
            }
        }
    }

    // Write Font objects (deduping identical underlying font files).
    let mut embedded_streams: HashMap<(*const u8, u32), Ref> = HashMap::new();
    for role in [
        FontRole::Regular,
        FontRole::Bold,
        FontRole::Italic,
        FontRole::BoldItalic,
        FontRole::Mono,
    ] {
        let Some(ef) = font_map.get(&role) else {
            continue;
        };
        if let Some(face_data) = &ef.face {
            let cid_ref = alloc();
            let desc_ref = alloc();
            let cmap_ref = alloc();
            let stream_key = (face_data.bytes.as_ptr(), face_data.face_index);
            let font_file_ref = if let Some(&existing) = embedded_streams.get(&stream_key) {
                existing
            } else {
                let r = alloc();
                let raw_font_bytes = if face_data.is_cff {
                    extract_cff_table(&face_data.bytes, face_data.face_index)
                        .unwrap_or_else(|| face_data.bytes.as_ref().clone())
                } else {
                    face_data.bytes.as_ref().clone()
                };
                let compressed = deflate_zlib(&raw_font_bytes)?;
                let mut stream = pdf.stream(r, &compressed);
                stream.filter(Filter::FlateDecode);
                if face_data.is_cff {
                    stream.pair(Name(b"Subtype"), Name(b"CIDFontType0C"));
                } else {
                    stream.pair(Name(b"Length1"), raw_font_bytes.len() as i32);
                }
                stream.finish();
                embedded_streams.insert(stream_key, r);
                r
            };

            let base_name = sanitize_ps_name(&face_data.family, role);
            let mut type0 = pdf.type0_font(ef.font_ref);
            type0.base_font(Name(base_name.as_bytes()));
            type0.encoding_predefined(Name(b"Identity-H"));
            type0.descendant_font(cid_ref);
            type0.to_unicode(cmap_ref);
            type0.finish();

            let mut cid = pdf.cid_font(cid_ref);
            cid.subtype(if face_data.is_cff {
                CidFontType::Type0
            } else {
                CidFontType::Type2
            });
            cid.base_font(Name(base_name.as_bytes()));
            cid.system_info(SystemInfo {
                registry: Str(b"Adobe"),
                ordering: Str(b"Identity"),
                supplement: 0,
            });
            cid.font_descriptor(desc_ref);
            cid.default_width(500.0);
            if !ef.used_glyphs.is_empty() {
                let mut widths = cid.widths();
                for (&gid, &(_, w)) in &ef.used_glyphs {
                    widths.same(gid, gid, w);
                }
                widths.finish();
            }
            if !face_data.is_cff {
                cid.cid_to_gid_map_predefined(Name(b"Identity"));
            }
            cid.finish();

            let scale = 1000.0 / f32::from(face_data.units_per_em);
            let ascent = f32::from(face_data.ascender) * scale;
            let descent = f32::from(face_data.descender) * scale;
            let mut flags = FontFlags::SYMBOLIC;
            if matches!(role, FontRole::Italic | FontRole::BoldItalic) {
                flags |= FontFlags::ITALIC;
            }
            if role == FontRole::Mono {
                flags |= FontFlags::FIXED_PITCH;
            }
            let mut desc = pdf.font_descriptor(desc_ref);
            desc.name(Name(base_name.as_bytes()));
            desc.flags(flags);
            desc.bbox(Rect::new(-200.0, descent, 1200.0, ascent));
            desc.italic_angle(if matches!(role, FontRole::Italic | FontRole::BoldItalic) {
                -12.0
            } else {
                0.0
            });
            desc.ascent(ascent);
            desc.descent(descent);
            desc.cap_height(ascent * 0.72);
            desc.stem_v(if matches!(role, FontRole::Bold | FontRole::BoldItalic) {
                120.0
            } else {
                80.0
            });
            if face_data.is_cff {
                desc.font_file3(font_file_ref);
            } else {
                desc.font_file2(font_file_ref);
            }
            desc.finish();

            let mut cmap = UnicodeCmap::new(
                Name(b"StwdiuUnicode"),
                SystemInfo {
                    registry: Str(b"Adobe"),
                    ordering: Str(b"UCS"),
                    supplement: 0,
                },
            );
            for (&gid, &(ch, _)) in &ef.used_glyphs {
                cmap.pair(gid, ch);
            }
            let cmap_z = deflate_zlib(&cmap.finish())?;
            pdf.stream(cmap_ref, &cmap_z).filter(Filter::FlateDecode);
        } else {
            let std_name: &[u8] = match role {
                FontRole::Regular => b"Times-Roman",
                FontRole::Bold => b"Times-Bold",
                FontRole::Italic => b"Times-Italic",
                FontRole::BoldItalic => b"Times-BoldItalic",
                FontRole::Mono => b"Courier",
            };
            let mut t1 = pdf.type1_font(ef.font_ref);
            t1.base_font(Name(std_name));
            t1.encoding_predefined(Name(b"WinAnsiEncoding"));
            t1.finish();
        }
    }

    Ok(pdf.finish())
}

fn deflate_zlib(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

fn sanitize_ps_name(family: &str, role: FontRole) -> String {
    let base: String = family
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let base = if base.is_empty() {
        "StwdiuFont".to_owned()
    } else {
        base
    };
    let suffix = match role {
        FontRole::Regular => "Regular",
        FontRole::Bold => "Bold",
        FontRole::Italic => "Italic",
        FontRole::BoldItalic => "BoldItalic",
        FontRole::Mono => "Mono",
    };
    format!("{base}-{suffix}")
}

fn extract_cff_table(bytes: &[u8], face_index: u32) -> Option<Vec<u8>> {
    let raw = ttf_parser::RawFace::parse(bytes, face_index).ok()?;
    let cff = raw.table(ttf_parser::Tag::from_bytes(b"CFF "))?;
    Some(cff.to_vec())
}
