use libc::{c_char, c_void, c_int};

use thiserror::Error;

use crate::goldsrc_entity_types::*;

const GET_MAX_CLIENTS_FUNCTION_OFFSET: usize = 0x90;
const GENGFUNCS_STRUCT_OFFSET: usize = 0x00958260;
const GET_ENTITY_BY_INDEX_FUNCTION_OFFSET: usize = 0xd4;
const GET_LOCAL_PLAYER_FUNCTION_OFFSET: usize = 51 * 4;
const P_TRI_API_STRUCT_OFFSET: usize = 0x148;
const WORLD_TO_SCREEN_OFFSET: usize = 0x30;
const FILL_RGBA_FUNCTION_OFFSET: usize = 0x04 * 11;
const GET_SCREEN_INFO_FUNCTION_OFFSET: usize = 0x30;

#[derive(Copy, Clone)]
struct BaseAddresses {
    hw: usize,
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
    #[error("Failed to get info: {0}")]
    Status(i32),
}

pub struct EngineApi {
    max_client_function: GetMaxClientsFunction,
    entity_by_index_function: GetEntityByIndexFunction,
    local_player_function: GetLocalPlayerFunction,
    world_to_screen_fuction: WorldToScreenFunction,
    fill_rgba_fuction: FillRGBAFunction,
    screen_info_function: GetScreenInfoFunction,
    player_info_pointer: usize,
}

impl EngineApi {
    pub fn new() -> Result<Self, InitError> {
        let base_addresses = Self::find_base_addresses()?;
        Ok(Self {
            max_client_function: Self::resolve_max_clients_function(&base_addresses)?,
            entity_by_index_function: Self::resolve_entity_by_index_function(&base_addresses)?,
            local_player_function: Self::resolve_local_player_function(&base_addresses)?,
            world_to_screen_fuction: Self::resolve_world_to_screen_function(&base_addresses)?,
            fill_rgba_fuction: Self::resolve_fill_rgba_function(&base_addresses)?,
            player_info_pointer: Self::resolve_player_info_array()?,
            screen_info_function: Self::resolve_screen_info_function(&base_addresses)?,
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

    pub fn world_to_screen(&self, world: *const f32, screen: *mut f32) -> i32 {
        unsafe { (self.world_to_screen_fuction)(world, screen) }
    }

    pub fn fill_rgba(&self, x: i32, y: i32, w: i32, h: i32, r: i32, g: i32, b: i32, a: i32) {
        unsafe {
            (self.fill_rgba_fuction)(x, y, w, h, r, g, b, a);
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

        let _ = unsafe {
            (self.screen_info_function)(&mut screen_info)
        };
        return Ok(screen_info)
    }

    fn resolve_screen_info_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetScreenInfoFunction, InitError> {
        let get_screen_info_slot =
            (base_addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_SCREEN_INFO_FUNCTION_OFFSET)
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
            + GENGFUNCS_STRUCT_OFFSET
            + FILL_RGBA_FUNCTION_OFFSET) as *const usize;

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
            + GENGFUNCS_STRUCT_OFFSET
            + P_TRI_API_STRUCT_OFFSET) as *const *const c_void;
        let p_tri_api = unsafe { std::ptr::read(p_tri_api_address) };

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
            return Err(InitError::MissingFunction(String::from(
                "player info pointer",
            )));
        }

        Ok(symbol as usize)
    }

    fn resolve_max_clients_function(
        base_addresses: &BaseAddresses,
    ) -> Result<GetMaxClientsFunction, InitError> {
        let get_max_clients_slot =
            (base_addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_MAX_CLIENTS_FUNCTION_OFFSET)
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
        let get_entity_by_index_slot =
            (base_addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_ENTITY_BY_INDEX_FUNCTION_OFFSET)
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
        let get_local_player_slot =
            (base_addresses.hw + GENGFUNCS_STRUCT_OFFSET + GET_LOCAL_PLAYER_FUNCTION_OFFSET)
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

        return Ok(function);
    }

    fn find_base_addresses() -> Result<BaseAddresses, InitError> {
        let maps = std::fs::read_to_string("/proc/self/maps")
            .map_err(|_| InitError::AddressesParsing(String::from("fail to read self maps")))?;
        let mut hw_address: Option<usize> = None;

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
        }

        let hw_address = match hw_address {
            Some(result) => result,
            None => {
                return Err(InitError::AddressesParsing(String::from(
                    "address not found: hw_address",
                )));
            }
        };

        let base_addresses = BaseAddresses { hw: hw_address };

        return Ok(base_addresses);
    }
}
