// GamePKG 0.4.x `game_main` native service runtime for DOOM.
//
// Owns the main loop through the audited GamePKG compatibility layer:
// - ROM loading via capability grant kind 3 (`file_rom_view` / `file_read`)
// - Launch options via `launch_settings()` (`render_scale`, `widescreen`,
//   `fullscreen`, `antialiasing`)
// - Independently resizable window scaling via `window_state()` +
//   `image_create()` + `present()` + `image_release()`
// - Keyboard, mouse, and gamepad input via `input_events()` + `gamepad(0)`
// - Backtick (`) stats overlay, Alt+Enter fullscreen, Alt+F4 clean exit
// - Exact 35 Hz DOOM tic pacing via `monotonic()` + `wait_until()`

use crate::doom::Doom;

pub const GRANT_KIND_ROM: u32 = 3;
pub const ROM_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const ROM_READ_CHUNK: u64 = 1024 * 1024;

// USB HID usage codes for host hotkeys.
pub const HID_ENTER: u32 = 0x28;
pub const HID_BACKQUOTE: u32 = 0x35;
pub const HID_F4: u32 = 0x3d;
pub const HID_LEFT_ALT: u32 = 0xe2;
pub const HID_RIGHT_ALT: u32 = 0xe6;

// Exact rational 35 Hz tic period in nanoseconds: 1_000_000_000 / 35.
const NS_PER_SEC: u64 = 1_000_000_000;
const TICRATE: u64 = 35;

// Read the player-selected WAD through the first kind-3 ROM grant in 1 MiB
// chunks. Returns None when no ROM grant is available or on any host error.
pub fn read_rom_from_grant() -> Option<Vec<u8>> {
    let grants = match crate::gamepkg::grants() {
        Ok(g) => g,
        Err(_) => return None,
    };
    let mut rom_grant: Option<u64> = None;
    let mut gi: usize = 0;
    while gi < grants.len() {
        if grants[gi].kind == GRANT_KIND_ROM {
            rom_grant = Some(grants[gi].id);
            break;
        }
        gi = gi + 1;
    }
    let grant_id = match rom_grant {
        Some(id) => id,
        None => return None,
    };
    let len = match crate::gamepkg::file_size(grant_id) {
        Ok(n) => n,
        Err(_) => return None,
    };
    if len == 0 || len > ROM_MAX_BYTES {
        return None;
    }
    let view = match crate::gamepkg::file_rom_view(grant_id, 0, len) {
        Ok(v) => v,
        Err(_) => return None,
    };
    let mut rom: Vec<u8> = Vec::new();
    rom.resize(len as usize, 0u8);
    let mut offset: u64 = 0;
    while offset < len {
        let mut end = offset + ROM_READ_CHUNK;
        if end > len {
            end = len;
        }
        let n = match crate::gamepkg::file_read(view, offset, &mut rom[offset as usize..end as usize]) {
            Ok(read_n) => read_n,
            Err(_) => {
                let _ = crate::gamepkg::file_close(view);
                return None;
            }
        };
        if n == 0 {
            let _ = crate::gamepkg::file_close(view);
            return None;
        }
        offset = offset + (n as u64);
    }
    let _ = crate::gamepkg::file_close(view);
    Some(rom)
}

// Compute the largest aspect-ratio-preserving destination rectangle inside
// the physical window `(win_w, win_h)`. Vanilla DOOM 320x200 has a 4:3 CRT
// display aspect ratio (1.2x pixel aspect); widescreen uses 16:9.
pub fn fit_aspect_rect(win_w: u32, win_h: u32, widescreen: bool) -> [f32; 4] {
    let ww = if win_w == 0 { 640.0 } else { win_w as f32 };
    let wh = if win_h == 0 { 480.0 } else { win_h as f32 };
    let target_aspect = if widescreen { 16.0 / 9.0 } else { 4.0 / 3.0 };
    let win_aspect = ww / wh;
    if win_aspect > target_aspect {
        let h = wh;
        let w = h * target_aspect;
        let x = (ww - w) * 0.5;
        [x, 0.0, w, h]
    } else {
        let w = ww;
        let h = w / target_aspect;
        let y = (wh - h) * 0.5;
        [0.0, y, w, h]
    }
}

pub struct RuntimeInput {
    pub kb: crate::input::DoomKeys,
    pub pad: crate::input::DoomKeys,
    pub left_alt: bool,
    pub right_alt: bool,
    pub mouse_dx: i32,
    pub mouse_dy: i32,
    pub mouse_buttons: u8,
}

impl RuntimeInput {
    pub fn new() -> RuntimeInput {
        RuntimeInput {
            kb: crate::input::DoomKeys::new(),
            pad: crate::input::DoomKeys::new(),
            left_alt: false,
            right_alt: false,
            mouse_dx: 0,
            mouse_dy: 0,
            mouse_buttons: 0,
        }
    }

    pub fn alt_held(&self) -> bool {
        self.left_alt || self.right_alt
    }

    pub fn merge_into(&self, dst: &mut crate::input::DoomKeys) {
        let mut i: usize = 0;
        while i < 256 {
            dst.pressed[i] = self.kb.pressed[i] || self.pad.pressed[i];
            i = i + 1;
        }
        // Mouse buttons: left -> fire, right -> strafe/use.
        if (self.mouse_buttons & 1) != 0 {
            dst.pressed[crate::input::KEY_FIRE as usize] = true;
        }
        if (self.mouse_buttons & 2) != 0 {
            dst.pressed[crate::input::KEY_USE as usize] = true;
        }
        if (self.mouse_buttons & 4) != 0 {
            dst.pressed[crate::input::KEY_RALT as usize] = true;
        }
    }
}

pub struct PumpResult {
    pub toggle_stats: bool,
    pub toggle_fullscreen: bool,
    pub quit_now: bool,
    pub any_key_down: bool,
}

// Pump GamePKG 0.4.x native input events and gamepad 0 state.
// Event kinds (winit_input.rs):
//   1 = physical key down (HID code)
//   2 = physical key up (HID code)
//   4 = relative mouse motion (x, y)
//   5 = mouse button down (1=left, 2=right, 3=middle)
//   6 = mouse button up
pub fn pump_host_input(state: &mut RuntimeInput, doom: &mut Doom) -> PumpResult {
    let mut res = PumpResult {
        toggle_stats: false,
        toggle_fullscreen: false,
        quit_now: false,
        any_key_down: false,
    };
    if let Ok(events) = crate::gamepkg::input_events() {
        let mut i: usize = 0;
        while i < events.len() {
            let ev = events[i];
            if ev.kind == 1 || ev.kind == 2 {
                let down = ev.kind == 1;
                if ev.code == HID_LEFT_ALT {
                    state.left_alt = down;
                } else if ev.code == HID_RIGHT_ALT {
                    state.right_alt = down;
                }
                if down {
                    res.any_key_down = true;
                    if ev.code == HID_BACKQUOTE {
                        res.toggle_stats = true;
                    } else if ev.code == HID_F4 && state.alt_held() {
                        res.quit_now = true;
                    } else if ev.code == HID_ENTER && state.alt_held() {
                        res.toggle_fullscreen = true;
                    } else {
                        crate::input::apply_native_key_event(&mut state.kb, down, ev.code);
                    }
                } else {
                    crate::input::apply_native_key_event(&mut state.kb, down, ev.code);
                }
            } else if ev.kind == 4 {
                state.mouse_dx = state.mouse_dx.wrapping_add(ev.x as i32);
                state.mouse_dy = state.mouse_dy.wrapping_add(ev.y as i32);
            } else if ev.kind == 5 || ev.kind == 6 {
                let bit: u8 = match ev.code {
                    1 => 1,
                    2 => 2,
                    3 => 4,
                    _ => 0,
                };
                if bit != 0 {
                    if ev.kind == 5 {
                        state.mouse_buttons = state.mouse_buttons | bit;
                        res.any_key_down = true;
                    } else {
                        state.mouse_buttons = state.mouse_buttons & !bit;
                    }
                }
            }
            i = i + 1;
        }
    }
    if let Ok(pad) = crate::gamepkg::gamepad(0) {
        if pad.device != 0 {
            if pad.buttons != 0 {
                res.any_key_down = true;
            }
            crate::input::apply_gamepad(&mut state.pad, &pad);
        } else {
            state.pad = crate::input::DoomKeys::new();
        }
    }
    state.merge_into(&mut doom.keys);
    doom.mouse_dx = doom.mouse_dx.wrapping_add(state.mouse_dx);
    doom.mouse_dy = doom.mouse_dy.wrapping_add(state.mouse_dy);
    state.mouse_dx = 0;
    state.mouse_dy = 0;
    res
}

pub fn game_main() {
    let wad_bytes = match read_rom_from_grant() {
        Some(b) => b,
        None => {
            let _ = crate::gamepkg::diagnostic_bytes(
                3,
                1,
                b"DOOM: no IWAD ROM grant supplied (select DOOM.WAD or DOOM2.WAD)",
            );
            return;
        }
    };
    let mut doom = match Doom::new(wad_bytes) {
        Ok(d) => d,
        Err(_) => {
            let _ = crate::gamepkg::diagnostic_bytes(
                3,
                2,
                b"DOOM: failed to open IWAD (invalid or unsupported WAD file)",
            );
            return;
        }
    };

    // Read GamePKG launch settings (command line / GUI preferences).
    let mut render_scale: u32 = 2;
    let mut widescreen = false;
    let mut linear_filter = false;
    if let Ok(ls) = crate::gamepkg::launch_settings() {
        if let Some(s) = ls.render_scale {
            if s >= 1 && s <= 4 {
                render_scale = s as u32;
            }
        }
        if let Some(ws) = ls.widescreen {
            widescreen = ws;
        }
        if let Some(aa) = ls.antialiasing {
            linear_filter = aa != 0;
        }
        if let Some(want_fs) = ls.fullscreen {
            if let Ok(ws) = crate::gamepkg::window_state() {
                if ws.fullscreen != want_fs {
                    let _ = crate::gamepkg::fullscreen(want_fs);
                }
            }
        }
    }
    doom.set_render_scale(render_scale);
    // Live interactive play animates DOOM's iconic 35 Hz screen melt wipe.
    doom.live_wipe = true;

    let mut rgba: Vec<u8> = Vec::new();
    let mut overlay_rgba: Vec<u8> = Vec::new();
    overlay_rgba.resize(crate::overlay::OVERLAY_BYTES, 0u8);

    let mut input_state = RuntimeInput::new();
    let mut stats_visible = false;
    let mut cursor_hidden = false;
    let _ = crate::gamepkg::cursor_locked(false);
    let mut frame: u64 = 0;
    let mut prev_frame_img: Option<u64> = None;
    let mut prev_overlay_img: Option<u64> = None;
    let mut endoom_ticks: u32 = 0;

    let (mut now_ns, _) = match crate::gamepkg::monotonic() {
        Ok(t) => t,
        Err(_) => (0, 0),
    };
    let mut next_tic_ns = now_ns;
    let mut tic_rem: u64 = 0;
    let mut last_present_ns = now_ns;
    let mut last_present_dt_us: u64 = 0;
    let mut last_work_us: u64 = 0;
    let mut last_win_w: u32 = 0;
    let mut last_win_h: u32 = 0;
    let mut dirty = true;

    loop {
        let (loop_start_ns, loop_gen) = match crate::gamepkg::monotonic() {
            Ok(t) => t,
            Err(_) => break,
        };
        now_ns = loop_start_ns;
        let ws = match crate::gamepkg::window_state() {
            Ok(w) => w,
            Err(_) => break,
        };
        if ws.closed {
            break;
        }
        if ws.width != last_win_w || ws.height != last_win_h {
            last_win_w = ws.width;
            last_win_h = ws.height;
            dirty = true;
        }

        let pumped = pump_host_input(&mut input_state, &mut doom);
        if pumped.quit_now {
            break;
        }
        if pumped.toggle_stats {
            stats_visible = !stats_visible;
            dirty = true;
        }
        if pumped.toggle_fullscreen {
            let _ = crate::gamepkg::fullscreen(!ws.fullscreen);
            dirty = true;
        }

        // Hide the OS cursor while the DOOM window is focused without locking
        // or confining it, so the user can move freely out of the window.
        let want_hidden = ws.focused && !ws.closed;
        if want_hidden != cursor_hidden {
            let _ = crate::gamepkg::cursor_visible(!want_hidden);
            cursor_hidden = want_hidden;
        }

        // Advance 35 Hz DOOM tics using exact rational timing (1e9 / 35 ns).
        let mut ran_tics: u32 = 0;
        while now_ns >= next_tic_ns && ran_tics < 4 {
            if doom.menu.quit_requested {
                if !doom.endoom_shown {
                    doom.endoom_drawer();
                    dirty = true;
                }
                endoom_ticks = endoom_ticks + 1;
                if endoom_ticks > 15 && pumped.any_key_down {
                    // Clean exit after showing ENDOOM.
                    if cursor_hidden {
                        let _ = crate::gamepkg::cursor_visible(true);
                    }
                    if let Some(h) = prev_frame_img {
                        let _ = crate::gamepkg::image_release(h);
                    }
                    if let Some(h) = prev_overlay_img {
                        let _ = crate::gamepkg::image_release(h);
                    }
                    return;
                }
                if endoom_ticks >= 105 {
                    if cursor_hidden {
                        let _ = crate::gamepkg::cursor_visible(true);
                    }
                    if let Some(h) = prev_frame_img {
                        let _ = crate::gamepkg::image_release(h);
                    }
                    if let Some(h) = prev_overlay_img {
                        let _ = crate::gamepkg::image_release(h);
                    }
                    return;
                }
            } else if doom.wipe.active {
                // Step the melt wipe one 35 Hz frame at a time while keeping
                // music/SFX flowing, just like vanilla D_Display.
                if doom.wipe_step() {
                    doom.wipe.active = false;
                }
                doom.sound_tick();
                dirty = true;
            } else {
                doom.tick();
                dirty = true;
            }
            let step = (NS_PER_SEC + tic_rem) / TICRATE;
            tic_rem = (NS_PER_SEC + tic_rem) % TICRATE;
            next_tic_ns = next_tic_ns.wrapping_add(step);
            ran_tics = ran_tics + 1;
        }
        // If we fell far behind (e.g. window drag or system sleep), resync
        // without spiraling.
        if now_ns > next_tic_ns.wrapping_add(NS_PER_SEC / 4) {
            next_tic_ns = now_ns;
        }

        if dirty && ws.width > 0 && ws.height > 0 {
            let iw = doom.video.width as u32;
            let ih = doom.video.height as u32;
            let need = (iw as usize) * (ih as usize) * 4;
            if rgba.len() != need {
                rgba.resize(need, 0u8);
            }
            doom.video.to_rgba_slice(&mut rgba);
            if let Ok(frame_img) = crate::gamepkg::image_create(iw, ih, &rgba) {
                let dst = fit_aspect_rect(ws.width, ws.height, widescreen);
                let mut draws: Vec<crate::gamepkg::ImageDraw> = Vec::new();
                draws.push(crate::gamepkg::ImageDraw {
                    image: frame_img,
                    rect: dst,
                    linear: linear_filter,
                    shader: None,
                });
                let mut new_overlay_img: Option<u64> = None;
                if stats_visible {
                    let ms_tenths: u32 = if last_work_us == 0 {
                        0
                    } else {
                        ((last_work_us * 10) / 1000) as u32
                    };
                    let fps: u32 = if last_present_dt_us == 0 {
                        0
                    } else {
                        (1_000_000 / last_present_dt_us.max(1)) as u32
                    };
                    let stats = crate::overlay::OverlayStats {
                        frame_ms_tenths: ms_tenths,
                        fps: fps,
                        tic: doom.tic,
                        frame: frame,
                        scale: doom.video.scale as u32,
                        internal_w: iw,
                        internal_h: ih,
                        win_w: ws.width,
                        win_h: ws.height,
                    };
                    crate::overlay::render_overlay_rgba(&stats, &mut overlay_rgba);
                    if let Ok(ov_img) = crate::gamepkg::image_create(
                        crate::overlay::OVERLAY_W as u32,
                        crate::overlay::OVERLAY_H as u32,
                        &overlay_rgba,
                    ) {
                        let ov_scale = if ws.height >= 1080 { 1.5 } else { 1.0 };
                        draws.push(crate::gamepkg::ImageDraw {
                            image: ov_img,
                            rect: [
                                12.0,
                                12.0,
                                (crate::overlay::OVERLAY_W as f32) * ov_scale,
                                (crate::overlay::OVERLAY_H as f32) * ov_scale,
                            ],
                            linear: false,
                            shader: None,
                        });
                        new_overlay_img = Some(ov_img);
                    }
                }
                let _ = crate::gamepkg::present(0x000000ff, &draws);
                if let Some(old) = prev_frame_img {
                    let _ = crate::gamepkg::image_release(old);
                }
                if let Some(old) = prev_overlay_img {
                    let _ = crate::gamepkg::image_release(old);
                }
                prev_frame_img = Some(frame_img);
                prev_overlay_img = new_overlay_img;
                frame = frame.wrapping_add(1);
                if let Ok((after_ns, _)) = crate::gamepkg::monotonic() {
                    last_work_us = after_ns.saturating_sub(loop_start_ns) / 1000;
                    last_present_dt_us = after_ns.saturating_sub(last_present_ns) / 1000;
                    last_present_ns = after_ns;
                }
            }
            dirty = false;
        }

        // Sleep until the next 35 Hz tic or an immediate host input/window wakeup.
        let (t_now, _) = match crate::gamepkg::monotonic() {
            Ok(t) => t,
            Err(_) => break,
        };
        if next_tic_ns > t_now {
            let max_wait = t_now.wrapping_add(NS_PER_SEC / 10);
            let deadline = if next_tic_ns < max_wait {
                next_tic_ns
            } else {
                max_wait
            };
            let _ = crate::gamepkg::wait_until(deadline, loop_gen);
        }
    }

    if cursor_hidden {
        let _ = crate::gamepkg::cursor_visible(true);
    }
    if let Some(old) = prev_frame_img {
        let _ = crate::gamepkg::image_release(old);
    }
    if let Some(old) = prev_overlay_img {
        let _ = crate::gamepkg::image_release(old);
    }
}
