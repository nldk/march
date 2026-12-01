//! Frame budget on a large tree (Review Focus 4). Timing depends on the
//! machine and the build profile, so it is ignored by default:
//! `cargo test --release -p march-studio-focus --test perf -- --ignored --nocapture`.

mod support;

use egui::{CentralPanel, Context, RawInput, Rect, pos2, vec2};
use march_studio_focus::canvas::{Canvas, NoIcons};
use march_studio_focus::style::CanvasStyle;
use march_studio_ui::ThemeKind;
use std::time::{Duration, Instant};
use support::*;

/// 500 focuses: 25 branches of 20, each focus requiring the one above it,
/// every fifth one also the neighbouring branch (OR), some exclusions.
fn big_tree() -> String {
    let mut s = String::from("focusTree Big for BEL {\n    focus Root { name = \"Root\" }\n");
    for b in 0..25 {
        for k in 0..20 {
            let id = format!("B{b}_{k}");
            let req = if k == 0 {
                "Root".to_string()
            } else if k % 5 == 0 && b > 0 {
                format!("B{b}_{} || B{}_{}", k - 1, b - 1, k - 1)
            } else {
                format!("B{b}_{}", k - 1)
            };
            let excl = if k == 3 && b % 2 == 1 {
                format!(" excludes (B{}_3)", b - 1)
            } else {
                String::new()
            };
            s.push_str(&format!(
                "    focus {id} requires ({req}){excl} {{ name = \"Focus {b}.{k} of the big tree\" }}\n"
            ));
        }
    }
    s.push_str("}\n");
    s
}

fn frame(
    ctx: &Context,
    canvas: &mut Canvas,
    m: &march_studio_focus::model::TreeModel,
    style: &CanvasStyle,
) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 1000.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        CentralPanel::default().show(ui, |ui| {
            canvas.show(ui, m, &mut NoIcons, style);
        });
    });
    out.textures_delta.clear();
    let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
    assert!(!prims.is_empty());
}

#[test]
#[ignore = "timing: run with --release"]
fn canvas_500_focuses_frame_budget() {
    let pack = pack();
    let mut m = model(&pack, &big_tree(), "Big");
    assert_eq!(m.nodes.len(), 501);
    let style = CanvasStyle::for_theme(ThemeKind::Wartime);
    let ctx = Context::default();
    let mut canvas = Canvas::new();
    for _ in 0..3 {
        frame(&ctx, &mut canvas, &m, &style); // warm-up: fonts, galleys
    }
    let (mut layout, mut paint, mut worst) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let runs = 30;
    for zoomed_in in [false, true] {
        if zoomed_in {
            // 100 %, top left of the tree.
            canvas.camera = march_studio_focus::camera::Camera::default();
        }
        for _ in 0..runs {
            let t = Instant::now();
            assert!(m.relayout(&pack));
            let l = t.elapsed();
            frame(&ctx, &mut canvas, &m, &style);
            let d = t.elapsed();
            layout += l;
            paint += d - l;
            worst = worst.max(d);
        }
    }
    let n = 2 * runs;
    let avg = (layout + paint) / n;
    println!(
        "501 focuses: layout avg {:?}, paint avg {:?}, layout + paint avg {avg:?}, worst {worst:?}",
        layout / n,
        paint / n
    );
    assert!(avg < Duration::from_millis(8), "avg {avg:?}");
}
