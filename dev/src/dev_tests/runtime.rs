use super::*;
use crate::d_iwad::Skill;
use crate::dev_tests::common::{read_test_wad, test_wad_from_bytes};
use crate::fixed::FRACBITS;
use crate::input::{DoomKeys, KEY_FIRE, KEY_RALT, KEY_UPARROW, KEY_USE};
use crate::r_draw::{draw_column, draw_span};
use crate::r_main::Render;
use crate::video::{Video, SCREEN_H, SCREEN_W};

fn load_doom() -> Option<Doom> {
    let bytes = read_test_wad()?;
    let wad = test_wad_from_bytes(bytes);
    Doom::from_wad(wad).ok()
}

#[test]
fn fit_aspect_rect_preserves_4_3_and_16_9() {
    // 1280x720 window with 4:3 target -> pillarboxed 960x720 centered at x=160.
    let r = fit_aspect_rect(1280, 720, false);
    assert!((r[0] - 160.0).abs() < 0.01);
    assert!(r[1].abs() < 0.01);
    assert!((r[2] - 960.0).abs() < 0.01);
    assert!((r[3] - 720.0).abs() < 0.01);

    // 800x800 square window with 4:3 target -> letterboxed 800x600 centered at y=100.
    let r2 = fit_aspect_rect(800, 800, false);
    assert!(r2[0].abs() < 0.01);
    assert!((r2[1] - 100.0).abs() < 0.01);
    assert!((r2[2] - 800.0).abs() < 0.01);
    assert!((r2[3] - 600.0).abs() < 0.01);

    // 1920x1080 window with 16:9 widescreen -> exact full window.
    let r3 = fit_aspect_rect(1920, 1080, true);
    assert!(r3[0].abs() < 0.01);
    assert!(r3[1].abs() < 0.01);
    assert!((r3[2] - 1920.0).abs() < 0.01);
    assert!((r3[3] - 1080.0).abs() < 0.01);

    // Zero dimensions fall back safely without NaN.
    let r4 = fit_aspect_rect(0, 0, false);
    assert!(r4[2] > 0.0 && r4[3] > 0.0);
}

#[test]
fn runtime_input_merges_keyboard_gamepad_and_mouse_non_destructively() {
    let mut ri = RuntimeInput::new();
    ri.kb.set(KEY_UPARROW, true);
    ri.pad.set(KEY_USE, true);
    ri.mouse_buttons = 1 | 4; // left (fire) + middle (strafe/alt)
    let mut dst = DoomKeys::new();
    ri.merge_into(&mut dst);
    assert!(dst.is_down(KEY_UPARROW));
    assert!(dst.is_down(KEY_USE));
    assert!(dst.is_down(KEY_FIRE));
    assert!(dst.is_down(KEY_RALT));

    // Releasing gamepad does not release keyboard key.
    ri.pad = DoomKeys::new();
    ri.mouse_buttons = 0;
    ri.merge_into(&mut dst);
    assert!(dst.is_down(KEY_UPARROW));
    assert!(!dst.is_down(KEY_USE));
    assert!(!dst.is_down(KEY_FIRE));
}

#[test]
fn mouse_dx_turns_and_strafes_in_build_ticcmd() {
    let mut doom = match load_doom() {
        Some(d) => d,
        None => return,
    };
    doom.init_new(Skill::MEDIUM, 1, 1);
    doom.do_load_level();

    // Zero mouse delta has zero effect.
    doom.mouse_dx = 0;
    let cmd0 = doom.build_ticcmd();
    assert_eq!(cmd0.angleturn, 0);
    assert_eq!(cmd0.sidemove, 0);

    // Positive mouse_dx turns right (negative angleturn).
    doom.mouse_dx = 20;
    let cmd_turn = doom.build_ticcmd();
    assert!(cmd_turn.angleturn < 0);
    assert_eq!(doom.mouse_dx, 0);

    // Holding strafe (Alt) turns mouse_dx into sidemove.
    doom.keys.set(KEY_RALT, true);
    doom.mouse_dx = 20;
    let cmd_strafe = doom.build_ticcmd();
    assert!(cmd_strafe.sidemove > 0);
    assert_eq!(cmd_strafe.angleturn, 0);
}

#[test]
fn gamma_table_brightens_rgba_output() {
    let mut video = Video::new();
    video.palette[3] = 32;
    video.palette[4] = 64;
    video.palette[5] = 128;
    video.frame[0] = 1;
    let mut out0 = vec![0u8; SCREEN_W * SCREEN_H * 4];
    let mut out4 = vec![0u8; SCREEN_W * SCREEN_H * 4];
    video.set_gamma(0);
    video.to_rgba_slice(&mut out0);
    video.set_gamma(4);
    video.to_rgba_slice(&mut out4);
    assert_eq!((out0[0], out0[1], out0[2], out0[3]), (32, 64, 128, 255));
    assert!(out4[0] > out0[0]);
    assert!(out4[1] > out0[1]);
    assert!(out4[2] > out0[2]);
    assert_eq!(out4[3], 255);
}

#[test]
fn internal_resolution_scaling_1x_to_4x_renders_and_preserves_sim_hash() {
    let mut hashes = Vec::new();
    for scale in [1u32, 2u32, 3u32, 4u32] {
        let mut doom = match load_doom() {
            Some(d) => d,
            None => return,
        };
        doom.set_render_scale(scale);
        assert_eq!(doom.video.scale, scale as usize);
        assert_eq!(doom.video.width, SCREEN_W * (scale as usize));
        assert_eq!(doom.video.height, SCREEN_H * (scale as usize));
        assert_eq!(
            doom.video.frame.len(),
            SCREEN_W * SCREEN_H * (scale as usize) * (scale as usize)
        );
        doom.defer_init_new(Skill::MEDIUM, 1, 1);
        for _ in 0..5 {
            doom.tick();
        }
        hashes.push(doom.sim_hash());
        // Non-black 3D frame and RGBA conversion works cleanly.
        let nonzero = doom.video.frame.iter().filter(|&&b| b != 0).count();
        assert!(nonzero > (10_000 * (scale as usize) * (scale as usize)));
        let mut rgba = vec![0u8; doom.video.width * doom.video.height * 4];
        doom.video.to_rgba_slice(&mut rgba);
        assert_eq!(rgba[3], 255);
        assert_eq!(rgba[rgba.len() - 1], 255);

        // Automap renders cleanly at every scale.
        doom.am_start();
        doom.am_drawer();
        doom.am_stop();
    }
    // Simulation hash MUST be 100% identical across 1x, 2x, 3x, 4x!
    assert_eq!(hashes[0], hashes[1]);
    assert_eq!(hashes[1], hashes[2]);
    assert_eq!(hashes[2], hashes[3]);
}

#[test]
fn simd_column_and_span_match_scalar_bit_for_bit() {
    let mut video = Video::new();
    video.colormap = (0..256u32).map(|v| ((v * 7 + 13) & 255) as u8).collect();
    let mut source_col = [0u8; 128];
    for i in 0..128 {
        source_col[i] = ((i * 5 + 3) & 255) as u8;
    }
    let mut render = Render::new();
    render.centery = 84;
    render.dc_x = 17;
    render.dc_yl = 10;
    render.dc_yh = 123;
    render.dc_iscale = 0x0001_3456;
    render.dc_texturemid = 64 << FRACBITS;
    render.dc_texheight = 128 << FRACBITS;
    render.dc_colormap = 0;

    draw_column(&mut render, &mut video, &source_col);
    let mut frac = render
        .dc_texturemid
        .wrapping_add((render.dc_yl - render.centery).wrapping_mul(render.dc_iscale));
    for y in render.dc_yl..=render.dc_yh {
        let expected = video.colormap[source_col[((frac >> FRACBITS) & 127) as usize] as usize];
        assert_eq!(video.frame[(y as usize) * 320 + 17], expected);
        frac = frac.wrapping_add(render.dc_iscale);
    }

    // Span check across 53 pixels (6x8 SIMD + 5 scalar tail).
    let mut flat = [0u8; 4096];
    for i in 0..4096 {
        flat[i] = ((i * 11 + 29) & 255) as u8;
    }
    render.ds_y = 95;
    render.ds_x1 = 13;
    render.ds_x2 = 65;
    render.ds_xfrac = 0x1234_5678;
    render.ds_yfrac = 0x09ab_cdef;
    render.ds_xstep = 0x0002_1111;
    render.ds_ystep = -0x0001_3333;
    render.ds_colormap = 0;
    draw_span(&mut render, &mut video, &flat);

    let mut pos: u32 = (((render.ds_xfrac as u32) << 10) & 0xffff0000)
        | (((render.ds_yfrac as u32) >> 6) & 0x0000ffff);
    let step: u32 = (((render.ds_xstep as u32) << 10) & 0xffff0000)
        | (((render.ds_ystep as u32) >> 6) & 0x0000ffff);
    for x in render.ds_x1..=render.ds_x2 {
        let spot = (((pos >> 4) & 0x0fc0) | (pos >> 26)) as usize;
        let expected = video.colormap[flat[spot] as usize];
        assert_eq!(video.frame[95 * 320 + (x as usize)], expected);
        pos = pos.wrapping_add(step);
    }
}
