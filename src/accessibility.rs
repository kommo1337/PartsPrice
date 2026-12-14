use std::ffi::c_void;
use std::ptr::null_mut;

use crate::win32::{Handle, wide};

const CLSCTX_INPROC_SERVER: u32 = 1;
const COINIT_APARTMENTTHREADED: u32 = 2;
const OBJID_CLIENT: u32 = 0xffff_fffc;

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_ACC_PROP_SERVICES: Guid = Guid {
    data1: 0xb5f8350b,
    data2: 0x0548,
    data3: 0x48b1,
    data4: [0xa6, 0xee, 0x88, 0xbd, 0x00, 0xb4, 0xa5, 0xe7],
};
const IID_ACC_PROP_SERVICES: Guid = Guid {
    data1: 0x6e26e776,
    data2: 0x04f0,
    data3: 0x495d,
    data4: [0x80, 0xe4, 0x33, 0x30, 0x35, 0x2e, 0x31, 0x69],
};
const PROPID_ACC_NAME: Guid = Guid {
    data1: 0x608d3df8,
    data2: 0x8128,
    data3: 0x4aa7,
    data4: [0xa4, 0x28, 0xf5, 0x5e, 0x49, 0x26, 0x72, 0x91],
};

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, model: u32) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        interface: *const Guid,
        object: *mut *mut c_void,
    ) -> i32;
}

#[repr(C)]
struct AccPropServices {
    vtable: *const AccPropVtable,
}

#[repr(C)]
struct AccPropVtable {
    query_interface: *const c_void,
    add_ref: *const c_void,
    release: unsafe extern "system" fn(*mut AccPropServices) -> u32,
    set_prop_value: *const c_void,
    set_prop_server: *const c_void,
    clear_props: *const c_void,
    set_hwnd_prop: *const c_void,
    set_hwnd_prop_str: unsafe extern "system" fn(
        *mut AccPropServices,
        Handle,
        u32,
        u32,
        *const Guid,
        *const u16,
    ) -> i32,
}

pub struct ComApartment;

impl ComApartment {
    pub fn initialize() -> Result<Self, String> {
        let result = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED) };
        if result < 0 {
            Err(format!("CoInitializeEx HRESULT 0x{:08x}", result as u32))
        } else {
            Ok(Self)
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

pub fn set_accessible_name(window: Handle, name: &str) -> Result<(), String> {
    let mut object: *mut c_void = null_mut();
    let result = unsafe {
        CoCreateInstance(
            &CLSID_ACC_PROP_SERVICES,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ACC_PROP_SERVICES,
            &mut object,
        )
    };
    if result < 0 || object.is_null() {
        return Err(format!(
            "CoCreateInstance(AccPropServices) HRESULT 0x{:08x}",
            result as u32
        ));
    }
    let services = object.cast::<AccPropServices>();
    let name = wide(name);
    let result = unsafe {
        let vtable = (*services).vtable;
        ((*vtable).set_hwnd_prop_str)(
            services,
            window,
            OBJID_CLIENT,
            0,
            &PROPID_ACC_NAME,
            name.as_ptr(),
        )
    };
    unsafe {
        ((*(*services).vtable).release)(services);
    }
    if result < 0 {
        Err(format!(
            "IAccPropServices::SetHwndPropStr HRESULT 0x{:08x}",
            result as u32
        ))
    } else {
        Ok(())
    }
}
