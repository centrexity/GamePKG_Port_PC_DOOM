// The vanilla sound system (s_sound.c), reimplemented in
// Rust â€” no C pasted.
//
// SFX: DS* lumps are 11025 Hz 8-bit unsigned samples with an
// 8-byte header (u16 format 3, u16 rate, u32 sample count).
// Eight channels, vanilla steal-lowest-priority allocation,
// distance attenuation and stereo separation from the
// listener (the console player's mobj) exactly as
// S_AdjustSoundParams computes them. Music is the MUS/OPL
// player in s_mus.rs. The mixer renders stereo 48 kHz PCM16
// and submits it through crate::gamepkg::audio_submit_stereo in
// <= 800-frame calls.
//
// Determinism: sound never touches the sim RNG
// (doom.random). Random sound picks (posit1/2/3,
// bgsit1/2, podth1/2/3, bgdth1/2) use this module's own
// fixed-seed LCG, so demo playback and sim_hash are
// unaffected by sound.
//
// Volume: the menu holds 0..15; the internal scale is
// 0..127 (menu * 8, as S_Init takes sfxVolume * 8).

use crate::d_iwad::GameMode;
use crate::fixed::{FRACUNIT};
use crate::r_bsp::point_to_angle2;
use crate::s_mus::MusicPlayer;
use crate::sounds::{MusicId, SfxId, MUSIC_NAMES, NUMMUSIC, NUMSFX, SFX_INFO};
use crate::tables::{ANGLETOFINESHIFT, FINESINE};
use crate::wad::Wad;

pub const SFX_SAMPLE_RATE: u32 = 11025;
pub const MIX_SAMPLE_RATE: u32 = 48000;
pub const SFX_CHANNELS: usize = 8;
pub const TIC_FRAMES_NUM: u32 = 48000;
pub const TIC_FRAMES_DEN: u32 = 35;

// S_AdjustSoundParams constants (s_sound.c).
pub const S_CLIPPING_DIST: i32 = 1200 * FRACUNIT;
pub const S_CLOSE_DIST: i32 = 200 * FRACUNIT;
pub const S_ATTENUATOR: i32 = (S_CLIPPING_DIST - S_CLOSE_DIST) >> 16;
pub const S_STEREO_SWING: i32 = 96 * FRACUNIT;
pub const NORM_PITCH: i32 = 128;
pub const NORM_SEP: i32 = 128;

const MAX_LOG: usize = 8192;

pub struct SfxChannel {
    pub active: bool,
    pub sfx: SfxId,
    pub origin_mobj: Option<usize>,
    pub origin_sector: Option<usize>,
    pub pos_x: i32,
    pub pos_y: i32,
    pub pos: u32,
    pub step: u32,
    pub volume: i32,
    pub sep: i32,
    pub pitch: i32,
}

impl SfxChannel {
    pub fn new() -> SfxChannel {
        SfxChannel {
            active: false,
            sfx: SfxId::NONE,
            origin_mobj: None,
            origin_sector: None,
            pos_x: 0,
            pos_y: 0,
            pos: 0,
            step: 0,
            volume: 0,
            sep: NORM_SEP,
            pitch: NORM_PITCH,
        }
    }
}

impl Clone for SfxChannel {
    fn clone(&self) -> SfxChannel {
        *self
    }
}

impl Copy for SfxChannel {}

pub struct SoundSystem {
    // Internal volumes, 0..127.
    pub sfx_volume: i32,
    pub music_volume: i32,
    pub channels: [SfxChannel; SFX_CHANNELS],
    // Decoded SFX sample data (8-bit unsigned, header
    // stripped), indexed by SfxId; None means not loaded.
    pub cache: Vec<Option<Vec<u8>>>,
    pub cache_rate: [u32; NUMSFX],
    // Sound-local RNG (never the sim RNG).
    pub rng: u32,
    // Evidence counters.
    pub started: [u32; NUMSFX],
    pub started_total: u64,
    pub log: Vec<(u32, u8)>,
    pub music: MusicPlayer,
    pub music_id: MusicId,
    pub music_has_song: bool,
    // Mix framing / stats.
    pub sample_accum: u32,
    pub frames_rendered: u64,
    pub peak: i16,
    pub sum_sq: u64,
    pub samples_rendered: u64,
    pub non_silent_frames: u64,
    pub music_scratch: Vec<f32>,
}

impl SoundSystem {
    pub fn new() -> SoundSystem {
        let mut cache: Vec<Option<Vec<u8>>> = Vec::new();
        let mut i: usize = 0;
        while i < NUMSFX {
            cache.push(None);
            i = i + 1;
        }
        let mut music_scratch: Vec<f32> = Vec::new();
        music_scratch.resize(2048, 0.0f32);
        SoundSystem {
            sfx_volume: 64,
            music_volume: 64,
            channels: [
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
                SfxChannel::new(),
            ],
            cache: cache,
            cache_rate: [SFX_SAMPLE_RATE; NUMSFX],
            rng: 0x12345678,
            started: [0u32; NUMSFX],
            started_total: 0,
            log: Vec::new(),
            music: MusicPlayer::new(),
            music_id: MusicId::NONE,
            music_has_song: false,
            sample_accum: 0,
            frames_rendered: 0,
            peak: 0,
            sum_sq: 0,
            samples_rendered: 0,
            non_silent_frames: 0,
            music_scratch: music_scratch,
        }
    }

    // Sound-local deterministic random byte.
    pub fn next_sound_random(&mut self) -> u8 {
        self.rng = self
            .rng
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        (self.rng >> 24) as u8
    }

    pub fn set_sfx_volume(&mut self, volume: i32) {
        let mut v = volume;
        if v < 0 {
            v = 0;
        }
        if v > 127 {
            v = 127;
        }
        self.sfx_volume = v;
    }

    pub fn set_music_volume(&mut self, volume: i32) {
        let mut v = volume;
        if v < 0 {
            v = 0;
        }
        if v > 127 {
            v = 127;
        }
        self.music_volume = v;
        self.music.set_music_volume(v);
    }

    // Load (and cache) one SFX lump: "DS" + name. Linked
    // sounds load their link's lump.
    pub fn load_sfx(&mut self, wad: &Wad, sfx: SfxId) -> bool {
        let idx = sfx.as_usize();
        if self.cache[idx].is_some() {
            return true;
        }
        let info = &SFX_INFO[idx];
        let play = match info.link {
            Some(l) => l,
            None => sfx,
        };
        let play_idx = play.as_usize();
        if self.cache[play_idx].is_some() {
            self.cache[idx] = self.cache[play_idx].clone();
            self.cache_rate[idx] = self.cache_rate[play_idx];
            return true;
        }
        let name = SFX_INFO[play_idx].name;
        let mut lump_name = [0u8; 8];
        lump_name[0] = b'D';
        lump_name[1] = b'S';
        let nb = name.as_bytes();
        let mut i: usize = 0;
        while i < nb.len() && i + 2 < 8 {
            lump_name[i + 2] = nb[i];
            i = i + 1;
        }
        let lump = match wad.find(&lump_name) {
            Some(l) => l,
            None => return false,
        };
        let data = wad.lump_data(lump);
        if data.len() < 8 {
            return false;
        }
        let format = (data[0] as u16) | ((data[1] as u16) << 8);
        if format != 3 {
            return false;
        }
        let rate = (data[2] as u32) | ((data[3] as u32) << 8);
        let count = (data[4] as u32)
            | ((data[5] as u32) << 8)
            | ((data[6] as u32) << 16)
            | ((data[7] as u32) << 24);
        let mut n = count as usize;
        if n > data.len() - 8 {
            n = data.len() - 8;
        }
        let mut samples: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < n {
            samples.push(data[8 + i]);
            i = i + 1;
        }
        if rate != 0 {
            self.cache_rate[play_idx] = rate;
        }
        self.cache[play_idx] = Some(samples);
        if play_idx != idx {
            self.cache[idx] = self.cache[play_idx].clone();
            self.cache_rate[idx] = self.cache_rate[play_idx];
        }
        true
    }

    fn stop_channel(&mut self, cnum: usize) {
        if cnum < SFX_CHANNELS {
            self.channels[cnum].active = false;
            self.channels[cnum].sfx = SfxId::NONE;
        }
    }

    pub fn stop_sound(&mut self, origin: Option<usize>) {
        let mut cnum: usize = 0;
        while cnum < SFX_CHANNELS {
            if self.channels[cnum].active && self.channels[cnum].origin_mobj == origin {
                self.stop_channel(cnum);
                break;
            }
            cnum = cnum + 1;
        }
    }

    pub fn stop_all_sounds(&mut self) {
        let mut cnum: usize = 0;
        while cnum < SFX_CHANNELS {
            if self.channels[cnum].active {
                self.stop_channel(cnum);
            }
            cnum = cnum + 1;
        }
    }

    // S_GetChannel (s_sound.c): a free channel, the same
    // origin's channel (stopped first), else the first
    // channel with priority >= the new sound's (steal the
    // lowest-priority sound); -1 when nothing can be stolen.
    fn get_channel(&mut self, origin_mobj: Option<usize>, origin_sector: Option<usize>, priority: i32) -> i32 {
        let mut cnum: usize = 0;
        while cnum < SFX_CHANNELS {
            if !self.channels[cnum].active {
                break;
            } else if origin_mobj.is_some()
                && self.channels[cnum].origin_mobj == origin_mobj
            {
                self.stop_channel(cnum);
                break;
            } else if origin_sector.is_some()
                && self.channels[cnum].origin_sector == origin_sector
            {
                self.stop_channel(cnum);
                break;
            }
            cnum = cnum + 1;
        }
        if cnum == SFX_CHANNELS {
            let mut c: usize = 0;
            while c < SFX_CHANNELS {
                if SFX_INFO[self.channels[c].sfx.as_usize()].priority >= priority {
                    break;
                }
                c = c + 1;
            }
            if c == SFX_CHANNELS {
                return -1;
            }
            self.stop_channel(c);
            cnum = c;
        }
        cnum as i32
    }

    // S_AdjustSoundParams (s_sound.c). Returns false when
    // the sound is inaudible at the listener; otherwise
    // writes the adjusted volume (0..127) and separation
    // (0..255).
    pub fn adjust_sound_params(
        listener_x: i32,
        listener_y: i32,
        listener_angle: u32,
        source_x: i32,
        source_y: i32,
        gamemap: i32,
        snd_sfx_volume: i32,
        vol: &mut i32,
        sep: &mut i32,
    ) -> bool {
        let adx = (listener_x - source_x).abs();
        let ady = (listener_y - source_y).abs();
        let mut approx_dist = adx + ady - ((if adx < ady { adx } else { ady }) >> 1);
        if gamemap != 8 && approx_dist > S_CLIPPING_DIST {
            return false;
        }
        let angle = point_to_angle2(listener_x, listener_y, source_x, source_y);
        let rel: u32 = if angle > listener_angle {
            angle - listener_angle
        } else {
            angle.wrapping_add(0xffffffffu32.wrapping_sub(listener_angle))
        };
        let fine = (rel >> ANGLETOFINESHIFT) as usize & 8191;
        // sep = 128 - (FixedMul(96*FRACUNIT, finesine) >> 16).
        let sine = FINESINE[fine] as i64;
        let swing = (S_STEREO_SWING as i64 * sine) >> 16;
        *sep = 128 - ((swing >> 16) as i32);
        if approx_dist < S_CLOSE_DIST {
            *vol = snd_sfx_volume;
        } else if gamemap == 8 {
            if approx_dist > S_CLIPPING_DIST {
                approx_dist = S_CLIPPING_DIST;
            }
            *vol = 15
                + ((snd_sfx_volume - 15) * ((S_CLIPPING_DIST - approx_dist) >> 16))
                    / S_ATTENUATOR;
        } else {
            *vol = (snd_sfx_volume * ((S_CLIPPING_DIST - approx_dist) >> 16)) / S_ATTENUATOR;
        }
        *vol > 0
    }

    // The channel-allocation half of S_StartSound, once the
    // listener/origin positions and the volume/separation
    // are known. origin_pos is None for a NULL origin (full
    // volume, centred).
    pub fn start_sound_at(
        &mut self,
        wad: &Wad,
        tic: u32,
        listener: Option<(i32, i32, u32)>,
        gamemap: i32,
        origin_mobj: Option<usize>,
        origin_sector: Option<usize>,
        origin_pos: Option<(i32, i32)>,
        sfx: SfxId,
    ) {
        if sfx == SfxId::NONE {
            return;
        }
        let info = &SFX_INFO[sfx.as_usize()];
        let mut volume = self.sfx_volume;
        let mut pitch = NORM_PITCH;
        let play_sfx: SfxId;
        if let Some(link) = info.link {
            volume = volume + info.link_volume;
            if volume < 1 {
                return;
            }
            if volume > self.sfx_volume {
                volume = self.sfx_volume;
            }
            pitch = info.link_pitch;
            play_sfx = link;
        } else {
            play_sfx = sfx;
        }
        let mut sep = NORM_SEP;
        if let Some((ox, oy)) = origin_pos {
            if let Some((lx, ly, la)) = listener {
                // The console player's own sounds are full
                // volume; S_StartSound skips the adjustment
                // when the origin IS the player's mobj, which
                // the caller signals by passing origin_pos
                // None for the player. Any other origin goes
                // through the distance check.
                let mut vol = volume;
                let mut s = sep;
                let audible = SoundSystem::adjust_sound_params(
                    lx, ly, la, ox, oy, gamemap, volume, &mut vol, &mut s,
                );
                if ox == lx && oy == ly {
                    s = NORM_SEP;
                }
                if !audible {
                    return;
                }
                volume = vol;
                sep = s;
            }
        }
        // Kill the old sound from this origin first.
        if origin_mobj.is_some() {
            self.stop_sound(origin_mobj);
        }
        let priority = SFX_INFO[play_sfx.as_usize()].priority;
        let cnum = self.get_channel(origin_mobj, origin_sector, priority);
        if cnum < 0 {
            return;
        }
        if !self.load_sfx(wad, play_sfx) {
            return;
        }
        let rate = self.cache_rate[play_sfx.as_usize()] as u64;
        // Source samples per output frame, 16.16 fixed.
        let step = ((rate * (pitch as u64) * 65536) / (128 * (MIX_SAMPLE_RATE as u64))) as u32;
        let c = cnum as usize;
        self.channels[c].active = true;
        self.channels[c].sfx = play_sfx;
        self.channels[c].origin_mobj = origin_mobj;
        self.channels[c].origin_sector = origin_sector;
        if let Some((ox, oy)) = origin_pos {
            self.channels[c].pos_x = ox;
            self.channels[c].pos_y = oy;
        }
        self.channels[c].pos = 0;
        self.channels[c].step = step;
        self.channels[c].volume = volume;
        self.channels[c].sep = sep;
        self.channels[c].pitch = pitch;
        let n = play_sfx.as_usize();
        self.started[n] = self.started[n] + 1;
        self.started_total = self.started_total + 1;
        if self.log.len() < MAX_LOG {
            self.log.push((tic, n as u8));
        }
    }

    pub fn inject_sfx(&mut self, sfx: SfxId, data: Vec<u8>) {
        let idx = sfx.as_usize();
        self.cache_rate[idx] = SFX_SAMPLE_RATE;
        self.cache[idx] = Some(data);
    }

    // Mix frames of audio (SFX + music) into interleaved stereo i16 in out
    // (length >= frames * 2) using GamePKG's 8-wide SIMD f32 helpers
    // (AVX2/SSE2/NEON/generic depending on build target).
    pub fn render_tic(&mut self, frames: usize, out: &mut [i16]) {
        let mut mframes = frames;
        if mframes > self.music_scratch.len() {
            mframes = self.music_scratch.len();
        }
        self.music.render_music(&mut self.music_scratch, mframes);
        // Music volume is already applied to OPL2 carrier Total Level
        // registers in s_mus::set_music_volume; avoid double attenuation here.
        let music_scale = if self.music_volume <= 0 {
            0.0f32
        } else {
            32767.0f32
        };
        let music_scale_v = [music_scale; 8];

        // Hoist active channels and per-channel gain vectors once per tic
        // (eliminates per-8-sample float divisions and idle-channel checks).
        let mut active_chs = [0usize; SFX_CHANNELS];
        let mut ch_lg = [[0.0f32; 8]; SFX_CHANNELS];
        let mut ch_rg = [[0.0f32; 8]; SFX_CHANNELS];
        let mut num_active: usize = 0;
        let mut c: usize = 0;
        while c < SFX_CHANNELS {
            if self.channels[c].active {
                let sep = self.channels[c].sep;
                let lg = if 255 - sep > 127 { 127 } else { 255 - sep };
                let rg = if sep > 127 { 127 } else { sep };
                let vol_scale = (256.0f32 * (self.channels[c].volume as f32)) / 127.0f32;
                ch_lg[num_active] = [(vol_scale * (lg as f32)) / 127.0f32; 8];
                ch_rg[num_active] = [(vol_scale * (rg as f32)) / 127.0f32; 8];
                active_chs[num_active] = c;
                num_active = num_active + 1;
            }
            c = c + 1;
        }

        let mut f: usize = 0;
        while f + 8 <= frames {
            let mv = [
                self.music_scratch[f],
                self.music_scratch[f + 1],
                self.music_scratch[f + 2],
                self.music_scratch[f + 3],
                self.music_scratch[f + 4],
                self.music_scratch[f + 5],
                self.music_scratch[f + 6],
                self.music_scratch[f + 7],
            ];
            let m8 = crate::gamepkg::simd_f32x8_mul(mv, music_scale_v);
            let mut mix_l = m8;
            let mut mix_r = m8;
            let mut ai: usize = 0;
            while ai < num_active {
                let c = active_chs[ai];
                if self.channels[c].active {
                    let sfx_idx = self.channels[c].sfx.as_usize();
                    let step = self.channels[c].step;
                    let mut pos = self.channels[c].pos;
                    let mut s8 = [0.0f32; 8];
                    let mut ended = false;
                    match &self.cache[sfx_idx] {
                        None => {
                            ended = true;
                        }
                        Some(d) => {
                            let dlen = d.len();
                            let mut k: usize = 0;
                            while k < 8 {
                                let p = (pos >> 16) as usize;
                                if p >= dlen {
                                    ended = true;
                                    break;
                                }
                                s8[k] = ((d[p] as i32) - 128) as f32;
                                pos = pos.wrapping_add(step);
                                k = k + 1;
                            }
                        }
                    }
                    mix_l = crate::gamepkg::simd_f32x8_mul_add(s8, ch_lg[ai], mix_l);
                    mix_r = crate::gamepkg::simd_f32x8_mul_add(s8, ch_rg[ai], mix_r);
                    if ended {
                        self.channels[c].active = false;
                        self.channels[c].sfx = SfxId::NONE;
                    } else {
                        self.channels[c].pos = pos;
                    }
                }
                ai = ai + 1;
            }
            let mut cl = [0.0f32; 8];
            let mut cr = [0.0f32; 8];
            let dst = &mut out[f * 2..f * 2 + 16];
            let mut k: usize = 0;
            while k < 8 {
                let mut left = mix_l[k] as i32;
                let mut right = mix_r[k] as i32;
                if left > 32767 {
                    left = 32767;
                } else if left < -32768 {
                    left = -32768;
                }
                if right > 32767 {
                    right = 32767;
                } else if right < -32768 {
                    right = -32768;
                }
                dst[k * 2] = left as i16;
                dst[k * 2 + 1] = right as i16;
                cl[k] = left as f32;
                cr[k] = right as f32;
                if left != 0 || right != 0 {
                    self.non_silent_frames = self.non_silent_frames + 1;
                }
                k = k + 1;
            }
            let peak_l = crate::gamepkg::simd_f32x8_max(crate::gamepkg::simd_f32x8_abs(cl)) as i32;
            let peak_r = crate::gamepkg::simd_f32x8_max(crate::gamepkg::simd_f32x8_abs(cr)) as i32;
            let pmax = if peak_l > peak_r { peak_l } else { peak_r };
            let p16 = if pmax > 32767 { 32767i16 } else { pmax as i16 };
            if p16 > self.peak {
                self.peak = p16;
            }
            let e_l = crate::gamepkg::simd_f32x8_dot(cl, cl) as u64;
            let e_r = crate::gamepkg::simd_f32x8_dot(cr, cr) as u64;
            self.sum_sq = self.sum_sq + e_l + e_r;
            self.samples_rendered = self.samples_rendered + 16;
            f = f + 8;
        }
        while f < frames {
            let mut left: f32 = 0.0;
            let mut right: f32 = 0.0;
            let mv = self.music_scratch[f];
            if mv != 0.0 {
                let mut m = mv * music_scale;
                if m > 32767.0 {
                    m = 32767.0;
                } else if m < -32768.0 {
                    m = -32768.0;
                }
                left = m;
                right = m;
            }
            let mut c: usize = 0;
            while c < SFX_CHANNELS {
                if self.channels[c].active {
                    let sfx_idx = self.channels[c].sfx.as_usize();
                    let pos = (self.channels[c].pos >> 16) as usize;
                    let sample_opt = match &self.cache[sfx_idx] {
                        Some(d) => {
                            if pos < d.len() {
                                Some(d[pos] as i32)
                            } else {
                                None
                            }
                        }
                        None => None,
                    };
                    match sample_opt {
                        None => {
                            self.channels[c].active = false;
                            self.channels[c].sfx = SfxId::NONE;
                        }
                        Some(sample) => {
                            let sep = self.channels[c].sep;
                            let lg = if 255 - sep > 127 { 127 } else { 255 - sep };
                            let rg = if sep > 127 { 127 } else { sep };
                            let v = ((sample - 128) as f32)
                                * (256.0f32 * (self.channels[c].volume as f32) / 127.0f32);
                            left = left + (v * (lg as f32)) / 127.0f32;
                            right = right + (v * (rg as f32)) / 127.0f32;
                            self.channels[c].pos =
                                self.channels[c].pos.wrapping_add(self.channels[c].step);
                        }
                    }
                }
                c = c + 1;
            }
            let mut li = left as i32;
            let mut ri = right as i32;
            if li > 32767 {
                li = 32767;
            } else if li < -32768 {
                li = -32768;
            }
            if ri > 32767 {
                ri = 32767;
            } else if ri < -32768 {
                ri = -32768;
            }
            out[f * 2] = li as i16;
            out[f * 2 + 1] = ri as i16;
            let a0 = if li < 0 { -li } else { li };
            let a1 = if ri < 0 { -ri } else { ri };
            let p = if a0 > a1 { a0 } else { a1 };
            if (p as i16) > self.peak {
                self.peak = p as i16;
            }
            self.sum_sq = self.sum_sq
                + (li as i64 * li as i64) as u64
                + (ri as i64 * ri as i64) as u64;
            self.samples_rendered = self.samples_rendered + 2;
            if li != 0 || ri != 0 {
                self.non_silent_frames = self.non_silent_frames + 1;
            }
            f = f + 1;
        }
        self.frames_rendered = self.frames_rendered + (frames as u64);
    }

    pub fn rms(&self) -> f32 {
        if self.samples_rendered == 0 {
            return 0.0;
        }
        ((self.sum_sq as f64 / self.samples_rendered as f64).sqrt()) as f32
    }
}

// Doom-side sound methods (impl Doom lives in several
// files; these are the s_sound.c entry points).
use crate::doom::Doom;

impl Doom {
    // Listener position: the console player's mobj, or None
    // when there is no player mobj (title screen).
    fn sound_listener(&self) -> Option<(i32, i32, u32)> {
        let cp = self.game.console_player;
        let mo = self.game.players[cp].mo?;
        if mo >= self.level.mobjs.len() {
            return None;
        }
        let m = &self.level.mobjs[mo];
        Some((m.x, m.y, m.angle))
    }

    // S_StartSound(origin, sfx): origin is a mobj index, or
    // None for a full-volume sound. The player's own mobj
    // bypasses distance attenuation (vanilla checks
    // origin != players[consoleplayer].mo).
    pub fn s_start_sound(&mut self, origin: Option<usize>, sfx: SfxId) {
        let listener = self.sound_listener();
        let gamemap = self.game.map;
        let tic = self.tic;
        let is_player = match (origin, listener) {
            (Some(o), Some(_)) => {
                let cp = self.game.console_player;
                self.game.players[cp].mo == Some(o)
            }
            _ => false,
        };
        let origin_pos: Option<(i32, i32)> = if is_player {
            None
        } else {
            match origin {
                Some(o) if o < self.level.mobjs.len() => {
                    let m = &self.level.mobjs[o];
                    Some((m.x, m.y))
                }
                _ => None,
            }
        };
        // A NULL origin also passes no position (full volume).
        let pos = if origin.is_none() { None } else { origin_pos };
        let wad = &self.wad;
        self.sound
            .start_sound_at(wad, tic, listener, gamemap, origin, None, pos, sfx);
    }

    // S_StartSound from a sector sound origin (doors,
    // floors, plats, switches): the sector's centre, as the
    // C soundorg mobj sits at the sector centre. The centre
    // is the midpoint of the sector's vertex bounding box
    // in map coordinates â€” NOT the stored blockbox, which
    // the guest keeps in blockmap block units (p_setup.rs)
    // and would put the origin near (0, 0), silencing
    // every sector sound by distance.
    pub fn s_start_sound_sector(&mut self, sector: usize, sfx: SfxId) {
        if sector >= self.level.sectors.len() {
            return;
        }
        let mut min_x = i32::MAX;
        let mut max_x = i32::MIN;
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        let mut found = false;
        let lines = self.level.sectors[sector].lines.clone();
        for line_idx in lines {
            if line_idx >= self.level.lines.len() {
                continue;
            }
            let line = &self.level.lines[line_idx];
            let mut vi = 0;
            while vi < 2 {
                let v = if vi == 0 { line.v1 } else { line.v2 };
                if v < self.level.vertexes.len() {
                    let vx = self.level.vertexes[v].x;
                    let vy = self.level.vertexes[v].y;
                    if vx < min_x {
                        min_x = vx;
                    }
                    if vx > max_x {
                        max_x = vx;
                    }
                    if vy < min_y {
                        min_y = vy;
                    }
                    if vy > max_y {
                        max_y = vy;
                    }
                    found = true;
                }
                vi = vi + 1;
            }
        }
        // No vertices (cannot happen for a real map):
        // full volume rather than silence.
        let pos = if found {
            let cx = ((min_x as i64 + max_x as i64) / 2) as i32;
            let cy = ((min_y as i64 + max_y as i64) / 2) as i32;
            Some((cx, cy))
        } else {
            None
        };
        let listener = self.sound_listener();
        let gamemap = self.game.map;
        let tic = self.tic;
        let wad = &self.wad;
        self.sound.start_sound_at(
            wad,
            tic,
            listener,
            gamemap,
            None,
            Some(sector),
            pos,
            sfx,
        );
    }

    // S_StopSound(origin).
    pub fn s_stop_sound(&mut self, origin: Option<usize>) {
        self.sound.stop_sound(origin);
    }

    // S_SetSfxVolume / S_SetMusicVolume (menu 0..15 scale
    // is converted by the caller, as in d_main.c).
    pub fn set_sfx_volume(&mut self, volume_127: i32) {
        self.sound.set_sfx_volume(volume_127);
    }

    pub fn set_music_volume(&mut self, volume_127: i32) {
        self.sound.set_music_volume(volume_127);
    }

    // The WAD index of the D_<name> MUS lump, if present
    // (s_sound.c builds the same "d_<name>" name and looks
    // it up with W_GetNumForName). Factored out so tests
    // can pin the missing-lump decision without triggering
    // the I_Error abort (cargo test --release builds with
    // panic=abort, so a test that asked for a missing
    // track would abort the whole test binary).
    pub fn music_lump(&self, name: &str) -> Option<usize> {
        let mut lump_name = [0u8; 8];
        lump_name[0] = b'D';
        lump_name[1] = b'_';
        let nb = name.as_bytes();
        let mut i: usize = 0;
        while i < nb.len() && i + 2 < 8 {
            lump_name[i + 2] = nb[i];
            i = i + 1;
        }
        self.wad.find(&lump_name)
    }

    // S_ChangeMusic(musicnum, looping): load the GENMIDI
    // table once, then the D_<name> MUS lump (intro plays
    // introa for the OPL device, as in s_sound.c). If the
    // lump is absent, vanilla I_Errors (W_GetNumForName,
    // w_wad.c) â€” the guest aborts the same way
    // (crate::doom::i_error) with the vanilla message.
    pub fn s_change_music(&mut self, id: MusicId, looping: bool) {
        if id == MusicId::NONE {
            return;
        }
        if self.sound.music_has_song && self.sound.music_id == id && self.sound.music.playing {
            return;
        }
        let mut name = MUSIC_NAMES[id.as_usize()];
        if id == MusicId::INTRO {
            name = "introa";
        }
        // GENMIDI first.
        if !self.sound.music.loaded {
            if let Some(idx) = self.wad.find_str("GENMIDI") {
                let data = self.wad.lump_data(idx);
                let mut lump: Vec<u8> = Vec::new();
                let mut i: usize = 0;
                while i < data.len() {
                    lump.push(data[i]);
                    i = i + 1;
                }
                self.sound.music.load_genmidi(&lump);
            }
        }
        let mus_idx = match self.music_lump(name) {
            Some(l) => l,
            None => {
                // Vanilla's message is "W_GetNumForName:
                // d_<name> not found!" (namebuf is built as
                // "d_%s" in S_ChangeMusic). Built by hand â€”
                // no format! macro in the guest.
                let mut buf = [0u8; 40];
                let head = b"W_GetNumForName: d_";
                let mut k: usize = 0;
                while k < head.len() {
                    buf[k] = head[k];
                    k = k + 1;
                }
                let nb = name.as_bytes();
                let mut j: usize = 0;
                while j < nb.len() {
                    buf[k] = nb[j];
                    k = k + 1;
                    j = j + 1;
                }
                let tail = b" not found!";
                let mut j: usize = 0;
                while j < tail.len() {
                    buf[k] = tail[j];
                    k = k + 1;
                    j = j + 1;
                }
                crate::doom::i_error(
                    core::str::from_utf8(&buf[..k])
                        .unwrap_or("W_GetNumForName: ? not found!"),
                );
            }
        };
        let data = self.wad.lump_data(mus_idx);
        let mut mus: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < data.len() {
            mus.push(data[i]);
            i = i + 1;
        }
        if self.sound.music.start_song(&mus, looping) {
            self.sound.music_id = id;
            self.sound.music_has_song = true;
        } else {
            self.sound.music_has_song = false;
        }
    }

    pub fn s_start_music(&mut self, id: MusicId) {
        self.s_change_music(id, false);
    }

    // S_Start (s_sound.c): kill all playing sounds and
    // start the level music.
    pub fn s_start_level_music(&mut self) {
        self.sound.stop_all_sounds();
        let mnum: usize = if self.identity.mode == GameMode::COMMERCIAL {
            // mus_runnin (33) + gamemap - 1.
            33 + (self.game.map as usize) - 1
        } else if self.game.episode < 4 {
            1 + ((self.game.episode - 1) as usize) * 9 + (self.game.map as usize) - 1
        } else {
            let spmus: [usize; 9] = [22, 20, 21, 5, 16, 13, 15, 14, 9];
            let m = (self.game.map as usize) - 1;
            if m < 9 {
                spmus[m]
            } else {
                1
            }
        };
        if mnum < NUMMUSIC {
            self.s_change_music(MusicId::from_usize(mnum), true);
        }
    }

    // Stop all sounds and the music (level exit / title).
    pub fn s_stop_level_sound(&mut self) {
        self.sound.stop_all_sounds();
        self.sound.music.stop_music();
        self.sound.music_has_song = false;
    }

    // Per-tic sound update (S_UpdateSounds + the mix): sync
    // the volumes from the menu, refresh every playing
    // channel's volume/separation from the current listener
    // and origin positions, render one tic of audio and
    // submit it in <= 800-frame calls.
    pub fn sound_tick(&mut self) {
        self.sound
            .set_sfx_volume(self.menu.sfx_volume * 8);
        self.sound
            .set_music_volume(self.menu.music_volume * 8);
        self.sound.music.paused = self.game.paused;
        // S_UpdateSounds: re-check each live channel.
        let listener = self.sound_listener();
        let gamemap = self.game.map;
        let snd_vol = self.sound.sfx_volume;
        let mut c: usize = 0;
        while c < SFX_CHANNELS {
            if self.sound.channels[c].active {
                let origin_mobj = self.sound.channels[c].origin_mobj;
                let origin_sector = self.sound.channels[c].origin_sector;
                let mut stop = false;
                let mut pos: Option<(i32, i32)> = None;
                if let Some(o) = origin_mobj {
                    if o >= self.level.mobjs.len() || self.level.mobjs[o].removed {
                        stop = true;
                    } else {
                        let m = &self.level.mobjs[o];
                        pos = Some((m.x, m.y));
                        self.sound.channels[c].pos_x = m.x;
                        self.sound.channels[c].pos_y = m.y;
                    }
                } else if origin_sector.is_some() {
                    pos = Some((
                        self.sound.channels[c].pos_x,
                        self.sound.channels[c].pos_y,
                    ));
                }
                if stop {
                    self.sound.channels[c].active = false;
                    self.sound.channels[c].sfx = SfxId::NONE;
                } else if let Some((ox, oy)) = pos {
                    if let Some((lx, ly, la)) = listener {
                        let is_player = match origin_mobj {
                            Some(o) => {
                                let cp = self.game.console_player;
                                self.game.players[cp].mo == Some(o)
                            }
                            None => false,
                        };
                        if !is_player {
                            let mut vol = snd_vol;
                            let mut sep = NORM_SEP;
                            let audible = SoundSystem::adjust_sound_params(
                                lx, ly, la, ox, oy, gamemap, snd_vol, &mut vol, &mut sep,
                            );
                            if ox == lx && oy == ly {
                                sep = NORM_SEP;
                            }
                            if !audible {
                                self.sound.channels[c].active = false;
                                self.sound.channels[c].sfx = SfxId::NONE;
                            } else {
                                self.sound.channels[c].volume = vol;
                                self.sound.channels[c].sep = sep;
                            }
                        }
                    }
                }
            }
            c = c + 1;
        }
        // One tic of audio: 48000/35 frames, fractional
        // accumulation so the long-run rate is exact.
        self.sound.sample_accum = self.sound.sample_accum + TIC_FRAMES_NUM;
        let frames = (self.sound.sample_accum / TIC_FRAMES_DEN) as usize;
        self.sound.sample_accum = self.sound.sample_accum % TIC_FRAMES_DEN;
        if frames == 0 {
            return;
        }
        let mut out = [0i16; 2800];
        self.sound.render_tic(frames, &mut out);
        let mut sent: usize = 0;
        while sent < frames {
            let mut chunk = 800;
            if frames - sent < chunk {
                chunk = frames - sent;
            }
            let _ = crate::gamepkg::audio(&out[sent * 2..(sent + chunk) * 2], 2);
            sent = sent + chunk;
        }
    }
}
