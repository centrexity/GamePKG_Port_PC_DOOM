// Keyboard / gamepad input -> DOOM keys (doomkeys.h).
//
// DOOM keys are the values from doomkeys.h: most are plain ASCII
// (uppercased), the rest are 0x80+scancode values. The host gives
// the guest physical key events with USB HID usage codes
// (tick2d.rs kinds 5/6) and a pad-0 tick input word plus a raw
// gamepad (op 41); this module translates all three into the
// 256-entry DoomKeys state the engine reads.

pub struct DoomKeys {
    pub pressed: [bool; 256],
}

impl DoomKeys {
    pub fn new() -> DoomKeys {
        DoomKeys {
            pressed: [false; 256],
        }
    }

    pub fn set(&mut self, key: u8, down: bool) {
        self.pressed[key as usize] = down;
    }

    pub fn is_down(&self, key: u8) -> bool {
        self.pressed[key as usize]
    }
}

// DOOM key codes, exactly as doomkeys.h defines them.
pub const KEY_RIGHTARROW: u8 = 0xae;
pub const KEY_LEFTARROW: u8 = 0xac;
pub const KEY_UPARROW: u8 = 0xad;
pub const KEY_DOWNARROW: u8 = 0xaf;
pub const KEY_STRAFE_L: u8 = 0xa0;
pub const KEY_STRAFE_R: u8 = 0xa1;
pub const KEY_USE: u8 = 0xa2;
pub const KEY_FIRE: u8 = 0xa3;
pub const KEY_ESCAPE: u8 = 27;
pub const KEY_ENTER: u8 = 13;
pub const KEY_TAB: u8 = 9;
pub const KEY_F1: u8 = 0x80 + 0x3b;
pub const KEY_F2: u8 = 0x80 + 0x3c;
pub const KEY_F3: u8 = 0x80 + 0x3d;
pub const KEY_F4: u8 = 0x80 + 0x3e;
pub const KEY_F5: u8 = 0x80 + 0x3f;
pub const KEY_F6: u8 = 0x80 + 0x40;
pub const KEY_F7: u8 = 0x80 + 0x41;
pub const KEY_F8: u8 = 0x80 + 0x42;
pub const KEY_F9: u8 = 0x80 + 0x43;
pub const KEY_F10: u8 = 0x80 + 0x44;
pub const KEY_F11: u8 = 0x80 + 0x57;
pub const KEY_F12: u8 = 0x80 + 0x58;
pub const KEY_BACKSPACE: u8 = 0x7f;
pub const KEY_PAUSE: u8 = 0xff;
pub const KEY_EQUALS: u8 = 0x3d;
pub const KEY_MINUS: u8 = 0x2d;
pub const KEY_RSHIFT: u8 = 0x80 + 0x36;
pub const KEY_RCTRL: u8 = 0x80 + 0x1d;
pub const KEY_RALT: u8 = 0x80 + 0x38;
pub const KEY_LALT: u8 = 0x80 + 0x38;
pub const KEY_CAPSLOCK: u8 = 0x80 + 0x3a;
pub const KEY_NUMLOCK: u8 = 0x80 + 0x45;
pub const KEY_SCRLCK: u8 = 0x80 + 0x46;
pub const KEY_PRTSCR: u8 = 0x80 + 0x59;
pub const KEY_HOME: u8 = 0x80 + 0x47;
pub const KEY_END: u8 = 0x80 + 0x4f;
pub const KEY_PGUP: u8 = 0x80 + 0x49;
pub const KEY_PGDN: u8 = 0x80 + 0x51;
pub const KEY_INS: u8 = 0x80 + 0x52;
pub const KEY_DEL: u8 = 0x80 + 0x53;
// Plain ASCII keys DOOM uses directly.
pub const KEY_SPACE: u8 = 0x20;
pub const KEY_COMMA: u8 = 0x2c;
pub const KEY_PERIOD: u8 = 0x2e;
// doomkeys.h defines only the right-hand Ctrl/Shift/Alt; DOOM
// treats them as the single Ctrl/Shift/Alt keys, so these names
// are the same values.
pub const KEY_CTRL: u8 = 0x80 + 0x1d;
pub const KEY_SHIFT: u8 = 0x80 + 0x36;
pub const KEY_ALT: u8 = 0x80 + 0x38;
// Keypad keys, as doomkeys.h defines them.
pub const KEYP_0: u8 = 0;
pub const KEYP_1: u8 = 0x80 + 0x4f;
pub const KEYP_2: u8 = 0xaf;
pub const KEYP_3: u8 = 0x80 + 0x51;
pub const KEYP_4: u8 = 0xac;
pub const KEYP_5: u8 = 0x35;
pub const KEYP_6: u8 = 0xae;
pub const KEYP_7: u8 = 0x80 + 0x47;
pub const KEYP_8: u8 = 0xad;
pub const KEYP_9: u8 = 0x80 + 0x49;
pub const KEYP_DIVIDE: u8 = 0x2f;
pub const KEYP_PLUS: u8 = 0x2b;
pub const KEYP_MINUS: u8 = 0x2d;
pub const KEYP_MULTIPLY: u8 = 0x2a;
pub const KEYP_PERIOD: u8 = 0;
pub const KEYP_EQUALS: u8 = 0x3d;
pub const KEYP_ENTER: u8 = 13;

// USB HID keyboard usage IDs (HID Usage Tables, keyboard page).
const HID_ENTER: u32 = 0x28;
const HID_ESCAPE: u32 = 0x29;
const HID_BACKSPACE: u32 = 0x2a;
const HID_TAB: u32 = 0x2b;
const HID_SPACE: u32 = 0x2c;
const HID_MINUS: u32 = 0x2d;
const HID_EQUALS: u32 = 0x2e;
const HID_COMMA: u32 = 0x36;
const HID_PERIOD: u32 = 0x37;
const HID_F1: u32 = 0x3a;
const HID_F12: u32 = 0x45;
const HID_PAUSE: u32 = 0x48;
const HID_RIGHT: u32 = 0x4f;
const HID_LEFT: u32 = 0x50;
const HID_DOWN: u32 = 0x51;
const HID_UP: u32 = 0x52;
const HID_LEFT_CTRL: u32 = 0xe0;
const HID_LEFT_SHIFT: u32 = 0xe1;
const HID_LEFT_ALT: u32 = 0xe2;
const HID_RIGHT_CTRL: u32 = 0xe4;
const HID_RIGHT_SHIFT: u32 = 0xe5;
const HID_RIGHT_ALT: u32 = 0xe6;
const HID_KP_ENTER: u32 = 0x58;
const HID_KP_PLUS: u32 = 0x57;
const HID_KP_MINUS: u32 = 0x56;
// Letters a-z are HID usages 0x04-0x1d, digits 1-0 are 0x1e-0x27.
const HID_A: u32 = 0x04;
const HID_Z: u32 = 0x1d;
const HID_1: u32 = 0x1e;
const HID_0: u32 = 0x27;

// USB HID usage -> DOOM key. DOOM keys are the doomkeys.h values:
// arrows / function / control keys are 0x80+scancode, digits are
// their ASCII. Letters are lowercase ASCII: the SDL / doomgeneric
// event stream carries lowercase letters (SDLK_y is 'y'), and the
// menu's confirm / abort keys are lowercase 'y' / 'n'
// (m_controls.c), so the guest must match. Letters and digits
// are mapped because the menu needs them: 'y'/'n' confirm or
// abort a message, digit keys select weapons, '='/'-' resize
// the screen, and Pause pauses the game. F1-F12 are a contiguous
// HID range.
//
// The action keys follow vanilla's i_input table (AT scancode
// -> DOOM key), not the physical key's own code: Ctrl produces
// KEY_FIRE, Space produces KEY_USE, Alt produces KEY_RALT
// (strafe), ',' produces KEY_STRAFE_L and '.' produces
// KEY_STRAFE_R. That is what G_BuildTiccmd compares against
// (via the config bindings, whose defaults are those codes),
// so a keyboard Ctrl/Space/Alt/,/. actually fires, uses,
// strafes and sidesteps. The plain codes (KEY_CTRL,
// KEY_SPACE, KEY_COMMA, KEY_PERIOD) are set alongside by
// apply_key_event (see below) so the menu still sees a
// space for "press a key" messages and ','/'.' can still be
// typed into a save name.
pub fn hid_to_doom_key(hid: u32) -> Option<u8> {
    match hid {
        HID_LEFT => Some(KEY_LEFTARROW),
        HID_RIGHT => Some(KEY_RIGHTARROW),
        HID_UP => Some(KEY_UPARROW),
        HID_DOWN => Some(KEY_DOWNARROW),
        HID_ENTER | HID_KP_ENTER => Some(KEY_ENTER),
        HID_ESCAPE => Some(KEY_ESCAPE),
        HID_TAB => Some(KEY_TAB),
        HID_SPACE => Some(KEY_USE),
        HID_BACKSPACE => Some(KEY_BACKSPACE),
        HID_COMMA => Some(KEY_STRAFE_L),
        HID_PERIOD => Some(KEY_STRAFE_R),
        HID_MINUS | HID_KP_MINUS => Some(KEY_MINUS),
        HID_EQUALS | HID_KP_PLUS => Some(KEY_EQUALS),
        HID_PAUSE => Some(KEY_PAUSE),
        HID_LEFT_CTRL | HID_RIGHT_CTRL => Some(KEY_FIRE),
        HID_LEFT_SHIFT | HID_RIGHT_SHIFT => Some(KEY_SHIFT),
        HID_LEFT_ALT | HID_RIGHT_ALT => Some(KEY_RALT),
        _ => {
            if hid >= HID_F1 && hid <= HID_F12 {
                let f = [
                    KEY_F1, KEY_F2, KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9,
                    KEY_F10, KEY_F11, KEY_F12,
                ];
                Some(f[(hid - HID_F1) as usize])
            } else if hid >= HID_A && hid <= HID_Z {
                // 'a' is HID 0x04; the DOOM key is lowercase.
                Some(b'a' + (hid - HID_A) as u8)
            } else if hid >= HID_1 && hid <= HID_0 {
                // '1' is HID 0x1e; '0' is HID 0x27.
                if hid == HID_0 {
                    Some(b'0')
                } else {
                    Some(b'1' + (hid - HID_1) as u8)
                }
            } else {
                None
            }
        }
    }
}

// The plain code set alongside the action code for the
// keys whose physical code the menu / save-name input
// still reads (space for "press a key", ','/'.' in save
// names, Ctrl as KEY_CTRL). None when there is no second
// code (or it equals the action code).
pub fn hid_to_doom_key_secondary(hid: u32) -> Option<u8> {
    match hid {
        HID_SPACE => Some(KEY_SPACE),
        HID_LEFT_CTRL | HID_RIGHT_CTRL => Some(KEY_CTRL),
        HID_COMMA => Some(KEY_COMMA),
        HID_PERIOD => Some(KEY_PERIOD),
        _ => None,
    }
}

pub fn apply_native_key_event(keys: &mut DoomKeys, down: bool, code: u32) {
    match hid_to_doom_key(code) {
        Some(key) => keys.set(key, down),
        None => (),
    }
    match hid_to_doom_key_secondary(code) {
        Some(key) => keys.set(key, down),
        None => (),
    }
}

// Host tick input-event kinds for physical keys (tick2d.rs).
pub const KEY_PRESS: u32 = 5;
pub const KEY_RELEASE: u32 = 6;

// Apply one host key event: kind 5 sets the key down, kind 6
// clears it, through hid_to_doom_key (plus the secondary
// plain code, when one exists). Other kinds and unmapped
// codes are ignored.
pub fn apply_key_event(keys: &mut DoomKeys, kind: u32, code: u32) {
    if kind != KEY_PRESS && kind != KEY_RELEASE {
        return;
    }
    match hid_to_doom_key(code) {
        Some(key) => keys.set(key, kind == KEY_PRESS),
        None => (),
    }
    match hid_to_doom_key_secondary(code) {
        Some(key) => keys.set(key, kind == KEY_PRESS),
        None => (),
    }
}

// Host tick input word bit layout (tick2d.rs __gamepkg_tick_input,
// as in ~/workspace/tm2/src/input.rs): press bits in the low byte
// and bits 16-19, held bits 8 higher.
pub const PAD_LEFT: u32 = 1;
pub const PAD_RIGHT: u32 = 1 << 1;
pub const PAD_UP: u32 = 1 << 2;
pub const PAD_DOWN: u32 = 1 << 3;
pub const PAD_B: u32 = 1 << 4;
pub const PAD_Y: u32 = 1 << 5;
pub const PAD_START: u32 = 1 << 6;
pub const PAD_SELECT: u32 = 1 << 7;
pub const PAD_A: u32 = 1 << 16;
pub const PAD_X: u32 = 1 << 17;
pub const PAD_L: u32 = 1 << 18;
pub const PAD_R: u32 = 1 << 19;
pub const PAD_PRESSED_MASK: u32 = 0x000f00ff;

fn pad_held_bits(buttons: u32) -> u32 {
    ((buttons & 0xff) << 8) | ((buttons & 0x000f0000) << 4)
}

fn pad_held(word: u32, buttons: u32) -> bool {
    word & pad_held_bits(buttons) != 0
}

fn pad_pressed(word: u32, buttons: u32) -> bool {
    word & buttons & PAD_PRESSED_MASK != 0
}

// Pad-0 tick word -> DOOM keys. The host builds this word from
// the keyboard and pad 0 together, so it is the unified source
// for these keys, and each mapped key is set from the word every
// tick: a released button clears its key.
//
// The controller layout matches DOOM.md (the builtin engine's
// scheme): B fires, A uses, Y runs, X maps, shoulders strafe,
// Start confirms, Select opens the menu.
//
//   UP/DOWN/LEFT/RIGHT held -> arrows (move forward/back, turn)
//   B held                  -> KEY_FIRE
//   A held                  -> KEY_USE
//   Y held                  -> KEY_RSHIFT (run)
//   X held                  -> KEY_TAB (automap)
//   L held / R held         -> KEY_STRAFE_L / KEY_STRAFE_R
//   START pressed           -> KEY_ENTER (confirm; down one tick)
//   SELECT pressed          -> KEY_ESCAPE (menu; down one tick)
pub fn apply_pad_word(keys: &mut DoomKeys, word: u32) {
    keys.set(KEY_UPARROW, pad_held(word, PAD_UP));
    keys.set(KEY_DOWNARROW, pad_held(word, PAD_DOWN));
    keys.set(KEY_LEFTARROW, pad_held(word, PAD_LEFT));
    keys.set(KEY_RIGHTARROW, pad_held(word, PAD_RIGHT));
    keys.set(KEY_FIRE, pad_held(word, PAD_B));
    keys.set(KEY_USE, pad_held(word, PAD_A));
    keys.set(KEY_RSHIFT, pad_held(word, PAD_Y));
    keys.set(KEY_TAB, pad_held(word, PAD_X));
    keys.set(KEY_STRAFE_L, pad_held(word, PAD_L));
    keys.set(KEY_STRAFE_R, pad_held(word, PAD_R));
    keys.set(KEY_ENTER, pad_pressed(word, PAD_START));
    keys.set(KEY_ESCAPE, pad_pressed(word, PAD_SELECT));
}

// Raw gamepad stick dead zone, as in tick2d.rs __gamepkg_tick_input
// (tm2 gamepad_mask).
pub const STICK_DEAD_ZONE: i16 = 10500;
// Trigger press threshold (triggers are 0..65535).
pub const TRIGGER_THRESHOLD: u16 = 16384;

// Raw gamepad (op 41) -> DOOM keys. Raw button bits, same layout
// as tick2d.rs __gamepkg_tick_input: bit 0 up, 1 down, 2 left,
// 3 right (D-pad); 4 START, 5 SELECT; 8 L, 9 R; 12 A, 13 B,
// 14 Y, 15 X. Sticks use the host dead zone (+/-10500).
//
// The controller layout matches DOOM.md: B fires, A uses,
// Y runs, X maps, shoulders strafe, Start confirms, Select
// opens the menu.
//
//   D-pad / left stick      -> arrows (forward/back, turn)
//   right stick left/right -> arrows (turn)
//   B / right trigger      -> KEY_FIRE
//   A                      -> KEY_USE
//   Y / left trigger       -> KEY_RSHIFT (run)
//   X                      -> KEY_TAB (automap)
//   L / R                  -> KEY_STRAFE_L / KEY_STRAFE_R
//   START / SELECT         -> KEY_ENTER / KEY_ESCAPE (while held)
// device == 0 means unclaimed/disconnected: the pad is ignored
// entirely, so it never clears keys another device set. Each
// mapped key is otherwise set from the pad every tick, so a
// released button or centred stick clears its key.
pub fn apply_gamepad(keys: &mut DoomKeys, pad: &crate::gamepkg::Gamepad) {
    if pad.device == 0 {
        return;
    }
    let b = pad.buttons;
    let dpad_up = b & 1 != 0;
    let dpad_down = b & 2 != 0;
    let dpad_left = b & 4 != 0;
    let dpad_right = b & 8 != 0;
    let stick_up = pad.left_y > STICK_DEAD_ZONE;
    let stick_down = pad.left_y < -STICK_DEAD_ZONE;
    let stick_left = pad.left_x < -STICK_DEAD_ZONE;
    let stick_right = pad.left_x > STICK_DEAD_ZONE;
    let turn_left = pad.right_x < -STICK_DEAD_ZONE;
    let turn_right = pad.right_x > STICK_DEAD_ZONE;
    keys.set(KEY_UPARROW, dpad_up || stick_up);
    keys.set(KEY_DOWNARROW, dpad_down || stick_down);
    keys.set(KEY_LEFTARROW, dpad_left || stick_left || turn_left);
    keys.set(KEY_RIGHTARROW, dpad_right || stick_right || turn_right);
    keys.set(
        KEY_FIRE,
        b & (1 << 13) != 0 || pad.right_trigger > TRIGGER_THRESHOLD,
    );
    keys.set(KEY_USE, b & (1 << 12) != 0);
    keys.set(
        KEY_RSHIFT,
        b & (1 << 14) != 0 || pad.left_trigger > TRIGGER_THRESHOLD,
    );
    keys.set(KEY_TAB, b & (1 << 15) != 0);
    keys.set(KEY_STRAFE_L, b & (1 << 8) != 0);
    keys.set(KEY_STRAFE_R, b & (1 << 9) != 0);
    keys.set(KEY_ENTER, b & (1 << 4) != 0);
    keys.set(KEY_ESCAPE, b & (1 << 5) != 0);
}
