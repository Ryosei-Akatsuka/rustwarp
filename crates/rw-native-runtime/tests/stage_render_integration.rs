//! Integration tests verifying that `rw-stage-render` is wired end-to-end into
//! `rw-native-runtime`'s embedded V8 + TurboWarp `scratch-vm` host.

use rw_bridge::Runtime;
use rw_core::Command;
use rw_native_runtime::NativeRuntime;
use rw_native_runtime::sb3::{
    build_pen_motion_sb3, build_svg_sprite_sb3, build_two_sprite_touching_sb3,
};
use rw_stage_render::effect_mask;

#[test]
fn project_load_creates_drawables_svg_and_bitmap_skins_and_renders_rgba() {
    let mut rt = NativeRuntime::new().expect("create NativeRuntime");
    let sb3 = build_svg_sprite_sb3();
    rt.load_project_sync(&sb3).expect("load svg sprite sb3");
    let _ = rt.poll();

    // Verify V8 created matching drawables and SVG skins in Rust StageRenderer.
    let info = rt
        .eval_json(
            r#"(() => {
                const box = vm.runtime.getSpriteTargetByName('Box');
                const stage = vm.runtime.getTargetForStage();
                return {
                    stageDrawable: stage.drawableID,
                    boxDrawable: box.drawableID,
                    boxSkinSize: vm.renderer.getSkinSize(box.sprite.costumes[0].skinId),
                    boxBounds: vm.renderer.getBounds(box.drawableID),
                };
            })()"#,
        )
        .expect("query V8 drawables");

    let box_drawable = info["boxDrawable"].as_i64().expect("box drawable id") as i32;
    assert_eq!(info["boxSkinSize"][0].as_f64(), Some(40.0));
    assert_eq!(info["boxSkinSize"][1].as_f64(), Some(40.0));

    {
        let stage = rt.stage_renderer_mut();
        assert!(stage.drawable_count() >= 2, "Stage + Box drawables must exist");
        assert!(stage.skin_count() >= 2, "Stage + Box SVG skins must exist");
        assert!(stage.get_drawable(box_drawable).is_some());
    }

    // Render full stage RGBA8 buffer: center (240, 180) must be solid red, corner (0, 0) white.
    let rgba = rt.render_stage_rgba();
    assert_eq!(rgba.len(), 480 * 360 * 4);

    let center_idx = (180 * 480 + 240) * 4;
    assert_eq!(
        &rgba[center_idx..center_idx + 4],
        &[255, 0, 0, 255],
        "expected red SVG sprite at stage center"
    );
    assert_eq!(
        &rgba[0..4],
        &[255, 255, 255, 255],
        "expected white stage background at corner"
    );

    // Also create a bitmap skin from V8 via direct RGBA arguments and place it at (-100, 60).
    let bmp_info = rt
        .eval_json(
            r#"(() => {
                const w = 20, h = 20;
                const px = new Uint8Array(w * h * 4);
                for (let i = 0; i < w * h; i++) {
                    px[i * 4] = 0;
                    px[i * 4 + 1] = 180;
                    px[i * 4 + 2] = 255;
                    px[i * 4 + 3] = 255;
                }
                const skinId = vm.renderer.createBitmapSkin(px, w, h, 1, 10, 10);
                const dId = vm.renderer.createDrawable('sprite');
                vm.renderer.updateDrawableProperties(dId, {
                    skinId,
                    position: [-100, 60],
                    visible: true,
                });
                vm.renderer.draw();
                return {skinId, dId, size: vm.renderer.getSkinSize(skinId)};
            })()"#,
        )
        .expect("create bitmap skin via V8");

    assert_eq!(bmp_info["size"][0].as_f64(), Some(20.0));
    assert_eq!(bmp_info["size"][1].as_f64(), Some(20.0));

    let rgba2 = rt.render_stage_rgba();
    // Scratch (-100, 60) -> pixel x = 240 - 100 = 140, y = 180 - 60 = 120.
    let bmp_idx = (120 * 480 + 140) * 4;
    assert_eq!(
        &rgba2[bmp_idx..bmp_idx + 4],
        &[0, 180, 255, 255],
        "expected cyan bitmap skin rendered at (-100, 60)"
    );
}

#[test]
fn scratch_move_50_steps_with_pen_down_draws_visible_pen_stroke() {
    let mut rt = NativeRuntime::new().expect("create NativeRuntime");
    let sb3 = build_pen_motion_sb3();
    rt.load_project_sync(&sb3).expect("load pen motion sb3");
    let _ = rt.poll();

    rt.send(Command::GreenFlag);
    let mut steps = 0;
    while steps < 20 {
        let active = rt.step().expect("step");
        steps += 1;
        if active == 0 {
            break;
        }
    }
    assert_eq!(rt.active_thread_count().unwrap(), 0);

    let bot = rt
        .get_target(Some("PenBot"))
        .expect("get PenBot")
        .expect("PenBot exists");
    assert!(
        (bot.x - 50.0).abs() < 1e-4 && bot.y.abs() < 1e-4,
        "PenBot should move 50 steps to (50, 0), got ({}, {})",
        bot.x,
        bot.y
    );

    let rgba = rt.render_stage_rgba();
    assert_eq!(rgba.len(), 480 * 360 * 4);

    // Check green (#00c800 -> [0, 200, 0]) pen stroke pixels along x = 10, 25, 40 at y = 0 (py = 180).
    for scratch_x in [10usize, 25, 40] {
        let px = 240 + scratch_x;
        let py = 180;
        let idx = (py * 480 + px) * 4;
        let r = rgba[idx];
        let g = rgba[idx + 1];
        let b = rgba[idx + 2];
        assert!(
            r < 30 && g >= 180 && b < 30,
            "expected green pen stroke pixel at scratch ({scratch_x}, 0), got rgba={:?}",
            &rgba[idx..idx + 4]
        );
    }

    // Pixel well past x = 50 (e.g. x = 120) must remain white background.
    let clear_idx = (180 * 480 + (240 + 120)) * 4;
    assert_eq!(&rgba[clear_idx..clear_idx + 4], &[255, 255, 255, 255]);
}

#[test]
fn v8_queries_fence_position_touching_drawables_and_touching_color() {
    let mut rt = NativeRuntime::new().expect("create NativeRuntime");
    let sb3 = build_two_sprite_touching_sb3();
    rt.load_project_sync(&sb3)
        .expect("load two-sprite touching sb3");
    let _ = rt.poll();

    let result = rt
        .eval_json(
            r#"(() => {
                const red = vm.runtime.getSpriteTargetByName('RedBox');
                const blue = vm.runtime.getSpriteTargetByName('BlueBox');

                const fencedRight = vm.renderer.getFencePosition(red.drawableID, [500, 0]);
                const fencedRightVm = vm.renderer.getFencedPositionOfDrawable(red.drawableID, [500, 0]);
                const fencedTop = vm.renderer.getFencePosition(red.drawableID, [0, 500]);

                const touchingBefore = vm.renderer.isTouchingDrawables(red.drawableID, [blue.drawableID]);
                const colorBefore = vm.renderer.isTouchingColor(red.drawableID, [0, 0, 255]);
                const wrongColorBefore = vm.renderer.isTouchingColor(red.drawableID, [0, 255, 0]);
                const pickedCenter = vm.renderer.pick(240, 180);

                // Move BlueBox far away so the two sprites no longer overlap.
                blue.setXY(150, 0);
                const touchingAfter = vm.renderer.isTouchingDrawables(red.drawableID, [blue.drawableID]);
                const colorAfter = vm.renderer.isTouchingColor(red.drawableID, [0, 0, 255]);

                return {
                    redId: red.drawableID,
                    blueId: blue.drawableID,
                    fencedRight,
                    fencedRightVm,
                    fencedTop,
                    touchingBefore,
                    colorBefore,
                    wrongColorBefore,
                    pickedCenter,
                    touchingAfter,
                    colorAfter,
                };
            })()"#,
        )
        .expect("eval touching & fencing queries");

    // 40×40 sprite on 480×360 stage: x_right = 240, inset = min(15, 20) = 15, half-width = 20 -> 245.
    assert_eq!(result["fencedRight"][0].as_f64(), Some(245.0));
    assert_eq!(result["fencedRight"][1].as_f64(), Some(0.0));
    assert_eq!(result["fencedRightVm"], result["fencedRight"]);
    // y_top = 180, inset = 15, half-height = 20 -> 185.
    assert_eq!(result["fencedTop"][0].as_f64(), Some(0.0));
    assert_eq!(result["fencedTop"][1].as_f64(), Some(185.0));

    assert_eq!(result["touchingBefore"], true);
    assert_eq!(result["colorBefore"], true);
    assert_eq!(result["wrongColorBefore"], false);
    assert_eq!(result["pickedCenter"], result["redId"]);

    assert_eq!(result["touchingAfter"], false);
    assert_eq!(result["colorAfter"], false);
}

#[test]
fn batched_property_updates_and_all_seven_graphic_effects_sync_to_stage_renderer() {
    let mut rt = NativeRuntime::new().expect("create NativeRuntime");
    let sb3 = build_svg_sprite_sb3();
    rt.load_project_sync(&sb3).expect("load svg sprite sb3");
    let _ = rt.poll();

    let box_id = rt
        .eval_json(
            r#"(() => {
                const box = vm.runtime.getSpriteTargetByName('Box');
                vm.renderer.updateDrawableProperties(box.drawableID, {
                    position: [35, -25],
                    direction: 135,
                    scale: [150, 125],
                    visible: true,
                    color: 50,
                    fisheye: 100,
                    whirl: 90,
                    pixelate: 20,
                    mosaic: 10,
                    brightness: 40,
                    ghost: 25,
                });
                return box.drawableID;
            })()"#,
        )
        .expect("apply all 7 effects via updateDrawableProperties")
        .as_i64()
        .expect("drawable id") as i32;

    // stage_renderer_mut() flushes any queued batch automatically.
    let stage = rt.stage_renderer_mut();
    let d = stage.get_drawable(box_id).expect("Box drawable present");
    assert_eq!(d.position(), [35.0, -25.0]);
    assert_eq!(d.direction(), 135.0);
    assert_eq!(d.scale(), [150.0, 125.0]);
    assert_eq!(d.enabled_effects(), effect_mask::ALL);
    assert!((d.effect_uniforms().u_color - 0.25).abs() < 1e-5);
    assert!((d.effect_uniforms().u_fisheye - 2.0).abs() < 1e-5);
    assert!((d.effect_uniforms().u_brightness - 0.4).abs() < 1e-5);
    assert!((d.effect_uniforms().u_ghost - 0.75).abs() < 1e-5);
}
