use mote_core::glam::{Vec2, Vec4};
use mote_core::MemoryAssets;
use mote_text::*;

fn style(size: f32) -> TextStyle {
    TextStyle { size, ..Default::default() }
}

/// Draw layouts white on dark at their positions; physical pixels.
fn paint(e: &mut TextEngine, w: u32, h: u32, scale: f32, items: &[(&TextLayout, Vec2, f32, f32, [f32; 3])]) -> Vec<u8> {
    let mut img = vec![40u8; (w * h * 3) as usize];
    e.begin_frame();
    for (l, at, outline, blur, color) in items {
        let quads = e.glyphs(l, scale, *outline, *blur);
        for q in quads {
            let p = &e.pages()[q.page as usize];
            let r = (q.rect + Vec4::new(at.x, at.y, 0.0, 0.0)) * scale;
            assert!((r.x - r.x.round()).abs() < 0.01, "glyph images sit on whole pixels");
            let (u, v) = ((q.uv.x * p.size as f32) as i32, (q.uv.y * p.size as f32) as i32);
            for y in 0..r.w.round() as i32 {
                for x in 0..r.z.round() as i32 {
                    let (dx, dy) = (r.x.round() as i32 + x, r.y.round() as i32 + y);
                    if dx < 0 || dy < 0 || dx >= w as i32 || dy >= h as i32 {
                        continue;
                    }
                    let s = (((v + y) as u32 * p.size + (u + x) as u32) * 4) as usize;
                    let d = ((dy as u32 * w + dx as u32) * 3) as usize;
                    let a = p.rgba[s + 3] as f32 / 255.0;
                    for c in 0..3 {
                        let src = p.rgba[s + c] as f32 * if q.color_glyph { 1.0 } else { color[c] };
                        img[d + c] = (img[d + c] as f32 * (1.0 - a) + src * a) as u8;
                    }
                }
            }
        }
    }
    img
}

fn save(name: &str, w: u32, h: u32, rgb: &[u8]) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let mut e = png::Encoder::new(std::fs::File::create(dir.join(name)).unwrap(), w, h);
    e.set_color(png::ColorType::Rgb);
    e.write_header().unwrap().write_image_data(rgb).unwrap();
}

#[test]
fn every_promised_character_has_a_glyph() {
    let mut e = TextEngine::new();
    for t in ["Árvíztűrő tükörfúrógép ÁRVÍZTŰRŐ", "Größe Übermäßig ẞ", "Ελληνικά ΆΈΉΊΌΎΏ", "Привет, Ёж Ґї", "←↑→↓↔ ▶◀▲▼●■◆ ★☆ ♥♦♣♠ ✓✗✔✖ ⚙⚠☰ €£¥₽ …–— ×÷±≤≥≠∞"] {
        let l = e.layout(t, &style(20.0), None);
        assert!(l.missing().is_empty(), "{t}: {:?}", l.missing());
    }
    let mono = TextStyle { family: "monospace".into(), ..Default::default() };
    let l = e.layout("il1WŐЖ→", &mono, None);
    assert!(l.glyphs.windows(2).all(|g| (g[0].advance - g[1].advance).abs() < 0.01));
    assert!(!e.layout("漢", &mono, None).missing().is_empty());
}

#[test]
fn wrapping_alignment_and_carets() {
    let mut e = TextEngine::new();
    let text = "The quick brown fox jumps over the lazy dog";
    let one = e.layout(text, &style(16.0), None);
    assert_eq!(one.lines.len(), 1);
    assert_eq!(one.size.y, 20.0);
    let l = e.layout(text, &TextStyle { align: Align::Right, ..style(16.0) }, Some(120.0));
    assert!(l.lines.len() > 2 && l.size.x <= 120.0);
    for line in &l.lines {
        assert!((line.x + line.width - 120.0).abs() < 0.01);
        assert_eq!(&text[line.text.clone()].chars().next().unwrap().is_whitespace(), &false);
    }
    let narrow = e.layout(text, &style(16.0), Some(one.min_width + 0.1));
    assert!(narrow.lines.iter().all(|l| text[l.text.clone()].trim_end().chars().all(|c| c != '\n')), "{narrow:?}");
    assert!(narrow.lines.iter().all(|l| text[..l.text.start].ends_with(' ') || l.text.start == 0), "no word is broken at min_width");
    // Caret and hit test are inverse.
    for (i, _) in text.char_indices() {
        let (x, line) = l.caret(i);
        let line = &l.lines[line];
        assert_eq!(l.hit(text, Vec2::new(x + 0.1, line.top + 1.0)), i, "at {i}");
    }
    let nl = e.layout("a\n\nb\n", &style(16.0), None);
    assert_eq!(nl.lines.iter().map(|l| l.text.start).collect::<Vec<_>>(), [0, 2, 3, 5]);
    assert_eq!(nl.size.y, 80.0);
    assert_eq!(e.layout("", &style(16.0), None).size, Vec2::new(0.0, 20.0));
    let cut = e.layout_spans(&[(text, &style(16.0))], Wrap { width: Some(100.0), no_wrap: true, ellipsis: true });
    assert!(cut.truncated && cut.size.x <= 100.0 && cut.lines.len() == 1);
}

#[test]
fn project_fonts_by_path_and_by_name() {
    let mut e = TextEngine::new();
    let a = MemoryAssets::default();
    let bytes: std::sync::Arc<[u8]> = include_bytes!("../fonts/JetBrainsMono-Regular.ttf").as_slice().into();
    a.0.borrow_mut().insert("fonts/pixel.ttf".into(), bytes);
    assert_eq!(e.load_font(&a, "fonts/pixel.ttf").unwrap(), "JetBrains Mono");
    e.alias("Pixel", "fonts/pixel.ttf");
    let w = |e: &mut TextEngine, f: &str| e.layout("iii", &TextStyle { family: f.into(), ..Default::default() }, None).size.x;
    assert_eq!(w(&mut e, "fonts/pixel.ttf"), w(&mut e, "monospace"));
    assert_eq!(w(&mut e, "Missing, 'Pixel', sans-serif"), w(&mut e, "monospace"));
    assert_ne!(w(&mut e, ""), w(&mut e, "monospace"));
    assert!(e.load_font(&a, "fonts/pixle.ttf").unwrap_err().contains("Did you mean `fonts/pixel.ttf`"));
    a.0.borrow_mut().insert("bad.ttf".into(), b"nope".as_slice().into());
    assert!(e.load_font(&a, "bad.ttf").is_err());
}

#[test]
fn eviction_keeps_this_frames_quads_right() {
    let mut e = TextEngine::new();
    let first = e.layout("Reference text", &style(24.0), None);
    let want = paint(&mut e, 200, 40, 1.0, &[(&first, Vec2::ZERO, 0.0, 0.0, [1.0; 3])]);
    for size in 40..140 {
        e.begin_frame();
        let l = e.layout("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789", &style(size as f32), None);
        let quads = e.glyphs(&l, 1.0, 0.0, 0.0);
        // Every quad of the frame still shows ink.
        for q in quads {
            let p = &e.pages()[q.page as usize];
            let (x0, y0, x1, y1) = ((q.uv.x * 1024.0) as usize, (q.uv.y * 1024.0) as usize, (q.uv.z * 1024.0) as usize, (q.uv.w * 1024.0) as usize);
            assert!((y0..y1).any(|y| (x0..x1).any(|x| p.rgba[(y * 1024 + x) * 4 + 3] > 0)));
        }
    }
    assert!(e.pages().len() <= 6, "{} pages", e.pages().len());
    assert!(want == paint(&mut e, 200, 40, 1.0, &[(&first, Vec2::ZERO, 0.0, 0.0, [1.0; 3])]), "same pixels after eviction");
}

#[test]
fn sample_sheet() {
    let mut e = TextEngine::new();
    let scale = 2.0;
    let mut img = vec![];
    for _ in 0..2 {
        let s = |size, weight, italic| TextStyle { size, weight, italic, ..Default::default() };
        let lines = [
            e.layout("Inter 400: Árvíztűrő tükörfúrógép, Größe, Ελληνικά, Привет", &s(16.0, 400, false), None),
            e.layout("Bold 700 AVATAR To  ", &s(22.0, 700, false), None),
            e.layout("Italic and semi-bold ♥ ★ → ⚙ ✔ ⚔ ☠", &s(18.0, 600, true), None),
            e.layout("mono 0123 fake italic {}", &TextStyle { family: "monospace".into(), ..s(16.0, 700, true) }, None),
            e.layout("OUTLINE 42", &s(36.0, 700, false), None),
            e.layout("Soft shadow", &s(30.0, 600, false), None),
            e.layout("tiny text 11px is still readable at 2x", &s(11.0, 400, false), None),
        ];
        let mut items = vec![];
        let mut y = 8.0;
        for (i, l) in lines.iter().enumerate() {
            let at = Vec2::new(10.0, y);
            if i == 4 {
                items.push((&**l, at, 3.0, 0.0, [0.8, 0.1, 0.1]));
            }
            if i == 5 {
                items.push((&**l, at + Vec2::new(2.0, 3.0), 0.0, 4.0, [0.0; 3]));
            }
            items.push((&**l, at, 0.0, 0.0, [1.0; 3]));
            y += l.size.y + 6.0;
        }
        let again = paint(&mut e, 1000, 480, scale, &items);
        assert!(img.is_empty() || img == again);
        img = again;
    }
    save("text.png", 1000, 480, &img);
}

#[test]
fn missing_characters_are_boxes_and_told_once() {
    let mut e = TextEngine::new();
    let l = e.layout("a\u{10ffff}b\u{10ffff}\u{200d}", &style(20.0), None);
    assert_eq!(l.missing().len(), 2);
    assert_eq!(e.take_missing(), ['\u{10ffff}']);
    e.layout("\u{10ffff}", &style(30.0), None);
    assert!(e.take_missing().is_empty());
    e.begin_frame();
    let q = e.glyphs(&l, 1.0, 0.0, 0.0);
    assert_eq!(q.len(), 4, "two letters and two boxes");
    assert!(q[1].rect.w > 12.0 && q[1].rect.z > 5.0, "{:?}", q[1]);
}

#[test]
fn lines_are_limited_and_raised() {
    let mut e = TextEngine::new();
    let text = "one two three four five six seven eight nine ten";
    let s = style(16.0);
    let wrap = Wrap { width: Some(100.0), ..Default::default() };
    assert!(e.layout_spans(&[(text, &s)], wrap).lines.len() > 3);
    let l = e.layout_lines(&[(text, &s)], wrap, 2);
    assert!(l.lines.len() == 2 && l.truncated, "{l:?}");
    let up = TextStyle { rise: 5.0, ..style(10.0) };
    let l = e.layout_spans(&[("x", &s), ("2", &up)], Wrap::default());
    assert_eq!(l.glyphs[0].y - l.glyphs[1].y, 5.0);
}
