use libc::{c_char, c_int, c_void};

use thiserror::Error;

use crate::goldsrc_entity_types::*;

const GENGFUNCS_STRUCT_OFFSET: usize = 0x00958260;
const GET_MAX_CLIENTS_FUNCTION_OFFSET: usize = 0x90;
const GET_ENTITY_BY_INDEX_FUNCTION_OFFSET: usize = 0xd4;
const GET_LOCAL_PLAYER_FUNCTION_OFFSET: usize = 51 * 4;
const P_TRI_API_STRUCT_OFFSET: usize = 0x148;
const WORLD_TO_SCREEN_OFFSET: usize = 0x30;
const FILL_RGBA_FUNCTION_OFFSET: usize = 0x04 * 11;
const GET_SCREEN_INFO_FUNCTION_OFFSET: usize = 0x30;

const CL_FUNCS_STRUCT_OFFSET: usize = 0xf20020;
const HUD_REDRAW_SLOT_OFFSET: usize = 0x04 * 3;
const HUD_KEY_EVENT_SLOT_OFFSET: usize = 0x04 * 34;
const G_LAST_FOV_SLOT_OFFSET: usize = 0x002332a0;

#[derive(Copy, Clone)]
struct BaseAddresses {
    hw: usize,
    client: usize,
}

#[derive(Debug, Error)]
pub enum InitError {
    #[error("Failed to get base address: {0}")]
    AddressesParsing(String),
    #[error("Missing function: {0}")]
    MissingFunction(String),
    #[error("Failed to get handle: {0}")]
    Handle(String),
}

#[derive(Debug, Error)]
pub enum ScreenInfoError {
    #[error("engine rejected the screen-info query (status {0})")]
    QueryFailed(i32),
    #[error("invalid screen dimensions: {width} x {height}")]
    InvalidDimensions { width: i32, height: i32 },
}

pub struct LocalPlayerInfo {
    pub index: i32,
    team: i16,
}

pub struct ScreenPosition {
    pub x: f32,
    pub y: f32,
}

// Existing metadata layout supports indices 0..65; player slots start at 1.
const MAX_PLAYER_INDEX: i32 = 64;

pub struct PlayerDrawingInfo {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub is_enemy: bool,
}

pub struct EngineApi {
    max_client_function: GetMaxClientsFunction,
    entity_by_index_function: GetEntityByIndexFunction,
    local_player_function: GetLocalPlayerFunction,
    world_to_screen_function: WorldToScreenFunction,
    fill_rgba_function: FillRGBAFunction,
    screen_info_function: GetScreenInfoFunction,
    player_info_pointer: usize,
    base_addresses: BaseAddresses,

    pub original_hud_redraw_function: HudRedrawFunction,
    pub original_hud_key_event_function: HudKeyEventFunction,
}

impl EngineApi {
    pub fn new() -> Result<Self, InitError> {
        let base_addresses = Self::find_base_addresses()?;
        let original_hud_redraw_function =
            Self::resolve_original_hud_redraw_function(&base_addresses)?;
        let original_hud_key_event_function =
            Self::resolve_original_hud_key_event_function(&base_addresses)?;
        Ok(Self {
            max_client_function: Self::resolve_max_clients_function(&base_addresses)?,
            entity_by_index_function: Self::resolve_entity_by_index_function(&base_addresses)?,
            local_player_function: Self::resolve_local_player_function(&base_addresses)?,
            world_to_screen_function: Self::resolve_world_to_screen_function(&base_addresses)?,
            fill_rgba_function: Self::resolve_fill_rgba_function(&base_addresses)?,
            screen_info_function: Self::resolve_screen_info_function(&base_addresses)?,
            player_info_pointer: Self::resolve_player_info_array()?,
            base_addresses,

            original_hud_redraw_function,
            original_hud_key_event_function,
        })
    }

    pub fn max_clients(&self) -> i32 {
        unsafe { (self.max_client_function)() }
    }
    pub fn entity_by_index(&self, index: i32) -> *mut ClEntity {
        unsafe { (self.entity_by_index_function)(index) }
    }
    pub fn local_player(&self) -> *mut ClEntity {
        unsafe { (self.local_player_function)() }
    }

    pub fn player_info(&self, index: usize) -> Option<ExtraPlayerInfo> {
        if index >= 65 {
            return None;
        }

        let array = self.player_info_pointer as *const ExtraPlayerInfo;

        Some(unsafe { std::ptr::read_volatile(array.add(index)) })
    }

    pub fn world_to_screen(&self, world: [f32; 3]) -> Option<ScreenPosition> {
        if !world.iter().all(|value| value.is_finite()) {
            return None;
        }
        let mut screen = [0.0_f32; 2];
        // SAFETY: the supported hw.so ScreenTransform reads three input floats
        // and writes two output floats (verified by disassembly). Both buffers
        // live through the call. Runtime restricts calls to the engine thread.
        let status =
            unsafe { (self.world_to_screen_function)(world.as_ptr(), screen.as_mut_ptr()) };
        if status != 0 || !screen.iter().all(|value| value.is_finite()) {
            return None;
        }
        Some(ScreenPosition {
            x: screen[0],
            y: screen[1],
        })
    }

    #[allow(clippy::too_many_arguments)] // Mirrors the engine drawing primitive.
    pub fn fill_rgba(&self, x: i32, y: i32, w: i32, h: i32, r: i32, g: i32, b: i32, a: i32) {
        unsafe {
            (self.fill_rgba_function)(x, y, w, h, r, g, b, a);
        }
    }

    pub fn screen_info(&self) -> Result<ScreenInfo, ScreenInfoError> {
        let mut screen_info = ScreenInfo {
            i_size: std::mem::size_of::<ScreenInfo>() as c_int,
            i_width: 0,
            i_height: 0,
            i_flags: 0,
            i_char_height: 0,
            i_char_widths: [0; 256],
        };

        // SAFETY: initialized writable storage has the supported SCREENINFO
        // layout and size and lives through the synchronous engine call.
        let status = unsafe { (self.screen_info_function)(&mut screen_info) };
        validate_screen_info(&screen_info, status)?;
        Ok(screen_info)
    }

    pub fn local_player_info(&self) -> Option<LocalPlayerInfo> {
        let local = self.local_player();
        if local.is_null() {
            return None;
        }
        // SAFETY: the HUD callback supplies a stable engine entity of the
        // supported layout. Read only the field needed, without retaining a reference.
        let index = unsafe { std::ptr::addr_of!((*local).index).read() };
        if !(1..=MAX_PLAYER_INDEX).contains(&index) {
            return None;
        }
        let info = self.player_info(index as usize)?;
        Some(LocalPlayerInfo {
            index,
            team: info.teamnumber,
        })
    }

    pub fn player_indices(&self) -> Option<std::ops::RangeInclusive<i32>> {
        player_indices(self.max_clients())
    }

    pub fn players_drawing_info(
        &self,
        index: i32,
        local: &LocalPlayerInfo,
    ) -> Option<PlayerDrawingInfo> {
        if !(1..=MAX_PLAYER_INDEX).contains(&index) || index == local.index {
            return None;
        }
        let entity = self.entity_by_index(index);
        if entity.is_null() {
            return None;
        }
        // SAFETY: the engine owns this live entity during the HUD callback.
        // Copy only initialized scalar fields; no Rust reference crosses FFI calls.
        let (player, origin) = unsafe {
            (
                std::ptr::addr_of!((*entity).player).read(),
                std::ptr::addr_of!((*entity).origin).read(),
            )
        };
        if player == 0 {
            return None;
        }
        let info = self.player_info(index as usize)?;
        if info.dead != 0 {
            return None;
        }
        Some(PlayerDrawingInfo {
            x: origin[0],
            y: origin[1],
            z: origin[2],
            is_enemy: local.team != info.teamnumber,
        })
    }

    fn resolve_original_hud_key_event_function(
        base_addresses: &BaseAddresses,
    ) -> Result<HudKeyEventFunction, InitError> {
        let slot =
            (base_addresses.hw + derive_from_cl_funcs(HUD_KEY_EVENT_SLOT_OFFSET)) as *mut usize;
        let original_address = unsafe { std::ptr::read(slot) };
        if original_address == 0 {
            return Err(InitError::MissingFunction(String::from("HudKeyEvent")));
        }

        eprintln!("before transmuting original key event function");

        let hud_key_event_function =
            unsafe { std::mem::transmute::<usize, HudKeyEventFunction>(original_address) };
        eprintln!("after transmuting original key event function");
        Ok(hud_key_event_function)
    }

    pub unsafe fn write_last_fov(&self, pov: f32) {
        let last_fov_pointer = (self.base_addresses.client + G_LAST_FOV_SLOT_OFFSET) as *mut f32;
        unsafe {
            std::ptr::write_volatile(last_fov_pointer, pov);
        }
    }

    fn resolve_original_hud_redraw_function(
        base_addresses: &BaseAddresses,
    ) -> Result<HudRedrawFunction, InitError> {
        let slot = (base_addresses.hw + derive_from_cl_funcs(HUD_REDRAW_SLOT_OFFSET)) as *mut usize;
        eprintln!("hud redraw slot: {:#x}", slot as usize);
        let original_address = unsafe { std::ptr::read(slot) };
        if original_address == 0 {
            return Err(InitError::MissingFunction(String::from("HudRedraw")));
        }

        let hud_redraw_function =
            unsafe { std::mem::transmute::<usize, HudRedrawFunction>(original_address) };
        Ok(hud_redraw_function)
    }

    /// # Safety
    /// Call once after publishing the runtime, on the engine thread while
    /// no other thread reads or writes the callback slot. The engine module
    /// and hook library must stay loaded for the remaining process lifetime.
    pub unsafe fn install_hud_redraw_function(&self, hud_redraw_hooked: HudRedrawFunction) {
        let slot =
            (self.base_addresses.hw + derive_from_cl_funcs(HUD_REDRAW_SLOT_OFFSET)) as *mut usize;
        // SAFETY: caller guarantees exclusive access to the validated writable slot.
        unsafe {
            std::ptr::write(slot, hud_redraw_hooked as *const () as usize);
        }
    }

    /// # Safety
    /// Call once after publishing the runtime, on the engine thread while
    /// no other thread reads or writes the callback slot. The engine module
    /// and hook library must stay loaded for the remaining process lifetime.
    pub unsafe fn install_hud_key_event_function(&self, hud_key_event_hooked: HudKeyEventFunction) {
        eprintln!("before installing original key event function");

        let slot = (self.base_addresses.hw + derive_from_cl_funcs(HUD_KEY_EVENT_SLOT_OFFSET))
            as *mut usize;
        // SAFETY: caller guarantees exclusive access to the validated writable slot.
        unsafe {
            std::ptr::write(slot, hud_key_event_hooked as *const () as usize);
        }
        eprintln!("after installing original key event function");
    }

    pub(crate) fn resolve_original_get_relative_mouse_state_function()
    -> Result<GetRelativeMouseStateFunction, InitError> {
        // Resolve the already-loaded SDL library independently of the installation directory.
        const SDL_PATH: &[u8] = b"libSDL2-2.0.so.0\0";

        let handle = unsafe {
            libc::dlopen(
                SDL_PATH.as_ptr().cast::<c_char>(),
                libc::RTLD_NOW | libc::RTLD_NOLOAD,
            )
        };

        if handle.is_null() {
            return Err(InitError::Handle(String::from("libSDL2-2.0.so.0")));
        }

        let symbol = unsafe { libc::dlsym(handle, c"SDL_GetRelativeMouseState".as_ptr()) };

        if symbol.is_null() {
            // SAFETY: balance this successful dlopen when symbol lookup fails.
            unsafe {
                libc::dlclose(handle);
            }
            return Err(InitError::MissingFunction(String::from(
                "GetRelativeMouseState",
            )));
        }

        let function =
            unsafe { std::mem::transmute::<*mut c_void, GetRelativeMouseStateFunction>(symbol) };

        Ok(function)
    }

    fn resolve_screen_info_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetScreenInfoFunction, InitError> {
        let get_screen_info_slot = (base_addresses.hw
            + derive_from_g_eng_funcs(GET_SCREEN_INFO_FUNCTION_OFFSET))
            as *const *const c_void;

        let get_screen_info_ptr = unsafe { std::ptr::read(get_screen_info_slot) };
        if get_screen_info_ptr.is_null() {
            return Err(InitError::MissingFunction(String::from("GetScreenInfo")));
        }
        let function = unsafe {
            std::mem::transmute::<*const c_void, GetScreenInfoFunction>(get_screen_info_ptr)
        };

        Ok(function)
    }

    fn resolve_fill_rgba_function(
        base_addresses: &BaseAddresses,
    ) -> Result<FillRGBAFunction, InitError> {
        let fill_rgba_address_slot = (base_addresses.hw
            + derive_from_g_eng_funcs(FILL_RGBA_FUNCTION_OFFSET))
            as *const usize;

        let fill_rgba_address = unsafe { std::ptr::read(fill_rgba_address_slot) as *const usize };

        if fill_rgba_address.is_null() {
            return Err(InitError::MissingFunction(String::from("FillRGBA")));
        }

        let function =
            unsafe { std::mem::transmute::<*const usize, FillRGBAFunction>(fill_rgba_address) };
        Ok(function)
    }

    fn resolve_world_to_screen_function(
        base_addresses: &BaseAddresses,
    ) -> Result<WorldToScreenFunction, InitError> {
        let p_tri_api_address = (base_addresses.hw
            + derive_from_g_eng_funcs(P_TRI_API_STRUCT_OFFSET))
            as *const *const c_void;
        let p_tri_api = unsafe { std::ptr::read(p_tri_api_address) };

        if p_tri_api.is_null() {
            return Err(InitError::MissingFunction(String::from("p_tri_api")));
        }

        let world_to_screen_address =
            (p_tri_api as usize + WORLD_TO_SCREEN_OFFSET) as *const *const c_void;
        let function_address = unsafe { std::ptr::read(world_to_screen_address) };

        if function_address.is_null() {
            return Err(InitError::MissingFunction(String::from("WorldToScreen")));
        }

        let function = unsafe {
            std::mem::transmute::<*const c_void, WorldToScreenFunction>(function_address)
        };

        Ok(function)
    }

    fn resolve_player_info_array() -> Result<usize, InitError> {
        const CLIENT_PATH: &[u8] =
            b"/home/iago/probe/hello_cs/HLCS/game/cstrike/cl_dlls/client.so\0";
        const SYMBOL_NAME: &[u8] = b"g_PlayerExtraInfo\0";

        let handle = unsafe {
            libc::dlopen(
                CLIENT_PATH.as_ptr().cast::<c_char>(),
                libc::RTLD_NOW | libc::RTLD_NOLOAD,
            )
        };

        if handle.is_null() {
            return Err(InitError::Handle(String::from("client.so")));
        }

        let symbol = unsafe { libc::dlsym(handle, SYMBOL_NAME.as_ptr().cast::<c_char>()) };

        if symbol.is_null() {
            // SAFETY: balance this successful dlopen when symbol lookup fails.
            unsafe {
                libc::dlclose(handle);
            }
            return Err(InitError::MissingFunction(String::from(
                "player info pointer",
            )));
        }

        Ok(symbol as usize)
    }

    fn resolve_max_clients_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetMaxClientsFunction, InitError> {
        let get_max_clients_slot = (base_addresses.hw
            + derive_from_g_eng_funcs(GET_MAX_CLIENTS_FUNCTION_OFFSET))
            as *const *const c_void;

        let get_max_clients_ptr = unsafe { std::ptr::read(get_max_clients_slot) };
        if get_max_clients_ptr.is_null() {
            return Err(InitError::MissingFunction("GetMaxClients".to_string()));
        }
        let function = unsafe {
            std::mem::transmute::<*const c_void, GetMaxClientsFunction>(get_max_clients_ptr)
        };
        Ok(function)
    }

    fn resolve_entity_by_index_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetEntityByIndexFunction, InitError> {
        let get_entity_by_index_slot = (base_addresses.hw
            + derive_from_g_eng_funcs(GET_ENTITY_BY_INDEX_FUNCTION_OFFSET))
            as *const *const c_void;

        let get_entity_index_ptr = unsafe { std::ptr::read(get_entity_by_index_slot) };
        if get_entity_index_ptr.is_null() {
            return Err(InitError::MissingFunction(
                "GetEntityByIndexFunction".to_string(),
            ));
        }
        let function = unsafe {
            std::mem::transmute::<*const c_void, GetEntityByIndexFunction>(get_entity_index_ptr)
        };
        Ok(function)
    }

    fn resolve_local_player_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetLocalPlayerFunction, InitError> {
        let get_local_player_slot = (base_addresses.hw
            + derive_from_g_eng_funcs(GET_LOCAL_PLAYER_FUNCTION_OFFSET))
            as *const *const c_void;

        let get_local_player_ptr = unsafe { std::ptr::read(get_local_player_slot) };
        if get_local_player_ptr.is_null() {
            return Err(InitError::MissingFunction(
                "GetLocalPlayerFunction".to_string(),
            ));
        }
        let function = unsafe {
            std::mem::transmute::<*const c_void, GetLocalPlayerFunction>(get_local_player_ptr)
        };

        Ok(function)
    }

    fn find_base_addresses() -> Result<BaseAddresses, InitError> {
        let maps = std::fs::read_to_string("/proc/self/maps")
            .map_err(|_| InitError::AddressesParsing(String::from("fail to read self maps")))?;
        let mut hw_address: Option<usize> = None;
        let mut client_address: Option<usize> = None;

        for line in maps.lines() {
            let mut fields = line.split_whitespace();

            let Some(range) = fields.next() else {
                continue;
            };

            let _permissions = fields.next();
            let Some(file_offset) = fields.next() else {
                continue;
            };

            let _device = fields.next();
            let _inode = fields.next();
            let path = fields.next().unwrap_or("");

            if file_offset == "00000000" && path.ends_with("/hw.so") {
                let start = range
                    .split_once('-')
                    .ok_or(InitError::AddressesParsing(String::from(
                        "failed to split range",
                    )))?
                    .0;
                hw_address = Some(usize::from_str_radix(start, 16).map_err(|_| {
                    InitError::AddressesParsing(String::from("failed to convert to radix"))
                })?);
            }
            if file_offset == "00000000" && path.ends_with("/client.so") {
                let start = range
                    .split_once('-')
                    .ok_or(InitError::AddressesParsing(String::from(
                        "failed to split range",
                    )))?
                    .0;
                client_address = Some(usize::from_str_radix(start, 16).map_err(|_| {
                    InitError::AddressesParsing(String::from("failed to convert to radix"))
                })?);
            }
        }

        let hw_address = match hw_address {
            Some(result) => result,
            None => {
                return Err(InitError::AddressesParsing(String::from(
                    "address not found: hw_address",
                )));
            }
        };

        let client_address = match client_address {
            Some(result) => result,
            None => {
                return Err(InitError::AddressesParsing(String::from(
                    "address not found: hw_address",
                )));
            }
        };

        let base_addresses = BaseAddresses {
            hw: hw_address,
            client: client_address,
        };

        Ok(base_addresses)
    }
}

fn player_indices(count: i32) -> Option<std::ops::RangeInclusive<i32>> {
    (1..=MAX_PLAYER_INDEX).contains(&count).then_some(1..=count)
}

fn validate_screen_info(info: &ScreenInfo, status: i32) -> Result<(), ScreenInfoError> {
    // Local hw.so hudGetScreenInfo returns sizeof(SCREENINFO), not boolean 1.
    if status != std::mem::size_of::<ScreenInfo>() as i32 {
        return Err(ScreenInfoError::QueryFailed(status));
    }
    if info.i_width <= 0 || info.i_height <= 0 {
        return Err(ScreenInfoError::InvalidDimensions {
            width: info.i_width,
            height: info.i_height,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_range_includes_last_slot_and_rejects_invalid_counts() {
        assert_eq!(player_indices(1).unwrap().collect::<Vec<_>>(), vec![1]);
        assert_eq!(player_indices(32).unwrap().last(), Some(32));
        for count in [-1, 0, 65, i32::MAX] {
            assert!(player_indices(count).is_none());
        }
    }

    #[test]
    fn screen_query_requires_success_and_positive_dimensions() {
        let mut info = ScreenInfo {
            i_size: std::mem::size_of::<ScreenInfo>() as i32,
            i_width: 1920,
            i_height: 1080,
            i_flags: 0,
            i_char_height: 0,
            i_char_widths: [0; 256],
        };
        assert!(validate_screen_info(&info, info.i_size).is_ok());
        assert!(matches!(
            validate_screen_info(&info, 0),
            Err(ScreenInfoError::QueryFailed(0))
        ));
        info.i_width = 0;
        assert!(matches!(
            validate_screen_info(&info, info.i_size),
            Err(ScreenInfoError::InvalidDimensions { .. })
        ));
    }
}

fn derive_from_g_eng_funcs(offset: usize) -> usize {
    return GENGFUNCS_STRUCT_OFFSET + offset;
}

fn derive_from_cl_funcs(offset: usize) -> usize {
    return CL_FUNCS_STRUCT_OFFSET + offset;
}
