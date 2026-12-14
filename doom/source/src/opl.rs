// OPL2 FM synthesizer (opl_synth.c / opl3 behaviour, reimplemented
// in Rust — no C pasted).
//
// A 9-channel, 2-operator FM chip at 48 kHz, driven through the
// register interface the music sequencer (s_mus.rs) writes, the
// same registers the reference OPL driver writes (0x20 tremolo /
// vibrato / sustain / KSR / multiplier, 0x40 KSL / level, 0x60
// attack / decay, 0x80 sustain / release, 0xA0/0xB0 frequency /
// key-on / block, 0xC0 feedback / connection, 0xE0 waveform).
// Operator numbers follow the reference voice_operators table
// (opl_tables.rs).
//
// Fidelity notes (honest approximations, see the Phase 5 report):
// the envelope is a per-sample exponential/linear model driven
// by the register rates, not the Nuked OPL3 cycle-accurate
// envelope generator; KSR and KSL attenuation, tremolo and
// vibrato are stored but do not modulate the output; the
// rhythm-mode register is ignored (the sequencer plays
// percussion as melodic voices, as the reference does in OPL2
// mode); output is mono, duplicated to both stereo channels
// by the mixer. Pitch (f-number / block), FM connection,
// feedback, waveforms and ADSR shape follow the chip.

pub const OPL_NUM_CHANNELS: usize = 9;
pub const OPL_NUM_OPERATORS: usize = 22;
pub const OPL_SAMPLE_RATE: u32 = 48000;

// Phase accumulator: 2^20 steps per cycle.
const PHASE_BITS: u32 = 20;
const PHASE_CYCLE: u32 = 1 << PHASE_BITS;
const SINE_LEN: usize = 1024;

// OPL frequency multiplier table (register value -> factor x2,
// so 1 = 0.5x, 2 = 1x, ...; values 11..15 are 10, 10, 12, 12, 15).
const MULT_X2: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];

// Envelope stages.
const ENV_OFF: u32 = 0;
const ENV_ATTACK: u32 = 1;
const ENV_DECAY: u32 = 2;
const ENV_SUSTAIN: u32 = 3;
const ENV_RELEASE: u32 = 4;

pub struct OplOperator {
    // Register state.
    pub tremolo: bool,
    pub vibrato: bool,
    pub sustain_flag: bool,
    pub ksr: bool,
    pub mult: u32,
    pub ksl: u32,
    pub level: u32,
    pub attack: u32,
    pub decay: u32,
    pub sustain_level: u32,
    pub release: u32,
    pub waveform: u32,
    // Live state.
    pub phase: u32,
    pub env: f32,
    pub stage: u32,
    pub key_on: bool,
    pub freq_hz: f32,
    pub out: f32,
    // Sequencer-driven gain (0..1): the carrier level after
    // the volume mapping; the modulator keeps its own level.
    pub gain: f32,
}

impl OplOperator {
    pub fn new() -> OplOperator {
        OplOperator {
            tremolo: false,
            vibrato: false,
            sustain_flag: false,
            ksr: false,
            mult: 0,
            ksl: 0,
            level: 63,
            attack: 0,
            decay: 0,
            sustain_level: 0,
            release: 0,
            waveform: 0,
            phase: 0,
            env: 0.0,
            stage: ENV_OFF,
            key_on: false,
            freq_hz: 0.0,
            out: 0.0,
            gain: 1.0,
        }
    }

    // Level-register attenuation as a linear gain: level 0 is
    // full volume, 63 is silent.
    pub fn level_gain(&self) -> f32 {
        let l = self.level;
        if l >= 63 {
            0.0
        } else {
            (63 - l) as f32 / 63.0
        }
    }

    pub fn sustain_target(&self) -> f32 {
        (15 - self.sustain_level) as f32 / 15.0
    }
}

impl Clone for OplOperator {
    fn clone(&self) -> OplOperator {
        let mut o = OplOperator::new();
        o.tremolo = self.tremolo;
        o.vibrato = self.vibrato;
        o.sustain_flag = self.sustain_flag;
        o.ksr = self.ksr;
        o.mult = self.mult;
        o.ksl = self.ksl;
        o.level = self.level;
        o.attack = self.attack;
        o.decay = self.decay;
        o.sustain_level = self.sustain_level;
        o.release = self.release;
        o.waveform = self.waveform;
        o.phase = self.phase;
        o.env = self.env;
        o.stage = self.stage;
        o.key_on = self.key_on;
        o.freq_hz = self.freq_hz;
        o.out = self.out;
        o.gain = self.gain;
        o
    }
}

pub struct OplChannel {
    pub fnum: u32,
    pub block: u32,
    pub key_on: bool,
    pub feedback: u32,
    pub connection: u32,
}

impl OplChannel {
    pub fn new() -> OplChannel {
        OplChannel {
            fnum: 0,
            block: 0,
            key_on: false,
            feedback: 0,
            connection: 0,
        }
    }
}

impl Clone for OplChannel {
    fn clone(&self) -> OplChannel {
        *self
    }
}

impl Copy for OplChannel {}

pub struct Opl {
    pub ops: [OplOperator; OPL_NUM_OPERATORS],
    pub channels: [OplChannel; OPL_NUM_CHANNELS],
    pub sine: [f32; SINE_LEN],
}

impl Opl {
    pub fn new() -> Opl {
        let mut sine = [0.0f32; SINE_LEN];
        let mut i: usize = 0;
        while i < SINE_LEN {
            let a = (i as f64) * 2.0 * core::f64::consts::PI / (SINE_LEN as f64);
            sine[i] = a.sin() as f32;
            i = i + 1;
        }
        let mut ops: [OplOperator; OPL_NUM_OPERATORS] = [
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
            OplOperator::new(),
                    OplOperator::new(),
];
        let mut i: usize = 0;
        while i < OPL_NUM_OPERATORS {
            ops[i] = OplOperator::new();
            i = i + 1;
        }
        Opl {
            ops: ops,
            channels: [OplChannel::new(); OPL_NUM_CHANNELS],
            sine: sine,
        }
    }

    pub fn reset(&mut self) {
        let mut i: usize = 0;
        while i < OPL_NUM_OPERATORS {
            self.ops[i] = OplOperator::new();
            i = i + 1;
        }
        let mut c: usize = 0;
        while c < OPL_NUM_CHANNELS {
            self.channels[c] = OplChannel::new();
            c = c + 1;
        }
    }

    // The reference FrequencyForVoice curve lookup: a raw
    // index of 64 + 32*note + bend wraps through the table
    // past 284, adding octaves. Returns the OPL register
    // value (f-number in the low 10 bits, octave in bits
    // 10..12).
    pub fn curve_freq(freq_index: i32) -> u32 {
        let mut idx = freq_index;
        if idx < 0 {
            idx = 0;
        }
        if idx < 284 {
            return crate::opl_tables::FREQUENCY_CURVE[idx as usize] as u32;
        }
        let sub = ((idx - 284) % (12 * 32)) as usize;
        let mut octave = (idx - 284) / (12 * 32);
        if octave >= 7 {
            octave = 7;
        }
        crate::opl_tables::FREQUENCY_CURVE[sub + 284] as u32 | ((octave as u32) << 10)
    }

    // Frequency in Hz from f-number / block (the OPL formula:
    // f = fnum * 2^(block-1) * 49716 / 2^19).
    pub fn freq_hz(fnum: u32, block: u32) -> f32 {
        if fnum == 0 {
            return 0.0;
        }
        let octave: f32 = if block == 0 {
            0.5
        } else {
            (1u32 << (block - 1)) as f32
        };
        (fnum as f32) * octave * 49716.0 / 524288.0
    }

    fn update_op_freq(&mut self, op: usize, ch: usize) {
        let f = Opl::freq_hz(self.channels[ch].fnum, self.channels[ch].block);
        let mult = MULT_X2[self.ops[op].mult as usize] as f32 / 2.0;
        self.ops[op].freq_hz = f * mult;
    }

    fn update_channel_freqs(&mut self, ch: usize) {
        let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
        self.update_op_freq(mod_op, ch);
        self.update_op_freq(car_op, ch);
    }

    // Write one OPL register (bank in the high bits, as the
    // reference writes reg | (bank << 8); only bank 0 is used
    // in OPL2 mode).
    pub fn write_reg(&mut self, reg: u32, value: u32) {
        let bank = (reg >> 8) & 0xff;
        if bank != 0 {
            return;
        }
        let addr = reg & 0xff;
        let v = value & 0xff;
        if addr >= 0x20 && addr < 0x20 + 0x16 {
            let op = (addr - 0x20) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].tremolo = v & 0x80 != 0;
                self.ops[op].vibrato = v & 0x40 != 0;
                self.ops[op].sustain_flag = v & 0x20 != 0;
                self.ops[op].ksr = v & 0x10 != 0;
                self.ops[op].mult = v & 0x0f;
            }
        } else if addr >= 0x40 && addr < 0x40 + 0x16 {
            let op = (addr - 0x40) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].ksl = (v >> 6) & 0x03;
                self.ops[op].level = v & 0x3f;
            }
        } else if addr >= 0x60 && addr < 0x60 + 0x16 {
            let op = (addr - 0x60) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].attack = (v >> 4) & 0x0f;
                self.ops[op].decay = v & 0x0f;
            }
        } else if addr >= 0x80 && addr < 0x80 + 0x16 {
            let op = (addr - 0x80) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].sustain_level = (v >> 4) & 0x0f;
                self.ops[op].release = v & 0x0f;
            }
        } else if addr >= 0xa0 && addr < 0xa0 + OPL_NUM_CHANNELS as u32 {
            let ch = (addr - 0xa0) as usize;
            self.channels[ch].fnum =
                (self.channels[ch].fnum & 0x300) | v;
            self.update_channel_freqs(ch);
        } else if addr >= 0xb0 && addr < 0xb0 + OPL_NUM_CHANNELS as u32 {
            let ch = (addr - 0xb0) as usize;
            let key_on = v & 0x20 != 0;
            self.channels[ch].fnum =
                (self.channels[ch].fnum & 0xff) | ((v & 0x03) << 8);
            self.channels[ch].block = (v >> 2) & 0x07;
            self.update_channel_freqs(ch);
            if key_on && !self.channels[ch].key_on {
                self.key_on_channel(ch);
            } else if !key_on && self.channels[ch].key_on {
                self.key_off_channel(ch);
            }
            self.channels[ch].key_on = key_on;
        } else if addr >= 0xc0 && addr < 0xc0 + OPL_NUM_CHANNELS as u32 {
            let ch = (addr - 0xc0) as usize;
            self.channels[ch].feedback = (v >> 1) & 0x07;
            self.channels[ch].connection = v & 0x01;
        } else if addr >= 0xe0 && addr < 0xe0 + 0x16 {
            let op = (addr - 0xe0) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].waveform = v & 0x07;
            }
        }
    }

    fn key_on_channel(&mut self, ch: usize) {
        let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
        let mut o: usize = 0;
        while o < 2 {
            let op = if o == 0 { mod_op } else { car_op };
            self.ops[op].phase = 0;
            self.ops[op].env = 0.0;
            self.ops[op].stage = ENV_ATTACK;
            self.ops[op].key_on = true;
            self.ops[op].out = 0.0;
            o = o + 1;
        }
    }

    fn key_off_channel(&mut self, ch: usize) {
        let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
        let mut o: usize = 0;
        while o < 2 {
            let op = if o == 0 { mod_op } else { car_op };
            self.ops[op].key_on = false;
            if self.ops[op].stage != ENV_OFF {
                self.ops[op].stage = ENV_RELEASE;
            }
            o = o + 1;
        }
    }

    // One envelope step for one operator.
    fn step_envelope(&mut self, op: usize) {
        let stage = self.ops[op].stage;
        if stage == ENV_OFF {
            self.ops[op].env = 0.0;
            self.ops[op].out = 0.0;
            return;
        }
        if stage == ENV_ATTACK {
            // Linear attack: rate 15 reaches full in 2
            // samples, each lower rate doubles the time.
            let steps = 2.0f32 * (1u32 << (15 - self.ops[op].attack)) as f32;
            self.ops[op].env = self.ops[op].env + 1.0 / steps;
            if self.ops[op].env >= 1.0 {
                self.ops[op].env = 1.0;
                self.ops[op].stage = ENV_DECAY;
            }
        } else if stage == ENV_DECAY {
            let target = self.ops[op].sustain_target();
            let tc = 24.0f32 * (1u32 << (15 - self.ops[op].decay)) as f32;
            let k = 1.0 / tc;
            if self.ops[op].sustain_flag {
                self.ops[op].env =
                    self.ops[op].env + (target - self.ops[op].env) * k;
                if (self.ops[op].env - target).abs() < 0.0005 {
                    self.ops[op].env = target;
                    self.ops[op].stage = ENV_SUSTAIN;
                }
            } else {
                // No sustain: decay runs on to silence.
                self.ops[op].env = self.ops[op].env * (1.0 - k);
                if self.ops[op].env < 0.0005 {
                    self.ops[op].env = 0.0;
                    self.ops[op].stage = ENV_OFF;
                }
            }
        } else if stage == ENV_SUSTAIN {
            self.ops[op].env = self.ops[op].sustain_target();
        } else if stage == ENV_RELEASE {
            let tc = 24.0f32 * (1u32 << (15 - self.ops[op].release)) as f32;
            let k = 1.0 / tc;
            self.ops[op].env = self.ops[op].env * (1.0 - k);
            if self.ops[op].env < 0.0005 {
                self.ops[op].env = 0.0;
                self.ops[op].stage = ENV_OFF;
            }
        }
    }

    fn wave(&self, op: usize, phase: u32) -> f32 {
        let idx = ((phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1);
        let s = self.sine[idx];
        match self.ops[op].waveform {
            0 => s,
            1 => {
                if idx < 512 {
                    s
                } else {
                    0.0
                }
            }
            2 => {
                if s < 0.0 {
                    -s
                } else {
                    s
                }
            }
            3 => {
                if idx < 256 || (idx >= 512 && idx < 768) {
                    s
                } else {
                    0.0
                }
            }
            4 => {
                let idx2 = (idx * 2) & (SINE_LEN - 1);
                if idx < 512 {
                    self.sine[idx2]
                } else {
                    0.0
                }
            }
            5 => {
                let idx2 = (idx * 2) & (SINE_LEN - 1);
                let s2 = self.sine[idx2];
                if idx < 512 {
                    if s2 < 0.0 {
                        -s2
                    } else {
                        s2
                    }
                } else {
                    0.0
                }
            }
            6 => {
                if idx < 512 {
                    1.0
                } else {
                    -1.0
                }
            }
            _ => {
                if idx < 256 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    fn step_phase(&self, op: usize) -> u32 {
        let f = self.ops[op].freq_hz;
        if f <= 0.0 {
            return 0;
        }
        ((f * (PHASE_CYCLE as f32) / (OPL_SAMPLE_RATE as f32)) as u32) & 0xffffffff
    }

    // Render one mono sample (-1..1). The sequencer/mixer
    // scales it to i16 and duplicates it to stereo.
    pub fn render_sample(&mut self) -> f32 {
        let mut mix: f32 = 0.0;
        let mut ch: usize = 0;
        while ch < OPL_NUM_CHANNELS {
            if self.channels[ch].key_on || self.ops[crate::opl_tables::VOICE_OPERATORS_CAR[ch]].stage != ENV_OFF {
                let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
                let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
                self.step_envelope(mod_op);
                self.step_envelope(car_op);
                // Modulator, with feedback into its own phase.
                let fb = self.channels[ch].feedback;
                let fb_phase: i32 = if fb == 0 {
                    0
                } else {
                    ((self.ops[mod_op].out * ((1u32 << fb) as f32) * 32.0) as i32)
                        & 0x000fffff
                };
                let mod_phase =
                    (self.ops[mod_op].phase as i32).wrapping_add(fb_phase) as u32;
                let mod_out = self.wave(mod_op, mod_phase)
                    * self.ops[mod_op].env
                    * self.ops[mod_op].level_gain()
                    * self.ops[mod_op].gain;
                self.ops[mod_op].out = mod_out;
                self.ops[mod_op].phase = self.ops[mod_op]
                    .phase
                    .wrapping_add(self.step_phase(mod_op));
                // Carrier: FM (modulator bends its phase) or
                // additive (both operators sound directly).
                let car_out: f32;
                if self.channels[ch].connection == 0 {
                    let bend = (mod_out * 512.0) as i32;
                    let car_phase =
                        (self.ops[car_op].phase as i32).wrapping_add(bend) as u32;
                    car_out = self.wave(car_op, car_phase)
                        * self.ops[car_op].env
                        * self.ops[car_op].level_gain()
                        * self.ops[car_op].gain;
                } else {
                    car_out = self.wave(car_op, self.ops[car_op].phase)
                        * self.ops[car_op].env
                        * self.ops[car_op].level_gain()
                        * self.ops[car_op].gain;
                    mix = mix + mod_out * 0.5;
                }
                self.ops[car_op].out = car_out;
                self.ops[car_op].phase = self.ops[car_op]
                    .phase
                    .wrapping_add(self.step_phase(car_op));
                mix = mix + car_out;
            }
            ch = ch + 1;
        }
        // Nine voices summed: scale down and clamp.
        let s = mix * 0.22;
        if s > 1.0 {
            1.0
        } else if s < -1.0 {
            -1.0
        } else {
            s
        }
    }

    // Render frames of mono samples into out (interleaved
    // stereo is the mixer's job).
    pub fn render(&mut self, out: &mut [f32], frames: usize) {
        let mut i: usize = 0;
        while i < frames && i < out.len() {
            out[i] = self.render_sample();
            i = i + 1;
        }
    }

    pub fn any_active(&self) -> bool {
        let mut ch: usize = 0;
        while ch < OPL_NUM_CHANNELS {
            if self.ops[crate::opl_tables::VOICE_OPERATORS_CAR[ch]].stage != ENV_OFF {
                return true;
            }
            ch = ch + 1;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed_opl() -> Opl {
        let mut opl = Opl::new();
        // Piano-ish instrument on channel 0, note A4
        // (fnum/block from the reference curve for note 69).
        let freq = Opl::curve_freq(64 + 32 * 69);
        let fnum = (freq & 0x3ff) as u32;
        let block = ((freq >> 10) & 0x07) as u32;
        opl.write_reg(0x20, 0x01);
        opl.write_reg(0x23, 0x01);
        opl.write_reg(0x40, 0x00);
        opl.write_reg(0x43, 0x00);
        opl.write_reg(0x60, 0xf0);
        opl.write_reg(0x63, 0xf0);
        opl.write_reg(0x80, 0x00);
        opl.write_reg(0x83, 0x00);
        opl.write_reg(0xe0, 0x00);
        opl.write_reg(0xe3, 0x00);
        opl.write_reg(0xa0, fnum & 0xff);
        opl.write_reg(0xb0, 0x20 | (block << 2) | ((fnum >> 8) & 0x03));
        opl
    }

    #[test]
    fn opl_renders_non_silent_and_deterministic() {
        let mut a = keyed_opl();
        let mut b = keyed_opl();
        let mut sa = [0.0f32; 1024];
        let mut sb = [0.0f32; 1024];
        a.render(&mut sa, 1024);
        b.render(&mut sb, 1024);
        assert_eq!(sa, sb);
        let mut peak: f32 = 0.0;
        let mut i: usize = 0;
        while i < 1024 {
            let v = sa[i];
            if v < 0.0 {
                if -v > peak {
                    peak = -v;
                }
            } else if v > peak {
                peak = v;
            }
            i = i + 1;
        }
        assert!(peak > 0.05, "peak {} too quiet", peak);
    }

    #[test]
    fn opl_keyoff_releases_to_silence() {
        let mut opl = keyed_opl();
        let mut s = [0.0f32; 48000];
        opl.render(&mut s, 4800);
        // Fastest release (rate 15): release rate 0 is the
        // slowest in the chip and would still be sounding
        // after a second, so the release test uses rate 15.
        opl.write_reg(0x80, 0x0f);
        opl.write_reg(0x83, 0x0f);
        opl.write_reg(0xb0, 0x00);
        opl.render(&mut s, 48000);
        let mut tail_peak: f32 = 0.0;
        let mut i: usize = 47000;
        while i < 48000 {
            let v = s[i];
            if v < 0.0 {
                if -v > tail_peak {
                    tail_peak = -v;
                }
            } else if v > tail_peak {
                tail_peak = v;
            }
            i = i + 1;
        }
        assert!(tail_peak < 0.01, "tail peak {}", tail_peak);
    }

    #[test]
    fn opl_freq_formula_sane() {
        // The reference driver maps MIDI note 69 to 880 Hz
        // (one octave above the MIDI name): the curve gives
        // fnum 580, block 5, and f = 580 * 2^4 * 49716 /
        // 524288 = 880 Hz (music_opl.c FrequencyForVoice
        // and opl_synth.c phase math — the sine table is
        // indexed by the low 10 bits of phase, so one cycle
        // is 2^19 phase units).
        let freq = Opl::curve_freq(64 + 32 * 69);
        let f = Opl::freq_hz((freq & 0x3ff) as u32, ((freq >> 10) & 0x07) as u32);
        assert!(f > 830.0 && f < 932.0, "note-69 freq {}", f);
    }
}
