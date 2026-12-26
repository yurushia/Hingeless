//! Vulkan, from the system's driver or from one the player installed, which libadrenotools loads.

use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;

use libloading::Library;

pub struct Driver {
    pub entry: ash::Entry,
    // a driver's libraries go after everything made from the entry
    _vulkan: Option<Library>,
    _tools: Option<Library>,
}

type Open = unsafe extern "C" fn(c_int, c_int, *const c_char, *const c_char, *const c_char, *const c_char, *const c_char, *mut *mut c_void) -> *mut c_void;
/// adrenotools' ADRENOTOOLS_DRIVER_CUSTOM.
const CUSTOM: c_int = 1;

impl Driver {
    /// library is the driver's own file, none for the system's. hooks is where the app's libraries are.
    pub fn load(library: Option<&Path>, hooks: &Path) -> Result<Driver, String> {
        let Some(library) = library else {
            // SAFETY: the system's Vulkan library
            let entry = unsafe { ash::Entry::load() }.map_err(|error| format!("This device has no Vulkan driver, {error}"))?;
            return Ok(Driver { entry, _vulkan: None, _tools: None });
        };
        let failed = || "The GPU driver you installed could not be loaded. Choose another one, or the system driver, on the game's page.".to_owned();
        let (folder, name) = library.parent().zip(library.file_name()).ok_or_else(failed)?;
        let c = |text: String| CString::new(text).map_err(|_| failed());
        let folder = c(format!("{}/", folder.display()))?;
        let name = c(name.to_string_lossy().into_owned())?;
        let hooks_text = c(format!("{}/", hooks.display()))?;
        // SAFETY: the app's own libadrenotools, whose interface Open is. the strings outlive the call
        unsafe {
            let tools = Library::new(hooks.join("libadrenotools.so")).map_err(|error| format!("Custom GPU drivers do not work on this device, {error}"))?;
            let handle = {
                let open = tools.get::<Open>(b"adrenotools_open_libvulkan\0").map_err(|error| error.to_string())?;
                open(libc::RTLD_NOW, CUSTOM, std::ptr::null(), hooks_text.as_ptr(), folder.as_ptr(), name.as_ptr(), std::ptr::null(), std::ptr::null_mut())
            };
            if handle.is_null() {
                return Err(failed());
            }
            let vulkan: Library = libloading::os::unix::Library::from_raw(handle).into();
            let get_instance_proc_addr = *vulkan.get(b"vkGetInstanceProcAddr\0").map_err(|_| failed())?;
            let entry = ash::Entry::from_static_fn(ash::StaticFn { get_instance_proc_addr });
            Ok(Driver { entry, _vulkan: Some(vulkan), _tools: Some(tools) })
        }
    }
}
