// Configuration (m_config.c / m_controls.c / default.cfg).
//
// The vanilla default.cfg holds the key bindings, mouse and
// joystick settings, sound volumes, screen size, messages and
// detail level. The guest has no filesystem, so the config
// lives in `Doom.config` and persists through the tick-save
// blob (p_saveg.rs), in a fixed 64-byte record. `Menu` keeps
// its own working copies of the scalar settings (screen size,
// volumes, sensitivity, messages, detail, gamma); the two
// are synced by `apply_to_menu` / `collect_from_menu` in
// m_menu.rs — the menu is the UI, the config is the record.
//
// Bindings are DOOM key codes (doomkeys.h), exactly the
// values `build_ticcmd` compares against. Defaults are the
// vanilla ones (m_controls.c): arrows move/turn, ','/'.'
// strafe (KEY_STRAFE_L/R — the guest's HID layer translates
// the physical comma/period keys to those codes, as vanilla's
// i_input table translates the AT scancodes to the action
// keys), Ctrl fires (KEY_FIRE), Space uses (KEY_USE), Alt
// strafes (KEY_RALT), Shift runs (KEY_RSHIFT), Tab opens
// the automap (KEY_TAB). See input.rs: the HID layer maps
// the physical keys to these action codes, so rebinding a
// key in the controls menu takes effect in build_ticcmd
// (it reads the config, not hardcoded codes).

use crate::input;

// One rebindable keyboard binding (m_controls.c).
// The order is the controls-menu order.
pub enum BindingId {
    Up,
    Down,
    Left,
    Right,
    StrafeLeft,
    StrafeRight,
    Fire,
    Use,
    Strafe,
    Speed,
    Map,
}

impl Clone for BindingId {
    fn clone(&self) -> BindingId {
        *self
    }
}

impl Copy for BindingId {}

impl PartialEq for BindingId {
    fn eq(&self, other: &BindingId) -> bool {
        *self as usize == *other as usize
    }
}

impl Eq for BindingId {}

pub const NUM_BINDINGS: usize = 11;

// Menu labels for the bindings, in BindingId order.
pub const BINDING_LABELS: [&str; NUM_BINDINGS] = [
    "MOVE FORWARD",
    "MOVE BACKWARD",
    "TURN LEFT",
    "TURN RIGHT",
    "STRAFE LEFT",
    "STRAFE RIGHT",
    "FIRE",
    "USE",
    "STRAFE",
    "RUN",
    "AUTOMAP",
];

pub fn binding_from_index(i: usize) -> Option<BindingId> {
    match i {
        0 => Some(BindingId::Up),
        1 => Some(BindingId::Down),
        2 => Some(BindingId::Left),
        3 => Some(BindingId::Right),
        4 => Some(BindingId::StrafeLeft),
        5 => Some(BindingId::StrafeRight),
        6 => Some(BindingId::Fire),
        7 => Some(BindingId::Use),
        8 => Some(BindingId::Strafe),
        9 => Some(BindingId::Speed),
        10 => Some(BindingId::Map),
        _ => None,
    }
}

// The full config record (default.cfg contents).
pub struct Config {
    pub key_up: u8,
    pub key_down: u8,
    pub key_left: u8,
    pub key_right: u8,
    pub key_strafe_left: u8,
    pub key_strafe_right: u8,
    pub key_fire: u8,
    pub key_use: u8,
    pub key_strafe: u8,
    pub key_speed: u8,
    pub key_map: u8,
    // Mouse buttons (m_controls.c defaults): 0 fire, 1
    // strafe, 2 forward; -1 means unbound. The guest has
    // no mouse input (the host gives no mouse buttons to a
    // game_tick package), so these are stored, not read.
    pub mouse_fire: i32,
    pub mouse_strafe: i32,
    pub mouse_forward: i32,
    pub mouse_sensitivity: i32,
    pub sfx_volume: i32,
    pub music_volume: i32,
    // View size in blocks (vanilla default 10 = 320x168
    // with the status bar; 11 = fullscreen 320x200).
    pub screenblocks: i32,
    pub show_messages: bool,
    pub detail_level: i32,
    pub usegamma: i32,
}

impl Clone for Config {
    fn clone(&self) -> Config {
        *self
    }
}

impl Copy for Config {}

impl Config {
    pub fn defaults() -> Config {
        Config {
            key_up: input::KEY_UPARROW,
            key_down: input::KEY_DOWNARROW,
            key_left: input::KEY_LEFTARROW,
            key_right: input::KEY_RIGHTARROW,
            key_strafe_left: input::KEY_STRAFE_L,
            key_strafe_right: input::KEY_STRAFE_R,
            key_fire: input::KEY_FIRE,
            key_use: input::KEY_USE,
            key_strafe: input::KEY_RALT,
            key_speed: input::KEY_RSHIFT,
            key_map: input::KEY_TAB,
            mouse_fire: 0,
            mouse_strafe: 1,
            mouse_forward: 2,
            mouse_sensitivity: 5,
            sfx_volume: 8,
            music_volume: 8,
            screenblocks: 10,
            show_messages: true,
            detail_level: 0,
            usegamma: 0,
        }
    }

    pub fn binding(&self, id: BindingId) -> u8 {
        match id {
            BindingId::Up => self.key_up,
            BindingId::Down => self.key_down,
            BindingId::Left => self.key_left,
            BindingId::Right => self.key_right,
            BindingId::StrafeLeft => self.key_strafe_left,
            BindingId::StrafeRight => self.key_strafe_right,
            BindingId::Fire => self.key_fire,
            BindingId::Use => self.key_use,
            BindingId::Strafe => self.key_strafe,
            BindingId::Speed => self.key_speed,
            BindingId::Map => self.key_map,
        }
    }

    pub fn set_binding(&mut self, id: BindingId, key: u8) {
        match id {
            BindingId::Up => self.key_up = key,
            BindingId::Down => self.key_down = key,
            BindingId::Left => self.key_left = key,
            BindingId::Right => self.key_right = key,
            BindingId::StrafeLeft => self.key_strafe_left = key,
            BindingId::StrafeRight => self.key_strafe_right = key,
            BindingId::Fire => self.key_fire = key,
            BindingId::Use => self.key_use = key,
            BindingId::Strafe => self.key_strafe = key,
            BindingId::Speed => self.key_speed = key,
            BindingId::Map => self.key_map = key,
        }
    }
}

// The on-disk (in-blob) record: fixed 64 bytes.
//   0..8   magic "DOOMCFG1"
//   8      version (1)
//   9..20  the 11 key bindings, one byte each
//   20..24 mouse_fire i32 LE
//   24..28 mouse_strafe i32 LE
//   28..32 mouse_forward i32 LE
//   32..36 mouse_sensitivity i32 LE
//   36..40 sfx_volume i32 LE
//   40..44 music_volume i32 LE
//   44..48 screenblocks i32 LE
//   48     show_messages (0/1)
//   49     detail_level
//   50     usegamma
//   51..64 reserved (zero)
pub const CONFIG_RECORD_LEN: usize = 64;
pub const CONFIG_MAGIC: [u8; 8] = *b"DOOMCFG1";
pub const CONFIG_VERSION: u8 = 1;

fn put_i32(out: &mut [u8; CONFIG_RECORD_LEN], off: usize, v: i32) {
    let b = v.to_le_bytes();
    let mut i: usize = 0;
    while i < 4 {
        out[off + i] = b[i];
        i = i + 1;
    }
}

fn get_i32(rec: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([rec[off], rec[off + 1], rec[off + 2], rec[off + 3]])
}

pub fn encode_config(cfg: &Config) -> [u8; CONFIG_RECORD_LEN] {
    let mut out = [0u8; CONFIG_RECORD_LEN];
    let mut i: usize = 0;
    while i < 8 {
        out[i] = CONFIG_MAGIC[i];
        i = i + 1;
    }
    out[8] = CONFIG_VERSION;
    out[9] = cfg.key_up;
    out[10] = cfg.key_down;
    out[11] = cfg.key_left;
    out[12] = cfg.key_right;
    out[13] = cfg.key_strafe_left;
    out[14] = cfg.key_strafe_right;
    out[15] = cfg.key_fire;
    out[16] = cfg.key_use;
    out[17] = cfg.key_strafe;
    out[18] = cfg.key_speed;
    out[19] = cfg.key_map;
    put_i32(&mut out, 20, cfg.mouse_fire);
    put_i32(&mut out, 24, cfg.mouse_strafe);
    put_i32(&mut out, 28, cfg.mouse_forward);
    put_i32(&mut out, 32, cfg.mouse_sensitivity);
    put_i32(&mut out, 36, cfg.sfx_volume);
    put_i32(&mut out, 40, cfg.music_volume);
    put_i32(&mut out, 44, cfg.screenblocks);
    out[48] = if cfg.show_messages { 1 } else { 0 };
    out[49] = cfg.detail_level as u8;
    out[50] = cfg.usegamma as u8;
    out
}

// Decode a record; None when the magic or version does
// not match, or a value is out of range (volumes 0..15,
// sensitivity 0..9, screenblocks 3..11, detail 0..1,
// gamma 0..4). Out-of-range values are a corrupt record,
// not defaults — the caller falls back to defaults.
pub fn decode_config(rec: &[u8]) -> Option<Config> {
    if rec.len() < CONFIG_RECORD_LEN {
        return None;
    }
    let mut i: usize = 0;
    while i < 8 {
        if rec[i] != CONFIG_MAGIC[i] {
            return None;
        }
        i = i + 1;
    }
    if rec[8] != CONFIG_VERSION {
        return None;
    }
    let mouse_sens = get_i32(rec, 32);
    let sfx = get_i32(rec, 36);
    let mus = get_i32(rec, 40);
    let blocks = get_i32(rec, 44);
    if mouse_sens < 0 || mouse_sens > 9 {
        return None;
    }
    if sfx < 0 || sfx > 15 || mus < 0 || mus > 15 {
        return None;
    }
    if blocks < 3 || blocks > 11 {
        return None;
    }
    if rec[49] > 1 || rec[50] > 4 {
        return None;
    }
    Some(Config {
        key_up: rec[9],
        key_down: rec[10],
        key_left: rec[11],
        key_right: rec[12],
        key_strafe_left: rec[13],
        key_strafe_right: rec[14],
        key_fire: rec[15],
        key_use: rec[16],
        key_strafe: rec[17],
        key_speed: rec[18],
        key_map: rec[19],
        mouse_fire: get_i32(rec, 20),
        mouse_strafe: get_i32(rec, 24),
        mouse_forward: get_i32(rec, 28),
        mouse_sensitivity: mouse_sens,
        sfx_volume: sfx,
        music_volume: mus,
        screenblocks: blocks,
        show_messages: rec[48] != 0,
        detail_level: rec[49] as i32,
        usegamma: rec[50] as i32,
    })
}

// A human-readable name for a DOOM key code, for the
// controls menu (letters/digits as themselves, the
// special keys by name). Unknown codes show as "???".
pub fn key_name(key: u8) -> &'static str {
    match key {
        input::KEY_UPARROW => "UP ARROW",
        input::KEY_DOWNARROW => "DOWN ARROW",
        input::KEY_LEFTARROW => "LEFT ARROW",
        input::KEY_RIGHTARROW => "RIGHT ARROW",
        input::KEY_STRAFE_L => "COMMA",
        input::KEY_STRAFE_R => "PERIOD",
        input::KEY_FIRE => "CTRL",
        input::KEY_USE => "SPACE",
        input::KEY_RALT => "ALT",
        input::KEY_RSHIFT => "SHIFT",
        input::KEY_TAB => "TAB",
        input::KEY_ENTER => "ENTER",
        input::KEY_ESCAPE => "ESC",
        b'a' => "A",
        b'b' => "B",
        b'c' => "C",
        b'd' => "D",
        b'e' => "E",
        b'f' => "F",
        b'g' => "G",
        b'h' => "H",
        b'i' => "I",
        b'j' => "J",
        b'k' => "K",
        b'l' => "L",
        b'm' => "M",
        b'n' => "N",
        b'o' => "O",
        b'p' => "P",
        b'q' => "Q",
        b'r' => "R",
        b's' => "S",
        b't' => "T",
        b'u' => "U",
        b'v' => "V",
        b'w' => "W",
        b'x' => "X",
        b'y' => "Y",
        b'z' => "Z",
        b'0' => "0",
        b'1' => "1",
        b'2' => "2",
        b'3' => "3",
        b'4' => "4",
        b'5' => "5",
        b'6' => "6",
        b'7' => "7",
        b'8' => "8",
        b'9' => "9",
        _ => "???",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_vanilla_bindings() {
        let c = Config::defaults();
        assert_eq!(c.key_up, input::KEY_UPARROW);
        assert_eq!(c.key_down, input::KEY_DOWNARROW);
        assert_eq!(c.key_left, input::KEY_LEFTARROW);
        assert_eq!(c.key_right, input::KEY_RIGHTARROW);
        assert_eq!(c.key_strafe_left, input::KEY_STRAFE_L);
        assert_eq!(c.key_strafe_right, input::KEY_STRAFE_R);
        assert_eq!(c.key_fire, input::KEY_FIRE);
        assert_eq!(c.key_use, input::KEY_USE);
        assert_eq!(c.key_strafe, input::KEY_RALT);
        assert_eq!(c.key_speed, input::KEY_RSHIFT);
        assert_eq!(c.key_map, input::KEY_TAB);
        assert_eq!(c.mouse_sensitivity, 5);
        assert_eq!(c.sfx_volume, 8);
        assert_eq!(c.music_volume, 8);
        assert_eq!(c.screenblocks, 10);
        assert!(c.show_messages);
        assert_eq!(c.detail_level, 0);
        assert_eq!(c.usegamma, 0);
    }

    #[test]
    fn config_round_trip() {
        let mut c = Config::defaults();
        c.set_binding(BindingId::Fire, b'f');
        c.set_binding(BindingId::Map, b'm');
        c.mouse_sensitivity = 9;
        c.sfx_volume = 15;
        c.music_volume = 0;
        c.screenblocks = 11;
        c.show_messages = false;
        c.detail_level = 1;
        c.usegamma = 3;
        let rec = encode_config(&c);
        assert_eq!(rec.len(), 64);
        let back = decode_config(&rec).expect("round trip");
        assert_eq!(back.key_fire, b'f');
        assert_eq!(back.key_map, b'm');
        assert_eq!(back.mouse_sensitivity, 9);
        assert_eq!(back.sfx_volume, 15);
        assert_eq!(back.music_volume, 0);
        assert_eq!(back.screenblocks, 11);
        assert!(!back.show_messages);
        assert_eq!(back.detail_level, 1);
        assert_eq!(back.usegamma, 3);
        // Every binding survives.
        let mut i: usize = 0;
        while i < NUM_BINDINGS {
            let id = binding_from_index(i).expect("binding");
            assert_eq!(back.binding(id), c.binding(id));
            i = i + 1;
        }
    }

    #[test]
    fn decode_rejects_bad_magic_version_range() {
        let mut rec = encode_config(&Config::defaults());
        rec[0] = b'X';
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        rec[8] = 9;
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        put_i32(&mut rec, 36, 16);
        assert!(decode_config(&rec).is_none());
        let mut rec = encode_config(&Config::defaults());
        put_i32(&mut rec, 44, 12);
        assert!(decode_config(&rec).is_none());
        assert!(decode_config(&[0u8; 10]).is_none());
    }

    #[test]
    fn binding_labels_cover_all_bindings() {
        assert_eq!(BINDING_LABELS.len(), NUM_BINDINGS);
        let mut i: usize = 0;
        while i < NUM_BINDINGS {
            assert!(binding_from_index(i).is_some());
            assert!(!BINDING_LABELS[i].is_empty());
            i = i + 1;
        }
        assert!(binding_from_index(NUM_BINDINGS).is_none());
    }
}
