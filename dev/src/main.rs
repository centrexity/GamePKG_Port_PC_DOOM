// doom-dev: headless development harness for the DOOM guest.
//
// Loads a WAD from disk (the package path reads it through the ROM
// grant instead), runs the engine's ticks, and prints framebuffer
// hashes. This binary is dev-only and never ships in the package;
// it may use std::fs / std::env, which the guest library must not.
//
//   doom-dev --wad /path/DOOM.WAD --title
//       Render the title screen once, print the framebuffer hash.
//   doom-dev --wad /path/DOOM.WAD --framehash --frames 300
//       Run N ticks, print one hash per frame.
//   doom-dev --wad /path/DOOM.WAD --frames 300
//       Run N ticks, print only the final hash.
//   doom-dev --wad /path/DOOM.WAD --demo demo1 [--frames 4000]
//       Play one demo to the end (single-demo mode: the run
//       stops when the demo ends), print the demo-state hash,
//       the demo tic count, and the final frame hash.
//   doom-dev --wad /path/DOOM.WAD --menu ESC,DOWN,ENTER
//       Apply one scripted key per tic (down for that tic,
//       up after), print the menu state and final frame hash.
//   doom-dev --wad /path/DOOM.WAD --attract [--frames 5000]
//       Run the attract loop, logging each state change
//       (title -> demo -> credit ...), print the final hash.
//   doom-dev --wad /path/DOOM.WAD --play UP:20,USE:2,UP:50,FIRE:15
//       Start a new game (E1M1, Medium) and apply one
//       scripted key set per tic: each segment is
//       KEYS:COUNT, KEYS '+'-joined (UP/DOWN/LEFT/RIGHT to
//       move/turn, FIRE, USE, RUN, STRAFE, STRAFE_L,
//       STRAFE_R). Prints the resulting sim state
//       (position, health, ammo, kills, monsters alive)
//       and the sim hash — the Phase 3 scripted-play
//       evidence: move, fire, open a door in E1M1.
//
//   doom-dev --wad /path/DOOM.WAD --idle 70 [--skill 3]
//       Start a new game (E1M1) and run exactly N tics
//       with no input — the counterpart of the C reference
//       harness's idle `-warp 1 1` captures. Tick 1 loads
//       the level and runs the first level tic, so N ticks
//       give leveltime N. --play cannot do this: its five
//       settle tics and per-segment idle tic make
//       leveltime 1 unreachable, and every segment holds
//       a key down. --skill N (0 Baby .. 4 Nightmare,
//       default 2 Medium) also applies to --play; the
//       reference idle captures used -skill 4, i.e.
//       Ultra-Violence = Hard = 3. --episode E --map M
//       (default 1, 1) choose the level for --idle/--play.
//
//   Any mode accepts --dump <path>: the final video.frame
//   is written to <path> as raw 64,000 paletted bytes
//   (row-major, top row first, no header) — the format the
//   pixel comparison uses.
//   Any mode accepts --audio <path>: the PCM the sound
//   system submitted to the host is written to <path> as a
//   48 kHz stereo s16 WAV, and an audio summary is printed
//   (frames, peak, RMS, non-silent frames, submit calls,
//   per-SFX trigger counts, music state). The shim's
//   audio_submit_stereo drops samples in real runs; the
//   dev sink in gamepkg.rs records them instead.
//
//   doom-dev --wad /path/DOOM.WAD --frametimes <scenario>
//       Phase 6 frame-time measurement: run one scenario
//       and time every doom.tick() (the guest tick+render
//       work game_tick does in a real package) in wall-clock
//       microseconds, printing one line per tic plus a
//       summary (count, mean, p50/p95/p99, worst frame with
//       tic + leveltime, count over 10 ms). Scenarios:
//       title, demo1/2/3, attract, play, idle-e1m1,
//       idle-e1m5, heavy. Headless, no vsync, no host
//       overhead: guest times only, the same proxy the
//       other ports' dev-harness measurements use.
//
// The hash is FNV-1a over the 320x200 paletted framebuffer plus
// the frame counter, printed as 8 hex digits. Deterministic:
// the same run twice prints the same hashes. The demo-state
// hash is FNV-1a over the demo ticcmds plus the gametic; two
// runs of the same demo print the same demo hash.

use doom::input;
use doom::video::{SCREEN_H, SCREEN_SIZE, SCREEN_W};
use doom::Doom;

const DEFAULT_WAD: &str = "/home/hatch/workspace/gamepkg-ports-staging/doom/DOOM.WAD";

fn fnv1a(frame: &[u8], counter: u64) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    let mut i: usize = 0;
    while i < frame.len() {
        h = (h ^ (frame[i] as u32)).wrapping_mul(0x01000193);
        i = i + 1;
    }
    let mut n = counter;
    let mut k: usize = 0;
    while k < 8 {
        h = (h ^ ((n & 0xff) as u32)).wrapping_mul(0x01000193);
        n = n >> 8;
        k = k + 1;
    }
    h
}

// One script token -> a DOOM key code. Letters are lowercase
// (the menu's shortcut / confirm keys are lowercase).
fn script_key(token: &str) -> Option<u8> {
    match token {
        "ESC" => Some(input::KEY_ESCAPE),
        "UP" => Some(input::KEY_UPARROW),
        "DOWN" => Some(input::KEY_DOWNARROW),
        "LEFT" => Some(input::KEY_LEFTARROW),
        "RIGHT" => Some(input::KEY_RIGHTARROW),
        "ENTER" => Some(input::KEY_ENTER),
        "BACKSPACE" => Some(input::KEY_BACKSPACE),
        "SPACE" => Some(input::KEY_SPACE),
        "TAB" => Some(input::KEY_TAB),
        "MAP" => Some(input::KEY_TAB),
        "Y" => Some(b'y'),
        "N" => Some(b'n'),
        "F1" => Some(input::KEY_F1),
        "F2" => Some(input::KEY_F2),
        "F3" => Some(input::KEY_F3),
        "F4" => Some(input::KEY_F4),
        "F5" => Some(input::KEY_F5),
        "F6" => Some(input::KEY_F6),
        "F7" => Some(input::KEY_F7),
        "F8" => Some(input::KEY_F8),
        "F9" => Some(input::KEY_F9),
        "F10" => Some(input::KEY_F10),
        "F11" => Some(input::KEY_F11),
        "F12" => Some(input::KEY_F12),
        "EQUALS" => Some(input::KEY_EQUALS),
        "MINUS" => Some(input::KEY_MINUS),
        _ => {
            let b = token.as_bytes();
            if b.len() == 1 {
                let c = b[0];
                if c >= b'A' && c <= b'Z' {
                    Some(c + 32)
                } else if (c >= b'0' && c <= b'9') || c == b'=' || c == b'-' {
                    Some(c)
                } else {
                    None
                }
            } else {
                None
            }
        }
    }
}

fn state_name(doom: &Doom) -> &'static str {
    match doom.game.state {
        doom::g_game::GameState::LEVEL => "LEVEL",
        doom::g_game::GameState::INTERMISSION => "INTERMISSION",
        doom::g_game::GameState::FINALE => "FINALE",
        doom::g_game::GameState::DEMOSCREEN => "DEMOSCREEN",
    }
}

// One play-script segment -> the keys it holds down.
// Segment form is KEYS:COUNT; KEYS is '+'-joined.
fn play_keys(token: &str) -> Option<u8> {
    match token {
        "2" => return Some(b'2'),
        "3" => return Some(b'3'),
        "4" => return Some(b'4'),
        "5" => return Some(b'5'),
        "6" => return Some(b'6'),
        "7" => return Some(b'7'),
        _ => {}
    }
    match token {
        "UP" => Some(input::KEY_UPARROW),
        "DOWN" => Some(input::KEY_DOWNARROW),
        "LEFT" => Some(input::KEY_LEFTARROW),
        "RIGHT" => Some(input::KEY_RIGHTARROW),
        "FIRE" => Some(input::KEY_FIRE),
        "USE" => Some(input::KEY_USE),
        "RUN" => Some(input::KEY_RSHIFT),
        "STRAFE" => Some(input::KEY_RALT),
        "STRAFE_L" => Some(input::KEY_STRAFE_L),
        "STRAFE_R" => Some(input::KEY_STRAFE_R),
        "TAB" => Some(input::KEY_TAB),
        "MAP" => Some(input::KEY_TAB),
        _ => {
            // Single letters (A-Z -> lowercase) and digits
            // so a play script can type cheats (idclev + 2
            // digits) and automap keys.
            let b = token.as_bytes();
            if b.len() == 1 {
                let c = b[0];
                if c >= b'A' && c <= b'Z' {
                    Some(c + 32)
                } else if (c >= b'a' && c <= b'z') || (c >= b'0' && c <= b'9') {
                    Some(c)
                } else {
                    None
                }
            } else {
                None
            }
        }
    }
}

// Live monsters: mobjs with MF_COUNTKILL that are still
// alive (not removed, health > 0).
fn monsters_alive(doom: &Doom) -> usize {
    let mut n: usize = 0;
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        let m = &doom.level.mobjs[i];
        if !m.removed && m.health > 0 && m.flags & doom::p_mobj::MF_COUNTKILL != 0 {
            n = n + 1;
        }
        i = i + 1;
    }
    n
}

// Print the sim state after a --play run: the console
// player's position (map units), facing (degrees), health,
// ammo and counts, plus monsters alive and the sim hash.
fn print_sim_state(doom: &Doom, label: &str) {
    let p = &doom.game.players[doom.game.console_player];
    let (x, y, z, angle, zraw, floorz) = match p.mo {
        Some(m) if m < doom.level.mobjs.len() => {
            let mo = &doom.level.mobjs[m];
            (
                mo.x / doom::fixed::FRACUNIT,
                mo.y / doom::fixed::FRACUNIT,
                mo.z / doom::fixed::FRACUNIT,
                ((mo.angle as u64 * 360) >> 32) as u32,
                mo.z,
                mo.floorz,
            )
        }
        _ => (0, 0, 0, 0, 0, 0),
    };
    let mut owned: u32 = 0;
    let mut k: usize = 0;
    while k < p.weaponowned.len() {
        if p.weaponowned[k] {
            owned = owned | (1 << k);
        }
        k = k + 1;
    }
    println!(
        "{}: state={} episode={} map={} leveltime={} pos=({},{},{}) zraw={} floorz={} angle={} health={} armor={} cheats={} ammo=[{},{},{},{}] wpn={} owned={:#x} cards={:?} kills={}/{} items={}/{} secrets={}/{} monsters_alive={} sim_hash={:08x}",
        label,
        state_name(doom),
        doom.game.episode,
        doom.game.map,
        doom.level.leveltime,
        x,
        y,
        z,
        zraw,
        floorz,
        angle,
        p.health,
        p.armorpoints,
        p.cheats,
        p.ammo[0],
        p.ammo[1],
        p.ammo[2],
        p.ammo[3],
        p.readyweapon.as_usize(),
        owned,
        p.cards,
        p.killcount,
        doom.level.totalkills,
        p.itemcount,
        doom.level.totalitems,
        p.secretcount,
        doom.level.totalsecret,
        monsters_alive(doom),
        doom.sim_hash()
    );
}

// Per-tic player trace line (dev-only, t211 investigation):
// leveltime, raw fixed x/y/z/momx/momy/momz/floorz, raw angle,
// health, M_Random index, P_Random index — same columns as the
// C harness trace.
fn print_trace(doom: &Doom) {
    let p = &doom.game.players[doom.game.console_player];
    if let Some(m) = p.mo {
        if m < doom.level.mobjs.len() {
            let mo = &doom.level.mobjs[m];
            println!(
                "{} {} {} {} {} {} {} {} {} {} {} {}",
                doom.level.leveltime,
                mo.x,
                mo.y,
                mo.z,
                mo.momx,
                mo.momy,
                mo.momz,
                mo.floorz,
                mo.angle,
                p.health,
                doom.random.index,
                doom.random.p_index
            );
        }
    }
}

// One-shot mobj dump (dev-only, t211 investigation): every live
// mobj at the current leveltime, in the C harness format:
// type x y z angle state health target (-1 if none).
fn write_mobdump(doom: &Doom, path: &str) {
    use std::io::Write;
    let mut out = match std::fs::File::create(path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("doom-dev: cannot write mobdump {}: {}", path, e);
            return;
        }
    };
    let _ = writeln!(
        out,
        "type x y z angle state health target tics movecount movedir reactiontime threshold lastlook"
    );
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        let mo = &doom.level.mobjs[i];
        if !mo.removed {
            let target = match mo.target {
                Some(t) if t < doom.level.mobjs.len() => {
                    doom.level.mobjs[t].mobj_type as i32
                }
                _ => -1,
            };
            let _ = writeln!(
                out,
                "{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
                mo.mobj_type as i32,
                mo.x,
                mo.y,
                mo.z,
                mo.angle,
                mo.state as i32,
                mo.health,
                target,
                mo.tics,
                mo.movecount,
                mo.movedir,
                mo.reactiontime,
                mo.threshold,
                mo.lastlook
            );
        }
        i = i + 1;
    }
}

// Write the final framebuffer as raw 64,000 paletted bytes
// (row-major, top row first, no header) — the pixel
// comparison format. Exits 2 on a write failure.
// Write the captured submitted audio as a 48 kHz stereo
// s16 WAV and print the audio summary (dev-only: the
// capture buffer lives in the gamepkg shim, never in the
// guest library).
fn write_audio(path: &str, doom: &Doom) {
    let (samples, submits) = doom::gamepkg::audio_capture_take();
    let frames = samples.len() / 2;
    let mut peak: i32 = 0;
    let mut sum_sq: f64 = 0.0;
    let mut non_silent: u64 = 0;
    let mut f: usize = 0;
    while f < frames {
        let l = samples[f * 2] as i32;
        let r = samples[f * 2 + 1] as i32;
        if l != 0 || r != 0 {
            non_silent = non_silent + 1;
        }
        let al = if l < 0 { -l } else { l };
        let ar = if r < 0 { -r } else { r };
        if al > peak {
            peak = al;
        }
        if ar > peak {
            peak = ar;
        }
        sum_sq = sum_sq + (l as f64) * (l as f64) + (r as f64) * (r as f64);
        f = f + 1;
    }
    let rms = if samples.len() > 0 {
        (sum_sq / samples.len() as f64).sqrt()
    } else {
        0.0
    };
    // 44-byte WAV header, PCM16 stereo 48 kHz.
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav: Vec<u8> = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&192000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for v in &samples {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    match std::fs::write(path, &wav) {
        Ok(_) => {}
        Err(e) => eprintln!("doom-dev: cannot write audio {}: {}", path, e),
    }
    println!(
        "audio {}: frames={} peak={} rms={:.1} non_silent_frames={} submits={} sfx_started_total={} music_song={} music_notes_started={} music_notes_stolen={} music_loops={}",
        path,
        frames,
        peak,
        rms,
        non_silent,
        submits,
        doom.sound.started_total,
        if doom.sound.music_has_song {
            doom::sounds::MUSIC_NAMES[doom.sound.music_id.as_usize()]
        } else {
            "none"
        },
        doom.sound.music.notes_started,
        doom.sound.music.notes_stolen,
        doom.sound.music.loops_done
    );
    let mut i: usize = 0;
    while i < doom::sounds::NUMSFX {
        let n = doom.sound.started[i];
        if n > 0 {
            println!(
                "audio sfx {}: {}",
                doom::sounds::SFX_INFO[i].name, n
            );
        }
        i = i + 1;
    }
}

fn write_dump(path: &str, frame: &[u8]) {
    match std::fs::write(path, frame) {
        Ok(()) => println!("dumped {} ({} bytes)", path, SCREEN_SIZE),
        Err(e) => {
            eprintln!("doom-dev: cannot write dump {}: {}", path, e);
            std::process::exit(2);
        }
    }
}

// Dev-only visplane dump (gap-1 investigation): every visplane's
// key and top/bottom arrays, in the same text format as the C
// harness's R_DumpPlanesDbg, so the two can be diffed directly.
fn write_planedump(doom: &Doom, path: &str) {
    let mut out = String::new();
    out.push_str(&format!("numvisplanes {}\n", doom.render.num_visplanes));
    let mut i: usize = 0;
    while i < doom.render.num_visplanes {
        let pl = &doom.render.visplanes[i];
        out.push_str(&format!(
            "plane {} height {} picnum {} lightlevel {} minx {} maxx {}\n",
            i, pl.height, pl.picnum, pl.lightlevel, pl.minx, pl.maxx
        ));
        out.push_str(" top");
        let mut x: usize = 0;
        while x < 320 {
            out.push_str(&format!(" {}", pl.top[x]));
            x = x + 1;
        }
        out.push_str("\n bottom");
        let mut x: usize = 0;
        while x < 320 {
            out.push_str(&format!(" {}", pl.bottom[x]));
            x = x + 1;
        }
        out.push_str("\n");
        i = i + 1;
    }
    match std::fs::write(path, out) {
        Ok(()) => println!("planedumped {}", path),
        Err(e) => {
            eprintln!("doom-dev: cannot write planedump {}: {}", path, e);
            std::process::exit(2);
        }
    }
}

// Dev-only vissprite dump (gap-1 investigation), appended to
// the plane dump: every projected sprite in array order with
// its screen range, scale, column step and patch lump.
fn write_spritedump(doom: &Doom, path: &str) {
    use std::io::Write;
    let mut f = match std::fs::OpenOptions::new().append(true).open(path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("doom-dev: cannot append spritedump {}: {}", path, e);
            std::process::exit(2);
        }
    };
    let mut out = String::new();
    out.push_str(&format!("numvissprites {}\n", doom.render.num_vissprites));
    let mut i: usize = 0;
    while i < doom.render.num_vissprites {
        let s = doom.render.vissprites[i];
        let pname = match doom.wad.get_lump((s.patch + doom.rdata.firstspritelump) as usize) {
            Some(l) => {
                let mut n = String::new();
                let mut k: usize = 0;
                while k < 8 && l.name[k] != 0 {
                    n.push(l.name[k] as char);
                    k = k + 1;
                }
                n
            }
            None => String::from("?"),
        };
        out.push_str(&format!(
            "sprite {} patch={} x1={} x2={} gx={} gy={} gz={} gzt={} scale={} xiscale={} startfrac={} texturemid={} colormap={} flags={}\n",
            i, pname, s.x1, s.x2, s.gx, s.gy, s.gz, s.gzt, s.scale, s.xiscale, s.startfrac,
            s.texturemid, s.colormap, s.mobjflags
        ));
        i = i + 1;
    }
    if f.write_all(out.as_bytes()).is_err() {
        eprintln!("doom-dev: cannot write spritedump {}", path);
        std::process::exit(2);
    }
}

// Dev-only drawseg dump (gap-1 investigation), appended to the
// plane dump: every drawseg with its sprite clip arrays, in the
// same format as the C harness's R_DumpDrawSegsDbg.
fn write_drawsegdump(doom: &Doom, path: &str) {
    use std::io::Write;
    let mut f = match std::fs::OpenOptions::new().append(true).open(path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("doom-dev: cannot append drawsegdump {}: {}", path, e);
            std::process::exit(2);
        }
    };
    let mut out = String::new();
    out.push_str(&format!("numdrawsegs {}\n", doom.render.num_drawsegs));
    let mut i: usize = 0;
    while i < doom.render.num_drawsegs {
        let ds = doom.render.drawsegs[i];
        out.push_str(&format!(
            "drawseg {} x1={} x2={} scale1={} scale2={} silhouette={} bsilheight={} tsilheight={}\n",
            i, ds.x1, ds.x2, ds.scale1, ds.scale2, ds.silhouette, ds.bsilheight, ds.tsilheight
        ));
        match ds.sprtopclip {
            Some(off) => {
                out.push_str(" sprtopclip");
                let mut x = ds.x1;
                while x <= ds.x2 {
                    let idx = off.wrapping_add(x as usize);
                    let v = if idx < doom.render.openings.len() {
                        doom.render.openings[idx]
                    } else {
                        0
                    };
                    out.push_str(&format!(" {}", v));
                    x = x + 1;
                }
                out.push_str("\n");
            }
            None => out.push_str(" sprtopclip none\n"),
        }
        match ds.sprbottomclip {
            Some(off) => {
                out.push_str(" sprbottomclip");
                let mut x = ds.x1;
                while x <= ds.x2 {
                    let idx = off.wrapping_add(x as usize);
                    let v = if idx < doom.render.openings.len() {
                        doom.render.openings[idx]
                    } else {
                        0
                    };
                    out.push_str(&format!(" {}", v));
                    x = x + 1;
                }
                out.push_str("\n");
            }
            None => out.push_str(" sprbottomclip none\n"),
        }
        i = i + 1;
    }
    if f.write_all(out.as_bytes()).is_err() {
        eprintln!("doom-dev: cannot write drawsegdump {}", path);
        std::process::exit(2);
    }
}

fn pagename(doom: &Doom) -> String {
    let n = doom.game.pagename;
    let mut s = String::new();
    let mut i: usize = 0;
    while i < 8 && n[i] != 0 {
        s.push(n[i] as char);
        i = i + 1;
    }
    s
}

// ---- Phase 6 frame-time measurement (main.rs only) ----
//
// FrameTimes times one doom.tick() per tic — the guest
// tick+render work game_tick does in a real package — in
// wall-clock microseconds, printing one line per tic plus a
// summary (count, mean, p50/p95/p99, worst frame with its
// tic number and leveltime, count of frames over 10 ms).
// The dev harness is headless with no vsync and no host
// overhead, so these are guest tick+render times, not
// real-package frame times — the best available proxy, and
// the same method the other ports' dev-harness measurements
// use.
//
// The ports' standard is zero frames over 10 ms,
// reproducible, not host noise: a frame over budget in both
// runs at the same tic is systematic; a one-off spike is
// host noise. The first tic of a level run loads the level
// (P_SetupLevel) and is reported separately
// (max_us_excl_first / over10ms_excl_first) so the
// steady-state picture is visible next to the honest
// totals, which always include it.
struct FrameTimes {
    label: String,
    us: Vec<u64>,
    leveltime: Vec<i32>,
}

impl FrameTimes {
    fn new(label: &str) -> FrameTimes {
        FrameTimes {
            label: label.to_string(),
            us: Vec::new(),
            leveltime: Vec::new(),
        }
    }

    // Time one guest tick and print its per-tic line.
    fn tick(&mut self, doom: &mut Doom) {
        let t0 = std::time::Instant::now();
        doom.tick();
        let dt = t0.elapsed().as_micros() as u64;
        let lt = doom.level.leveltime;
        let n = self.us.len();
        self.us.push(dt);
        self.leveltime.push(lt);
        println!(
            "ft {} tic={} leveltime={} us={}",
            self.label, n, lt, dt
        );
    }

    fn summary(&self) {
        let n = self.us.len();
        if n == 0 {
            println!("frametimes {}: no tics", self.label);
            return;
        }
        let mut sorted = self.us.clone();
        sorted.sort_unstable();
        let pct = |p: f64| -> u64 {
            let idx = ((p / 100.0) * (n as f64)).ceil() as usize;
            let idx = if idx == 0 { 0 } else { idx - 1 };
            sorted[idx.min(n - 1)]
        };
        let sum: u64 = self.us.iter().sum();
        let mean = sum as f64 / n as f64;
        let mut worst = 0usize;
        let mut over: u64 = 0;
        let mut over_ex: u64 = 0;
        let mut i = 0usize;
        while i < n {
            if self.us[i] > self.us[worst] {
                worst = i;
            }
            if self.us[i] > 10_000 {
                over = over + 1;
                if i > 0 {
                    over_ex = over_ex + 1;
                }
            }
            i = i + 1;
        }
        // Worst frame excluding the first tic (level load /
        // allocator warm-up on a fresh run).
        let mut worst_ex: usize = 0;
        let mut j = 1usize;
        while j < n {
            if self.us[j] > self.us[worst_ex + 1] {
                worst_ex = j - 1;
            }
            j = j + 1;
        }
        println!(
            "frametimes {}: n={} mean_us={:.1} p50={} p95={} p99={} max_us={} max_tic={} max_leveltime={} over10ms={} max_us_excl_first={} max_tic_excl_first={} over10ms_excl_first={}",
            self.label,
            n,
            mean,
            pct(50.0),
            pct(95.0),
            pct(99.0),
            self.us[worst],
            worst,
            self.leveltime[worst],
            over,
            if n > 1 { self.us[worst_ex + 1] } else { 0 },
            if n > 1 { worst_ex + 1 } else { 0 },
            over_ex
        );
    }
}

// ---- Phase 6 playthrough: waypoint autopilot (main.rs only) ----
//
// --drive "G x y;U;W n;F;A deg;3;2" drives the console player
// through a list of waypoints with directed navigation (not blind
// wandering): steer toward each waypoint, USE doors/switches,
// wait for lifts, and fire at monsters that block the path.
// Every segment is recorded as a "KEYS:COUNT" play-script
// segment (the same hold/release/idle-tic semantics as --play
// and the lib tests' run_script), so a successful drive can be
// replayed verbatim and pinned as a lib test.
//
// Waypoint tokens (separated by ';'):
//   G x y  go to map point (x,y), arrive within 32 units
//   U      press USE 2 tics, then wait 30 (door / switch)
//   W n    wait n tics
//   F      face the nearest live monster and fire one burst
//   A deg  turn to absolute angle deg (0 east, 90 north)
//   3      select shotgun (key '3', 1 tic)
//   2      select pistol (key '2', 1 tic)
//
// --from-e1m1 first replays the pinned E1M1 exit script and the
// intermission accel, so the drive starts in E1M2 with the real
// episode carry-over state (health 40, pistol+shotgun, 44/8
// ammo). Without it the drive starts a fresh E1M2 (health 100)
// for route development. When the exit switch fires and the
// game enters the intermission, the driver accelerates it with
// FIRE taps and keeps driving the remaining waypoints in the
// next level, so one --drive run can span E1M2 -> E1M3 -> ...
// The recorded script is the whole chain and is printed at the
// end (and written to --drive-record <path> when given).

const E1M1_EXIT_SCRIPT: &str = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,UP:10,RIGHT:28,UP+RUN:30,USE:2,UP+RUN:40,RIGHT:28,UP+RUN:7,LEFT:28,UP+RUN:60,UP+RUN:6,RIGHT:28,UP+RUN:6,LEFT:28,UP+RUN:15,RIGHT:28,STRAFE_R+UP+RUN:25,UP+RUN:40,UP+RUN:30,LEFT:28,UP+RUN:15,RIGHT:28,UP+RUN:35,USE:2,UP+RUN:45,FIRE:80,UP+RUN:25,USE:2,UP+RUN:35,RIGHT:28,UP:4,USE:2,UP:8,USE:2";

#[derive(Clone, Copy, PartialEq)]
enum WpKind {
    Go,
    Use,
    Wait,
    Fire,
    Face,
    Weapon,
    // Barrel shot: fine-aim at a point (a barrel) and fire one
    // shotgun blast. The ordinary Fire waypoint aims at the
    // nearest monster; a barrel is not a monster, so it needs
    // its own token. Dev-harness only.
    Barrel,
    // Hold in place and fight for up to `n` tics. The player
    // stands where it is (usually just past a USEd door) and
    // engages any monster in range, instead of standing idle
    // while being shot — the W 40 lift-fight wait cost 22 HP
    // that way, and the W 30 door wait cost 20 HP. Exits early
    // when no monster has been engaged for 35 tics. Dev-harness
    // only.
    Hold,
    // Combat-go (better combat mode): per-tic controller that
    // moves toward (x,y) while fighting — simultaneous turn +
    // strafe-orbit + range-keeping + fire, target prioritised
    // (hitscan first, melee last unless imminent), LOS-checked
    // via P_CheckSight, projectile dodging. Unlike Go, it does
    // not stop to fire in 12-tic stationary segments.
    CombatGo,
    // Room-clear: fight from anchor (x,y) until no hostile has
    // line of sight for a quiet window; retreats toward the
    // anchor (cover) when several hostiles have LOS or health
    // is low, orbits a single hostile otherwise.
    RoomClear,
    // Dash: per-tic strafe-run (SR40) toward (x,y) with no
    // combat: forward + strafe + run held every tic, facing
    // offset 38.66 degrees from the travel direction, for
    // 21.35 u/tic vs 16.67 straight. For timed platform
    // windows (E1M3 secret platform tag 2) where Go's
    // turn-in-place and CombatGo's obstacle blending miss
    // the window. `n` picks the strafe side (1 left,
    // 2 right, 0 auto).
    Dash,
}

#[derive(Clone, Copy)]
struct Waypoint {
    kind: WpKind,
    x: i32,
    y: i32,
    n: u32,
    // Sprint Go: move toward the target without the combat
    // check. For time-critical crossings (a lift that rises
    // again): stopping to fight a monster in range burns the
    // window the crossing needs. Set only where the route
    // has measured the crossing as safe to run through.
    sprint: bool,
    // Close-combat Go: only engage targets within 120 units.
    // A distant projectile-thrower (imp fireballs at 200+)
    // is not worth duelling with the shotgun — the pellets
    // spread and do almost nothing, while standing still to
    // fire eats fireballs. The player keeps walking (closing
    // distance, dodging by moving) and fires once close
    // enough for the shotgun to kill. Scoped to the
    // waypoints that set it, so other drives are unaffected.
    // (A global version of this gate regressed E1M2 and the
    // E1M3 staircase, where the player must return fire at
    // range; do not make it global.)
    close: bool,
    // Turn-to-engage Go: turn toward a monster out to the
    // full combat range (280 shotgun / 130 pistol) instead
    // of only within 120 units. The autopilot only turns
    // toward a close off-axis monster (md < 120); beyond
    // that it steers to the waypoint and runs past, taking
    // fire in the back/side without returning it — fatal at
    // low HP on the blue-key approach, where three shotgun
    // guys sit 150-200 units off the path. Scoped to the
    // waypoints that set it. (A global turn-cap raise
    // regressed E1M2 badly — the player turned toward
    // distant monsters instead of walking the route — so
    // do not make it global.)
    turn: bool,
}

fn parse_drive_spec(spec: &str) -> Vec<Waypoint> {
    let mut out: Vec<Waypoint> = Vec::new();
    for tok in spec.split(';') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let mut parts = t.split_whitespace();
        let head = parts.next().unwrap_or("");
        match head {
            "G" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Go, x, y, n: 0, sprint: false, close: false, turn: false });
            }
            "S" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Go, x, y, n: 0, sprint: true, close: false, turn: false });
            }
            "K" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Go, x, y, n: 0, sprint: false, close: true, turn: false });
            }
            "T" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Go, x, y, n: 0, sprint: false, close: false, turn: true });
            }
            "V" => {
                // Strafe-run dash (SR40): per-tic forward +
                // strafe + run with the facing held ~38.7
                // degrees off the travel direction, the
                // classic vanilla speed tech (21.35 u/tic vs
                // 16.67 straight). Optional third arg picks
                // the strafe side: -1 left, 1 right, absent
                // or 0 = whichever needs less turning at
                // dash start. For timed platform windows
                // (E1M3 secret platform tag 2).
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let s: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let n: u32 = if s < 0 { 1 } else if s > 0 { 2 } else { 0 };
                out.push(Waypoint { kind: WpKind::Dash, x, y, n, sprint: true, close: false, turn: false });
            }
            "U" => out.push(Waypoint { kind: WpKind::Use, x: 0, y: 0, n: 0, sprint: false, close: false, turn: false }),
            "W" => {
                let n: u32 = parts.next().unwrap_or("0").parse::<u32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Wait, x: 0, y: 0, n, sprint: false, close: false, turn: false });
            }
            "X" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::CombatGo, x, y, n: 0, sprint: false, close: false, turn: false });
            }
            "Y" => {
                // Run-go: combat-go engaging only close
                // threats (150u), for pit/nukage crossings
                // where duelling distant monsters in the
                // open is fatal.
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::CombatGo, x, y, n: 0, sprint: false, close: true, turn: false });
            }
            "Z" => {
                // Push-go: run-go that also ignores hazard
                // avoidance and cover-retreat, for deliberate
                // nukage crossings (E1M5 west pit). The hazard
                // steering otherwise refuses to enter a
                // damaging sector at all, and cover-retreat
                // toward the token start aborts the crossing
                // when the cage monsters release. sprint=true
                // carries the push flag for CombatGo.
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::CombatGo, x, y, n: 0, sprint: true, close: true, turn: false });
            }
            "R" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::RoomClear, x, y, n: 0, sprint: false, close: false, turn: false });
            }
            "H" => {
                let n: u32 = parts.next().unwrap_or("0").parse::<u32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Hold, x: 0, y: 0, n, sprint: false, close: false, turn: false });
            }
            "F" => out.push(Waypoint { kind: WpKind::Fire, x: 0, y: 0, n: 0, sprint: false, close: false, turn: false }),
            "B" => {
                let x: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                let y: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Barrel, x, y, n: 0, sprint: false, close: false, turn: false });
            }
            "A" => {
                let d: i32 = parts.next().unwrap_or("0").parse::<i32>().unwrap_or(0);
                out.push(Waypoint { kind: WpKind::Face, x: d, y: 0, n: 0, sprint: false, close: false, turn: false });
            }
            "2" | "3" | "4" | "5" | "6" | "7" => {
                out.push(Waypoint {
                    kind: WpKind::Weapon,
                    x: head.parse::<i32>().unwrap_or(2),
                    y: 0,
                    n: 0,
                    sprint: false,
                    close: false,
                    turn: false,
                });
            }
            _ => eprintln!("doom-dev: unknown drive token {}", t),
        }
    }
    out
}

struct Drive {
    recorded: String,
    tics: u64,
    // Pending run of raw (per-tic, no idle tic) key sets from
    // the combat controller, coalesced for recording as
    // "!KEYS:COUNT" — replay applies exactly COUNT tics with
    // no trailing idle tic, unlike ordinary segments.
    raw_keys: Vec<u8>,
    raw_count: u32,
}

impl Drive {
    fn new() -> Drive {
        Drive { recorded: String::new(), tics: 0, raw_keys: Vec::new(), raw_count: 0 }
    }

    // Hold `keys` for `count` tics, release, one idle tic — the
    // --play / run_script segment semantics. Records the
    // segment as "KEYS:COUNT".
    fn flush_raw(&mut self) {
        if self.raw_count == 0 {
            return;
        }
        if !self.recorded.is_empty() {
            self.recorded.push(',');
        }
        self.recorded.push('!');
        let mut first = true;
        for k in &self.raw_keys {
            if !first {
                self.recorded.push('+');
            }
            first = false;
            self.recorded.push_str(key_name(*k));
        }
        self.recorded.push(':');
        self.recorded.push_str(&self.raw_count.to_string());
        self.raw_keys.clear();
        self.raw_count = 0;
    }

    // One tic with exactly `keys` held (all other drive keys
    // released), recorded raw (no idle tic). The combat
    // controller decides fresh every tic, so it cannot use
    // segment()'s hold-then-idle shape without standing still
    // between decisions.
    fn tic_raw(&mut self, doom: &mut Doom, keys: &[u8]) {
        const ALL: &[u8] = &[
            input::KEY_UPARROW,
            input::KEY_DOWNARROW,
            input::KEY_LEFTARROW,
            input::KEY_RIGHTARROW,
            input::KEY_FIRE,
            input::KEY_USE,
            input::KEY_RSHIFT,
            input::KEY_RALT,
            input::KEY_STRAFE_L,
            input::KEY_STRAFE_R,
            b'2',
            b'3',
            b'4',
            b'5',
            b'6',
            b'7',
        ];
        for k in ALL {
            doom.keys.set(*k, keys.contains(k));
        }
        doom.tick();
        self.tics = self.tics + 1;
        if self.raw_count > 0 && self.raw_keys.as_slice() == keys {
            self.raw_count = self.raw_count + 1;
        } else {
            self.flush_raw();
            self.raw_keys = keys.to_vec();
            self.raw_count = 1;
        }
    }

    fn segment(&mut self, doom: &mut Doom, keys: &[u8], count: u32) {
        if count == 0 {
            return;
        }
        self.flush_raw();
        // Clear every drive key first: the combat controller
        // leaves its last key set held, and a segment must not
        // inherit movement/fire keys from it.
        for k in [
            input::KEY_UPARROW,
            input::KEY_DOWNARROW,
            input::KEY_LEFTARROW,
            input::KEY_RIGHTARROW,
            input::KEY_FIRE,
            input::KEY_USE,
            input::KEY_RSHIFT,
            input::KEY_RALT,
            input::KEY_STRAFE_L,
            input::KEY_STRAFE_R,
            b'2',
            b'3',
            b'4',
            b'5',
            b'6',
            b'7',
        ] {
            doom.keys.set(k, false);
        }
        for k in keys {
            doom.keys.set(*k, true);
        }
        let mut c: u32 = 0;
        while c < count {
            doom.tick();
            c = c + 1;
            self.tics = self.tics + 1;
        }
        for k in keys {
            doom.keys.set(*k, false);
        }
        doom.tick();
        self.tics = self.tics + 1;
        if !self.recorded.is_empty() {
            self.recorded.push(',');
        }
        let mut first = true;
        for k in keys {
            if !first {
                self.recorded.push('+');
            }
            first = false;
            self.recorded.push_str(key_name(*k));
        }
        self.recorded.push(':');
        self.recorded.push_str(&count.to_string());
    }

    // Replay a --play-style script string through segments.
    fn run_script_str(&mut self, doom: &mut Doom, script: &str) {
        for seg in script.split(',') {
            let (keys_part, count_part) = match seg.split_once(':') {
                Some((k, c)) => (k, c),
                None => continue,
            };
            let count: u32 = count_part.parse::<u32>().unwrap_or(0);
            let raw = keys_part.starts_with('!');
            let keys_part = if raw { &keys_part[1..] } else { keys_part };
            let mut held: Vec<u8> = Vec::new();
            for key in keys_part.split('+') {
                if let Some(k) = play_keys(key) {
                    held.push(k);
                }
            }
            if raw {
                let mut c: u32 = 0;
                while c < count {
                    self.tic_raw(doom, &held);
                    c = c + 1;
                }
            } else {
                self.segment(doom, &held, count);
            }
        }
    }
}

fn key_name(k: u8) -> &'static str {
    match k {
        _ if k == input::KEY_UPARROW => "UP",
        _ if k == input::KEY_DOWNARROW => "DOWN",
        _ if k == input::KEY_LEFTARROW => "LEFT",
        _ if k == input::KEY_RIGHTARROW => "RIGHT",
        _ if k == input::KEY_FIRE => "FIRE",
        _ if k == input::KEY_USE => "USE",
        _ if k == input::KEY_RSHIFT => "RUN",
        _ if k == input::KEY_RALT => "STRAFE",
        _ if k == input::KEY_STRAFE_L => "STRAFE_L",
        _ if k == input::KEY_STRAFE_R => "STRAFE_R",
        b'2' => "2",
        b'3' => "3",
        b'4' => "4",
        b'5' => "5",
        b'6' => "6",
        b'7' => "7",
        _ => "?",
    }
}

// Console player position (map units), facing (degrees,
// 0 east, 90 north), health. None if the player has no mobj.
fn player_state(doom: &Doom) -> Option<(i32, i32, f64, i32)> {
    let p = &doom.game.players[doom.game.console_player];
    let m = p.mo?;
    if m >= doom.level.mobjs.len() {
        return None;
    }
    let mo = &doom.level.mobjs[m];
    let angle = ((mo.angle as u64 * 360) >> 32) as f64;
    Some((
        mo.x / doom::fixed::FRACUNIT,
        mo.y / doom::fixed::FRACUNIT,
        angle,
        p.health,
    ))
}

// Console player's height (z) and the floor under it, in map
// units. Lift diagnosis: if a plat lowers but z stays at the
// old floor, the player is not riding the floor down.
fn player_z_floor(doom: &Doom) -> (i32, i32) {
    let p = &doom.game.players[doom.game.console_player];
    match p.mo {
        Some(m) if m < doom.level.mobjs.len() => {
            let mo = &doom.level.mobjs[m];
            (
                mo.z / doom::fixed::FRACUNIT,
                mo.floorz / doom::fixed::FRACUNIT,
            )
        }
        _ => (0, 0),
    }
}

// Sector the console player stands on: index, floor in map
// units, and whether it has an active special (a plat
// thinker). Lift diagnosis: if the sector still has a
// special when the player USEs the lift switch, EV_DoPlat
// refuses to start a new plat and the USE is a no-op.
fn player_sector_info(doom: &Doom) -> (usize, i32, bool) {
    let p = &doom.game.players[doom.game.console_player];
    match p.mo {
        Some(m) if m < doom.level.mobjs.len() => {
            let mo = &doom.level.mobjs[m];
            let sub = mo.subsector;
            if sub < doom.level.subsectors.len() {
                let sec = doom.level.subsectors[sub].sector;
                if sec < doom.level.sectors.len() {
                    let s = &doom.level.sectors[sec];
                    return (
                        sec,
                        s.floorheight / doom::fixed::FRACUNIT,
                        s.specialdata.is_some(),
                    );
                }
            }
            (usize::MAX, 0, false)
        }
        _ => (usize::MAX, 0, false),
    }
}

fn angle_to(x1: i32, y1: i32, x2: i32, y2: i32) -> f64 {
    let dx = (x2 - x1) as f64;
    let dy = (y2 - y1) as f64;
    let mut a = dy.atan2(dx).to_degrees();
    if a < 0.0 {
        a = a + 360.0;
    }
    a
}

// Normalised turn from `from` to `to`, in (-180, 180];
// positive means turn left (counterclockwise).
fn angle_diff(to: f64, from: f64) -> f64 {
    let mut d = to - from;
    while d > 180.0 {
        d = d - 360.0;
    }
    while d <= -180.0 {
        d = d + 360.0;
    }
    d
}

// Player's z height in map units (for the combat height check).
fn player_z(doom: &Doom) -> i32 {
    let p = &doom.game.players[doom.game.console_player];
    match p.mo {
        Some(m) if m < doom.level.mobjs.len() => {
            doom.level.mobjs[m].z / doom::fixed::FRACUNIT
        }
        _ => 0,
    }
}

// Nearest live monster: (index, x, y, dist, angle-to, type, z).
// None if no live monster is within 600 units.
fn nearest_monster(doom: &Doom) -> Option<(usize, i32, i32, f64, f64, i32, i32)> {
    let (px, py, _pa, _ph) = player_state(doom)?;
    let mut best: Option<(usize, i32, i32, f64, f64, i32, i32)> = None;
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        let m = &doom.level.mobjs[i];
        if !m.removed
            && m.health > 0
            && m.flags & doom::p_mobj::MF_COUNTKILL != 0
        {
            let mx = m.x / doom::fixed::FRACUNIT;
            let my = m.y / doom::fixed::FRACUNIT;
            let dx = (mx - px) as f64;
            let dy = (my - py) as f64;
            let d = (dx * dx + dy * dy).sqrt();
            if d < 600.0 {
                let a = angle_to(px, py, mx, my);
                let better = match best {
                    Some((_, _, _, bd, _, _, _)) => d < bd,
                    None => true,
                };
                if better {
                    best = Some((
                        i,
                        mx,
                        my,
                        d,
                        a,
                        m.mobj_type as i32,
                        m.z / doom::fixed::FRACUNIT,
                    ));
                }
            }
        }
        i = i + 1;
    }
    best
}

// The same (idx, x, y, dist, angle, type, z) tuple as
// nearest_monster, but for one mobj index, or None if it is
// removed, dead, not countable, or out of the 600u scan.
// Used by Hold focus-fire (v75) to keep shooting the current
// target instead of re-picking the nearest monster every tic.
// Dev-harness only.
fn monster_info(doom: &Doom, idx: usize) -> Option<(usize, i32, i32, f64, f64, i32, i32)> {
    let (px, py, _pa, _ph) = player_state(doom)?;
    if idx >= doom.level.mobjs.len() {
        return None;
    }
    let m = &doom.level.mobjs[idx];
    if m.removed || m.health <= 0 || m.flags & doom::p_mobj::MF_COUNTKILL == 0 {
        return None;
    }
    let mx = m.x / doom::fixed::FRACUNIT;
    let my = m.y / doom::fixed::FRACUNIT;
    let dx = (mx - px) as f64;
    let dy = (my - py) as f64;
    let d = (dx * dx + dy * dy).sqrt();
    if d >= 600.0 {
        return None;
    }
    let a = angle_to(px, py, mx, my);
    Some((idx, mx, my, d, a, m.mobj_type as i32, m.z / doom::fixed::FRACUNIT))
}

// Advance an intermission with short FIRE taps only — no UP
// keys: a trailing UP segment would keep running after the
// new level starts and walk the player into the next level's
// monsters before the drive begins. (The recorded
// E1M1_INTERMISSION_SCRIPT has UP segments that do exactly
// that; it is only for the pinned E1M1 test, not for driving.)
fn accelerate_intermission(drive: &mut Drive, doom: &mut Doom) {
    let mut guard: u32 = 0;
    while doom.game.state == doom::g_game::GameState::INTERMISSION && guard < 40 {
        drive.run_script_str(doom, "FIRE:2");
        guard = guard + 1;
    }
}

// ---- Better combat mode (dev harness only) ----
//
// Per-tic combat controller behind the X (combat-go) and R
// (room-clear) tokens. The old autopilot decided in coarse
// segments: turn (standing still), then a 12-tic stationary
// FIRE segment, then move — with an idle tic between every
// segment, nearest-monster targeting, and no line-of-sight
// check. Against several monsters that means taking free
// fire while turning/firing in place and shooting at walls.
//
// This controller decides every tic and combines keys the
// way a player does: turn toward the priority target while
// strafing in an orbit around it, keeping shotgun range
// (close on distant targets, back away from melee), firing
// the tic the weapon is ready and the aim is inside the
// target's angular radius, and dodging incoming missiles
// perpendicular to their flight. Target priority is by
// threat, not distance: hitscan first (chaingunner, shotgun
// guy, trooper), then projectile throwers, then melee —
// unless a melee monster is close enough to bite, when it
// becomes the movement priority. Only monsters with real
// line of sight (P_CheckSight) are engaged. With an anchor
// (R token, or X's goal as a soft leash) it uses cover:
// several hostiles with LOS, or low health, pulls it back
// toward the anchor while still firing, so only the
// monsters that follow through the choke stay in sight.
//
// Returns "arrived" / "cleared", or a stop reason ("died",
// "not in level", "combat timeout") matching drive_waypoints.
fn combat_drive(
    doom: &mut Doom,
    drive: &mut Drive,
    wi: usize,
    goal: (i32, i32),
    anchor: Option<(i32, i32)>,
    close_only: bool,
    push: bool,
) -> String {
    use doom::info::{MobjType, StateNum, WeaponType};
    let start_tics = drive.tics;
    let mut orbit: f64 = 1.0; // +1 strafe-left orbit, -1 right
    let mut orbit_until: u64 = drive.tics + 22;
    let mut cur_target: Option<usize> = None;
    let mut quiet: u32 = 0;
    let mut shots: u32 = 0;
    let mut last_pos: Option<(i32, i32, u64)> = None;
    let mut sidestep_until: u64 = 0;
    let mut sidestep_dir: f64 = 1.0;
    let mut best_goal: f64 = f64::MAX;
    let mut best_goal_tic: u64 = drive.tics;
    let mut escape_until: u64 = 0;
    let mut escape_dir: f64 = 1.0;
    let mut use_cooldown_until: u64 = 0;
    let mut use_target: Option<(i32, i32)> = None;
    let mut target_since: u64 = drive.tics;
    let mut target_hp: i32 = i32::MAX;
    let start_pos: Option<(i32, i32)> = player_state(doom).map(|(x, y, _, _)| (x, y));
    let mut ignored: Vec<(usize, u64)> = Vec::new();
    loop {
        if drive.tics - start_tics > 7000 {
            drive.flush_raw();
            println!("drive: combat timeout at wp {}", wi);
            return String::from("combat timeout");
        }
        let (px, py, pa, health) = match player_state(doom) {
            Some(s) => s,
            None => {
                drive.flush_raw();
                return String::from("no mobj");
            }
        };
        if health <= 0 {
            drive.flush_raw();
            println!(
                "drive: DIED at ({},{}) health={} leveltime={} wp={} sim_hash={:08x}",
                px, py, health, doom.level.leveltime, wi, doom.sim_hash()
            );
            return String::from("died");
        }
        if doom.game.state != doom::g_game::GameState::LEVEL {
            drive.flush_raw();
            println!(
                "drive: state={} at wp {} pos=({},{}) leveltime={} — intermission/level change",
                state_name(doom), wi, px, py, doom.level.leveltime
            );
            return String::from("not in level");
        }
        let pidx = match doom.game.players[doom.game.console_player].mo {
            Some(m) => m,
            None => {
                drive.flush_raw();
                return String::from("no mobj");
            }
        };
        let pz = player_z(doom);
        // Scan hostiles; LOS only for plausible engagements.
        // (idx, x, y, dist, angle, type, health, los)
        let mut cands: Vec<(usize, i32, i32, f64, f64, MobjType, i32, bool)> = Vec::new();
        let mut i: usize = 0;
        while i < doom.level.mobjs.len() {
            let (is_hostile, mx, my, mt, mh, mz) = {
                let m = &doom.level.mobjs[i];
                (
                    !m.removed
                        && m.health > 0
                        && m.flags & doom::p_mobj::MF_COUNTKILL != 0,
                    m.x / doom::fixed::FRACUNIT,
                    m.y / doom::fixed::FRACUNIT,
                    m.mobj_type,
                    m.health,
                    m.z / doom::fixed::FRACUNIT,
                )
            };
            if is_hostile && (mz - pz).abs() < 80 {
                let dx = (mx - px) as f64;
                let dy = (my - py) as f64;
                let d = (dx * dx + dy * dy).sqrt();
                if d < 560.0 {
                    let los = doom::p_sight::check_sight(doom, pidx, i);
                    cands.push((i, mx, my, d, angle_to(px, py, mx, my), mt, mh, los));
                }
            }
            i = i + 1;
        }
        let los_count = cands.iter().filter(|c| c.7 && c.3 < 460.0).count();
        // Priority target among LOS hostiles in engagement range.
        let mut best: Option<(usize, i32, i32, f64, f64, MobjType, i32, bool)> = None;
        let mut best_score = f64::MAX;
        for c in &cands {
            let engage_cap = if anchor.is_some() { 460.0 } else if close_only { 150.0 } else { 350.0 };
            if !c.7 || c.3 >= engage_cap {
                continue;
            }
            if ignored.iter().any(|(idx, until)| *idx == c.0 && drive.tics < *until) {
                continue;
            }
            let base = match c.5 {
                MobjType::CHAINGUY => 0.0,
                MobjType::SHOTGUY => 10.0,
                MobjType::POSSESSED => 35.0,
                MobjType::TROOP => 65.0,
                MobjType::HEAD => 75.0,
                MobjType::SKULL => 85.0,
                MobjType::SERGEANT | MobjType::SHADOWS => 130.0,
                _ => 55.0,
            };
            let mut score = base + c.3 * 0.35 + c.6 as f64 * 0.12;
            // Melee about to bite overrides ranged priority.
            if matches!(c.5, MobjType::SERGEANT | MobjType::SHADOWS) && c.3 < 110.0 {
                score -= 160.0;
            }
            if Some(c.0) == cur_target {
                score -= 45.0; // stickiness: finish what we started
            }
            if score < best_score {
                best_score = score;
                best = Some(*c);
            }
        }
        // Abandon a target that takes no damage for a long
        // stretch (unreachable / behind a door edge): ignore
        // it for a while and make progress instead of
        // fighting in a doorway for thousands of tics.
        if let Some(t) = best {
            if Some(t.0) != cur_target || t.6 < target_hp {
                target_since = drive.tics;
                target_hp = t.6;
            } else if drive.tics - target_since > 450 {
                println!(
                    "drive: combat abandoning target idx={} type={} dist={:.0} wp {} leveltime={}",
                    t.0, t.5 as i32, t.3, wi, doom.level.leveltime
                );
                ignored.push((t.0, drive.tics + 350));
                target_since = drive.tics;
                target_hp = i32::MAX;
                best = None;
            }
        }
        cur_target = best.map(|c| c.0);
        let goal_dist = {
            let dx = (goal.0 - px) as f64;
            let dy = (goal.1 - py) as f64;
            (dx * dx + dy * dy).sqrt()
        };
        if anchor.is_none() {
            if goal_dist < best_goal - 8.0 {
                best_goal = goal_dist;
                best_goal_tic = drive.tics;
            } else if drive.tics - best_goal_tic > 170 && drive.tics >= escape_until {
                // No progress toward the goal: wall-follow
                // escape perpendicular to the goal direction
                // for a while, alternating sides each time.
                escape_dir = -escape_dir;
                escape_until = drive.tics + 75;
                best_goal_tic = drive.tics;
                println!(
                    "drive: combat escape wp {} pos=({},{}) goal_dist={:.0} dir={:.0} leveltime={}",
                    wi, px, py, goal_dist, escape_dir, doom.level.leveltime
                );
            }
        }
        // Completion.
        if anchor.is_some() {
            if best.is_none() {
                quiet = quiet + 1;
                if quiet > 60 {
                    drive.flush_raw();
                    println!(
                        "drive: room cleared wp {} pos=({},{}) health={} armor={} kills={}/{} shots={} leveltime={} sim_hash={:08x}",
                        wi, px, py, health,
                        doom.game.players[doom.game.console_player].armorpoints,
                        doom.game.players[doom.game.console_player].killcount,
                        doom.level.totalkills, shots, doom.level.leveltime, doom.sim_hash()
                    );
                    return String::from("cleared");
                }
            } else {
                quiet = 0;
            }
        } else if goal_dist < 24.0 {
            drive.flush_raw();
            println!(
                "drive: combat-go arrived wp {} G ({},{}) pos=({},{}) health={} armor={} kills={}/{} shots={} leveltime={} sim_hash={:08x}",
                wi, goal.0, goal.1, px, py, health,
                doom.game.players[doom.game.console_player].armorpoints,
                doom.game.players[doom.game.console_player].killcount,
                doom.level.totalkills, shots, doom.level.leveltime, doom.sim_hash()
            );
            return String::from("arrived");
        }
        // Stuck detection: trying to move but not moving flips
        // the orbit and sidesteps for a while.
        match last_pos {
            Some((lx, ly, lt)) if drive.tics - lt >= 12 => {
                let dx = (px - lx) as f64;
                let dy = (py - ly) as f64;
                if (dx * dx + dy * dy).sqrt() < 10.0 {
                    orbit = -orbit;
                    orbit_until = drive.tics + 22;
                    sidestep_dir = orbit;
                    sidestep_until = drive.tics + 14;
                }
                last_pos = Some((px, py, drive.tics));
            }
            None => last_pos = Some((px, py, drive.tics)),
            _ => {}
        }
        if drive.tics >= orbit_until {
            orbit = -orbit;
            orbit_until = drive.tics + 22;
        }
        // Door handling: progress stalled with a door line
        // nearby (closed door sector / door special) — face
        // its midpoint and press USE, like a player would.
        // This lets X routes cross ordinary/key doors without
        // explicit U tokens at every doorway. (A toward-goal
        // filter on the door choice regressed E1M4, where a
        // needed door is not toward the goal; routes with a
        // nearer wrong door — E1M5 far-west secret — use
        // explicit A/U/W tokens instead.)
        if anchor.is_none()
            && best.is_none()
            && drive.tics >= use_cooldown_until
            && drive.tics - best_goal_tic > 80
            && goal_dist > 60.0
        {
            if use_target.is_none() {
                let mut bd = 110.0f64;
                let mut li: usize = 0;
                while li < doom.level.lines.len() {
                    let line = &doom.level.lines[li];
                    let doorish = matches!(
                        line.special,
                        1 | 26 | 27 | 28 | 31 | 32 | 33 | 34 | 61 | 63 | 90 | 103 | 114 | 115 | 117 | 118
                    ) || match line.backsector {
                        Some(bs) => {
                            let f = &doom.level.sectors[line.frontsector];
                            let b = &doom.level.sectors[bs];
                            (f.ceilingheight - f.floorheight) / doom::fixed::FRACUNIT < 8
                                || (b.ceilingheight - b.floorheight) / doom::fixed::FRACUNIT < 8
                        }
                        None => false,
                    };
                    if doorish {
                        let ax = doom.level.vertexes[line.v1].x / doom::fixed::FRACUNIT;
                        let ay = doom.level.vertexes[line.v1].y / doom::fixed::FRACUNIT;
                        let bx = doom.level.vertexes[line.v2].x / doom::fixed::FRACUNIT;
                        let by = doom.level.vertexes[line.v2].y / doom::fixed::FRACUNIT;
                        let mx = (ax + bx) / 2;
                        let my = (ay + by) / 2;
                        let d = (((mx - px) as f64).powi(2) + ((my - py) as f64).powi(2)).sqrt();
                        if d < bd {
                            bd = d;
                            use_target = Some((mx, my));
                        }
                    }
                    li = li + 1;
                }
            }
            if let Some((mx, my)) = use_target {
                let want = angle_to(px, py, mx, my);
                let diff = angle_diff(want, pa);
                if diff.abs() > 9.0 {
                    let key = if diff > 0.0 {
                        input::KEY_LEFTARROW
                    } else {
                        input::KEY_RIGHTARROW
                    };
                    drive.tic_raw(doom, &[key]);
                    continue;
                }
                println!(
                    "drive: combat USE door at ({},{}) from ({},{}) wp {} leveltime={}",
                    mx, my, px, py, wi, doom.level.leveltime
                );
                drive.tic_raw(doom, &[input::KEY_USE]);
                drive.tic_raw(doom, &[input::KEY_USE]);
                use_target = None;
                use_cooldown_until = drive.tics + 220;
                best_goal_tic = drive.tics;
                continue;
            }
        }
        // Desired movement direction (world angle, degrees).
        let mut desired: Option<f64> = None;
        let mut face: f64 = pa;
        if let Some(t) = best {
            face = t.4;
            let melee = matches!(t.5, MobjType::SERGEANT | MobjType::SHADOWS);
            let boss = matches!(
                t.5,
                MobjType::BRUISER | MobjType::KNIGHT | MobjType::CYBORG | MobjType::SPIDER
            );
            // Radial component: +1 toward target, -1 away.
            let radial = if boss {
                // Bosses: hold rocket range, never let the
                // baron close to melee/splash distance.
                if t.3 < 260.0 { -1.0 } else if t.3 > 340.0 { 0.7 } else { 0.0 }
            } else if melee {
                if t.3 < 150.0 { -1.0 } else if t.3 > 230.0 { 0.7 } else { 0.0 }
            } else if t.3 > 210.0 {
                1.0
            } else if t.3 > 150.0 {
                0.45
            } else if t.3 < 75.0 {
                -0.8
            } else {
                0.0
            };
            // Tangential orbit component.
            let tang = if t.3 > 300.0 { 0.35 } else { 1.0 };
            let a_rad = t.4.to_radians();
            let mut vx = a_rad.cos() * radial + (-a_rad.sin()) * tang * orbit;
            let mut vy = a_rad.sin() * radial + a_rad.cos() * tang * orbit;
            // Cover: several LOS hostiles or low health pulls
            // toward the anchor (doorway/choke) while firing.
            // Push-go (Z) never retreats: the crossing must
            // complete even under fire.
            let cover = anchor.or(start_pos).filter(|_| !push && (los_count >= 3 || health < 35));
            if let Some((ax, ay)) = cover {
                let dx = (ax - px) as f64;
                let dy = (ay - py) as f64;
                let d = (dx * dx + dy * dy).sqrt();
                if d > 40.0 {
                    vx += dx / d * 1.1;
                    vy += dy / d * 1.1;
                }
            }
            // Leash: room-clear must not chase deep into the
            // room; beyond the leash, bias back to the anchor.
            if let Some((ax, ay)) = anchor {
                let dx = (ax - px) as f64;
                let dy = (ay - py) as f64;
                let d = (dx * dx + dy * dy).sqrt();
                if d > 320.0 {
                    vx += dx / d * 1.4;
                    vy += dy / d * 1.4;
                }
            }
            // Melee pack repulsion: orbiting the priority
            // target walks into the other demons. Every
            // melee monster inside bite-approach range
            // pushes the desired direction away from it,
            // strongest inside 110u. Scoped to multi-hostile
            // fights so single-demon drives are unchanged.
            if los_count >= 3 {
                for c in &cands {
                    if c.7
                        && matches!(c.5, MobjType::SERGEANT | MobjType::SHADOWS)
                        && c.3 < 180.0
                        && c.3 > 1.0
                    {
                        let dx = (px - c.1) as f64;
                        let dy = (py - c.2) as f64;
                        let w = (180.0 - c.3) / 180.0 * 2.2;
                        vx += dx / c.3 * w;
                        vy += dy / c.3 * w;
                    }
                }
            }
            desired = Some(vy.atan2(vx).to_degrees());
        } else {
            // No engagement: head for the goal (X) or return to
            // the anchor and wait out the quiet window (R).
            let dest = if anchor.is_some() { goal } else { goal };
            if goal_dist > 24.0 {
                face = angle_to(px, py, dest.0, dest.1);
                desired = Some(face);
            }
        }
        if best.is_none() && drive.tics < escape_until {
            desired = Some(angle_to(px, py, goal.0, goal.1) + 90.0 * escape_dir);
        }
        // Projectile dodge overrides the tangential choice:
        // a missile whose closest approach is near and soon
        // gets a perpendicular step away from its line.
        {
            let mut j: usize = 0;
            while j < doom.level.mobjs.len() {
                let m = &doom.level.mobjs[j];
                if !m.removed && m.flags & doom::p_mobj::MF_MISSILE != 0 {
                    let mx = (m.x / doom::fixed::FRACUNIT) as f64;
                    let my = (m.y / doom::fixed::FRACUNIT) as f64;
                    let vx = (m.momx / doom::fixed::FRACUNIT) as f64;
                    let vy = (m.momy / doom::fixed::FRACUNIT) as f64;
                    let sp2 = vx * vx + vy * vy;
                    if sp2 > 1.0 {
                        let rx = px as f64 - mx;
                        let ry = py as f64 - my;
                        let tca = (rx * vx + ry * vy) / sp2;
                        if tca > 0.0 && tca < 28.0 {
                            let cx = mx + vx * tca;
                            let cy = my + vy * tca;
                            let miss = ((px as f64 - cx).powi(2) + (py as f64 - cy).powi(2)).sqrt();
                            if miss < 48.0 {
                                // Step perpendicular, away from
                                // the missile's line.
                                let side = if (px as f64 - cx) * (-vy) + (py as f64 - cy) * vx >= 0.0 {
                                    1.0
                                } else {
                                    -1.0
                                };
                                let dx = -vy * side;
                                let dy = vx * side;
                                desired = Some(dy.atan2(dx).to_degrees());
                                break;
                            }
                        }
                    }
                }
                j = j + 1;
            }
        }
        // Local obstacle avoidance: repulsion from solid
        // mobjs (barrels, decorations, corpses that still
        // block) so navigation slides around them instead of
        // grinding into them — the blue-key barrel at
        // (-2496,-1856) wedged plain steering repeatedly.
        if let Some(d) = desired {
            let mut vx = d.to_radians().cos();
            let mut vy = d.to_radians().sin();
            let mut j: usize = 0;
            while j < doom.level.mobjs.len() {
                let m = &doom.level.mobjs[j];
                if !m.removed
                    && j != pidx
                    && m.flags & doom::p_mobj::MF_SOLID != 0
                    && m.flags & doom::p_mobj::MF_COUNTKILL == 0
                {
                    let mx = m.x / doom::fixed::FRACUNIT;
                    let my = m.y / doom::fixed::FRACUNIT;
                    let dx = (px - mx) as f64;
                    let dy = (py - my) as f64;
                    let dist = (dx * dx + dy * dy).sqrt();
                    if dist > 1.0 && dist < 90.0 {
                        let w = (90.0 - dist) / 90.0 * 1.7;
                        vx += dx / dist * w;
                        vy += dy / dist * w;
                    }
                }
                j = j + 1;
            }
            // Wall repulsion: blocking linedefs (one-sided,
            // or a step/opening the player cannot pass at
            // its current height) push the desired direction
            // away, so steering slides along walls and around
            // corners instead of grinding into them. Lines
            // with specials (doors/switches/triggers) are
            // excluded so doorways stay enterable.
            let mut li: usize = 0;
            while li < doom.level.lines.len() {
                let line = &doom.level.lines[li];
                if line.special == 0 {
                    let blocked = match line.backsector {
                        None => true,
                        Some(bs) => {
                            let f = &doom.level.sectors[line.frontsector];
                            let b = &doom.level.sectors[bs];
                            let ff = f.floorheight / doom::fixed::FRACUNIT;
                            let bf = b.floorheight / doom::fixed::FRACUNIT;
                            let fc = f.ceilingheight / doom::fixed::FRACUNIT;
                            let bc = b.ceilingheight / doom::fixed::FRACUNIT;
                            let opening = fc.min(bc) - ff.max(bf);
                            opening < 56 || (ff - bf).abs() > 24
                        }
                    };
                    if blocked {
                        let ax = doom.level.vertexes[line.v1].x / doom::fixed::FRACUNIT;
                        let ay = doom.level.vertexes[line.v1].y / doom::fixed::FRACUNIT;
                        let bx = doom.level.vertexes[line.v2].x / doom::fixed::FRACUNIT;
                        let by = doom.level.vertexes[line.v2].y / doom::fixed::FRACUNIT;
                        if (ax - px).abs() < 220 && (ay - py).abs() < 220
                            || (bx - px).abs() < 220 && (by - py).abs() < 220
                        {
                            let ex = (bx - ax) as f64;
                            let ey = (by - ay) as f64;
                            let l2 = ex * ex + ey * ey;
                            let t = if l2 > 0.0 {
                                (((px - ax) as f64 * ex + (py - ay) as f64 * ey) / l2).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let cx = ax as f64 + t * ex;
                            let cy = ay as f64 + t * ey;
                            let dx = px as f64 - cx;
                            let dy = py as f64 - cy;
                            let dist = (dx * dx + dy * dy).sqrt();
                            if dist > 1.0 && dist < 58.0 {
                                let w = (58.0 - dist) / 58.0 * 1.15;
                                vx += dx / dist * w;
                                vy += dy / dist * w;
                            }
                        }
                    }
                }
                li = li + 1;
            }
            desired = Some(vy.atan2(vx).to_degrees());
        }
        // Hazard avoidance: do not orbit/strafe into a
        // damaging floor (nukage/slime sector specials) or
        // off a deep drop. Sample the sector ahead in the
        // desired direction; if it is hazardous, steer
        // perpendicular instead. If already standing in a
        // damaging sector, head straight for the goal/anchor.
        // Push-go (Z) skips this entirely: the route has
        // deliberately chosen to cross the nukage, and the
        // steering otherwise refuses to enter it at all.
        if !push {
            let sector_at = |x: i32, y: i32| -> Option<(i32, i32)> {
                let sub = doom::p_mapdata::point_in_subsector(
                    &doom.level,
                    x * doom::fixed::FRACUNIT,
                    y * doom::fixed::FRACUNIT,
                );
                if sub < doom.level.subsectors.len() {
                    let sec = doom.level.subsectors[sub].sector;
                    if sec < doom.level.sectors.len() {
                        let s = &doom.level.sectors[sec];
                        return Some((
                            s.special,
                            s.floorheight / doom::fixed::FRACUNIT,
                        ));
                    }
                }
                None
            };
            let damaging = |spec: i32| matches!(spec, 4 | 5 | 7 | 11 | 16);
            if let Some((spec, _)) = sector_at(px, py) {
                if damaging(spec) {
                    desired = Some(angle_to(px, py, goal.0, goal.1));
                }
            }
            if let Some(d) = desired {
                let hazard = |ang: f64| -> bool {
                    let hx = px + (ang.to_radians().cos() * 60.0) as i32;
                    let hy = py + (ang.to_radians().sin() * 60.0) as i32;
                    match sector_at(hx, hy) {
                        Some((spec, floor)) => {
                            damaging(spec) || pz - floor > 64
                        }
                        None => false,
                    }
                };
                if hazard(d) {
                    if !hazard(d + 90.0 * orbit) {
                        desired = Some(d + 90.0 * orbit);
                    } else if !hazard(d - 90.0 * orbit) {
                        desired = Some(d - 90.0 * orbit);
                    } else if !hazard(d + 180.0) {
                        desired = Some(d + 180.0);
                    }
                }
            }
        }
        if drive.tics < sidestep_until {
            if let Some(d) = desired {
                desired = Some(d + 90.0 * sidestep_dir);
            }
        }
        // Translate desired direction + facing into keys.
        let mut keys: Vec<u8> = Vec::new();
        let fdiff = angle_diff(face, pa);
        if fdiff > 2.0 {
            keys.push(input::KEY_LEFTARROW);
        } else if fdiff < -2.0 {
            keys.push(input::KEY_RIGHTARROW);
        }
        if let Some(d) = desired {
            let diff = angle_diff(d, pa).to_radians();
            if diff.cos() > 0.35 {
                keys.push(input::KEY_UPARROW);
            } else if diff.cos() < -0.35 {
                keys.push(input::KEY_DOWNARROW);
            }
            if diff.sin() > 0.35 {
                keys.push(input::KEY_STRAFE_L);
            } else if diff.sin() < -0.35 {
                keys.push(input::KEY_STRAFE_R);
            }
            keys.push(input::KEY_RSHIFT);
        }
        // Weapon + fire.
        if let Some(t) = best {
            let p = &doom.game.players[doom.game.console_player];
            let bullets = p.ammo[0];
            let shells = p.ammo[1];
            let cells = p.ammo[2];
            let rockets = p.ammo[3];
            let ready = p.readyweapon;
            // Prefer: chaingun at range / vs many, shotgun
            // close, plasma if owned, pistol as fallback.
            let want = if rockets > 0
                && p.weaponowned[WeaponType::MISSILE.as_usize()]
                && matches!(
                    t.5,
                    MobjType::BRUISER | MobjType::KNIGHT | MobjType::CYBORG | MobjType::SPIDER
                )
                && t.3 > 150.0
            {
                // Boss-class targets: rockets out-damage the
                // chaingun and the splash punishes the
                // baron's slow advance (E1M8 arena).
                WeaponType::MISSILE
            } else if rockets > 0
                && p.weaponowned[WeaponType::MISSILE.as_usize()]
                && los_count >= 2
                && t.3 > 190.0
                && t.3 < 430.0
            {
                // Packed group at splash-safe range: one
                // rocket into the pack (demon room, red-key
                // room) beats single-target fire.
                WeaponType::MISSILE
            } else if p.weaponowned[WeaponType::PLASMA.as_usize()] && cells > 0 && t.3 > 90.0 {
                WeaponType::PLASMA
            } else if p.weaponowned[WeaponType::CHAINGUN.as_usize()]
                && bullets > 0
                && (t.3 > 185.0
                    || shells == 0
                    || los_count >= 2
                    || (matches!(t.5, MobjType::SERGEANT | MobjType::SHADOWS) && t.3 > 120.0))
                && !(matches!(t.5, MobjType::SERGEANT | MobjType::SHADOWS)
                    && t.3 < 120.0
                    && shells > 0)
            {
                WeaponType::CHAINGUN
            } else if p.weaponowned[WeaponType::SHOTGUN.as_usize()] && shells > 0 {
                WeaponType::SHOTGUN
            } else if p.weaponowned[WeaponType::CHAINGUN.as_usize()] && bullets > 0 {
                WeaponType::CHAINGUN
            } else if rockets > 0
                && p.weaponowned[WeaponType::MISSILE.as_usize()]
                && t.3 > 220.0
            {
                WeaponType::MISSILE
            } else {
                WeaponType::PISTOL
            };
            if ready != want {
                let k = match want {
                    WeaponType::PISTOL => b'2',
                    WeaponType::SHOTGUN => b'3',
                    WeaponType::CHAINGUN => b'4',
                    WeaponType::MISSILE => b'5',
                    WeaponType::PLASMA => b'6',
                    _ => b'2',
                };
                keys.push(k);
            } else {
                let ready_state = match want {
                    WeaponType::SHOTGUN => StateNum::SGUN,
                    WeaponType::CHAINGUN => StateNum::CHAIN,
                    WeaponType::PLASMA => StateNum::PLASMA,
                    WeaponType::MISSILE => StateNum::MISSILE,
                    _ => StateNum::PISTOL,
                };
                let aim_tol = if want == WeaponType::SHOTGUN {
                    (12.0f64 / t.3.max(1.0)).atan().to_degrees().clamp(3.0, 12.0)
                } else {
                    6.0
                };
                let max_range = if want == WeaponType::SHOTGUN { 340.0 } else { 460.0 };
                if p.psprites[doom::p_pspr::PS_WEAPON].state == ready_state
                    && fdiff.abs() < aim_tol
                    && t.3 < max_range
                {
                    keys.push(input::KEY_FIRE);
                    shots = shots + 1;
                    if shots % 5 == 1 {
                        println!(
                            "drive: combat shot wp {} target type={} idx={} dist={:.0} health={} los={} pos=({},{}) leveltime={}",
                            wi, t.5 as i32, t.0, t.3, health, los_count, px, py, doom.level.leveltime
                        );
                    }
                }
            }
        }
        if (drive.tics - start_tics) % 350 == 349 {
            println!(
                "drive: combat wp {} pos=({},{}) health={} goal_dist={:.0} los={} target={:?} leveltime={}",
                wi, px, py, health, goal_dist, los_count,
                best.map(|c| (c.0, c.5 as i32, c.3 as i32)), doom.level.leveltime
            );
        }
        drive.tic_raw(doom, &keys);
    }
}

// Drive the waypoint list starting at index `start_wi`.
// Returns (next waypoint index, arrived at all, reason).
// Stops early (returning the current index) on death, on
// leaving the level (exit -> intermission), or on getting
// stuck, so the caller can accelerate the intermission and
// resume the remaining waypoints in the next level.
fn drive_waypoints(
    doom: &mut Doom,
    wps: &[Waypoint],
    drive: &mut Drive,
    start_wi: usize,
) -> (usize, bool, String) {
    let mut wi: usize = start_wi;
    let mut blocked: u32 = 0;
    let mut strafe_tried: u32 = 0;
    // Combat target: (mobj index, health when first engaged,
    // bursts fired at it). If two bursts do not lower its
    // health the shots are missing — abandon it so the drive
    // does not burn all its ammo on a target it cannot hit.
    let mut target: Option<(usize, i32, u32)> = None;
    let mut ignored: Vec<(usize, u64)> = Vec::new();
    // Strafe-run dash state: (waypoint index, strafe side
    // -1 left / +1 right), chosen at dash start and held for
    // the whole dash so the facing offset does not flip.
    let mut dash_side: Option<(usize, i32)> = None;
    while wi < wps.len() {
        // Death or level change ends the drive for this leg.
        let (px, py, pa, health) = match player_state(doom) {
            Some(s) => s,
            None => {
                println!("drive: player has no mobj at wp {} — abort", wi);
                return (wi, false, String::from("no mobj"));
            }
        };
        if health <= 0 {
            println!(
                "drive: DIED at ({},{}) health={} leveltime={} wp={} sim_hash={:08x}",
                px,
                py,
                health,
                doom.level.leveltime,
                wi,
                doom.sim_hash()
            );
            return (wi, false, String::from("died"));
        }
        if doom.game.state != doom::g_game::GameState::LEVEL {
            println!(
                "drive: state={} at wp {} pos=({},{}) leveltime={} — intermission/level change",
                state_name(doom),
                wi,
                px,
                py,
                doom.level.leveltime
            );
            return (wi, false, String::from("not in level"));
        }
        let wp = wps[wi];
        match wp.kind {
            WpKind::Dash => {
                // Strafe-run (SR40): hold forward + strafe +
                // run with the facing offset atan(40/50) =
                // 38.66 degrees from the travel direction.
                // Terminal velocity is sqrt(16.67^2 +
                // 13.33^2) = 21.35 u/tic, vs 16.67 for a
                // straight run. Per-tic raw keys (no idle
                // tic — the old segment(1) dash ran at half
                // speed and converged to facing the goal,
                // which is just straight running).
                let dx = (wp.x - px) as f64;
                let dy = (wp.y - py) as f64;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < 40.0 {
                    let (sec, sfloor, _) = player_sector_info(doom);
                    println!(
                        "drive: dash arrived wp {} G ({},{}) pos=({},{}) sector={} floor={} health={} leveltime={} sim_hash={:08x}",
                        wi, wp.x, wp.y, px, py, sec, sfloor, health,
                        doom.level.leveltime, doom.sim_hash()
                    );
                    wi = wi + 1;
                    blocked = 0;
                    dash_side = None;
                    continue;
                }
                let travel = angle_to(px, py, wp.x, wp.y);
                let side: i32 = match dash_side {
                    Some((dwi, s)) if dwi == wi => s,
                    _ => {
                        let s = if wp.n == 1 {
                            -1
                        } else if wp.n == 2 {
                            1
                        } else {
                            let dl = angle_diff(travel - 38.66, pa).abs();
                            let dr = angle_diff(travel + 38.66, pa).abs();
                            if dl <= dr { -1 } else { 1 }
                        };
                        println!(
                            "drive: dash start wp {} G ({},{}) pos=({},{}) angle={:.0} side={} dist={:.0} leveltime={}",
                            wi, wp.x, wp.y, px, py, pa, s, dist,
                            doom.level.leveltime
                        );
                        dash_side = Some((wi, s));
                        s
                    }
                };
                let facing = travel + (side as f64) * 38.66;
                let diff = angle_diff(facing, pa);
                let mut keys: Vec<u8> = vec![input::KEY_RSHIFT, input::KEY_UPARROW];
                keys.push(if side < 0 {
                    input::KEY_STRAFE_L
                } else {
                    input::KEY_STRAFE_R
                });
                if diff.abs() > 1.5 {
                    keys.push(if diff > 0.0 {
                        input::KEY_LEFTARROW
                    } else {
                        input::KEY_RIGHTARROW
                    });
                }
                drive.tic_raw(doom, &keys);
                blocked = blocked + 1;
                if blocked > 900 {
                    return (wi, false, String::from("dash stuck"));
                }
            }
            WpKind::Go => {
                let dx = (wp.x - px) as f64;
                let dy = (wp.y - py) as f64;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < 32.0 {
                    let (pz, pfloor) = player_z_floor(doom);
                    println!(
                        "drive: arrived wp {} G ({},{}) pos=({},{}) z={} floor={} health={} armor={} ammo=[{},{},{},{}] kills={}/{} leveltime={} sim_hash={:08x}",
                        wi,
                        wp.x,
                        wp.y,
                        px,
                        py,
                        pz,
                        pfloor,
                        health,
                        doom.game.players[doom.game.console_player].armorpoints,
                        doom.game.players[doom.game.console_player].ammo[0],
                        doom.game.players[doom.game.console_player].ammo[1],
                        doom.game.players[doom.game.console_player].ammo[2],
                        doom.game.players[doom.game.console_player].ammo[3],
                        doom.game.players[doom.game.console_player].killcount,
                        doom.level.totalkills,
                        doom.level.leveltime,
                        doom.sim_hash()
                    );
                    wi = wi + 1;
                    blocked = 0;
                    strafe_tried = 0;
                    target = None;
                    continue;
                }
                // Combat first: a live monster close and
                // roughly in front gets a burst before we move
                // on. Only inside effective range and with a
                // tight aim (12 deg) — at 300 units a 20-degree
                // error misses by 100 units and the drive burns
                // all its ammo on nothing. The shotgun reaches
                // further (280) than the pistol (200): the
                // monsters in the lift area shoot from 200+
                // units, and waiting until 180 lets them shred
                // the player before it fires back.
                // Never fire with an empty weapon.
                let p = &doom.game.players[doom.game.console_player];
                let bullets = p.ammo[0];
                let shells = p.ammo[1];
                let has_shotgun = p.weaponowned[2];
                let ready = p.readyweapon.as_usize();
                let shotgun_n = doom::info::WeaponType::SHOTGUN.as_usize();
                let pistol_n = doom::info::WeaponType::PISTOL.as_usize();
                let ready_ammo = if ready == shotgun_n {
                    shells
                } else {
                    bullets
                };
                // Pistol short (130): at 200 it misses
                // twice, the abandon logic then ignores a live
                // trooper that keeps shooting. Shotgun long
                // (280): the lift-area monsters shoot from 200+.
                let combat_range = if ready == shotgun_n { 280.0 } else { 130.0 };
                // Sprint waypoints skip combat: the crossing
                // is time-critical and stopping to fight burns
                // the window (the E1M3 armor lift rises again
                // while the player fights the sector-122
                // Shotguy). The monster is dealt with after
                // the crossing, from the far side.
                let threat = if wp.sprint { None } else { nearest_monster(doom) };
                if let Some((mi, _mx, _my, md, ma, mt, mz)) = threat {
                    let mdiff = angle_diff(ma, pa);
                    // Do not shoot at a monster far above or
                    // below the player: at close range a target
                    // 200 units up (an imp on the raised lift)
                    // is nearly straight overhead, the pellets
                    // pass underneath, and the player stands
                    // still getting shot while missing. Run
                    // past instead; the lift brings them down.
                    let dz = mz - player_z(doom);
                    let height_ok = dz.abs() < 64;
                    let ignored_now = ignored.iter().any(|(idx, until)| {
                        *idx == mi && drive.tics < *until
                    });
                    let target_health = if mi < doom.level.mobjs.len() {
                        doom.level.mobjs[mi].health
                    } else {
                        0
                    };
                    // Drop a finished target (dead, or its
                    // health dropped — the burst hit).
                    if let Some((ti, th, _tb)) = target {
                        if ti != mi || target_health <= 0 || target_health < th {
                            target = None;
                        }
                    }
                    // Close-combat waypoint: only engage within
                    // 120 units (see Waypoint::close). Distant
                    // targets are closed on, not duelled.
                    // Turn-to-engage waypoints get the same gate:
                    // they turn toward a distant monster (so it
                    // is faced, not run past) but do not fire
                    // until close enough for the shotgun to kill
                    // — firing at 150-220 units wastes shells
                    // (pellets spread, no kill) while standing
                    // still getting shot, which is what killed
                    // the v41 player at 2 HP after 7 long-range
                    // bursts at the same Shotguy.
                    let close_gated = (wp.close || wp.turn) && md > 120.0;
                    // Turn-to-engage waypoint: turn toward an
                    // off-axis monster out to the full combat
                    // range (see Waypoint::turn). Ordinary
                    // waypoints only turn within 120 units.
                    let turn_cap = if wp.turn { combat_range } else { 120.0 };
                    if height_ok && !ignored_now && md < combat_range && ready_ammo > 0 && !close_gated {
                        // Aim tolerance: the shotgun's pellets
                        // spread, so at close range the target
                        // subtends a wide angle and a shot still
                        // lands with the aim off by up to the
                        // target's angular radius. Firing
                        // instead of turning saves the slow
                        // two-stage keyboard turn (up to 30
                        // tics), during which the player stands
                        // still while imp fireballs fly in — the
                        // staircase leg burned ~345 tics largely
                        // on turns. The radius is the target's
                        // 20 units MINUS the ~6 degree pellet
                        // spread: the pellets must land inside
                        // the target, not merely the aim line.
                        // The pistol is a single precise shot,
                        // so it keeps the tight 12 degrees; the
                        // tolerance never goes below 12, so
                        // long-range behaviour (E1M2's 200+ lift
                        // fights) is unchanged.
                        let aim_tol = if ready == shotgun_n {
                            let a = (14.0f64 / md).atan().to_degrees();
                            if a < 12.0 {
                                12.0
                            } else if a > 25.0 {
                                25.0
                            } else {
                                a
                            }
                        } else {
                            12.0
                        };
                        if mdiff.abs() < aim_tol {
                            // Prefer the shotgun while it has
                            // shells — one close blast kills a
                            // trooper; the pistol takes several
                            // shots and the player dies first.
                            // (A range-based pistol-at-long-range
                            // variant regressed E1M2 badly: the
                            // player died at wp 168, leveltime
                            // 6829 — the pistol's 15 dmg/shot is
                            // too weak and the shotgun, even
                            // spread at range, still lands more
                            // damage per shot. Reverted.)
                            if has_shotgun && shells > 0 && ready != shotgun_n {
                                drive.segment(doom, &[b'3'], 1);
                                continue;
                            }
                            if shells == 0 && ready != pistol_n {
                                drive.segment(doom, &[b'2'], 1);
                                continue;
                            }
                            // Engage (or keep engaging) it.
                            let (th, tb) = match target {
                                Some((ti, h, b)) if ti == mi => (h, b),
                                _ => (target_health, 0),
                            };
                            if tb >= 3 && target_health >= th {
                                // Three bursts, no damage: the
                                // shots miss. Abandon it for
                                // 350 tics and walk on.
                                println!(
                                    "drive: abandoning monster type={} idx={} dist={:.0} (no damage after {} bursts)",
                                    mt, mi, md, tb
                                );
                                ignored.push((mi, drive.tics + 350));
                                target = None;
                            } else {
                                // Low-health weapon-readiness poll
                                // (v63, v65): when the player is
                                // nearly dead (< 20 HP) and the
                                // shotgun is still refiring, do NOT
                                // burn a 12-tic dry FIRE segment.
                                // v80 tried extending this to all of
                                // E1M3 (map == 3) at any health — it
                                // REGRESSED the upstream (arrived at
                                // wp 320 at 50 HP vs 79, 431 tics
                                // later) and still only fired twice,
                                // proving dry segments are not the
                                // limiter (the monsters are rarely in
                                // a fireable position). Reverted to
                                // the health < 20 gate. v65: strafe
                                // sideways (alternating) instead of
                                // idling in place, so the player
                                // dodges imp fireballs while the
                                // weapon comes up — idling in place
                                // at 13 HP dies inside the ~29-tic
                                // refire window. The health gate
                                // scopes this to the wp 320 demon
                                // fight (E1M1/E1M2 never drop
                                // below 25 HP; E1M3 stays >= 50
                                // until wp 320). (The v63 log printed
                                // a "burst" before this check, so
                                // idle polls were logged as dry
                                // bursts — the check is now before
                                // the log, so only live bursts print.)
                                if ready == shotgun_n
                                    && health < 20
                                    && doom
                                        .game
                                        .players[doom.game.console_player]
                                        .psprites[doom::p_pspr::PS_WEAPON]
                                        .state
                                        != doom::info::StateNum::SGUN
                                {
                                    let dir = if drive.tics % 2 == 0 {
                                        input::KEY_STRAFE_L
                                    } else {
                                        input::KEY_STRAFE_R
                                    };
                                    drive.segment(
                                        doom,
                                        &[dir, input::KEY_RSHIFT],
                                        1,
                                    );
                                    continue;
                                }
                                println!(
                                    "drive: combat burst at wp {} monster type={} idx={} dist={:.0} anglediff={:.0} health={} ammo=[{},{}]",
                                    wi,
                                    mt,
                                    mi,
                                    md,
                                    mdiff,
                                    health,
                                    bullets,
                                    shells
                                );
                                target = Some((mi, th, tb + 1));
                                // Demon (Sergeant) is melee-only:
                                // standing still trading bites
                                // loses — it bites every ~20 tics
                                // once in range and the player
                                // needs ~5 blasts to kill it. Fire
                                // while backpedalling (DOWN+RUN+
                                // FIRE) so the player gains distance
                                // (run 16 u/tic vs demon 10 u/tic)
                                // and shoots it from range instead.
                                // Other monsters keep the plain
                                // FIRE segment. (v62; the earlier
                                // UP+RUN+FIRE fire-while-moving
                                // regressed E1M2 — backpedalling is
                                // the opposite direction and was
                                // never tried.)
                                if mt
                                    == doom::info::MobjType::SERGEANT
                                        as i32
                                {
                                    drive.segment(
                                        doom,
                                        &[
                                            input::KEY_DOWNARROW,
                                            input::KEY_RSHIFT,
                                            input::KEY_FIRE,
                                        ],
                                        12,
                                    );
                                } else {
                                    drive.segment(
                                        doom,
                                        &[input::KEY_FIRE],
                                        12,
                                    );
                                }
                                continue;
                            }
                        } else if md < turn_cap {
                            // Close but off-axis: turn toward it.
                            // Turn-to-engage waypoints raise the
                            // cap to the full combat range so the
                            // player turns toward a distant
                            // off-axis monster instead of running
                            // past it; ordinary waypoints keep
                            // the 120 cap so the route is not
                            // abandoned for a distant target.
                            let n = turn_tics(mdiff.abs());
                            let key = if mdiff > 0.0 {
                                input::KEY_LEFTARROW
                            } else {
                                input::KEY_RIGHTARROW
                            };
                            drive.segment(doom, &[key], n);
                            continue;
                        }
                    } else if height_ok
                        && !ignored_now
                        && md < combat_range
                        && ready_ammo == 0
                    {
                        // Empty weapon: switch to the one with
                        // ammo instead of clicking dry.
                        if has_shotgun && shells > 0 && ready != shotgun_n
                        {
                            drive.segment(doom, &[b'3'], 1);
                            continue;
                        }
                        if bullets > 0 && ready != pistol_n
                        {
                            drive.segment(doom, &[b'2'], 1);
                            continue;
                        }
                    }
                }
                // Steer toward the waypoint.
                let want = angle_to(px, py, wp.x, wp.y);
                let diff = angle_diff(want, pa);
                if diff.abs() > 12.0 {
                    let n = turn_tics(diff.abs());
                    let key = if diff > 0.0 {
                        input::KEY_LEFTARROW
                    } else {
                        input::KEY_RIGHTARROW
                    };
                    drive.segment(doom, &[key], n);
                } else {
                    let n = ((dist / 14.0) as u32).clamp(2, 12);
                    drive.segment(
                        doom,
                        &[input::KEY_UPARROW, input::KEY_RSHIFT],
                        n,
                    );
                    let (nx, ny, _, _) = player_state(doom).unwrap_or((px, py, pa, health));
                    // Progress is measured toward the waypoint,
                    // not raw movement: sliding sideways along
                    // a door face (or a strafe recovery) moves
                    // the player without getting it closer, and
                    // must NOT reset the blocked counter —
                    // otherwise the counter never reaches the
                    // USE at blocked==4 and the drive grinds
                    // along the door for thousands of tics.
                    let ndx = (wp.x - nx) as f64;
                    let ndy = (wp.y - ny) as f64;
                    let ndist = (ndx * ndx + ndy * ndy).sqrt();
                    let progress = dist - ndist;
                    if progress < 3.0 {
                        blocked = blocked + 1;
                        let (bz, bfloor) = player_z_floor(doom);
                        let (_, bsecfloor, bsecspecial) = player_sector_info(doom);
                        // Diagnostic: is a monster standing in the
                        // way? Print the nearest countable monster
                        // (index, type, pos, dist, angle, z) so a
                        // blocked grind can be told apart from a
                        // wall/door/lift problem. Also list every
                        // mobj (countable or not) within 120 units,
                        // since a non-countable one can block too.
                        let near = match nearest_monster(doom) {
                            Some((mi, mx, my, md, ma, mt, mz)) => format!(
                                " near mobj idx={} type={} pos=({},{}) dist={:.0} ang={:.0} z={}",
                                mi, mt, mx, my, md, ma, mz
                            ),
                            None => String::from(" near mobj none"),
                        };
                        let (px2, py2, _, _) = player_state(doom).unwrap_or((0, 0, 0.0, 0));
                        let mut close = String::new();
                        let mut j: usize = 0;
                        while j < doom.level.mobjs.len() {
                            let m = &doom.level.mobjs[j];
                            if !m.removed && m.health > 0 {
                                let mx = m.x / doom::fixed::FRACUNIT;
                                let my = m.y / doom::fixed::FRACUNIT;
                                let dx = (mx - px2) as f64;
                                let dy = (my - py2) as f64;
                                let d = (dx * dx + dy * dy).sqrt();
                                if d < 120.0 {
                                    close.push_str(&format!(
                                        " [idx={} type={} ({},{}) d={:.0} z={}]",
                                        j,
                                        m.mobj_type as i32,
                                        mx,
                                        my,
                                        d,
                                        m.z / doom::fixed::FRACUNIT
                                    ));
                                }
                            }
                            j = j + 1;
                        }
                        if close.is_empty() {
                            close.push_str(" close none");
                        }
                        println!(
                            "drive: blocked {} at wp {} pos=({},{}) z={} floor={} secfloor={} secspecial={} target=({},{}) progress={:.1}{} close:{}",
                            blocked, wi, nx, ny, bz, bfloor, bsecfloor, bsecspecial, wp.x, wp.y, progress, near, close
                        );
                        // USE first: the common blocked cause in
                        // a level is a closed door or a lift that
                        // needs triggering, and the line is right
                        // in front (the player faces the waypoint).
                        // Strafing first only slides the player
                        // along the obstacle and can reset the
                        // counter forever (the lift at (-192,384)
                        // ground the drive for 28k tics that way).
                        if blocked == 2 {
                            drive.segment(doom, &[input::KEY_USE], 2);
                            drive.segment(doom, &[], 30);
                        } else if blocked == 4 {
                            // Strafe around the obstacle — long
                            // enough (15 tics) to clear a pillar
                            // a 6-tic strafe only slides along.
                            let dir = if strafe_tried % 2 == 0 {
                                input::KEY_STRAFE_L
                            } else {
                                input::KEY_STRAFE_R
                            };
                            strafe_tried = strafe_tried + 1;
                            drive.segment(
                                doom,
                                &[dir, input::KEY_UPARROW, input::KEY_RSHIFT],
                                15,
                            );
                        } else if blocked == 6 {
                            // Still blocked: try the other strafe
                            // side, long.
                            let dir = if strafe_tried % 2 == 0 {
                                input::KEY_STRAFE_L
                            } else {
                                input::KEY_STRAFE_R
                            };
                            strafe_tried = strafe_tried + 1;
                            drive.segment(
                                doom,
                                &[dir, input::KEY_UPARROW, input::KEY_RSHIFT],
                                15,
                            );
                        } else if blocked >= 8 {
                            println!(
                                "drive: STUCK at wp {} G ({},{}) pos=({},{}) health={}",
                                wi, wp.x, wp.y, nx, ny, health
                            );
                            return (wi, false, String::from("stuck"));
                        }
                    } else {
                        blocked = 0;
                    }
                }
            }
            WpKind::CombatGo | WpKind::RoomClear => {
                let anchor = if wp.kind == WpKind::RoomClear {
                    Some((wp.x, wp.y))
                } else {
                    None
                };
                let reason = combat_drive(doom, drive, wi, (wp.x, wp.y), anchor, wp.close, wp.sprint);
                if reason == "arrived" || reason == "cleared" {
                    wi = wi + 1;
                    blocked = 0;
                    strafe_tried = 0;
                    target = None;
                } else {
                    return (wi, false, reason);
                }
            }
            WpKind::Use => {
                // Face the next Go waypoint first: the door or
                // switch is in the direction of travel, and a
                // USE in a stray facing (left over from a combat
                // turn) misses the line entirely.
                // Exception: if the previous token was an explicit
                // Face, the switch is NOT in the direction of
                // travel (e.g. the blue-key door switch ld 535 is
                // north of the player while the retrace goes
                // south-west) — the Face already aimed the player
                // and re-facing toward the next Go would turn it
                // away from the switch. Skip the auto-face then.
                let prev_is_face =
                    wi > 0 && wps[wi - 1].kind == WpKind::Face;
                if (!prev_is_face || (wi + 1 < wps.len() && wps[wi + 1].kind == WpKind::CombatGo)) && wi + 1 < wps.len() && (wps[wi + 1].kind == WpKind::Go || wps[wi + 1].kind == WpKind::CombatGo) {
                    let want = angle_to(px, py, wps[wi + 1].x, wps[wi + 1].y);
                    let diff = angle_diff(want, pa);
                    if diff.abs() > 10.0 {
                        let n = turn_tics(diff.abs());
                        let key = if diff > 0.0 {
                            input::KEY_LEFTARROW
                        } else {
                            input::KEY_RIGHTARROW
                        };
                        drive.segment(doom, &[key], n);
                    }
                }
                let (pz0, pfloor0) = player_z_floor(doom);
                println!(
                    "drive: USE at wp {} pos=({},{}) z={} floor={} angle={:.0} health={} leveltime={}",
                    wi, px, py, pz0, pfloor0, pa, health, doom.level.leveltime
                );
                drive.segment(doom, &[input::KEY_USE], 2);
                drive.segment(doom, &[], 30);
                let (pz1, pfloor1) = player_z_floor(doom);
                let (sec1, secfloor1, secspecial1) = player_sector_info(doom);
                // Door diagnostic: sector 121 is the blue-key door
                // (tag 10, opened by the ld 535 switch). Print its
                // ceiling so a USE can be confirmed to have opened it
                // (closed = 64, open = 176). Dev-harness only.
                let door121ceil = if doom.level.sectors.len() > 121 {
                    doom.level.sectors[121].ceilingheight / doom::fixed::FRACUNIT
                } else {
                    -1
                };
                println!(
                    "drive: after USE wp {} z={} floor={} sector={} secfloor={} secspecial={} door121ceil={} leveltime={}",
                    wi, pz1, pfloor1, sec1, secfloor1, secspecial1, door121ceil, doom.level.leveltime
                );
                wi = wi + 1;
                blocked = 0;
            }
            WpKind::Wait => {
                drive.segment(doom, &[], wp.n);
                wi = wi + 1;
            }
            WpKind::Hold => {
                // Hold in place and fight for up to wp.n tics.
                // The player stands where it is (usually just
                // past a USEd door) and engages any monster in
                // range, instead of standing idle while being
                // shot — the W 40 lift-fight wait cost 22 HP
                // that way, and the W 30 door wait cost 20 HP.
                // Exits early when nothing has been engaged
                // for 35 tics. Uses the full combat range as
                // the turn cap (the player is here to fight,
                // not to walk on). Fires in place even at a
                // demon — no backpedal, because the point of
                // holding is to keep the doorway. Dev-harness
                // only; the guest lib is untouched.
                let start_tics = drive.tics;
                let mut last_engaged = drive.tics;
                while drive.tics - start_tics < wp.n as u64 {
                    let (px, py, pa, health) = match player_state(doom) {
                        Some(s) => s,
                        None => {
                            println!("drive: player has no mobj at wp {} — abort", wi);
                            return (wi, false, String::from("no mobj"));
                        }
                    };
                    if health <= 0 {
                        println!(
                            "drive: DIED at ({},{}) health={} leveltime={} wp={} sim_hash={:08x}",
                            px,
                            py,
                            health,
                            doom.level.leveltime,
                            wi,
                            doom.sim_hash()
                        );
                        return (wi, false, String::from("died"));
                    }
                    if doom.game.state != doom::g_game::GameState::LEVEL {
                        println!(
                            "drive: state={} at wp {} pos=({},{}) leveltime={} — intermission/level change",
                            state_name(doom),
                            wi,
                            px,
                            py,
                            doom.level.leveltime
                        );
                        return (wi, false, String::from("not in level"));
                    }
                    let p = &doom.game.players[doom.game.console_player];
                    let bullets = p.ammo[0];
                    let shells = p.ammo[1];
                    let has_shotgun = p.weaponowned[2];
                    let ready = p.readyweapon.as_usize();
                    let shotgun_n = doom::info::WeaponType::SHOTGUN.as_usize();
                    let pistol_n = doom::info::WeaponType::PISTOL.as_usize();
                    // Hold engages to 400u (pistol range) so it
                    // can snipe approaching monsters instead of
                    // waiting until shotgun range (v76).
                    let combat_range = 400.0;
                    // Focus-fire (v75): once the Hold has a
                    // target, keep shooting it until it dies or
                    // leaves combat range, instead of re-picking
                    // the nearest monster every tic and spreading
                    // one burst across three monsters (v74 fired
                    // once each at 136u/208u/261u and killed
                    // none). The shotgun is weak at long range,
                    // so a monster needs 2-4 bursts to die
                    // there — spreading bursts kills nothing.
                    let threat = match target {
                        Some((ti, _, _)) => monster_info(doom, ti)
                            .filter(|(_, _, _, md, _, _, _)| *md < combat_range)
                            .or_else(|| nearest_monster(doom)),
                        None => nearest_monster(doom),
                    };
                    let mut engaged = false;
                    if let Some((mi, _mx, _my, md, ma, mt, mz)) = threat {
                        let mdiff = angle_diff(ma, pa);
                        let dz = mz - player_z(doom);
                        let height_ok = dz.abs() < 64;
                        let ignored_now = ignored.iter().any(|(idx, until)| *idx == mi && drive.tics < *until);
                        let target_health = if mi < doom.level.mobjs.len() { doom.level.mobjs[mi].health } else { 0 };
                        // A damaged target stays targeted (that
                        // is the point of focus-fire) — only clear
                        // it when it is a different monster or
                        // dead. The old `target_health < th`
                        // reset cleared the target on every
                        // successful hit, which is what spread
                        // v74's bursts. The abandon check below
                        // (3 bursts, no damage) still handles a
                        // target the shots cannot hurt.
                        if let Some((ti, _th, _tb)) = target {
                            if ti != mi || target_health <= 0 {
                                target = None;
                            }
                        }
                        // Weapon by range (v76) + chaingun
                        // (v77): if the player owns the chaingun
                        // and has bullets, prefer it at ANY range
                        // — it fires ~4x faster than the shotgun
                        // (hitscan, ~15 dmg/shot) and is accurate
                        // at long range, which is what the
                        // blue-key demon fight needs. The player
                        // grabs it at (-2080,-1376) on the way to
                        // the blue key. E1M2's player never owns
                        // it, so E1M2 is unaffected; the lift
                        // fight happens before the pickup, so it
                        // still uses the shotgun. Otherwise the
                        // shotgun is weak past ~180u (pellets
                        // spread), the pistol is hitscan and
                        // accurate at any range (15 dmg/shot):
                        // beyond 180u prefer the pistol to snipe
                        // the Shotguy/imps as they approach;
                        // inside 180u prefer the shotgun (35
                        // dmg/blast at close range). Scoped to
                        // Hold only.
                        let has_chaingun = p.weaponowned[3];
                        let want_chaingun = has_chaingun && bullets > 0;
                        let want_shotgun = !want_chaingun && md <= 180.0;
                        let want_n = if want_chaingun {
                            doom::info::WeaponType::CHAINGUN.as_usize()
                        } else if want_shotgun {
                            shotgun_n
                        } else {
                            pistol_n
                        };
                        let ready_ammo = if want_chaingun {
                            bullets
                        } else if want_shotgun {
                            shells
                        } else {
                            bullets
                        };
                        if height_ok && !ignored_now && md < combat_range && ready_ammo > 0 {
                            let aim_tol = if ready == shotgun_n {
                                let a = (14.0f64 / md).atan().to_degrees();
                                if a < 12.0 {
                                    12.0
                                } else if a > 25.0 {
                                    25.0
                                } else {
                                    a
                                }
                            } else {
                                12.0
                            };
                            if mdiff.abs() < aim_tol {
                                if ready != want_n {
                                    // Switch to the preferred
                                    // weapon for this range (v76)
                                    // or the chaingun (v77).
                                    let want_key = if want_chaingun {
                                        b'4'
                                    } else if want_shotgun {
                                        b'3'
                                    } else {
                                        b'2'
                                    };
                                    drive.segment(doom, &[want_key], 1);
                                    engaged = true;
                                } else {
                                    let (th, tb) = match target {
                                        Some((ti, h, b)) if ti == mi => (h, b),
                                        _ => (target_health, 0),
                                    };
                                    if tb >= 3 && target_health >= th {
                                        println!(
                                            "drive: abandoning monster type={} idx={} dist={:.0} (no damage after {} bursts)",
                                            mt, mi, md, tb
                                        );
                                        ignored.push((mi, drive.tics + 350));
                                        target = None;
                                        engaged = true;
                                    } else if ready == shotgun_n
                                        && health < 20
                                        && doom.game.players[doom.game.console_player].psprites[doom::p_pspr::PS_WEAPON].state
                                            != doom::info::StateNum::SGUN
                                    {
                                        let dir = if drive.tics % 2 == 0 {
                                            input::KEY_STRAFE_L
                                        } else {
                                            input::KEY_STRAFE_R
                                        };
                                        drive.segment(doom, &[dir, input::KEY_RSHIFT], 1);
                                        engaged = true;
                                    } else {
                                        println!(
                                            "drive: hold burst at wp {} monster type={} idx={} dist={:.0} anglediff={:.0} health={} ammo=[{},{}]",
                                            wi, mt, mi, md, mdiff, health, bullets, shells
                                        );
                                        target = Some((mi, th, tb + 1));
                                        drive.segment(doom, &[input::KEY_FIRE], 12);
                                        engaged = true;
                                    }
                                }
                            } else if md < combat_range {
                                let n = turn_tics(mdiff.abs());
                                let key = if mdiff > 0.0 {
                                    input::KEY_LEFTARROW
                                } else {
                                    input::KEY_RIGHTARROW
                                };
                                drive.segment(doom, &[key], n);
                                engaged = true;
                            }
                        } else if height_ok && !ignored_now && md < combat_range && ready_ammo == 0 {
                            if has_shotgun && shells > 0 && ready != shotgun_n {
                                drive.segment(doom, &[b'3'], 1);
                                engaged = true;
                            } else if bullets > 0 && ready != pistol_n {
                                drive.segment(doom, &[b'2'], 1);
                                engaged = true;
                            }
                        }
                    }
                    if engaged {
                        last_engaged = drive.tics;
                    } else {
                        drive.segment(doom, &[], 1);
                    }
                    if drive.tics - last_engaged > 35 {
                        println!(
                            "drive: hold wp {} quiet for 35 tics — advancing (health={} leveltime={})",
                            wi,
                            health,
                            doom.level.leveltime
                        );
                        break;
                    }
                }
                target = None;
                wi = wi + 1;
                blocked = 0;
            }
            WpKind::Fire => {
                // Face the nearest monster and fire one burst.
                if let Some((_mi, _mx, _my, _md, ma, _mt, _mz)) = nearest_monster(doom) {
                    let diff = angle_diff(ma, pa);
                    if diff.abs() > 8.0 {
                        let n = turn_tics(diff.abs());
                        let key = if diff > 0.0 {
                            input::KEY_LEFTARROW
                        } else {
                            input::KEY_RIGHTARROW
                        };
                        drive.segment(doom, &[key], n);
                    }
                }
                drive.segment(doom, &[input::KEY_FIRE], 12);
                wi = wi + 1;
            }
            WpKind::Face => {
                // Loop until the angle is reached: a single
                // turn segment caps at 30 tics (~100 deg), so
                // a 180-degree turn undershoots and the player
                // ends up facing the wrong way (the E1M2 exit
                // switch was missed that way).
                let mut cur = pa;
                let mut guard: u32 = 0;
                loop {
                    let diff = angle_diff(wp.x as f64, cur);
                    if diff.abs() <= 8.0 || guard >= 6 {
                        break;
                    }
                    guard = guard + 1;
                    let n = turn_tics(diff.abs());
                    let key = if diff > 0.0 {
                        input::KEY_LEFTARROW
                    } else {
                        input::KEY_RIGHTARROW
                    };
                    drive.segment(doom, &[key], n);
                    let (_x, _y, na, _h) =
                        player_state(doom).unwrap_or((px, py, cur, health));
                    cur = na;
                }
                wi = wi + 1;
            }
            WpKind::Weapon => {
                // '2' pistol, '3' shotgun.
                let k = (b'0' + wp.x as u8) as u8;
                drive.segment(doom, &[k], 1);
                wi = wi + 1;
            }
            WpKind::Barrel => {
                // Shoot a barrel at (wp.x, wp.y): make sure the
                // shotgun is the ready weapon and in its ready
                // state, fine-aim at the barrel, and fire.
                // Retry up to 3 blasts until the barrel is
                // gone: a single blast misses ~30-40% at
                // 130-150u (v66/v67 both missed one), and a
                // surviving barrel blocks the squeeze, so one
                // blast is not reliable enough. The ready check
                // matters: a stray weapon token ('2' pistol)
                // before this one leaves the weapon mid-switch,
                // so a FIRE during the switch does nothing —
                // v45 fired no shot at all (the barrel stayed
                // at 20 HP and the pistol's 130u range then
                // kept the autopilot from engaging).
                // A barrel has 20 HP and a shotgun blast is 7
                // pellets of 5, so one blast destroys it if >= 4
                // pellets land (fine aim puts the pattern centre
                // on the barrel; at 150 units the barrel subtends
                // ~8 degrees and the pellet spread is ~5 degrees
                // sigma). The blast (128 damage, falloff with
                // distance, radius 128) kills the shotgun-guy
                // cluster around the barrel while the player,
                // 140+ units away, takes only a few HP.
                let shotgun_n = doom::info::WeaponType::SHOTGUN.as_usize();
                let p = &doom.game.players[doom.game.console_player];
                if p.readyweapon.as_usize() != shotgun_n {
                    drive.segment(doom, &[b'3'], 1);
                }
                let mut attempts: u32 = 0;
                while attempts < 3 {
                    // Wait for the weapon to be up and ready
                    // (the switch, or a refire cycle, takes up
                    // to ~40 tics); give up after 40 so a stuck
                    // weapon cannot stall the drive.
                    let mut waited: u32 = 0;
                    while waited < 40 {
                        let pr = &doom.game.players[doom.game.console_player];
                        if pr.psprites[doom::p_pspr::PS_WEAPON].state
                            == doom::info::StateNum::SGUN
                        {
                            break;
                        }
                        drive.segment(doom, &[], 1);
                        waited = waited + 1;
                    }
                    let b0 = barrel_near(doom, wp.x, wp.y);
                    if b0.is_none() {
                        println!(
                            "drive: BARREL at wp {} target=({},{}) already gone (attempt {}) leveltime={}",
                            wi,
                            wp.x,
                            wp.y,
                            attempts + 1,
                            doom.level.leveltime
                        );
                        break;
                    }
                    let (px0, py0, _pa0, _) = player_state(doom).unwrap_or((0, 0, 0.0, 0));
                    let want = angle_to(px0, py0, wp.x, wp.y);
                    let err = fine_face(drive, doom, want);
                    let hp0 = doom.game.players[doom.game.console_player].health;
                    println!(
                        "drive: BARREL at wp {} target=({},{}) angle={:.0} aim_err={:.1} waited={} barrel_before={:?} health={} leveltime={} attempt={}",
                        wi, wp.x, wp.y, want, err, waited, b0, hp0, doom.level.leveltime, attempts + 1
                    );
                    drive.segment(doom, &[input::KEY_FIRE], 12);
                    attempts = attempts + 1;
                    let b1 = barrel_near(doom, wp.x, wp.y);
                    let p = &doom.game.players[doom.game.console_player];
                    println!(
                        "drive: after BARREL wp {} barrel_after={:?} health={} armor={} ammo=[{},{}] kills={}/{} leveltime={} attempt={}",
                        wi,
                        b1,
                        p.health,
                        p.armorpoints,
                        p.ammo[0],
                        p.ammo[1],
                        p.killcount,
                        doom.level.totalkills,
                        doom.level.leveltime,
                        attempts
                    );
                    if b1.is_none() {
                        break;
                    }
                }
                wi = wi + 1;
                blocked = 0;
            }
        }
        if drive.tics > 300000 {
            println!("drive: tic budget exceeded at wp {}", wi);
            return (wi, false, String::from("tic budget"));
        }
    }
    (wi, true, String::from("all waypoints"))
}

// Fine-aim at an absolute angle (degrees): coarse turns to
// within 8 degrees, then 1-tic turns to within 2 degrees. The
// ordinary Face handler stops at 8 degrees, which is too
// coarse to hit a 10-unit-radius barrel at 150+ units (8
// degrees is ~20 units off at that range). A 1-tic turn is
// 1.76 degrees, so single-tic segments converge to ~2
// degrees. Dev-harness only. Returns the final aim error.
fn fine_face(drive: &mut Drive, doom: &mut Doom, target_deg: f64) -> f64 {
    let mut cur = match player_state(doom) {
        Some((_, _, a, _)) => a,
        None => target_deg,
    };
    let mut guard: u32 = 0;
    loop {
        let diff = angle_diff(target_deg, cur);
        if diff.abs() <= 8.0 || guard >= 6 {
            break;
        }
        guard = guard + 1;
        let n = turn_tics(diff.abs());
        let key = if diff > 0.0 {
            input::KEY_LEFTARROW
        } else {
            input::KEY_RIGHTARROW
        };
        drive.segment(doom, &[key], n);
        cur = match player_state(doom) {
            Some((_, _, a, _)) => a,
            None => cur,
        };
    }
    guard = 0;
    loop {
        let diff = angle_diff(target_deg, cur);
        if diff.abs() <= 2.0 || guard >= 30 {
            return diff;
        }
        guard = guard + 1;
        let key = if diff > 0.0 {
            input::KEY_LEFTARROW
        } else {
            input::KEY_RIGHTARROW
        };
        drive.segment(doom, &[key], 1);
        cur = match player_state(doom) {
            Some((_, _, a, _)) => a,
            None => cur,
        };
    }
}

// Nearest live barrel mobj to (x, y): (index, health). None if
// no live barrel within 48 units (already exploded, or the
// coordinates are wrong). Dev-harness diagnostic only.
fn barrel_near(doom: &Doom, x: i32, y: i32) -> Option<(usize, i32)> {
    let mut best: Option<(usize, i32)> = None;
    let mut best_d = 48.0f64;
    let mut i: usize = 0;
    while i < doom.level.mobjs.len() {
        let m = &doom.level.mobjs[i];
        if !m.removed && m.health > 0 && m.mobj_type == doom::info::MobjType::BARREL {
            let mx = m.x / doom::fixed::FRACUNIT;
            let my = m.y / doom::fixed::FRACUNIT;
            let dx = (mx - x) as f64;
            let dy = (my - y) as f64;
            let d = (dx * dx + dy * dy).sqrt();
            if d < best_d {
                best_d = d;
                best = Some((i, m.health));
            }
        }
        i = i + 1;
    }
    best
}

// Turn-segment length for |diff| degrees: the first 6 tics
// of a hold turn slowly (1.76 deg/tic), then 3.5 deg/tic.
fn turn_tics(diff: f64) -> u32 {
    if diff <= 10.0 {
        return 6;
    }
    let n = 6.0 + (diff - 10.0) / 3.5;
    (n.ceil() as u32).clamp(1, 30)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut wad_path: String = DEFAULT_WAD.to_string();
    let mut frames: u64 = 1;
    let mut frames_given = false;
    let mut title = false;
    let mut framehash = false;
    let mut demo: Option<String> = None;
    let mut menu_script: Option<String> = None;
    let mut play_script: Option<String> = None;
    let mut drive_spec: Option<String> = None;
    let mut drive_from_e1m1 = false;
    let mut fast = false;
    let mut drive_record: Option<String> = None;
    let mut idle: Option<u64> = None;
    let mut skill = doom::d_iwad::Skill::MEDIUM;
    let mut episode: i32 = 1;
    let mut map: i32 = 1;
    let mut attract = false;
    let mut dump: Option<String> = None;
    let mut planedump: Option<String> = None;
    let mut fuzztrace = false;
    let mut trace: Option<(u64, u64)> = None;
    let mut mobdump: Option<(u64, String)> = None;
    let mut audio: Option<String> = None;
    let mut quit = false;
    let mut savetest = false;
    let mut frametimes: Option<String> = None;
    let mut scale: u32 = 1;
    let mut i: usize = 1;
    while i < args.len() {
        if args[i] == "--wad" && i + 1 < args.len() {
            wad_path = args[i + 1].clone();
            i = i + 1;
        } else if args[i] == "--frames" && i + 1 < args.len() {
            frames = args[i + 1].parse::<u64>().unwrap_or(1);
            frames_given = true;
            i = i + 1;
        } else if args[i] == "--title" {
            title = true;
        } else if args[i] == "--framehash" {
            framehash = true;
        } else if args[i] == "--demo" && i + 1 < args.len() {
            demo = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--menu" && i + 1 < args.len() {
            menu_script = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--play" && i + 1 < args.len() {
            play_script = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--drive" && i + 1 < args.len() {
            drive_spec = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--drive-file" && i + 1 < args.len() {
            match std::fs::read_to_string(&args[i + 1]) {
                Ok(text) => drive_spec = Some(text),
                Err(e) => {
                    eprintln!("doom-dev: cannot read drive file {}: {}", args[i + 1], e);
                    return;
                }
            }
            i = i + 1;
        } else if args[i] == "--from-e1m1" {
            drive_from_e1m1 = true;
        } else if args[i] == "--fast" {
            fast = true;
        } else if args[i] == "--drive-record" && i + 1 < args.len() {
            drive_record = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--idle" && i + 1 < args.len() {
            idle = Some(args[i + 1].parse::<u64>().unwrap_or(1));
            i = i + 1;
        } else if args[i] == "--skill" && i + 1 < args.len() {
            skill = doom::d_iwad::Skill::from_i32(args[i + 1].parse::<i32>().unwrap_or(2));
            i = i + 1;
        } else if args[i] == "--episode" && i + 1 < args.len() {
            episode = args[i + 1].parse::<i32>().unwrap_or(1);
            i = i + 1;
        } else if args[i] == "--map" && i + 1 < args.len() {
            map = args[i + 1].parse::<i32>().unwrap_or(1);
            i = i + 1;
        } else if args[i] == "--attract" {
            attract = true;
        } else if args[i] == "--quit" {
            quit = true;
        } else if args[i] == "--savetest" {
            savetest = true;
        } else if args[i] == "--frametimes" && i + 1 < args.len() {
            frametimes = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--scale" && i + 1 < args.len() {
            scale = args[i + 1].parse::<u32>().unwrap_or(1);
            i = i + 1;
        } else if args[i] == "--planedump" && i + 1 < args.len() {
            planedump = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--fuzztrace" {
            fuzztrace = true;
        } else if args[i] == "--dump" && i + 1 < args.len() {
            dump = Some(args[i + 1].clone());
            i = i + 1;
        } else if args[i] == "--trace" && i + 2 < args.len() {
            // Dev-only per-tic player trace for the t211
            // investigation: --trace <t0> <t1> prints one line
            // per leveltime in [t0, t1] in the same format as the
            // C reference harness trace (raw fixed-point values).
            trace = Some((
                args[i + 1].parse::<u64>().unwrap_or(0),
                args[i + 2].parse::<u64>().unwrap_or(0),
            ));
            i = i + 2;
        } else if args[i] == "--mobdump" && i + 2 < args.len() {
            // Dev-only one-shot mobj dump (t211 investigation):
            // --mobdump <leveltime> <file> writes every live
            // mobj at that leveltime in the C harness format.
            mobdump = Some((
                args[i + 1].parse::<u64>().unwrap_or(0),
                args[i + 2].clone(),
            ));
            i = i + 2;
        } else if args[i] == "--audio" && i + 1 < args.len() {
            audio = Some(args[i + 1].clone());
            i = i + 1;
        }
        i = i + 1;
    }
    let bytes = match std::fs::read(&wad_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("doom-dev: cannot read WAD {}: {}", wad_path, e);
            std::process::exit(2);
        }
    };
    // The --demo, --play and --idle paths skip the title (vanilla
    // -playdemo: G_DeferedPlayDemo then D_DoomLoop, no
    // D_StartTitle); every other mode boots to the title
    // screen. --frametimes title/attract boot to the title;
    // the other frametimes scenarios skip it.
    let ft_no_title = match &frametimes {
        Some(s) => s != "title" && s != "attract",
        None => false,
    };
    let mut doom = if demo.is_some() || play_script.is_some() || idle.is_some() || savetest || ft_no_title || drive_spec.is_some() {
        match Doom::new_no_title(bytes) {
            Ok(d) => d,
            Err(_) => {
                eprintln!("doom-dev: cannot open WAD {}", wad_path);
                std::process::exit(2);
            }
        }
    } else {
        match Doom::new(bytes) {
            Ok(d) => d,
            Err(_) => {
                eprintln!("doom-dev: cannot open WAD {}", wad_path);
                std::process::exit(2);
            }
        }
    };
    doom.fast = fast;
    if scale > 1 {
        doom.set_render_scale(scale);
    }
    if let Some(scenario) = &frametimes {
        // Phase 6 frame-time measurement. Every tick is timed
        // through FrameTimes::tick (doom.tick() only — the
        // per-tic println runs outside the timed region).
        // Scenarios: title (170 tics — the title screen
        // before the attract demo starts at tic 172),
        // demo1/2/3 (full playback to the end), attract
        // (5000 tics), play (the pinned E1M1 scripted-play
        // run, Medium), idle-e1m1 / idle-e1m5 (700 tics, no
        // input, skill 3 Hard), heavy (idle E3M5, 1400
        // tics, skill 3 — the largest demo map; the
        // busiest combat scene measured is DEMO1's E1M5,
        // covered by the demo1 scenario).
        let label = scenario.clone();
        let mut ft = FrameTimes::new(&label);
        match scenario.as_str() {
            "title" => {
                let mut t: u64 = 0;
                while t < 170 {
                    ft.tick(&mut doom);
                    t = t + 1;
                }
                ft.summary();
                println!(
                    "frametimes title final framehash: {:08x}",
                    fnv1a(&doom.video.frame, 170)
                );
            }
            "demo1" | "demo2" | "demo3" => {
                doom.game.single_demo = true;
                doom.defer_play_demo(scenario);
                let mut f: u64 = 0;
                while f < 4000 {
                    ft.tick(&mut doom);
                    f = f + 1;
                    if doom.game.single_demo_done {
                        break;
                    }
                }
                ft.summary();
                println!(
                    "demo {} ran {} tics ({} demo tics), demo_hash={:08x}, sim_hash={:08x}, single_demo_done={}, state={}, final framehash: {:08x}",
                    scenario,
                    f,
                    doom.game.demo_tics,
                    doom.game.demo_hash,
                    doom.sim_hash(),
                    doom.game.single_demo_done,
                    state_name(&doom),
                    fnv1a(&doom.video.frame, f)
                );
                print_sim_state(&doom, "demo end");
            }
            "attract" => {
                let mut f: u64 = 0;
                while f < 5000 {
                    ft.tick(&mut doom);
                    f = f + 1;
                }
                ft.summary();
                println!(
                    "attract ran {} tics, final framehash: {:08x}",
                    5000,
                    fnv1a(&doom.video.frame, 5000)
                );
            }
            "play" => {
                // The pinned E1M1 scripted-play run (same
                // script, skill and settle tics as --play,
                // so the sim_hash baseline applies).
                let script = "UP:130,LEFT:29,UP:12,RIGHT:29,DOWN:10,RIGHT:29,UP:40,LEFT:29,UP:60,RIGHT:29,UP:30,USE:2,UP:50,FIRE:60,UP:30,FIRE:60,FIRE:90";
                doom.defer_init_new(skill, episode, map);
                ft.tick(&mut doom);
                let segments: Vec<&str> = script.split(',').collect();
                let mut t: usize = 0;
                while t < segments.len() {
                    let seg = segments[t];
                    let (keys_part, count_part) = match seg.split_once(':') {
                        Some((k, c)) => (k, c),
                        None => {
                            eprintln!("doom-dev: bad play segment {}", seg);
                            t = t + 1;
                            continue;
                        }
                    };
                    let count: u64 = count_part.parse::<u64>().unwrap_or(0);
                    let mut held: Vec<u8> = Vec::new();
                    let mut ok = true;
                    for key in keys_part.split('+') {
                        match play_keys(key) {
                            Some(k) => held.push(k),
                            None => {
                                eprintln!("doom-dev: unknown play key {}", key);
                                ok = false;
                            }
                        }
                    }
                    if ok {
                        for k in &held {
                            doom.keys.set(*k, true);
                        }
                        let mut c: u64 = 0;
                        while c < count {
                            ft.tick(&mut doom);
                            c = c + 1;
                        }
                        for k in &held {
                            doom.keys.set(*k, false);
                        }
                        // One idle tic so the key-up reaches
                        // prev_keys before the next segment.
                        ft.tick(&mut doom);
                    }
                    t = t + 1;
                }
                let mut s: u64 = 0;
                while s < 5 {
                    ft.tick(&mut doom);
                    s = s + 1;
                }
                ft.summary();
                print_sim_state(&doom, "play end");
                println!(
                    "play script {} final framehash: {:08x}",
                    script,
                    fnv1a(&doom.video.frame, doom.tic as u64)
                );
            }
            "idle-e1m1" | "idle-e1m5" | "heavy" => {
                let (ep, mp, n) = match scenario.as_str() {
                    "idle-e1m1" => (1, 1, 700u64),
                    "idle-e1m5" => (1, 5, 700u64),
                    _ => (3, 5, 1400u64),
                };
                doom.defer_init_new(
                    doom::d_iwad::Skill::from_i32(3),
                    ep,
                    mp,
                );
                let mut t: u64 = 0;
                while t < n {
                    ft.tick(&mut doom);
                    t = t + 1;
                }
                ft.summary();
                print_sim_state(&doom, "idle end");
                println!(
                    "idle {} tics final framehash: {:08x}",
                    n,
                    fnv1a(&doom.video.frame, doom.tic as u64)
                );
            }
            _ => {
                eprintln!(
                    "doom-dev: unknown frametimes scenario {} (title, demo1/2/3, attract, play, idle-e1m1, idle-e1m5, heavy)",
                    scenario
                );
                std::process::exit(2);
            }
        }
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
        if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if title {
        doom.render_title();
        println!("title framehash: {:08x}", fnv1a(&doom.video.frame, 0));
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if let Some(name) = demo {
        // Single-demo mode: the run stops when the demo ends.
        if !frames_given {
            frames = 4000;
        }
        doom.game.single_demo = true;
        doom.defer_play_demo(&name);
        let mut f: u64 = 0;
        let mut mobdump_done = false;
        while f < frames {
            doom.tick();
            if let Some((t0, t1)) = trace {
                let lt = doom.level.leveltime as u64;
                if lt >= t0 && lt <= t1 {
                    print_trace(&doom);
                }
            }
            if let Some((mt, mpath)) = &mobdump {
                if !mobdump_done && doom.level.leveltime as u64 == *mt {
                    write_mobdump(&doom, mpath);
                    mobdump_done = true;
                }
            }
            if framehash {
                println!("framehash frame={} hash={:08x}", f, fnv1a(&doom.video.frame, f));
            }
            f = f + 1;
            if doom.game.single_demo_done {
                break;
            }
        }
        println!(
            "demo {} ran {} tics ({} demo tics), demo_hash={:08x}, sim_hash={:08x}, single_demo_done={}, state={}, final framehash: {:08x}",
            name,
            f,
            doom.game.demo_tics,
            doom.game.demo_hash,
            doom.sim_hash(),
            doom.game.single_demo_done,
            state_name(&doom),
            fnv1a(&doom.video.frame, f)
        );
        print_sim_state(&doom, "demo end");
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if let Some(idle_tics) = idle {
        // Idle E1M1: start a new game directly (episode 1,
        // map 1) at the chosen skill and run exactly N tics
        // with no input. Tick 1 processes the NewGame
        // action, loads the level and runs the first level
        // tic, so N ticks give leveltime N — the state the
        // C reference's gametic-N frame shows.
        doom.defer_init_new(skill, episode, map);
        let mut t: u64 = 0;
        let mut mobdump_done = false;
        while t < idle_tics {
            doom.tick();
            if fuzztrace {
                println!(
                    "fuzz leveltime={} fuzzpos={}",
                    doom.level.leveltime, doom.render.fuzzpos
                );
            }
            if let Some((mt, mpath)) = &mobdump {
                if !mobdump_done && doom.level.leveltime as u64 == *mt {
                    write_mobdump(&doom, mpath);
                    mobdump_done = true;
                }
            }
            t = t + 1;
        }
        print_sim_state(&doom, "idle end");
        println!(
            "idle {} tics final framehash: {:08x}",
            idle_tics,
            fnv1a(&doom.video.frame, doom.tic as u64)
        );
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
        if let Some(path) = &planedump {
            write_planedump(&doom, path);
            write_spritedump(&doom, path);
            write_drawsegdump(&doom, path);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if savetest {
        // Save/load round-trip (phase 5): start E1M1, play
        // a scripted run, save slot 0, record the sim hash,
        // play on, load, and show the restored hash is
        // identical to the save point — then replay the
        // same input and show the continuation matches too.
        doom.defer_init_new(skill, episode, map);
        doom.tick();
        doom.keys.set(input::KEY_UPARROW, true);
        doom.keys.set(input::KEY_RSHIFT, true);
        let mut c: u64 = 0;
        while c < 35 {
            doom.tick();
            c = c + 1;
        }
        doom.keys.set(input::KEY_UPARROW, false);
        doom.keys.set(input::KEY_RSHIFT, false);
        doom.tick();
        let saved_hash = doom.sim_hash();
        let saved = doom.save_game(0);
        println!(
            "savetest save slot=0 saved={} sim_hash={:08x} leveltime={}",
            saved,
            saved_hash,
            doom.level.leveltime
        );
        doom.keys.set(input::KEY_UPARROW, true);
        let mut c: u64 = 0;
        while c < 35 {
            doom.tick();
            c = c + 1;
        }
        doom.keys.set(input::KEY_UPARROW, false);
        doom.tick();
        let continued_hash = doom.sim_hash();
        println!(
            "savetest continued sim_hash={:08x} leveltime={}",
            continued_hash,
            doom.level.leveltime
        );
        let loaded = doom.load_game(0);
        let loaded_hash = doom.sim_hash();
        println!(
            "savetest load slot=0 loaded={} sim_hash={:08x} match_save={}",
            loaded,
            loaded_hash,
            loaded_hash == saved_hash
        );
        doom.keys.set(input::KEY_UPARROW, true);
        let mut c: u64 = 0;
        while c < 35 {
            doom.tick();
            c = c + 1;
        }
        doom.keys.set(input::KEY_UPARROW, false);
        doom.tick();
        let replay_hash = doom.sim_hash();
        println!(
            "savetest replay sim_hash={:08x} match_continued={} result={}",
            replay_hash,
            replay_hash == continued_hash,
            if loaded && loaded_hash == saved_hash && replay_hash == continued_hash {
                "PASS"
            } else {
                "FAIL"
            }
        );
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
        return;
    }
    if let Some(spec) = drive_spec {
        // Waypoint autopilot drive. With --from-e1m1 the pinned
        // E1M1 exit script + intermission accel run first, so
        // the drive starts in E1M2 with the episode
        // carry-over state; otherwise a fresh level starts
        // at the chosen episode/map/skill.
        let mut drive = Drive::new();
        if drive_from_e1m1 {
            doom.defer_init_new(skill, 1, 1);
            doom.tick();
            drive.run_script_str(&mut doom, E1M1_EXIT_SCRIPT);
            print_sim_state(&doom, "drive after e1m1 exit");
            accelerate_intermission(&mut drive, &mut doom);
            print_sim_state(&doom, "drive after e1m1 intermission");
        } else {
            doom.defer_init_new(skill, episode, map);
            doom.tick();
        }
        print_sim_state(&doom, "drive start");
        let wps = parse_drive_spec(&spec);
        println!("drive: {} waypoints", wps.len());
        let mut wi: usize = 0;
        loop {
            let (next, done, reason) =
                drive_waypoints(&mut doom, &wps, &mut drive, wi);
            wi = next;
            if done {
                println!("drive: DONE ({})", reason);
                break;
            }
            if doom.game.state == doom::g_game::GameState::INTERMISSION {
                // Accelerate the intermission with short FIRE
                // taps only (see accelerate_intermission), then
                // keep driving the remaining waypoints in the
                // next level.
                println!("drive: intermission at wp {} — accelerating", wi);
                accelerate_intermission(&mut drive, &mut doom);
                print_sim_state(&doom, "drive post-intermission");
                if doom.game.state == doom::g_game::GameState::LEVEL {
                    continue;
                }
            }
            println!("drive: stopped at wp {}: {}", wi, reason);
            break;
        }
        drive.flush_raw();
        print_sim_state(&doom, "drive end");
        println!(
            "drive recorded script ({} tics): {}",
            drive.tics, drive.recorded
        );
        if let Some(path) = &drive_record {
            match std::fs::write(path, &drive.recorded) {
                Ok(()) => println!("drive: recorded script written to {}", path),
                Err(e) => eprintln!("doom-dev: cannot write drive record {}: {}", path, e),
            }
        }
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
        if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if let Some(script) = play_script {
        // Start a new game directly (E1M1, Medium): no
        // title, no menu navigation — the script drives the
        // level. One idle tic processes the NewGame action
        // and loads the level before the script starts.
        doom.defer_init_new(skill, episode, map);
        doom.tick();
        print_sim_state(&doom, "play start");
        let segments: Vec<&str> = script.split(',').collect();
        let mut t: usize = 0;
        while t < segments.len() {
            let seg = segments[t];
            let (keys_part, count_part) = match seg.split_once(':') {
                Some((k, c)) => (k, c),
                None => {
                    eprintln!("doom-dev: bad play segment {}", seg);
                    t = t + 1;
                    continue;
                }
            };
            let count: u64 = count_part.parse::<u64>().unwrap_or(0);
            let mut held: Vec<u8> = Vec::new();
            let mut ok = true;
            for key in keys_part.split('+') {
                match play_keys(key) {
                    Some(k) => held.push(k),
                    None => {
                        eprintln!("doom-dev: unknown play key {}", key);
                        ok = false;
                    }
                }
            }
            if ok {
                for k in &held {
                    doom.keys.set(*k, true);
                }
                let mut c: u64 = 0;
                while c < count {
                    doom.tick();
                    c = c + 1;
                }
                for k in &held {
                    doom.keys.set(*k, false);
                }
                // One idle tic so the key-up reaches
                // prev_keys before the next segment.
                doom.tick();
                print_sim_state(&doom, seg);
            }
            t = t + 1;
        }
        // A few idle tics to let the display settle.
        let mut s: u64 = 0;
        while s < 5 {
            doom.tick();
            s = s + 1;
        }
        print_sim_state(&doom, "play end");
        println!(
            "play script {} final framehash: {:08x}",
            script,
            fnv1a(&doom.video.frame, doom.tic as u64)
        );
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if let Some(script) = menu_script {
        // One token per tic: the key is down for that tic,
        // up after it. An idle tick runs after the release
        // so the key-up reaches prev_keys: without it the
        // next press of the same key has no down edge (the
        // host pump runs every tick, so the guest always
        // sees the release).
        let tokens: Vec<&str> = script.split(',').collect();
        let mut t: usize = 0;
        while t < tokens.len() {
            match script_key(tokens[t]) {
                Some(k) => {
                    doom.keys.set(k, true);
                    doom.tick();
                    doom.keys.set(k, false);
                    doom.tick();
                }
                None => {
                    eprintln!("doom-dev: unknown menu token {}", tokens[t]);
                }
            }
            t = t + 1;
        }
        // A few idle tics to let the display settle.
        let mut s: u64 = 0;
        while s < 5 {
            doom.tick();
            s = s + 1;
        }
        // I_Endoom (phase 5): --quit, or a menu script that
        // ended in the quit confirmation, shows the end
        // screen as the final frame.
        if quit || doom.menu.quit_requested {
            doom.endoom_drawer();
            println!(
                "endoom framehash: {:08x}",
                fnv1a(&doom.video.frame, 2 * tokens.len() as u64 + 5)
            );
        }
        let menu_name = match doom.menu.current {
            doom::m_menu::MenuId::MAIN => "MAIN",
            doom::m_menu::MenuId::EPISODE => "EPISODE",
            doom::m_menu::MenuId::NEWGAME => "NEWGAME",
            doom::m_menu::MenuId::OPTIONS => "OPTIONS",
            doom::m_menu::MenuId::READTHIS1 => "READTHIS1",
            doom::m_menu::MenuId::READTHIS2 => "READTHIS2",
            doom::m_menu::MenuId::SOUND => "SOUND",
            doom::m_menu::MenuId::CONTROLS => "CONTROLS",
            doom::m_menu::MenuId::LOAD => "LOAD",
            doom::m_menu::MenuId::SAVE => "SAVE",
        };
        println!(
            "menu script {} ({} tokens): menu_active={}, menu={}, item_on={}, state={}, skill={}, episode={}, map={}, quit_requested={}, final framehash: {:08x}",
            script,
            tokens.len(),
            doom.menu.active,
            menu_name,
            doom.menu.item_on,
            state_name(&doom),
            doom.game.skill.rank(),
            doom.game.episode,
            doom.game.map,
            doom.menu.quit_requested,
            fnv1a(&doom.video.frame, 2 * tokens.len() as u64 + 5)
        );
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    if attract {
        if !frames_given {
            frames = 5000;
        }
        // Log each attract state change.
        let mut prev_state = state_name(&doom).to_string();
        let mut prev_seq = doom.game.demosequence;
        let mut prev_page = pagename(&doom);
        let mut prev_demo = doom.game.demo_playback;
        println!(
            "tic 0: state={} demosequence={} pagename={} demo={}",
            prev_state, prev_seq, prev_page, prev_demo
        );
        let mut f: u64 = 0;
        while f < frames {
            doom.tick();
            if framehash {
                println!("framehash frame={} hash={:08x}", f, fnv1a(&doom.video.frame, f));
            }
            let st = state_name(&doom);
            let pg = pagename(&doom);
            if st != prev_state
                || doom.game.demosequence != prev_seq
                || pg != prev_page
                || doom.game.demo_playback != prev_demo
            {
                println!(
                    "tic {}: state={} demosequence={} pagename={} demo={} (episode={}, map={}, demo_hash={:08x}, demo_tics={})",
                    f + 1,
                    st,
                    doom.game.demosequence,
                    pg,
                    doom.game.demo_playback,
                    doom.game.episode,
                    doom.game.map,
                    doom.game.demo_hash,
                    doom.game.demo_tics
                );
                prev_state = st.to_string();
                prev_seq = doom.game.demosequence;
                prev_page = pg;
                prev_demo = doom.game.demo_playback;
            }
            f = f + 1;
        }
        println!(
            "attract ran {} tics, final framehash: {:08x}",
            frames,
            fnv1a(&doom.video.frame, frames)
        );
        if let Some(path) = &dump {
            write_dump(path, &doom.video.frame);
        }
                if let Some(path) = &audio {
            write_audio(path, &doom);
        }
        return;
    }
    let mut f: u64 = 0;
    while f < frames {
        doom.tick();
        if framehash {
            println!("framehash frame={} hash={:08x}", f, fnv1a(&doom.video.frame, f));
        }
        f = f + 1;
    }
    if quit {
        doom.endoom_drawer();
        println!(
            "endoom framehash: {:08x}",
            fnv1a(&doom.video.frame, frames)
        );
    }
    if !framehash {
        println!(
            "ran {} frames ({}x{}), final framehash: {:08x}",
            frames,
            SCREEN_W,
            SCREEN_H,
            fnv1a(&doom.video.frame, frames)
        );
    }
    if let Some(path) = &dump {
        write_dump(path, &doom.video.frame);
    }
    if let Some(path) = &audio {
        write_audio(path, &doom);
    }
}
