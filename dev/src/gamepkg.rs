// LOCAL DEVELOPMENT SHIM ONLY (lives in dev/src/gamepkg.rs, never packed).
// Mirrors the exact GamePKG 0.4.2 native-services `client.rs` + `game_state.rs`
// module injected into `doom/source/src/lib.rs` during `gamepkg build`.

pub struct LaunchSettings {
    pub fullscreen: Option<bool>,
    pub widescreen: Option<bool>,
    pub render_scale: Option<u8>,
    pub antialiasing: Option<u8>,
    pub texture_lod: Option<u8>,
    pub sharpening_percent: Option<u8>,
    pub widescreen_hud: Option<bool>,
    pub menu_hud_scale: Option<u8>,
}

pub fn launch_settings() -> Result<LaunchSettings, i32> {
    Err(-1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputEvent {
    pub device: u64,
    pub timestamp_ns: u64,
    pub kind: u32,
    pub code: u32,
    pub x: f32,
    pub y: f32,
    pub contact: u64,
}

pub fn input_events() -> Result<Vec<InputEvent>, i32> {
    Ok(Vec::new())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: u64,
    pub kind: u32,
}

pub fn grants() -> Result<Vec<Grant>, i32> {
    Err(-1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gamepad {
    pub device: u64,
    pub timestamp_ns: u64,
    pub buttons: u32,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub left_trigger: u16,
    pub right_trigger: u16,
}

pub fn gamepad(_player: u32) -> Result<Gamepad, i32> {
    Err(-1)
}

pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub focused: bool,
    pub closed: bool,
}

pub fn window_state() -> Result<WindowState, i32> {
    Err(-1)
}

pub fn fullscreen(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn cursor_visible(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn cursor_locked(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn monotonic() -> Result<(u64, u64), i32> {
    Err(-1)
}

pub fn wait_until(_deadline: u64, _generation: u64) -> Result<(u64, u64, u32), i32> {
    Err(-1)
}

pub fn diagnostic_bytes(_level: u32, _code: u32, _bytes: &[u8]) -> Result<u64, i32> {
    Ok(0)
}

pub fn file_rom_view(_grant: u64, _start: u64, _length: u64) -> Result<u64, i32> {
    Err(-1)
}

pub fn file_size(_handle: u64) -> Result<u64, i32> {
    Err(-1)
}

pub fn file_open(_grant: u64, _writable: bool, _name: &str) -> Result<u64, i32> {
    Err(-1)
}

pub fn file_read(_handle: u64, _offset: u64, _reply: &mut [u8]) -> Result<usize, i32> {
    Err(-1)
}

pub fn file_write(_handle: u64, _offset: u64, _bytes: &[u8]) -> Result<(), i32> {
    Err(-1)
}

pub fn file_sync(_handle: u64) -> Result<(), i32> {
    Err(-1)
}

pub fn file_resize(_handle: u64, _length: u64) -> Result<(), i32> {
    Err(-1)
}

pub fn file_close(_handle: u64) -> Result<(), i32> {
    Err(-1)
}

pub fn file_exists(_grant: u64, _name: &str) -> Result<bool, i32> {
    Err(-1)
}

pub fn file_replace(_grant: u64, _from: &str, _to: &str, _durable: bool) -> Result<(), i32> {
    Err(-1)
}

#[derive(Clone, Copy, Debug)]
pub struct ImageDraw {
    pub image: u64,
    pub rect: [f32; 4],
    pub linear: bool,
    pub shader: Option<u32>,
}

pub fn image_create(width: u32, height: u32, rgba: &[u8]) -> Result<u64, i32> {
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || (width as usize) * (height as usize) * 4 != rgba.len()
    {
        return Err(-1);
    }
    Ok(1)
}

pub fn image_release(_handle: u64) -> Result<(), i32> {
    Ok(())
}

pub fn present(_clear: u32, _draws: &[ImageDraw]) -> Result<(), i32> {
    Ok(())
}

pub static AUDIO_CAPTURE: std::sync::Mutex<Vec<i16>> = std::sync::Mutex::new(Vec::new());
pub static AUDIO_SUBMITS: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

pub fn audio(samples: &[i16], channels: u32) -> Result<(), i32> {
    if !(channels == 1 || channels == 2)
        || samples.is_empty()
        || samples.len() % (channels as usize) != 0
        || samples.len() > 1600 * (channels as usize)
    {
        return Err(-1);
    }
    if let Ok(mut cap) = AUDIO_CAPTURE.lock() {
        if cap.len() < 60_000_000 {
            cap.extend_from_slice(samples);
        }
        if let Ok(mut n) = AUDIO_SUBMITS.lock() {
            *n = n.wrapping_add(1);
        }
    }
    Ok(())
}

pub fn audio_capture_take() -> (Vec<i16>, u64) {
    let samples = match AUDIO_CAPTURE.lock() {
        Ok(mut cap) => std::mem::take(&mut *cap),
        Err(_) => Vec::new(),
    };
    let submits = match AUDIO_SUBMITS.lock() {
        Ok(mut n) => {
            let v = *n;
            *n = 0;
            v
        }
        Err(_) => 0,
    };
    (samples, submits)
}

// Compile-time SIMD helpers mirroring engines/native-services/client.rs.
pub fn simd_u32x4_add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
        a[3].wrapping_add(b[3]),
    ]
}

pub fn simd_u32x8_add(a: [u32; 8], b: [u32; 8]) -> [u32; 8] {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
        a[3].wrapping_add(b[3]),
        a[4].wrapping_add(b[4]),
        a[5].wrapping_add(b[5]),
        a[6].wrapping_add(b[6]),
        a[7].wrapping_add(b[7]),
    ]
}

pub fn simd_u32x4_shl(v: [u32; 4], bits: u32) -> [u32; 4] {
    let s = bits & 31;
    [v[0] << s, v[1] << s, v[2] << s, v[3] << s]
}

pub fn simd_u32x4_shr(v: [u32; 4], bits: u32) -> [u32; 4] {
    let s = bits & 31;
    [v[0] >> s, v[1] >> s, v[2] >> s, v[3] >> s]
}

pub fn simd_u32x8_shl(v: [u32; 8], bits: u32) -> [u32; 8] {
    let s = bits & 31;
    [
        v[0] << s,
        v[1] << s,
        v[2] << s,
        v[3] << s,
        v[4] << s,
        v[5] << s,
        v[6] << s,
        v[7] << s,
    ]
}

pub fn simd_u32x8_shr(v: [u32; 8], bits: u32) -> [u32; 8] {
    let s = bits & 31;
    [
        v[0] >> s,
        v[1] >> s,
        v[2] >> s,
        v[3] >> s,
        v[4] >> s,
        v[5] >> s,
        v[6] >> s,
        v[7] >> s,
    ]
}

pub fn simd_f32x4_add(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

pub fn simd_f32x4_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

pub fn simd_f32x4_mul_add(a: [f32; 4], b: [f32; 4], c: [f32; 4]) -> [f32; 4] {
    [
        a[0] * b[0] + c[0],
        a[1] * b[1] + c[1],
        a[2] * b[2] + c[2],
        a[3] * b[3] + c[3],
    ]
}

pub fn simd_f32x8_add(a: [f32; 8], b: [f32; 8]) -> [f32; 8] {
    [
        a[0] + b[0],
        a[1] + b[1],
        a[2] + b[2],
        a[3] + b[3],
        a[4] + b[4],
        a[5] + b[5],
        a[6] + b[6],
        a[7] + b[7],
    ]
}

pub fn simd_f32x8_mul(a: [f32; 8], b: [f32; 8]) -> [f32; 8] {
    [
        a[0] * b[0],
        a[1] * b[1],
        a[2] * b[2],
        a[3] * b[3],
        a[4] * b[4],
        a[5] * b[5],
        a[6] * b[6],
        a[7] * b[7],
    ]
}

pub fn simd_f32x8_mul_add(a: [f32; 8], b: [f32; 8], c: [f32; 8]) -> [f32; 8] {
    [
        a[0] * b[0] + c[0],
        a[1] * b[1] + c[1],
        a[2] * b[2] + c[2],
        a[3] * b[3] + c[3],
        a[4] * b[4] + c[4],
        a[5] * b[5] + c[5],
        a[6] * b[6] + c[6],
        a[7] * b[7] + c[7],
    ]
}

pub fn simd_f32x4_dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

pub fn simd_f32x4_sum(v: [f32; 4]) -> f32 {
    v[0] + v[1] + v[2] + v[3]
}

pub fn simd_f32x8_sum(v: [f32; 8]) -> f32 {
    v[0] + v[1] + v[2] + v[3] + v[4] + v[5] + v[6] + v[7]
}

pub fn simd_f32x8_abs(v: [f32; 8]) -> [f32; 8] {
    [
        v[0].abs(),
        v[1].abs(),
        v[2].abs(),
        v[3].abs(),
        v[4].abs(),
        v[5].abs(),
        v[6].abs(),
        v[7].abs(),
    ]
}

pub fn simd_f32x8_max(v: [f32; 8]) -> f32 {
    let mut m = v[0];
    let mut i: usize = 1;
    while i < 8 {
        if v[i] > m {
            m = v[i];
        }
        i = i + 1;
    }
    m
}

pub fn simd_f32x8_dot(a: [f32; 8], b: [f32; 8]) -> f32 {
    a[0] * b[0]
        + a[1] * b[1]
        + a[2] * b[2]
        + a[3] * b[3]
        + a[4] * b[4]
        + a[5] * b[5]
        + a[6] * b[6]
        + a[7] * b[7]
}

pub fn simd_u32x8_wrapping_sum(v: [u32; 8]) -> u32 {
    v[0].wrapping_add(v[1])
        .wrapping_add(v[2])
        .wrapping_add(v[3])
        .wrapping_add(v[4])
        .wrapping_add(v[5])
        .wrapping_add(v[6])
        .wrapping_add(v[7])
}
