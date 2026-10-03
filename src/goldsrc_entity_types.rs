use std::ffi::c_char;

use libc::{c_float, c_int, c_short, c_uchar, c_uint};

pub type GetRelativeMouseStateFunction = unsafe extern "C" fn(*mut c_int, *mut c_int) -> u32;
pub type HudRedrawFunction = unsafe extern "C" fn(f32, c_int) -> c_int;
pub type HudKeyEventFunction =
    unsafe extern "C" fn(c_int, c_int, *const c_char) -> c_int;

#[repr(C)]
pub struct ScreenInfo {
    pub i_size: c_int,
    pub i_width: c_int,
    pub i_height: c_int,
    pub i_flags: c_int,
    pub i_char_height: c_int,
    pub i_char_widths: [c_short; 256],
}

pub type GetScreenInfoFunction = unsafe extern "C" fn(*mut ScreenInfo) -> c_int;
pub type WorldToScreenFunction = unsafe extern "C" fn(*const f32, *mut f32) -> c_int;

pub type FillRGBAFunction =
    unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int, c_int, c_int, c_int) -> ();

pub type QBoolean = c_int;
pub type Byte = c_uchar;
pub type Vec3 = [c_float; 3];

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct Color24 {
    pub r: Byte,
    pub g: Byte,
    pub b: Byte,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct ColorVec {
    pub r: c_uint,
    pub g: c_uint,
    pub b: c_uint,
    pub a: c_uint,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct EntityState {
    pub entity_type: c_int,
    pub number: c_int,
    pub msg_time: c_float,
    pub messagenum: c_int,
    pub origin: Vec3,
    pub angles: Vec3,
    pub modelindex: c_int,
    pub sequence: c_int,
    pub frame: c_float,
    pub colormap: c_int,
    pub skin: c_short,
    pub solid: c_short,
    pub effects: c_int,
    pub scale: c_float,
    pub eflags: Byte,
    pub rendermode: c_int,
    pub renderamt: c_int,
    pub rendercolor: Color24,
    pub renderfx: c_int,
    pub movetype: c_int,
    pub animtime: c_float,
    pub framerate: c_float,
    pub body: c_int,
    pub controller: [c_uchar; 4],
    pub blending: [c_uchar; 4],
    pub velocity: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub aiment: c_int,
    pub owner: c_int,
    pub friction: c_float,
    pub gravity: c_float,
    pub team: c_int,
    pub playerclass: c_int,
    pub health: c_int,
    pub spectator: QBoolean,
    pub weaponmodel: c_int,
    pub gaitsequence: c_int,
    pub basevelocity: Vec3,
    pub usehull: c_int,
    pub oldbuttons: c_int,
    pub onground: c_int,
    pub i_step_left: c_int,
    pub fl_fall_velocity: c_float,
    pub fov: c_float,
    pub weaponanim: c_int,
    pub startpos: Vec3,
    pub endpos: Vec3,
    pub impacttime: c_float,
    pub starttime: c_float,
    pub iuser1: c_int,
    pub iuser2: c_int,
    pub iuser3: c_int,
    pub iuser4: c_int,
    pub fuser1: c_float,
    pub fuser2: c_float,
    pub fuser3: c_float,
    pub fuser4: c_float,
    pub vuser1: Vec3,
    pub vuser2: Vec3,
    pub vuser3: Vec3,
    pub vuser4: Vec3,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct PositionHistory {
    pub animtime: c_float,
    pub origin: Vec3,
    pub angles: Vec3,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct Mouth {
    pub mouthopen: Byte,
    pub sndcount: Byte,
    pub sndavg: c_int,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct LatchedVars {
    pub prevanimtime: c_float,
    pub sequencetime: c_float,
    pub prevseqblending: [c_uchar; 2],
    pub prevorigin: Vec3,
    pub prevangles: Vec3,
    pub prevsequence: c_int,
    pub prevframe: c_float,
    pub prevcontroller: [c_uchar; 4],
    pub prevblending: [c_uchar; 2],
}

#[repr(C)]
pub struct Model {
    _private: [u8; 0],
}

#[repr(C)]
pub struct Efrag {
    _private: [u8; 0],
}

#[repr(C)]
pub struct MNode {
    _private: [u8; 0],
}

#[repr(C)]
pub struct ClEntity {
    pub index: c_int,
    pub player: QBoolean,
    pub baseline: EntityState,
    pub prevstate: EntityState,
    pub curstate: EntityState,
    pub current_position: c_int,
    pub ph: [PositionHistory; 64],
    pub mouth: Mouth,
    pub latched: LatchedVars,
    pub lastmove: c_float,
    pub origin: Vec3,
    pub angles: Vec3,
    pub attachment: [[c_float; 3]; 4],
    pub trivial_accept: c_int,
    pub model: *mut Model,
    pub efrag: *mut Efrag,
    pub topnode: *mut MNode,
    pub syncbase: c_float,
    pub visframe: c_int,
    pub cv_floor_color: ColorVec,
}

pub type GetEntityByIndexFunction = unsafe extern "C" fn(index: c_int) -> *mut ClEntity;

pub type GetMaxClientsFunction = unsafe extern "C" fn() -> c_int;

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct Vector {
    pub x: c_float,
    pub y: c_float,
    pub z: c_float,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct ExtraPlayerInfo {
    pub frags: c_short,
    pub deaths: c_short,
    pub team_id: c_short,

    // Rust inserts two padding bytes here before the next c_int.
    pub has_c4: c_int,
    pub vip: c_int,
    pub origin: Vector,
    pub radarflash: c_float,
    pub radarflashon: c_int,
    pub radarflashes: c_int,
    pub playerclass: c_short,
    pub teamnumber: c_short,
    pub teamname: [c_char; 16],

    // C++ bool occupies one byte in this build.
    pub dead: u8,

    // Rust inserts three padding bytes here before showhealth.
    pub showhealth: c_float,
    pub health: c_int,
    pub location: [c_char; 32],
}

const _: () = assert!(std::mem::size_of::<ExtraPlayerInfo>() == 104);

pub type GetLocalPlayerFunction = unsafe extern "C" fn() -> *mut ClEntity;
