//! Effects ▸ Object Align: moves what is drawn on the layer to an edge or the centre of the selection, or of the canvas
//! when nothing is selected. paint.rs's own, with the commands of Kris Vandermotten's Object Align plug-in.

use crate::canvas::ImageData;
use crate::effect::{Category, CpuFn, EffectDef, EffectEnv, EffectKind};
use crate::pixel::IntRect;

/// Where the object goes along one axis.
#[derive(Clone, Copy)]
enum To {
    Stay,
    Start,
    Center,
    End,
}

pub fn effects() -> Vec<EffectDef> {
    let item = |id, render: CpuFn| {
        let m = super::manifest::manifest(id).expect("manifest row");
        EffectDef {
            id: m.id,
            icon: m.icon,
            category: Category::Effect("objectAlign"),
            controls: vec![],
            kind: EffectKind::Cpu {
                render,
                clip_to_selection: true,
            },
            dialog: None,
            dialog_title: None,
            indirect: None,
        }
    };
    vec![
        item("pcCenterBoth", |src, _, env| {
            align(src, env, To::Center, To::Center)
        }),
        item("pcCenterHorizontally", |src, _, env| {
            align(src, env, To::Center, To::Stay)
        }),
        item("pcCenterVertically", |src, _, env| {
            align(src, env, To::Stay, To::Center)
        }),
        item("pcAlignLeft", |src, _, env| {
            align(src, env, To::Start, To::Stay)
        }),
        item("pcAlignRight", |src, _, env| {
            align(src, env, To::End, To::Stay)
        }),
        item("pcAlignTop", |src, _, env| {
            align(src, env, To::Stay, To::Start)
        }),
        item("pcAlignBottom", |src, _, env| {
            align(src, env, To::Stay, To::End)
        }),
    ]
}

/// How far an object at `start..end` moves to sit `to` within `from..until`.
fn shift(to: To, (start, end): (i32, i32), (from, until): (i32, i32)) -> i32 {
    match to {
        To::Stay => 0,
        To::Start => from - start,
        To::Center => from + ((until - from) - (end - start)) / 2 - start,
        To::End => until - end,
    }
}

/// Moves the object, the selected pixels that are not fully transparent, as one; what it leaves behind is transparent.
fn align(src: &ImageData, env: &EffectEnv, x_to: To, y_to: To) -> ImageData {
    let mut out = src.clone();
    let b = env
        .bounds
        .intersect(&IntRect::new(0, 0, src.width, src.height));
    let selected = |x, y| env.mask.is_none_or(|m| m.get(x, y) > 0);
    let at = |x: i32, y: i32| (y as usize * src.width as usize + x as usize) * 4;
    // The object's box: left, top, right, bottom.
    let mut object: Option<[i32; 4]> = None;
    for y in b.y..b.bottom() {
        for x in b.x..b.right() {
            if src.data[at(x, y) + 3] > 0 && selected(x, y) {
                let [l, t, r, d] = object.unwrap_or([x, y, x + 1, y + 1]);
                object = Some([l.min(x), t.min(y), r.max(x + 1), d.max(y + 1)]);
            }
        }
    }
    let Some([l, t, r, d]) = object else {
        return out;
    };
    let dx = shift(x_to, (l, r), (b.x, b.right()));
    let dy = shift(y_to, (t, d), (b.y, b.bottom()));
    if (dx, dy) == (0, 0) {
        return out;
    }
    for y in b.y..b.bottom() {
        for x in b.x..b.right() {
            if !selected(x, y) {
                continue;
            }
            let (sx, sy) = (x - dx, y - dy);
            let inside = (l..r).contains(&sx) && (t..d).contains(&sy) && selected(sx, sy);
            let pixel = if inside {
                let i = at(sx, sy);
                [
                    src.data[i],
                    src.data[i + 1],
                    src.data[i + 2],
                    src.data[i + 3],
                ]
            } else {
                [0; 4]
            };
            out.data[at(x, y)..][..4].copy_from_slice(&pixel);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::canvas::ImageData;
    use crate::effect::bb::test_util::{rect_selection, with_selection};
    use crate::effect::test_util::{from_fn, px};
    use crate::effect::{EffectEnv, apply, defaults, find};

    /// A 6×4 object at (3, 5) on a 40×30 layer, each of its pixels its own colour.
    fn object(x: u32, y: u32) -> [u8; 4] {
        if (3..9).contains(&x) && (5..9).contains(&y) {
            [(x - 3) as u8 * 40, (y - 5) as u8 * 60, 7, 255]
        } else {
            [0; 4]
        }
    }

    fn run(id: &str, src: &ImageData, env: &EffectEnv) -> ImageData {
        let def = find(id).unwrap();
        apply(src, &def, &defaults(&def), env)
    }

    /// Each command puts the whole object where its name says, and leaves nothing behind.
    #[test]
    fn each_command_moves_the_whole_object() {
        let src = from_fn(40, 30, object);
        for (id, x, y) in [
            ("pcCenterBoth", 17, 13),
            ("pcCenterHorizontally", 17, 5),
            ("pcCenterVertically", 3, 13),
            ("pcAlignLeft", 0, 5),
            ("pcAlignRight", 34, 5),
            ("pcAlignTop", 3, 0),
            ("pcAlignBottom", 3, 26),
        ] {
            let want = from_fn(40, 30, |px, py| {
                object((px + 3).wrapping_sub(x), (py + 5).wrapping_sub(y))
            });
            let out = run(id, &src, &EffectEnv::whole(40, 30));
            assert!(out.data == want.data, "{id}");
        }
    }

    /// With a selection the object is what is drawn inside it, and aligns to it; the rest of the layer stays.
    #[test]
    fn a_selection_is_what_it_aligns_to() {
        let src = from_fn(40, 30, |x, y| {
            if (x, y) == (30, 20) {
                [1, 2, 3, 255]
            } else {
                object(x, y)
            }
        });
        let (mask, polys) = rect_selection(40, 30, 2, 4, 22, 24);
        let env = with_selection(40, 30, &mask, &polys);
        let out = run("pcCenterBoth", &src, &env);
        assert_eq!(px(&out, 9, 12), object(3, 5));
        assert_eq!(px(&out, 14, 15), object(8, 8));
        assert_eq!(px(&out, 3, 5), [0; 4]);
        assert_eq!(px(&out, 30, 20), [1, 2, 3, 255]);
    }

    /// Nothing drawn, or nothing to move: the layer is as it was.
    #[test]
    fn an_empty_or_full_layer_stays() {
        for src in [
            from_fn(9, 7, |_, _| [0; 4]),
            from_fn(9, 7, |x, y| [x as u8, y as u8, 0, 255]),
        ] {
            let out = run("pcCenterBoth", &src, &EffectEnv::whole(9, 7));
            assert!(out.data == src.data);
        }
    }
}
