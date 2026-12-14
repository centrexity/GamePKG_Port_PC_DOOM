// MUS music sequencer + GENMIDI instruments (music_opl.c /
// mus2mid.c behaviour, reimplemented in Rust — no C pasted).
//
// The sequencer reads a MUS lump directly (no MIDI file in
// between): it applies the mus2mid conversion rules — MUS
// channel 15 is percussion (MIDI channel 9), other MUS
// channels are allocated MIDI channels in first-use order
// skipping 9, controller numbers map through controller_map,
// pitch-wheel bytes become a bend of (byte >> 1) - 64 — and
// drives the OPL chip (opl.rs) with the same voice
// allocation, instrument loading and volume math as the
// reference (doom 1.9 driver: 9 OPL2 voices, double-voice
// instruments take two, ReplaceExistingVoice steals the
// second voice or the highest channel first).
//
// Timing: MUS ticks run at 140 Hz (the MIDI default of
// 500,000 us per beat over a 70-tick-per-beat division, as
// the reference sets for converted MUS files). One MUS tick
// is 48000/140 output samples. The song loops with a 5 ms
// gap, as the reference restarts a finished looping track
// 5 ms after its end.
//
// Fidelity notes: the GENMIDI instrument data comes from
// the WAD's GENMIDI lump at runtime (nothing is bundled);
// tempo meta events cannot occur in MUS data, so the tempo
// is fixed; pan is stored but has no effect in OPL2 mode
// (the reference only applies it in OPL3 mode).

use crate::opl::{Opl, OPL_NUM_CHANNELS};
use crate::opl_tables::VOLUME_MAPPING_TABLE;

pub const MUS_TICKS_PER_SECOND: u32 = 140;
pub const GENMIDI_NUM_INSTRS: usize = 128;
pub const GENMIDI_NUM_PERCUSSION: usize = 47;
pub const GENMIDI_HEADER: &[u8; 8] = b"#OPL_II#";
pub const GENMIDI_LUMP_LEN: usize = 11908;
pub const MAX_MUS_EVENTS: usize = 65536;

// MUS controller number -> MIDI controller (mus2mid.c).
const CONTROLLER_MAP: [u8; 15] = [
    0x00, 0x20, 0x01, 0x07, 0x0a, 0x0b, 0x5b, 0x5d, 0x40, 0x43, 0x78, 0x7b, 0x7e,
    0x7f, 0x79,
];

const MIDI_CTRL_VOLUME: u8 = 0x07;
const MIDI_CTRL_PAN: u8 = 0x0a;
const MIDI_CTRL_ALL_NOTES_OFF: u8 = 0x7b;
const MIDI_PERCUSSION_CHAN: usize = 9;
const MUS_PERCUSSION_CHAN: usize = 15;

// GENMIDI flags (music_opl.c).
const GENMIDI_FLAG_FIXED: u16 = 0x0001;
const GENMIDI_FLAG_2VOICE: u16 = 0x0004;

pub struct GenmidiOp {
    pub tremolo: u8,
    pub attack: u8,
    pub sustain: u8,
    pub waveform: u8,
    pub scale: u8,
    pub level: u8,
}

impl Clone for GenmidiOp {
    fn clone(&self) -> GenmidiOp {
        *self
    }
}

impl Copy for GenmidiOp {}

pub struct GenmidiVoice {
    pub modulator: GenmidiOp,
    pub feedback: u8,
    pub carrier: GenmidiOp,
    pub base_note_offset: i16,
}

impl Clone for GenmidiVoice {
    fn clone(&self) -> GenmidiVoice {
        *self
    }
}

impl Copy for GenmidiVoice {}

pub struct GenmidiInstr {
    pub flags: u16,
    pub fine_tuning: u8,
    pub fixed_note: u8,
    pub voices: [GenmidiVoice; 2],
}

impl Clone for GenmidiInstr {
    fn clone(&self) -> GenmidiInstr {
        *self
    }
}

impl Copy for GenmidiInstr {}

fn parse_op(data: &[u8], off: usize) -> GenmidiOp {
    GenmidiOp {
        tremolo: data[off],
        attack: data[off + 1],
        sustain: data[off + 2],
        waveform: data[off + 3],
        scale: data[off + 4],
        level: data[off + 5],
    }
}

fn parse_voice(data: &[u8], off: usize) -> GenmidiVoice {
    let base = (data[off + 14] as u16) | ((data[off + 15] as u16) << 8);
    GenmidiVoice {
        modulator: parse_op(data, off),
        feedback: data[off + 6],
        carrier: parse_op(data, off + 7),
        base_note_offset: base as i16,
    }
}

fn parse_instr(data: &[u8], off: usize) -> GenmidiInstr {
    let flags = (data[off] as u16) | ((data[off + 1] as u16) << 8);
    GenmidiInstr {
        flags: flags,
        fine_tuning: data[off + 2],
        fixed_note: data[off + 3],
        voices: [parse_voice(data, off + 4), parse_voice(data, off + 20)],
    }
}

// Parse the GENMIDI lump: 128 melodic + 47 percussion
// instruments (36 bytes each) after the 8-byte header.
pub fn parse_genmidi(data: &[u8]) -> Option<(Vec<GenmidiInstr>, Vec<GenmidiInstr>)> {
    if data.len() < GENMIDI_LUMP_LEN {
        return None;
    }
    let mut i: usize = 0;
    while i < 8 {
        if data[i] != GENMIDI_HEADER[i] {
            return None;
        }
        i = i + 1;
    }
    let mut main: Vec<GenmidiInstr> = Vec::new();
    let mut perc: Vec<GenmidiInstr> = Vec::new();
    let mut n: usize = 0;
    while n < GENMIDI_NUM_INSTRS {
        main.push(parse_instr(data, 8 + n * 36));
        n = n + 1;
    }
    let mut n: usize = 0;
    while n < GENMIDI_NUM_PERCUSSION {
        perc.push(parse_instr(data, 8 + (GENMIDI_NUM_INSTRS + n) * 36));
        n = n + 1;
    }
    Some((main, perc))
}

pub enum MusEventKind {
    NoteOn { chan: usize, key: u8, vel: u8 },
    NoteOff { chan: usize, key: u8 },
    PitchBend { chan: usize, bend: i32 },
    Program { chan: usize, prog: u8 },
    Controller { chan: usize, ctrl: u8, value: u8 },
    AllNotesOff { chan: usize },
}

impl Clone for MusEventKind {
    fn clone(&self) -> MusEventKind {
        *self
    }
}

impl Copy for MusEventKind {}

pub struct MusEvent {
    pub time: u32,
    pub kind: MusEventKind,
}

impl Clone for MusEvent {
    fn clone(&self) -> MusEvent {
        *self
    }
}

impl Copy for MusEvent {}

// Parse a MUS lump into timed events (times in MUS ticks).
// Returns the events and the total song length in ticks.
pub fn parse_mus(data: &[u8]) -> Option<(Vec<MusEvent>, u32)> {
    if data.len() < 14 {
        return None;
    }
    if data[0] != b'M' || data[1] != b'U' || data[2] != b'S' || data[3] != 0x1a {
        return None;
    }
    let score_len = (data[4] as usize) | ((data[5] as usize) << 8);
    let score_start = (data[6] as usize) | ((data[7] as usize) << 8);
    let _instrument_count = (data[12] as usize) | ((data[13] as usize) << 8);
    if score_start >= data.len() {
        return None;
    }
    let score_end = score_start + score_len;
    let end = if score_end > data.len() {
        data.len()
    } else {
        score_end
    };
    let mut events: Vec<MusEvent> = Vec::new();
    let mut channel_map: [i32; 16] = [-1; 16];
    let mut velocities: [u8; 16] = [127; 16];
    let mut pos: usize = score_start;
    let mut time: u32 = 0;
    let mut score_done = false;
    while !score_done && pos < end {
        // One group of events, then a delay.
        let mut group_done = false;
        while !group_done && !score_done && pos < end {
            let desc = data[pos];
            pos = pos + 1;
            let mus_chan = (desc & 0x0f) as usize;
            // Allocate the MIDI channel (mus2mid rules).
            let chan: usize;
            if mus_chan == MUS_PERCUSSION_CHAN {
                chan = MIDI_PERCUSSION_CHAN;
            } else {
                if channel_map[mus_chan] == -1 {
                    // Next free channel, skipping percussion.
                    let mut max: i32 = -1;
                    let mut i: usize = 0;
                    while i < 16 {
                        if channel_map[i] > max {
                            max = channel_map[i];
                        }
                        i = i + 1;
                    }
                    let mut alloc = max + 1;
                    if alloc == MIDI_PERCUSSION_CHAN as i32 {
                        alloc = alloc + 1;
                    }
                    if alloc > 15 {
                        return None;
                    }
                    channel_map[mus_chan] = alloc;
                    // First use of the channel: all notes off
                    // (the D_DDTBLU fix in mus2mid).
                    if events.len() < MAX_MUS_EVENTS {
                        events.push(MusEvent {
                            time: time,
                            kind: MusEventKind::AllNotesOff { chan: alloc as usize },
                        });
                    }
                }
                chan = channel_map[mus_chan] as usize;
            }
            let ev = desc & 0x70;
            if ev == 0x00 {
                // Release key.
                if pos >= end {
                    return None;
                }
                let key = data[pos];
                pos = pos + 1;
                if events.len() < MAX_MUS_EVENTS {
                    events.push(MusEvent {
                        time: time,
                        kind: MusEventKind::NoteOff { chan: chan, key: key },
                    });
                }
            } else if ev == 0x10 {
                // Press key.
                if pos >= end {
                    return None;
                }
                let key = data[pos];
                pos = pos + 1;
                if key & 0x80 != 0 {
                    if pos >= end {
                        return None;
                    }
                    velocities[chan] = data[pos] & 0x7f;
                    pos = pos + 1;
                }
                if events.len() < MAX_MUS_EVENTS {
                    events.push(MusEvent {
                        time: time,
                        kind: MusEventKind::NoteOn {
                            chan: chan,
                            // The key byte's high bit is the
                            // "velocity follows" flag, not part
                            // of the key (mus2mid).
                            key: key & 0x7f,
                            vel: velocities[chan],
                        },
                    });
                }
            } else if ev == 0x20 {
                // Pitch wheel.
                if pos >= end {
                    return None;
                }
                let wheel = data[pos];
                pos = pos + 1;
                let bend = ((wheel >> 1) as i32) - 64;
                if events.len() < MAX_MUS_EVENTS {
                    events.push(MusEvent {
                        time: time,
                        kind: MusEventKind::PitchBend { chan: chan, bend: bend },
                    });
                }
            } else if ev == 0x30 {
                // System event (valueless controller).
                if pos >= end {
                    return None;
                }
                let num = data[pos];
                pos = pos + 1;
                if num < 10 || num > 14 {
                    return None;
                }
                let ctrl = CONTROLLER_MAP[num as usize];
                if events.len() < MAX_MUS_EVENTS {
                    events.push(MusEvent {
                        time: time,
                        kind: MusEventKind::Controller {
                            chan: chan,
                            ctrl: ctrl,
                            value: 0,
                        },
                    });
                }
            } else if ev == 0x40 {
                // Change controller.
                if pos >= end {
                    return None;
                }
                let num = data[pos];
                pos = pos + 1;
                if pos >= end {
                    return None;
                }
                let mut value = data[pos];
                pos = pos + 1;
                if num == 0 {
                    if events.len() < MAX_MUS_EVENTS {
                        events.push(MusEvent {
                            time: time,
                            kind: MusEventKind::Program { chan: chan, prog: value },
                        });
                    }
                } else {
                    if num < 1 || num > 9 {
                        return None;
                    }
                    // MUS values are 7-bit in practice; clamp
                    // the out-of-range quirk as mus2mid does.
                    if value & 0x80 != 0 {
                        value = 0x7f;
                    }
                    let ctrl = CONTROLLER_MAP[num as usize];
                    if events.len() < MAX_MUS_EVENTS {
                        events.push(MusEvent {
                            time: time,
                            kind: MusEventKind::Controller {
                                chan: chan,
                                ctrl: ctrl,
                                value: value,
                            },
                        });
                    }
                }
            } else if ev == 0x60 {
                // Score end.
                score_done = true;
            } else {
                return None;
            }
            if desc & 0x80 != 0 {
                group_done = true;
            }
        }
        // The delay after the group (base-128, big-endian).
        if !score_done {
            let mut delay: u32 = 0;
            loop {
                if pos >= end {
                    return None;
                }
                let b = data[pos];
                pos = pos + 1;
                delay = delay * 128 + ((b & 0x7f) as u32);
                if b & 0x80 == 0 {
                    break;
                }
            }
            time = time + delay;
        }
    }
    Some((events, time))
}

// One MIDI channel's sequencer state.
pub struct MusicChannel {
    pub instrument: usize,
    pub volume: i32,
    pub volume_base: i32,
    pub pan: u8,
    pub bend: i32,
}

impl MusicChannel {
    pub fn new(music_volume: i32) -> MusicChannel {
        let mut volume = 100;
        if music_volume < volume {
            volume = music_volume;
        }
        MusicChannel {
            instrument: 0,
            volume: volume,
            volume_base: 100,
            pan: 64,
            bend: 0,
        }
    }
}

impl Clone for MusicChannel {
    fn clone(&self) -> MusicChannel {
        *self
    }
}

impl Copy for MusicChannel {}

// One allocated OPL voice.
pub struct MusicVoice {
    pub opl_channel: usize,
    pub midi_channel: usize,
    pub key: u8,
    pub note: u8,
    pub is_percussion: bool,
    pub instr_index: usize,
    pub instr_voice: usize,
    pub note_volume: u8,
    pub freq: u32,
    pub priority: u32,
    pub car_volume: u32,
    pub mod_volume: u32,
    pub reg_pan: u32,
}

impl MusicVoice {
    pub fn new() -> MusicVoice {
        MusicVoice {
            opl_channel: 0,
            midi_channel: 0,
            key: 0,
            note: 0,
            is_percussion: false,
            instr_index: 0,
            instr_voice: 0,
            note_volume: 0,
            freq: 0,
            priority: 0,
            car_volume: 0x3f,
            mod_volume: 0x3f,
            reg_pan: 0,
        }
    }
}

impl Clone for MusicVoice {
    fn clone(&self) -> MusicVoice {
        *self
    }
}

impl Copy for MusicVoice {}

pub struct MusicPlayer {
    pub opl: Opl,
    pub main_instrs: Vec<GenmidiInstr>,
    pub perc_instrs: Vec<GenmidiInstr>,
    pub loaded: bool,
    pub events: Vec<MusEvent>,
    pub next_event: usize,
    pub total_ticks: u32,
    pub end_samples: u64,
    pub sample_clock: u64,
    pub playing: bool,
    pub looping: bool,
    pub paused: bool,
    pub music_volume: i32,
    pub channels: [MusicChannel; 16],
    pub voices: [MusicVoice; OPL_NUM_CHANNELS],
    pub free_list: [usize; OPL_NUM_CHANNELS],
    pub free_num: usize,
    pub alloc_list: [usize; OPL_NUM_CHANNELS],
    pub alloc_num: usize,
    // Evidence counters (dev/diagnostics only).
    pub notes_started: u64,
    pub notes_stolen: u64,
    pub loops_done: u64,
}

impl MusicPlayer {
    pub fn new() -> MusicPlayer {
        let mut channels = [MusicChannel::new(64); 16];
        let mut i: usize = 0;
        while i < 16 {
            channels[i] = MusicChannel::new(64);
            i = i + 1;
        }
        let mut free_list = [0usize; OPL_NUM_CHANNELS];
        let mut i: usize = 0;
        while i < OPL_NUM_CHANNELS {
            free_list[i] = i;
            i = i + 1;
        }
        MusicPlayer {
            opl: Opl::new(),
            main_instrs: Vec::new(),
            perc_instrs: Vec::new(),
            loaded: false,
            events: Vec::new(),
            next_event: 0,
            total_ticks: 0,
            end_samples: 0,
            sample_clock: 0,
            playing: false,
            looping: false,
            paused: false,
            music_volume: 64,
            channels: channels,
            voices: [
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
                MusicVoice::new(),
            ],
            free_list: free_list,
            free_num: OPL_NUM_CHANNELS,
            alloc_list: [0usize; OPL_NUM_CHANNELS],
            alloc_num: 0,
            notes_started: 0,
            notes_stolen: 0,
            loops_done: 0,
        }
    }

    pub fn load_genmidi(&mut self, data: &[u8]) -> bool {
        match parse_genmidi(data) {
            Some((main, perc)) => {
                self.main_instrs = main;
                self.perc_instrs = perc;
                self.loaded = true;
                true
            }
            None => false,
        }
    }

    fn event_samples(time: u32) -> u64 {
        (time as u64) * 48000 / (MUS_TICKS_PER_SECOND as u64)
    }

    fn reset_song_state(&mut self) {
        self.opl.reset();
        let mut i: usize = 0;
        while i < 16 {
            self.channels[i] = MusicChannel::new(self.music_volume);
            i = i + 1;
        }
        let mut i: usize = 0;
        while i < OPL_NUM_CHANNELS {
            self.voices[i] = MusicVoice::new();
            self.free_list[i] = i;
            i = i + 1;
        }
        self.free_num = OPL_NUM_CHANNELS;
        self.alloc_num = 0;
        self.next_event = 0;
        self.sample_clock = 0;
    }

    pub fn start_song(&mut self, mus_data: &[u8], looping: bool) -> bool {
        if !self.loaded {
            return false;
        }
        let parsed = match parse_mus(mus_data) {
            Some(p) => p,
            None => return false,
        };
        self.events = parsed.0;
        self.total_ticks = parsed.1;
        // 5 ms restart gap after the last event.
        self.end_samples = MusicPlayer::event_samples(self.total_ticks) + 240;
        self.looping = looping;
        self.playing = true;
        self.paused = false;
        self.reset_song_state();
        true
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.opl.reset();
        self.alloc_num = 0;
        self.free_num = OPL_NUM_CHANNELS;
        let mut i: usize = 0;
        while i < OPL_NUM_CHANNELS {
            self.free_list[i] = i;
            i = i + 1;
        }
    }

    pub fn set_music_volume(&mut self, volume: i32) {
        let mut vol = volume;
        if vol < 0 {
            vol = 0;
        }
        if vol > 127 {
            vol = 127;
        }
        self.music_volume = vol;
        // Channel 15 (percussion) takes the volume directly;
        // the rest are capped by their volume_base.
        let mut i: usize = 0;
        while i < 16 {
            if i == MUS_PERCUSSION_CHAN {
                self.channels[i].volume_base = vol;
                self.channels[i].volume = vol;
            } else {
                let mut v = self.channels[i].volume_base;
                if v > vol {
                    v = vol;
                }
                self.channels[i].volume = v;
            }
            i = i + 1;
        }
        // Re-apply the volume to every live voice.
        let mut a: usize = 0;
        while a < self.alloc_num {
            let vi = self.alloc_list[a];
            self.set_voice_volume(vi);
            a = a + 1;
        }
    }

    fn instr_for(&self, voice: &MusicVoice) -> GenmidiInstr {
        if voice.is_percussion {
            self.perc_instrs[voice.instr_index]
        } else {
            self.main_instrs[voice.instr_index]
        }
    }

    // SetVoiceVolume (music_opl.c): full_volume from the
    // note volume and the channel volume through the volume
    // mapping table; the carrier level register becomes
    // 0x3f - full_volume (KSL bits kept).
    fn set_voice_volume(&mut self, vi: usize) {
        let voice = self.voices[vi];
        let instr = self.instr_for(&voice);
        let gvoice = instr.voices[voice.instr_voice];
        let chan_vol = self.channels[voice.midi_channel].volume;
        let midi_volume = 2 * (VOLUME_MAPPING_TABLE[chan_vol as usize] + 1);
        let full_volume =
            (VOLUME_MAPPING_TABLE[voice.note_volume as usize] * midi_volume) >> 9;
        let car_volume = 0x3f - full_volume;
        self.voices[vi].car_volume = car_volume;
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[voice.opl_channel];
        let ksl = self.opl.ops[car_op].ksl;
        self.opl
            .write_reg(0x40 + (car_op as u32), (ksl << 6) | car_volume);
        // Non-modulating (additive) voices also set the
        // modulator level, floored at the carrier volume.
        if gvoice.feedback & 0x01 != 0 && gvoice.modulator.level != 0x3f {
            let mut mod_volume = gvoice.modulator.level as u32;
            if mod_volume < car_volume {
                mod_volume = car_volume;
            }
            self.voices[vi].mod_volume = mod_volume;
            let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[voice.opl_channel];
            let mod_ksl = self.opl.ops[mod_op].ksl;
            self.opl
                .write_reg(0x40 + (mod_op as u32), (mod_ksl << 6) | mod_volume);
        }
    }

    // LoadOperatorData (music_opl.c): the operator register
    // bytes come straight from the GENMIDI voice data.
    fn load_operator(&mut self, op: usize, data: &GenmidiOp, max_level: bool) {
        let mut level = data.scale as u32;
        if max_level {
            level = level | 0x3f;
        } else {
            level = level | (data.level as u32);
        }
        self.opl.write_reg(0x40 + (op as u32), level);
        self.opl.write_reg(0x20 + (op as u32), data.tremolo as u32);
        self.opl.write_reg(0x60 + (op as u32), data.attack as u32);
        self.opl.write_reg(0x80 + (op as u32), data.sustain as u32);
        self.opl.write_reg(0xe0 + (op as u32), data.waveform as u32);
    }

    fn set_voice_instrument(&mut self, vi: usize, instr: &GenmidiInstr, instr_voice: usize) {
        let voice = self.voices[vi];
        let data = instr.voices[instr_voice];
        let modulating = (data.feedback & 0x01) == 0;
        let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[voice.opl_channel];
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[voice.opl_channel];
        // The carrier is set to maximum level first (the
        // volume is applied by set_voice_volume below); the
        // modulator keeps its own level unless the voice is
        // non-modulating.
        self.load_operator(car_op, &data.carrier, true);
        self.load_operator(mod_op, &data.modulator, !modulating);
        self.opl.write_reg(
            0xc0 + (voice.opl_channel as u32),
            (data.feedback as u32) | self.voices[vi].reg_pan,
        );
        let priority = 0x0f - ((data.carrier.attack >> 4) as u32)
            + 0x0f - ((data.carrier.sustain & 0x0f) as u32);
        self.voices[vi].priority = priority;
    }

    // FrequencyForVoice (music_opl.c) through the curve.
    fn frequency_for_voice(&self, voice: &MusicVoice) -> u32 {
        let instr = self.instr_for(voice);
        let gvoice = instr.voices[voice.instr_voice];
        let mut note: i32 = voice.note as i32;
        if instr.flags & GENMIDI_FLAG_FIXED == 0 {
            note = note + (gvoice.base_note_offset as i32);
        }
        while note < 0 {
            note = note + 12;
        }
        while note > 95 {
            note = note - 12;
        }
        let mut freq_index: i32 = 64 + 32 * note + self.channels[voice.midi_channel].bend;
        if voice.instr_voice != 0 {
            freq_index = freq_index + ((instr.fine_tuning as i32) / 2) - 64;
        }
        Opl::curve_freq(freq_index)
    }

    fn update_voice_frequency(&mut self, vi: usize) {
        let voice = self.voices[vi];
        let freq = self.frequency_for_voice(&voice);
        if self.voices[vi].freq != freq {
            self.voices[vi].freq = freq;
            let block = (freq >> 10) & 0x07;
            self.opl.write_reg(
                0xa0 + (voice.opl_channel as u32),
                freq & 0xff,
            );
            // Key-on bit set: writing it while the note is
            // already on does not retrigger (the chip only
            // acts on the 0 -> 1 edge).
            self.opl.write_reg(
                0xb0 + (voice.opl_channel as u32),
                ((freq >> 8) & 0x03) | (block << 2) | 0x20,
            );
        }
    }

    fn get_free_voice(&mut self) -> Option<usize> {
        if self.free_num == 0 {
            return None;
        }
        self.free_num = self.free_num - 1;
        let vi = self.free_list[self.free_num];
        self.alloc_list[self.alloc_num] = vi;
        self.alloc_num = self.alloc_num + 1;
        Some(vi)
    }

    fn release_voice(&mut self, alloc_index: usize) {
        if alloc_index >= self.alloc_num {
            return;
        }
        let vi = self.alloc_list[alloc_index];
        let opl_channel = self.voices[vi].opl_channel;
        // Key off: B0 without the key-on bit.
        let freq = self.voices[vi].freq;
        self.opl.write_reg(
            0xb0 + (opl_channel as u32),
            (freq >> 8) & 0x03,
        );
        self.voices[vi].midi_channel = 0;
        self.voices[vi].note = 0;
        let mut i: usize = alloc_index;
        while i + 1 < self.alloc_num {
            self.alloc_list[i] = self.alloc_list[i + 1];
            i = i + 1;
        }
        self.alloc_num = self.alloc_num - 1;
        self.free_list[self.free_num] = vi;
        self.free_num = self.free_num + 1;
    }

    // ReplaceExistingVoice (doom 1.9): steal a second voice
    // of a double-voice instrument first, else the voice on
    // the highest MIDI channel.
    fn replace_existing_voice(&mut self) {
        if self.alloc_num == 0 {
            return;
        }
        let mut result: usize = 0;
        let mut i: usize = 0;
        while i < self.alloc_num {
            let vi = self.alloc_list[i];
            let rvi = self.alloc_list[result];
            if self.voices[vi].instr_voice != 0
                || self.voices[vi].midi_channel >= self.voices[rvi].midi_channel
            {
                result = i;
            }
            i = i + 1;
        }
        self.notes_stolen = self.notes_stolen + 1;
        self.release_voice(result);
    }

    fn voice_key_on(
        &mut self,
        midi_channel: usize,
        instr: &GenmidiInstr,
        instr_voice: usize,
        note: u8,
        key: u8,
        volume: u8,
        is_percussion: bool,
        instr_index: usize,
    ) {
        let vi = match self.get_free_voice() {
            Some(v) => v,
            None => return,
        };
        // A voice slot is its OPL channel (0..8).
        let opl_channel = vi;
        self.voices[vi].opl_channel = opl_channel;
        self.voices[vi].midi_channel = midi_channel;
        self.voices[vi].key = key;
        if instr.flags & GENMIDI_FLAG_FIXED != 0 {
            self.voices[vi].note = instr.fixed_note;
        } else {
            self.voices[vi].note = note;
        }
        self.voices[vi].is_percussion = is_percussion;
        self.voices[vi].instr_index = instr_index;
        self.voices[vi].instr_voice = instr_voice;
        self.voices[vi].note_volume = volume;
        self.voices[vi].reg_pan = 0;
        self.voices[vi].freq = 0;
        let instr_copy = *instr;
        self.set_voice_instrument(vi, &instr_copy, instr_voice);
        self.set_voice_volume(vi);
        self.update_voice_frequency(vi);
        self.notes_started = self.notes_started + 1;
    }

    fn key_off_event(&mut self, chan: usize, key: u8) {
        let mut i: usize = 0;
        while i < self.alloc_num {
            let vi = self.alloc_list[i];
            if self.voices[vi].midi_channel == chan && self.voices[vi].key == key {
                self.release_voice(i);
            } else {
                i = i + 1;
            }
        }
    }

    fn all_notes_off(&mut self, chan: usize) {
        let mut i: usize = 0;
        while i < self.alloc_num {
            let vi = self.alloc_list[i];
            if self.voices[vi].midi_channel == chan {
                self.release_voice(i);
            } else {
                i = i + 1;
            }
        }
    }

    fn key_on_event(&mut self, chan: usize, key: u8, volume: u8) {
        if volume == 0 {
            self.key_off_event(chan, key);
            return;
        }
        if !self.loaded {
            return;
        }
        let mut note: u8 = key;
        let mut is_percussion = false;
        let instr_index: usize;
        if chan == MIDI_PERCUSSION_CHAN {
            if key < 35 || key > 81 {
                return;
            }
            instr_index = (key - 35) as usize;
            if instr_index >= self.perc_instrs.len() {
                return;
            }
            is_percussion = true;
            note = 60;
        } else {
            instr_index = self.channels[chan].instrument;
            if instr_index >= self.main_instrs.len() {
                return;
            }
        }
        let instr: GenmidiInstr = if is_percussion {
            self.perc_instrs[instr_index]
        } else {
            self.main_instrs[instr_index]
        };
        let double_voice = instr.flags & GENMIDI_FLAG_2VOICE != 0;
        if self.free_num == 0 {
            self.replace_existing_voice();
        }
        self.voice_key_on(chan, &instr, 0, note, key, volume, is_percussion, instr_index);
        if double_voice {
            if self.free_num == 0 {
                self.replace_existing_voice();
            }
            self.voice_key_on(chan, &instr, 1, note, key, volume, is_percussion, instr_index);
        }
    }

    fn process_event(&mut self, ev: MusEvent) {
        match ev.kind {
            MusEventKind::NoteOn { chan, key, vel } => {
                self.key_on_event(chan, key, vel);
            }
            MusEventKind::NoteOff { chan, key } => {
                self.key_off_event(chan, key);
            }
            MusEventKind::PitchBend { chan, bend } => {
                self.channels[chan].bend = bend;
                let mut a: usize = 0;
                while a < self.alloc_num {
                    let vi = self.alloc_list[a];
                    if self.voices[vi].midi_channel == chan {
                        self.update_voice_frequency(vi);
                    }
                    a = a + 1;
                }
            }
            MusEventKind::Program { chan, prog } => {
                if (prog as usize) < GENMIDI_NUM_INSTRS {
                    self.channels[chan].instrument = prog as usize;
                }
            }
            MusEventKind::Controller { chan, ctrl, value } => {
                if ctrl == MIDI_CTRL_VOLUME {
                    self.channels[chan].volume_base = value as i32;
                    let mut v = value as i32;
                    if v > self.music_volume {
                        v = self.music_volume;
                    }
                    self.channels[chan].volume = v;
                    let mut a: usize = 0;
                    while a < self.alloc_num {
                        let vi = self.alloc_list[a];
                        if self.voices[vi].midi_channel == chan {
                            self.set_voice_volume(vi);
                        }
                        a = a + 1;
                    }
                } else if ctrl == MIDI_CTRL_PAN {
                    self.channels[chan].pan = value;
                } else if ctrl == MIDI_CTRL_ALL_NOTES_OFF {
                    self.all_notes_off(chan);
                }
            }
            MusEventKind::AllNotesOff { chan } => {
                self.all_notes_off(chan);
            }
        }
    }

    // Render frames of mono music into out (0..frames).
    // Advances the sequencer clock; loops or stops at the
    // end of the song.
    pub fn render(&mut self, out: &mut [f32], frames: usize) {
        let mut f: usize = 0;
        while f < frames && f < out.len() {
            if !self.playing {
                out[f] = 0.0;
                f = f + 1;
                continue;
            }
            if !self.paused {
                if self.sample_clock >= self.end_samples {
                    if self.looping {
                        self.loops_done = self.loops_done + 1;
                        self.reset_song_state();
                    } else {
                        self.stop();
                        out[f] = 0.0;
                        f = f + 1;
                        continue;
                    }
                }
                while self.next_event < self.events.len()
                    && MusicPlayer::event_samples(self.events[self.next_event].time)
                        <= self.sample_clock
                {
                    let ev = self.events[self.next_event];
                    self.next_event = self.next_event + 1;
                    self.process_event(ev);
                }
                out[f] = self.opl.render_sample();
                self.sample_clock = self.sample_clock + 1;
            } else {
                out[f] = 0.0;
            }
            f = f + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A minimal synthetic MUS: header (score start 14, no
    // instruments), one press-key event (channel 0, key 69,
    // velocity 100), one release, score end. Delays are
    // single zero bytes.
    fn tiny_mus() -> Vec<u8> {
        let mut d: Vec<u8> = Vec::new();
        d.push(b'M');
        d.push(b'U');
        d.push(b'S');
        d.push(0x1a);
        // scorelength 9 (the score bytes below), scorestart 14.
        d.push(9);
        d.push(0x00);
        d.push(14);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        d.push(0);
        // press key 69 (0x90: last-in-group + press + chan 0),
        // key with velocity bit, velocity 100.
        d.push(0x90);
        d.push(0xc5);
        d.push(100);
        // delay 140 ticks (0x81 0x0c: 1*128+12).
        d.push(0x81);
        d.push(0x0c);
        // release key 69 (0x80: last + release + chan 0).
        d.push(0x80);
        d.push(69);
        // delay 0, then score end (0xe0: last + scoreend).
        d.push(0x00);
        d.push(0xe0);
        d
    }

    #[test]
    fn mus_parse_tiny() {
        let data = tiny_mus();
        let parsed = parse_mus(&data).expect("parse");
        let (events, total) = parsed;
        assert_eq!(total, 140);
        // All-notes-off on first channel use, note on, note off.
        assert_eq!(events.len(), 3);
        match events[1].kind {
            MusEventKind::NoteOn { chan, key, vel } => {
                assert_eq!(chan, 0);
                assert_eq!(key, 69);
                assert_eq!(vel, 100);
            }
            _ => panic!("expected note on"),
        }
        assert_eq!(events[1].time, 0);
        assert_eq!(events[2].time, 140);
        match events[2].kind {
            MusEventKind::NoteOff { chan, key } => {
                assert_eq!(chan, 0);
                assert_eq!(key, 69);
            }
            _ => panic!("expected note off"),
        }
    }

    #[test]
    fn mus_parse_bad() {
        assert!(parse_mus(&[b'M', b'U', b'S', 0x1a]).is_none());
        assert!(parse_mus(&[0u8; 20]).is_none());
    }

    #[test]
    fn genmidi_parse_bad() {
        assert!(parse_genmidi(&[0u8; 100]).is_none());
        assert!(parse_genmidi(b"#OPL_II#").is_none());
    }

    #[test]
    fn music_render_deterministic() {
        // Synthetic GENMIDI: header + 175 zero instruments
        // (valid shape; all levels zero, so silence is
        // expected — this only pins parse + render stability).
        let mut lump: Vec<u8> = Vec::new();
        let mut i: usize = 0;
        while i < 8 {
            lump.push(GENMIDI_HEADER[i]);
            i = i + 1;
        }
        while lump.len() < GENMIDI_LUMP_LEN {
            lump.push(0);
        }
        let mut player = MusicPlayer::new();
        assert!(player.load_genmidi(&lump));
        let data = tiny_mus();
        assert!(player.start_song(&data, false));
        let mut a = [0.0f32; 512];
        let mut b = [0.0f32; 512];
        player.render(&mut a, 512);
        let mut player2 = MusicPlayer::new();
        assert!(player2.load_genmidi(&lump));
        assert!(player2.start_song(&data, false));
        player2.render(&mut b, 512);
        assert_eq!(a, b);
        assert!(player.notes_started >= 1);
    }
}
