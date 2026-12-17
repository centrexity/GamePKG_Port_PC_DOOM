// Shared render data types and constants (r_defs.h / r_state.h).
//
// Plain data shared by the renderer modules. The render state
// itself (Render) lives in r_main.rs; the loaded render data
// (RData: textures, flats, sprites) is defined here so its shape
// is fixed before the modules that fill it are written.
//
// No #[derive] anywhere (guest rule): manual Clone/Copy impls
// where a type must be Copy. No function pointers, no closures,
// no unsafe. Pointer fields from the C code become indices or
// Option<usize> offsets (None = null).

// ---- constants (doomdef.h / r_main.h / r_plane.h / r_bsp.c / r_sky.h) ----
pub const MAX_INTERNAL_W: usize = 1280;
pub const MAX_INTERNAL_H: usize = 800;
pub const VISPLANE_EMPTY: u16 = 0xffff;
pub const MAXVISPLANES: usize = 128;
pub const MAXDRAWSEGS: usize = 256;
pub const MAXSEGS: usize = 32;
pub const MAXVISSPRITES: usize = 128;
pub const MAXOPENINGS: usize = MAX_INTERNAL_W * 64;
pub const LIGHTLEVELS: usize = 16;
pub const MAXLIGHTSCALE: usize = 48;
pub const MAXLIGHTZ: usize = 128;
pub const NUMCOLORMAPS: usize = 32;
pub const LIGHTZSHIFT: i32 = 20;
pub const LIGHTSCALESHIFT: i32 = 12;
pub const DISTMAP: i32 = 2;
pub const FUZZTABLE: usize = 50;
pub const FIELDOFVIEW: i32 = 2048;
pub const ANGLETOSKYSHIFT: u32 = 22;
pub const SKYFLATNAME: [u8; 8] = [b'F', b'S', b'K', b'Y', b'1', 0, 0, 0];
// Silhouette bits (r_defs.h).
pub const SIL_NONE: i32 = 0;
pub const SIL_BOTTOM: i32 = 1;
pub const SIL_TOP: i32 = 2;
pub const SIL_BOTH: i32 = 3;

// ---- textures (r_data.c) ----

// One patch inside a texture definition: the patch lump and its
// origin within the texture rectangle.
pub struct TexPatch {
    pub originx: i32,
    pub originy: i32,
    pub patch: i32, // WAD lump index of the patch
}

impl TexPatch {
    pub fn new() -> TexPatch {
        TexPatch {
            originx: 0,
            originy: 0,
            patch: -1,
        }
    }
}

impl Clone for TexPatch {
    fn clone(&self) -> TexPatch {
        *self
    }
}

impl Copy for TexPatch {}

// A wall texture (r_data.c texture_t, minus the hash chain).
// Per-column lookup (collump/colofs) follows R_GenerateLookup:
// collump[x] >= 0 means the column is a single patch, read
// directly from that patch lump at colofs[x] (which already
// includes the +3 past the post header); collump[x] == -1
// means the column is composited, at composite[colofs[x]].
pub struct Texture {
    pub name: [u8; 8],
    pub width: i32,
    pub height: i32,
    pub widthmask: i32,
    // Height in fixed point (height << FRACBITS); used for
    // texture pegging and by raiseToTexture.
    pub textureheight: i32,
    pub patches: Vec<TexPatch>,
    pub collump: Vec<i32>,
    pub colofs: Vec<usize>,
    pub composite: Option<Vec<u8>>,
    pub compositesize: usize,
}

impl Texture {
    pub fn new() -> Texture {
        Texture {
            name: [0u8; 8],
            width: 0,
            height: 0,
            widthmask: 0,
            textureheight: 0,
            patches: Vec::new(),
            collump: Vec::new(),
            colofs: Vec::new(),
            composite: None,
            compositesize: 0,
        }
    }
}

// ---- sprites (r_defs.h) ----

// One sprite animation frame: the lump and flip bit to use for
// each of the 8 view rotations. rotate == false means lump[0]
// is used for every angle.
pub struct SpriteFrame {
    pub rotate: bool,
    pub lump: [i32; 8],
    pub flip: [bool; 8],
}

impl SpriteFrame {
    pub fn new() -> SpriteFrame {
        SpriteFrame {
            rotate: false,
            lump: [-1; 8],
            flip: [false; 8],
        }
    }
}

impl Clone for SpriteFrame {
    fn clone(&self) -> SpriteFrame {
        *self
    }
}

impl Copy for SpriteFrame {}

// A sprite definition: a number of animation frames.
pub struct SpriteDef {
    pub numframes: i32,
    pub frames: Vec<SpriteFrame>,
}

impl SpriteDef {
    pub fn new() -> SpriteDef {
        SpriteDef {
            numframes: 0,
            frames: Vec::new(),
        }
    }
}

// ---- visplane (r_defs.h visplane_t) ----

pub struct VisPlane {
    pub height: i32,
    pub picnum: i32,
    pub lightlevel: i32,
    pub minx: i32,
    pub maxx: i32,
    pub top: Vec<u16>,
    pub bottom: Vec<u16>,
}

impl VisPlane {
    pub fn new() -> VisPlane {
        let mut top: Vec<u16> = Vec::new();
        top.resize(MAX_INTERNAL_W, VISPLANE_EMPTY);
        let mut bottom: Vec<u16> = Vec::new();
        bottom.resize(MAX_INTERNAL_W, 0u16);
        VisPlane {
            height: 0,
            picnum: 0,
            lightlevel: 0,
            minx: 0,
            maxx: -1,
            top: top,
            bottom: bottom,
        }
    }

    pub fn clear_columns(&mut self, width: usize) {
        let n = if width > self.top.len() {
            self.top.len()
        } else {
            width
        };
        self.top[..n].fill(VISPLANE_EMPTY);
        self.bottom[..n].fill(0);
    }
}

impl Clone for VisPlane {
    fn clone(&self) -> VisPlane {
        VisPlane {
            height: self.height,
            picnum: self.picnum,
            lightlevel: self.lightlevel,
            minx: self.minx,
            maxx: self.maxx,
            top: self.top.clone(),
            bottom: self.bottom.clone(),
        }
    }
}

// ---- drawseg (r_defs.h drawseg_t) ----
// The C pointers (sprtopclip / sprbottomclip /
// maskedtexturecol) become offsets into Render.openings
// (None = null).

pub struct DrawSeg {
    pub curline: usize, // seg index into Level.segs
    pub x1: i32,
    pub x2: i32,
    pub scale1: i32,
    pub scale2: i32,
    pub scalestep: i32,
    pub silhouette: i32,
    pub bsilheight: i32,
    pub tsilheight: i32,
    pub sprtopclip: Option<usize>,
    pub sprbottomclip: Option<usize>,
    pub maskedtexturecol: Option<usize>,
}

impl DrawSeg {
    pub fn new() -> DrawSeg {
        DrawSeg {
            curline: 0,
            x1: 0,
            x2: 0,
            scale1: 0,
            scale2: 0,
            scalestep: 0,
            silhouette: SIL_NONE,
            bsilheight: 0,
            tsilheight: 0,
            sprtopclip: None,
            sprbottomclip: None,
            maskedtexturecol: None,
        }
    }
}

impl Clone for DrawSeg {
    fn clone(&self) -> DrawSeg {
        *self
    }
}

impl Copy for DrawSeg {}

// ---- vissprite (r_defs.h vissprite_t) ----
// The C doubly-linked list (prev/next pointers) becomes i32
// indices into Render.vissprites (-1 = none). patch is the
// WAD lump index of the sprite patch. colormap is an offset
// into Video.colormap.

pub struct VisSprite {
    pub prev: i32,
    pub next: i32,
    pub x1: i32,
    pub x2: i32,
    pub gx: i32,
    pub gy: i32,
    pub gz: i32,
    pub gzt: i32,
    pub startfrac: i32,
    pub scale: i32,
    pub xiscale: i32, // negative if flipped
    pub texturemid: i32,
    pub patch: i32,
    pub colormap: usize,
    pub mobjflags: i32,
}

impl VisSprite {
    pub fn new() -> VisSprite {
        VisSprite {
            prev: -1,
            next: -1,
            x1: 0,
            x2: 0,
            gx: 0,
            gy: 0,
            gz: 0,
            gzt: 0,
            startfrac: 0,
            scale: 0,
            xiscale: 0,
            texturemid: 0,
            patch: -1,
            colormap: 0,
            mobjflags: 0,
        }
    }
}

impl Clone for VisSprite {
    fn clone(&self) -> VisSprite {
        *self
    }
}

impl Copy for VisSprite {}

// ---- clip seg (r_bsp.c cliprange_t) ----

pub struct ClipSeg {
    pub first: i32,
    pub last: i32,
}

impl ClipSeg {
    pub fn new() -> ClipSeg {
        ClipSeg { first: 0, last: 0 }
    }
}

impl Clone for ClipSeg {
    fn clone(&self) -> ClipSeg {
        *self
    }
}

impl Copy for ClipSeg {}

// ---- loaded render data (r_data.c globals) ----
// Filled by r_data::init_data at Doom startup; read by the
// renderer and by the sim (raiseToTexture reads texture
// heights). The sprite definitions are filled by
// r_things::init_sprites.

// One flat/texture animation cycle (p_spec.c anim_t):
// the frames basepic .. basepic+numpics-1 advance one
// step every `speed` tics. Built once at startup by
// p_spec::init_pic_anims (C: P_InitPicAnims, called from
// P_Init); p_spec::update_specials cycles the
// flattranslation / texturetranslation tables from it.
pub struct Anim {
    pub basepic: i32,
    pub numpics: i32,
    pub speed: i32,
    pub istexture: bool,
}

impl Clone for Anim {
    fn clone(&self) -> Anim {
        *self
    }
}

impl Copy for Anim {}

impl Anim {
    pub fn new(basepic: i32, numpics: i32, speed: i32, istexture: bool) -> Anim {
        Anim {
            basepic: basepic,
            numpics: numpics,
            speed: speed,
            istexture: istexture,
        }
    }
}

pub struct RData {
    pub textures: Vec<Texture>,
    pub firstflat: i32,
    pub lastflat: i32,
    pub numflats: i32,
    pub firstpatch: i32,
    pub lastpatch: i32,
    pub numpatches: i32,
    pub firstspritelump: i32,
    pub lastspritelump: i32,
    pub numspritelumps: i32,
    pub spritewidth: Vec<i32>,
    pub spriteoffset: Vec<i32>,
    pub spritetopoffset: Vec<i32>,
    pub flattranslation: Vec<i32>,
    pub texturetranslation: Vec<i32>,
    pub anims: Vec<Anim>,
    pub sprites: Vec<SpriteDef>,
    pub numsprites: i32,
}

impl RData {
    pub fn new() -> RData {
        RData {
            textures: Vec::new(),
            firstflat: 0,
            lastflat: -1,
            numflats: 0,
            firstpatch: 0,
            lastpatch: -1,
            numpatches: 0,
            firstspritelump: 0,
            lastspritelump: -1,
            numspritelumps: 0,
            spritewidth: Vec::new(),
            spriteoffset: Vec::new(),
            spritetopoffset: Vec::new(),
            flattranslation: Vec::new(),
            texturetranslation: Vec::new(),
            anims: Vec::new(),
            sprites: Vec::new(),
            numsprites: 0,
        }
    }
}
