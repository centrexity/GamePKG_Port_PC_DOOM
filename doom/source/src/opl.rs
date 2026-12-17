// OPL2 FM synthesizer (YM3812 / opl_synth.c behaviour, reimplemented in Rust).
//
// A 9-channel, 2-operator FM chip at 48 kHz driven through the register
// interface that s_mus.rs writes:
//   0x20: tremolo / vibrato / sustain / KSR / frequency multiplier
//   0x40: KSL (key scale level) / total level (0.75 dB/step exponential)
//   0x60: attack / decay rates
//   0x80: sustain level (3.0 dB/step exponential) / release rate
//   0xA0/0xB0: f-number / block / key-on
//   0xC0: modulator feedback (2-sample averaged) / FM vs additive connection
//   0xE0: OPL2/OPL3 waveform select (0..7)
//
// Precomputes per-operator phase increments, KSL-adjusted exponential level
// gains, and envelope step factors on register writes so the 48 kHz sample
// loop does zero per-sample divisions or pow/trig calls.

pub const OPL_NUM_CHANNELS: usize = 9;
pub const OPL_NUM_OPERATORS: usize = 22;
pub const OPL_SAMPLE_RATE: u32 = 48000;

// Phase accumulator: 2^20 steps per full sine cycle; low 10 bits are
// fractional, high 10 bits index the 1024-entry sine table.
const PHASE_BITS: u32 = 20;
const PHASE_CYCLE: u32 = 1 << PHASE_BITS;
const SINE_LEN: usize = 1024;

// OPL frequency multiplier table (register value -> factor x2:
// 1 = 0.5x, 2 = 1x, 4 = 2x, ..., 30 = 15x).
const MULT_X2: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];

// YM3812 Total Level exponential attenuation table: 0.75 dB per step
// (2^(-tl / 8)), with tl == 63 silent.
const TL_GAIN: [f32; 64] = [
    1.000000, 0.917004, 0.840896, 0.771105, 0.707107, 0.648420, 0.594604, 0.545254,
    0.500000, 0.458502, 0.420448, 0.385553, 0.353553, 0.324210, 0.297302, 0.272627,
    0.250000, 0.229251, 0.210224, 0.192776, 0.176777, 0.162105, 0.148651, 0.136313,
    0.125000, 0.114626, 0.105112, 0.096388, 0.088388, 0.081052, 0.074325, 0.068157,
    0.062500, 0.057313, 0.052556, 0.048194, 0.044194, 0.040526, 0.037163, 0.034078,
    0.031250, 0.028656, 0.026278, 0.024097, 0.022097, 0.020263, 0.018581, 0.017039,
    0.015625, 0.014328, 0.013139, 0.012049, 0.011049, 0.010132, 0.009291, 0.008520,
    0.007813, 0.007164, 0.006570, 0.006024, 0.005524, 0.005066, 0.004645, 0.000000,
];

// YM3812 Sustain Level table: 3.0 dB per step (2^(-sl / 2)), sl == 15 -> silent.
const SL_GAIN: [f32; 16] = [
    1.000000, 0.707107, 0.500000, 0.353553, 0.250000, 0.176777, 0.125000, 0.088388,
    0.062500, 0.044194, 0.031250, 0.022097, 0.015625, 0.011049, 0.007813, 0.000000,
];

// YM3812 KSL ROM table (indexed by fnum >> 6), in 0.75 dB steps at 3 dB/oct.
const KSL_ROM: [i32; 16] = [0, 32, 40, 45, 48, 51, 53, 55, 56, 58, 59, 60, 61, 62, 63, 64];

// Global LFO increments at 48 kHz (20-bit phase):
//   AM tremolo = 3.7 Hz -> 3.7 * 1048576 / 48000 = 81
//   FM vibrato = 6.1 Hz -> 6.1 * 1048576 / 48000 = 133
const AM_LFO_INC: u32 = 81;
const VIB_LFO_INC: u32 = 133;

// Reverse map: operator index -> OPL channel (0..8), or 255 for unused slots.
const OP_TO_CHAN: [usize; OPL_NUM_OPERATORS] = [
    0, 1, 2, 0, 1, 2, 255, 255, 3, 4, 5, 3, 4, 5, 255, 255, 6, 7, 8, 6, 7, 8,
];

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
    pub phase_inc: u32,
    pub envelope: f32,
    pub stage: u32,
    pub key_on: bool,
    pub freq_hz: f32,
    pub out: f32,
    pub prev_out: f32,
    // Sequencer-driven gain (0..1) and cached KSL/TL/envelope factors.
    pub gain: f32,
    pub eff_level_gain: f32,
    pub sustain_target_val: f32,
    pub attack_inc: f32,
    pub decay_k: f32,
    pub release_k: f32,
}

impl OplOperator {
    pub fn new() -> OplOperator {
        let mut op = OplOperator {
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
            phase_inc: 0,
            envelope: 0.0,
            stage: ENV_OFF,
            key_on: false,
            freq_hz: 0.0,
            out: 0.0,
            prev_out: 0.0,
            gain: 1.0,
            eff_level_gain: 0.0,
            sustain_target_val: 1.0,
            attack_inc: 0.0,
            decay_k: 0.0,
            release_k: 0.0,
        };
        op.recompute_rates(0);
        op
    }

    // Level-register attenuation as an exponential gain (0.75 dB/step).
    pub fn level_gain(&self) -> f32 {
        let l = self.level as usize;
        if l >= 63 {
            0.0
        } else {
            TL_GAIN[l]
        }
    }

    pub fn sustain_target(&self) -> f32 {
        let sl = (self.sustain_level as usize) & 15;
        SL_GAIN[sl]
    }

    fn recompute_rates(&mut self, ksr_shift: u32) {
        self.sustain_target_val = self.sustain_target();
        let ksr_add = if self.ksr { ksr_shift } else { ksr_shift >> 2 };
        if self.attack == 0 {
            self.attack_inc = 0.0;
        } else {
            let eff = (self.attack * 4 + ksr_add).min(63);
            let r = (eff >> 2).min(15);
            let steps = 2.0f32 * (1u32 << (15 - r)) as f32;
            self.attack_inc = 1.0 / steps;
        }
        if self.decay == 0 {
            self.decay_k = 0.0;
        } else {
            let eff = (self.decay * 4 + ksr_add).min(63);
            let r = (eff >> 2).min(15);
            let tc = 24.0f32 * (1u32 << (15 - r)) as f32;
            self.decay_k = 1.0 / tc;
        }
        if self.release == 0 {
            self.release_k = 0.0;
        } else {
            let eff = (self.release * 4 + ksr_add).min(63);
            let r = (eff >> 2).min(15);
            let tc = 24.0f32 * (1u32 << (15 - r)) as f32;
            self.release_k = 1.0 / tc;
        }
    }

    fn recompute_level(&mut self, fnum: u32, block: u32) {
        if self.level >= 63 {
            self.eff_level_gain = 0.0;
            return;
        }
        let mut ksl_atten: i32 = 0;
        if self.ksl != 0 {
            let base = KSL_ROM[((fnum >> 6) & 15) as usize] - 8 * (7 - (block as i32));
            if base > 0 {
                // OPL2 KSL bits: 1 = 1.5 dB/oct, 2 = 3.0 dB/oct, 3 = 6.0 dB/oct.
                // Note register encoding: bit 1 is 3 dB, bit 0 is 1.5 dB ->
                // 0=none, 1=3dB (no: 1=1.5dB? Hardware swaps 1 & 2:
                // 00=0, 10=1.5 dB/oct, 01=3.0 dB/oct, 11=6.0 dB/oct).
                ksl_atten = match self.ksl {
                    2 => base >> 2,
                    1 => base >> 1,
                    3 => base,
                    _ => 0,
                };
            }
        }
        let total = (self.level as i32 + ksl_atten).min(63) as usize;
        self.eff_level_gain = TL_GAIN[total];
    }
}

impl Clone for OplOperator {
    fn clone(&self) -> OplOperator {
        OplOperator {
            tremolo: self.tremolo,
            vibrato: self.vibrato,
            sustain_flag: self.sustain_flag,
            ksr: self.ksr,
            mult: self.mult,
            ksl: self.ksl,
            level: self.level,
            attack: self.attack,
            decay: self.decay,
            sustain_level: self.sustain_level,
            release: self.release,
            waveform: self.waveform,
            phase: self.phase,
            phase_inc: self.phase_inc,
            envelope: self.envelope,
            stage: self.stage,
            key_on: self.key_on,
            freq_hz: self.freq_hz,
            out: self.out,
            prev_out: self.prev_out,
            gain: self.gain,
            eff_level_gain: self.eff_level_gain,
            sustain_target_val: self.sustain_target_val,
            attack_inc: self.attack_inc,
            decay_k: self.decay_k,
            release_k: self.release_k,
        }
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
    pub am_phase: u32,
    pub vib_phase: u32,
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
        let ops: [OplOperator; OPL_NUM_OPERATORS] = [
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
        Opl {
            ops: ops,
            channels: [OplChannel::new(); OPL_NUM_CHANNELS],
            sine: sine,
            am_phase: 0,
            vib_phase: 0,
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
        self.am_phase = 0;
        self.vib_phase = 0;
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
    pub fn opl_freq_hz(fnum: u32, block: u32) -> f32 {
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

    fn ksr_key_code(fnum: u32, block: u32) -> u32 {
        ((block & 7) << 1) | ((fnum >> 9) & 1)
    }

    fn update_op_freq(&mut self, op: usize, ch: usize) {
        let fnum = self.channels[ch].fnum;
        let block = self.channels[ch].block;
        let f = Opl::opl_freq_hz(fnum, block);
        let mult = MULT_X2[self.ops[op].mult as usize] as f32 * 0.5;
        let freq_hz = f * mult;
        self.ops[op].freq_hz = freq_hz;
        self.ops[op].phase_inc = if freq_hz <= 0.0 {
            0
        } else {
            ((freq_hz * ((PHASE_CYCLE as f32) / (OPL_SAMPLE_RATE as f32))) as u32) & 0xffffffff
        };
        self.ops[op].recompute_level(fnum, block);
        self.ops[op].recompute_rates(Opl::ksr_key_code(fnum, block));
    }

    fn update_channel_freqs(&mut self, ch: usize) {
        let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
        let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
        self.update_op_freq(mod_op, ch);
        self.update_op_freq(car_op, ch);
    }

    // Write one OPL register (bank in the high bits; bank 0 in OPL2 mode).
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
                let ch = OP_TO_CHAN[op];
                if ch < OPL_NUM_CHANNELS {
                    self.update_op_freq(op, ch);
                }
            }
        } else if addr >= 0x40 && addr < 0x40 + 0x16 {
            let op = (addr - 0x40) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].ksl = (v >> 6) & 0x03;
                self.ops[op].level = v & 0x3f;
                let ch = OP_TO_CHAN[op];
                if ch < OPL_NUM_CHANNELS {
                    let fnum = self.channels[ch].fnum;
                    let block = self.channels[ch].block;
                    self.ops[op].recompute_level(fnum, block);
                } else {
                    self.ops[op].eff_level_gain = self.ops[op].level_gain();
                }
            }
        } else if addr >= 0x60 && addr < 0x60 + 0x16 {
            let op = (addr - 0x60) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].attack = (v >> 4) & 0x0f;
                self.ops[op].decay = v & 0x0f;
                let ch = OP_TO_CHAN[op];
                let kc = if ch < OPL_NUM_CHANNELS {
                    Opl::ksr_key_code(self.channels[ch].fnum, self.channels[ch].block)
                } else {
                    0
                };
                self.ops[op].recompute_rates(kc);
            }
        } else if addr >= 0x80 && addr < 0x80 + 0x16 {
            let op = (addr - 0x80) as usize;
            if op < OPL_NUM_OPERATORS {
                self.ops[op].sustain_level = (v >> 4) & 0x0f;
                self.ops[op].release = v & 0x0f;
                let ch = OP_TO_CHAN[op];
                let kc = if ch < OPL_NUM_CHANNELS {
                    Opl::ksr_key_code(self.channels[ch].fnum, self.channels[ch].block)
                } else {
                    0
                };
                self.ops[op].recompute_rates(kc);
            }
        } else if addr >= 0xa0 && addr < 0xa0 + OPL_NUM_CHANNELS as u32 {
            let ch = (addr - 0xa0) as usize;
            self.channels[ch].fnum = (self.channels[ch].fnum & 0x300) | v;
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
            self.ops[op].envelope = 0.0;
            self.ops[op].stage = if self.ops[op].attack == 0 {
                ENV_OFF
            } else {
                ENV_ATTACK
            };
            self.ops[op].key_on = true;
            self.ops[op].out = 0.0;
            self.ops[op].prev_out = 0.0;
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

    // One envelope step for one operator (zero divisions; uses cached rates).
    fn step_envelope(&mut self, op: usize) {
        let o = &mut self.ops[op];
        let stage = o.stage;
        if stage == ENV_OFF {
            o.envelope = 0.0;
            o.out = 0.0;
            o.prev_out = 0.0;
            return;
        }
        if stage == ENV_ATTACK {
            o.envelope = o.envelope + o.attack_inc;
            if o.envelope >= 1.0 {
                o.envelope = 1.0;
                o.stage = ENV_DECAY;
            }
        } else if stage == ENV_DECAY {
            let k = o.decay_k;
            if o.sustain_flag {
                let target = o.sustain_target_val;
                o.envelope = o.envelope + (target - o.envelope) * k;
                if (o.envelope - target).abs() < 0.0005 {
                    o.envelope = target;
                    o.stage = ENV_SUSTAIN;
                }
            } else {
                // Non-sustaining (percussive) operator decays toward silence.
                o.envelope = o.envelope * (1.0 - k);
                if o.envelope < 0.0005 {
                    o.envelope = 0.0;
                    o.stage = ENV_OFF;
                }
            }
        } else if stage == ENV_SUSTAIN {
            o.envelope = o.sustain_target_val;
        } else if stage == ENV_RELEASE {
            o.envelope = o.envelope * (1.0 - o.release_k);
            if o.envelope < 0.0005 {
                o.envelope = 0.0;
                o.stage = ENV_OFF;
            }
        }
    }

    fn wave(&self, waveform: u32, phase: u32) -> f32 {
        let idx = ((phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1);
        let s = self.sine[idx];
        match waveform {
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

    // Render one mono sample (-1..1). The sequencer/mixer scales it to i16
    // and duplicates it to stereo.
    pub fn render_sample(&mut self) -> f32 {
        self.am_phase = self.am_phase.wrapping_add(AM_LFO_INC);
        self.vib_phase = self.vib_phase.wrapping_add(VIB_LFO_INC);
        let am_s = self.sine[((self.am_phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1)];
        let vib_s = self.sine[((self.vib_phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1)];
        // OPL2 standard AM depth ~1.0 dB (0.89..1.0), vibrato ~7 cents (+-0.4%).
        let am_mod = 1.0 - 0.11 * (0.5 + 0.5 * am_s);
        let vib_scale = vib_s * 0.004;

        let mut mix: f32 = 0.0;
        let mut ch: usize = 0;
        while ch < OPL_NUM_CHANNELS {
            let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
            if self.channels[ch].key_on || self.ops[car_op].stage != ENV_OFF {
                let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
                self.step_envelope(mod_op);
                self.step_envelope(car_op);

                // Modulator with YM3812 2-sample averaged feedback.
                let fb = self.channels[ch].feedback;
                let fb_phase: i32 = if fb == 0 {
                    0
                } else {
                    let fb_sum = self.ops[mod_op].out + self.ops[mod_op].prev_out;
                    (fb_sum * ((1u32 << fb) as f32) * 2048.0) as i32
                };
                let mod_phase =
                    (self.ops[mod_op].phase as i32).wrapping_add(fb_phase) as u32;
                let mod_am = if self.ops[mod_op].tremolo { am_mod } else { 1.0 };
                let mod_wf = self.ops[mod_op].waveform;
                let mod_out = self.wave(mod_wf, mod_phase)
                    * self.ops[mod_op].envelope
                    * self.ops[mod_op].eff_level_gain
                    * self.ops[mod_op].gain
                    * mod_am;
                self.ops[mod_op].prev_out = self.ops[mod_op].out;
                self.ops[mod_op].out = mod_out;
                let mod_inc = if self.ops[mod_op].vibrato {
                    let inc = self.ops[mod_op].phase_inc as f32;
                    (inc + inc * vib_scale) as u32
                } else {
                    self.ops[mod_op].phase_inc
                };
                self.ops[mod_op].phase = self.ops[mod_op].phase.wrapping_add(mod_inc);

                // Carrier: FM (YM3812 +-4 cycles at full modulator) or additive.
                let car_am = if self.ops[car_op].tremolo { am_mod } else { 1.0 };
                let car_wf = self.ops[car_op].waveform;
                let car_amp = self.ops[car_op].envelope
                    * self.ops[car_op].eff_level_gain
                    * self.ops[car_op].gain
                    * car_am;
                let car_out: f32;
                if self.channels[ch].connection == 0 {
                    let bend = (mod_out * (4.0 * (PHASE_CYCLE as f32))) as i32;
                    let car_phase =
                        (self.ops[car_op].phase as i32).wrapping_add(bend) as u32;
                    car_out = self.wave(car_wf, car_phase) * car_amp;
                } else {
                    car_out = self.wave(car_wf, self.ops[car_op].phase) * car_amp;
                    mix = mix + mod_out * 0.5;
                }
                self.ops[car_op].prev_out = self.ops[car_op].out;
                self.ops[car_op].out = car_out;
                let car_inc = if self.ops[car_op].vibrato {
                    let inc = self.ops[car_op].phase_inc as f32;
                    (inc + inc * vib_scale) as u32
                } else {
                    self.ops[car_op].phase_inc
                };
                self.ops[car_op].phase = self.ops[car_op].phase.wrapping_add(car_inc);
                mix = mix + car_out;
            }
            ch = ch + 1;
        }
        // Nine voices summed: scale to avoid clipping while preserving punch.
        let s = mix * 0.35;
        if s > 1.0 {
            1.0
        } else if s < -1.0 {
            -1.0
        } else {
            s
        }
    }

    // Render frames of mono samples into out (interleaved stereo is the
    // mixer's job). Uses 8-sample batches with hoisted active channels and
    // GamePKG 8-wide SIMD (AVX2/SSE2/NEON/generic) for channel mixing & gain.
    pub fn render_opl(&mut self, out: &mut [f32], frames: usize) {
        let n = if frames < out.len() { frames } else { out.len() };
        let mut active = [0usize; OPL_NUM_CHANNELS];
        let mut active_n: usize = 0;
        let mut ch: usize = 0;
        while ch < OPL_NUM_CHANNELS {
            let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
            if self.channels[ch].key_on || self.ops[car_op].stage != ENV_OFF {
                active[active_n] = ch;
                active_n = active_n + 1;
            }
            ch = ch + 1;
        }
        if active_n == 0 {
            self.am_phase = self.am_phase.wrapping_add(AM_LFO_INC.wrapping_mul(n as u32));
            self.vib_phase = self.vib_phase.wrapping_add(VIB_LFO_INC.wrapping_mul(n as u32));
            out[..n].fill(0.0);
            return;
        }
        let gain_v = [0.35f32; 8];
        let mut i: usize = 0;
        while i + 8 <= n {
            // Update AM/Vibrato LFOs once per 8-sample block (6 kHz update for
            // 3.7 Hz / 6.1 Hz LFOs — finer than YM3812's hardware 64-sample LFO).
            self.am_phase = self.am_phase.wrapping_add(AM_LFO_INC * 8);
            self.vib_phase = self.vib_phase.wrapping_add(VIB_LFO_INC * 8);
            let am_s = self.sine[((self.am_phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1)];
            let vib_s =
                self.sine[((self.vib_phase >> (PHASE_BITS - 10)) as usize) & (SINE_LEN - 1)];
            let am_mod = 1.0 - 0.11 * (0.5 + 0.5 * am_s);
            let vib_scale = vib_s * 0.004;

            let mut mix8 = [0.0f32; 8];
            let mut ai: usize = 0;
            while ai < active_n {
                let ch = active[ai];
                let mod_op = crate::opl_tables::VOICE_OPERATORS_MOD[ch];
                let car_op = crate::opl_tables::VOICE_OPERATORS_CAR[ch];
                if self.channels[ch].key_on || self.ops[car_op].stage != ENV_OFF {
                    let fb = self.channels[ch].feedback;
                    let fb_scale = if fb == 0 { 0.0f32 } else { ((1u32 << fb) as f32) * 2048.0 };
                    let conn = self.channels[ch].connection;
                    let mod_wf = self.ops[mod_op].waveform;
                    let car_wf = self.ops[car_op].waveform;
                    let mod_base_amp = self.ops[mod_op].eff_level_gain
                        * self.ops[mod_op].gain
                        * if self.ops[mod_op].tremolo { am_mod } else { 1.0 };
                    let car_base_amp = self.ops[car_op].eff_level_gain
                        * self.ops[car_op].gain
                        * if self.ops[car_op].tremolo { am_mod } else { 1.0 };
                    let mod_inc = if self.ops[mod_op].vibrato {
                        let inc = self.ops[mod_op].phase_inc as f32;
                        (inc + inc * vib_scale) as u32
                    } else {
                        self.ops[mod_op].phase_inc
                    };
                    let car_inc = if self.ops[car_op].vibrato {
                        let inc = self.ops[car_op].phase_inc as f32;
                        (inc + inc * vib_scale) as u32
                    } else {
                        self.ops[car_op].phase_inc
                    };
                    let mut ch8 = [0.0f32; 8];
                    let mut k: usize = 0;
                    while k < 8 {
                        self.step_envelope(mod_op);
                        self.step_envelope(car_op);
                        let fb_phase: i32 = if fb == 0 {
                            0
                        } else {
                            ((self.ops[mod_op].out + self.ops[mod_op].prev_out) * fb_scale) as i32
                        };
                        let mod_phase =
                            (self.ops[mod_op].phase as i32).wrapping_add(fb_phase) as u32;
                        let mod_out =
                            self.wave(mod_wf, mod_phase) * self.ops[mod_op].envelope * mod_base_amp;
                        self.ops[mod_op].prev_out = self.ops[mod_op].out;
                        self.ops[mod_op].out = mod_out;
                        self.ops[mod_op].phase = self.ops[mod_op].phase.wrapping_add(mod_inc);

                        let car_amp = self.ops[car_op].envelope * car_base_amp;
                        let sample: f32;
                        if conn == 0 {
                            let bend = (mod_out * (4.0 * (PHASE_CYCLE as f32))) as i32;
                            let car_phase =
                                (self.ops[car_op].phase as i32).wrapping_add(bend) as u32;
                            let car_out = self.wave(car_wf, car_phase) * car_amp;
                            self.ops[car_op].prev_out = self.ops[car_op].out;
                            self.ops[car_op].out = car_out;
                            sample = car_out;
                        } else {
                            let car_out = self.wave(car_wf, self.ops[car_op].phase) * car_amp;
                            self.ops[car_op].prev_out = self.ops[car_op].out;
                            self.ops[car_op].out = car_out;
                            sample = car_out + mod_out * 0.5;
                        }
                        self.ops[car_op].phase = self.ops[car_op].phase.wrapping_add(car_inc);
                        ch8[k] = sample;
                        k = k + 1;
                    }
                    mix8 = crate::gamepkg::simd_f32x8_add(mix8, ch8);
                }
                ai = ai + 1;
            }
            let scaled = crate::gamepkg::simd_f32x8_mul(mix8, gain_v);
            let dst = &mut out[i..i + 8];
            let mut k: usize = 0;
            while k < 8 {
                let s = scaled[k];
                dst[k] = if s > 1.0 {
                    1.0
                } else if s < -1.0 {
                    -1.0
                } else {
                    s
                };
                k = k + 1;
            }
            i = i + 8;
        }
        while i < n {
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
