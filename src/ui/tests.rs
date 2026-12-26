use super::*;
use std::collections::HashMap;

fn frame(ctx: &Context, panel: &mut Panel, size: Vec2, events: Vec<Event>) -> FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        },
        |ctx| panel.show(ctx),
    )
}

#[test]
fn transport_and_controls() {
    let ctx = Context::default();
    let mut panel = Panel::new(&ctx);
    let pump = |p: &mut Panel, events| frame(&ctx, p, vec2(1210., 832.), events);
    let locate = |p: &mut Panel, label: &str| {
        pump(p, vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {label}"))
    };
    let click = |p: &mut Panel, label: &str| {
        let pos = locate(p, label);
        pump(p, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            pump(
                p,
                vec![Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
    };
    pump(&mut panel, vec![]);
    click(&mut panel, "Pause");
    assert!(!panel.running);
    click(&mut panel, "Reset");
    assert_eq!(panel.processor.stats.slots, 0);
    click(&mut panel, "Step");
    assert_eq!(panel.processor.stats.slots, 1);
    click(&mut panel, "Identity");
    assert_eq!(panel.cfg.matrix, IDENTITY);
    click(&mut panel, "50");
    assert_eq!(panel.processor.settings().rate, 50.);
    let pos = locate(&mut panel, "SYMBOL CLOCK") + vec2(0., 47.);
    pump(&mut panel, vec![Event::PointerMoved(pos)]);
    let mouse = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    pump(&mut panel, vec![mouse(pos, true)]);
    let end = pos - vec2(0., 20.);
    pump(&mut panel, vec![Event::PointerMoved(end)]);
    pump(&mut panel, vec![mouse(end, false)]);
    assert!(panel.cfg.rate > 50.);
    click(&mut panel, "Probe pins");
    assert_eq!(panel.part, "W12");
    assert!(panel.page == Page::Wiring);
    click(&mut panel, "O_P13");
    assert_eq!(panel.query, "=O_P13");
    click(&mut panel, "MX3    Mux");
    assert_eq!(panel.part, "MX3");
    click(&mut panel, "Link model");
    click(&mut panel, "Restore defaults");
    assert_eq!(panel.cfg, Settings::default());
    panel.source = Pattern::Hold;
    panel.word_edit = "FEDCBA9876543210".into();
    click(&mut panel, "Apply");
    assert_eq!(
        panel.manual,
        [0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe]
    );
}

/// CPU rasterizer for CI previews. Uses egui's real meshes and font atlas
/// so this also catches clipping and first-frame layout regressions.
#[test]
fn previews() {
    let Some(dest) = std::env::var_os("VISION_PREVIEWS") else {
        return;
    };
    let dest = std::path::PathBuf::from(dest);
    std::fs::create_dir_all(&dest).unwrap();
    for (page, file, w, h) in [
        (Page::Processor, "Simulator", 1210, 832),
        (Page::Link, "Link", 1210, 832),
        (Page::Wiring, "Wiring", 1210, 832),
        (Page::Processor, "Compact", 1060, 680),
    ] {
        let ctx = Context::default();
        let mut panel = Panel::new(&ctx);
        panel.page = page;
        panel.next = Instant::now() + Duration::from_secs(30);
        let mut textures = HashMap::<TextureId, ColorImage>::new();
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let result = frame(&ctx, &mut panel, vec2(w as f32, h as f32), vec![]);
            shapes = result.shapes;
            for (id, delta) in result.textures_delta.set {
                let image = match delta.image {
                    ImageData::Font(f) => ColorImage {
                        size: f.size,
                        pixels: f.srgba_pixels(None).collect(),
                    },
                    ImageData::Color(c) => (*c).clone(),
                };
                if let Some([ox, oy]) = delta.pos {
                    let dest = textures.get_mut(&id).unwrap();
                    for y in 0..image.height() {
                        for x in 0..image.width() {
                            dest[(x + ox, y + oy)] = image[(x, y)];
                        }
                    }
                } else {
                    textures.insert(id, image);
                }
            }
        }
        let mut pixels = vec![0u8; w * h * 3];
        for command in ctx.tessellate(shapes, 1.0) {
            let epaint::Primitive::Mesh(mesh) = command.primitive else {
                continue;
            };
            let tex = &textures[&mesh.texture_id];
            for face in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[face[i] as usize]);
                let e = b.pos - a.pos;
                let f = c.pos - a.pos;
                let determinant = e.x * f.y - e.y * f.x;
                if determinant.abs() < 1e-6 {
                    continue;
                }
                let r = Rect::from_points(&[a.pos, b.pos, c.pos]).intersect(command.clip_rect);
                for y in (r.min.y.floor() as usize)..(r.max.y.ceil() as usize).min(h) {
                    for x in (r.min.x.floor() as usize)..(r.max.x.ceil() as usize).min(w) {
                        let rel = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let u = (rel.x * f.y - rel.y * f.x) / determinant;
                        let v = (rel.y * e.x - rel.x * e.y) / determinant;
                        if u < 0. || v < 0. || u + v > 1. {
                            continue;
                        }
                        let uv = a.uv + (b.uv - a.uv) * u + (c.uv - a.uv) * v;
                        let t = tex[(
                            (uv.x * tex.width() as f32) as usize % tex.width(),
                            (uv.y * tex.height() as f32) as usize % tex.height(),
                        )];
                        let rgba = |i: usize| {
                            (a.color[i] as f32 * (1. - u - v)
                                + b.color[i] as f32 * u
                                + c.color[i] as f32 * v)
                                * t[i] as f32
                                / 255.
                        };
                        let ix = (w * y + x) * 3;
                        for i in 0..3 {
                            pixels[ix + i] =
                                (rgba(i) + pixels[ix + i] as f32 * (1. - rgba(3) / 255.)) as u8;
                        }
                    }
                }
            }
        }
        let png = std::fs::File::create(dest.join(format!("{file}.png"))).unwrap();
        let mut encoder = png::Encoder::new(png, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
}
