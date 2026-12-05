//! Loader ↔ layer interface structures from `vk_layer.h` (not part of the Vulkan registry, so not in ash).
use ash::vk;
use std::ffi::c_void;

/// `VK_LAYER_LINK_INFO` in `VkLayerFunction`.
pub const LINK_INFO: i32 = 0;
/// `LAYER_NEGOTIATE_INTERFACE_STRUCT` in `VkNegotiateLayerStructType`.
pub const NEGOTIATE_INTERFACE_STRUCT: i32 = 1;

#[repr(C)]
pub struct LayerInstanceLink {
    pub next: *mut LayerInstanceLink,
    pub next_get_instance_proc_addr: Option<vk::PFN_vkGetInstanceProcAddr>,
    pub next_get_physical_device_proc_addr: *const c_void,
}
#[repr(C)]
pub struct LayerDeviceLink {
    pub next: *mut LayerDeviceLink,
    pub next_get_instance_proc_addr: Option<vk::PFN_vkGetInstanceProcAddr>,
    pub next_get_device_proc_addr: Option<vk::PFN_vkGetDeviceProcAddr>,
}
/// Common prefix of `VkLayerInstanceCreateInfo` / `VkLayerDeviceCreateInfo`: only the
/// first union member (`pLayerInfo`) is used, never written beyond it.
#[repr(C)]
pub struct LayerCreateInfo {
    pub s_type: vk::StructureType,
    pub p_next: *const c_void,
    pub function: i32,
    pub layer_info: *mut c_void,
}
#[repr(C)]
pub struct NegotiateLayerInterface {
    pub s_type: i32,
    pub p_next: *mut c_void,
    pub loader_layer_interface_version: u32,
    pub get_instance_proc_addr: Option<vk::PFN_vkGetInstanceProcAddr>,
    pub get_device_proc_addr: Option<vk::PFN_vkGetDeviceProcAddr>,
    pub get_physical_device_proc_addr: *const c_void,
}

/// Link-info structure of type `s_type` in a create-info `pNext` chain.
///
/// # Safety
/// `p_next` must be a valid Vulkan structure chain (each element starts with sType/pNext).
pub unsafe fn find_link(mut p_next: *const c_void, s_type: vk::StructureType) -> *mut LayerCreateInfo {
    while !p_next.is_null() {
        let info = p_next as *mut LayerCreateInfo;
        // `function` is only read once sType says this is a loader structure.
        if (*info).s_type == s_type && (*info).function == LINK_INFO {
            return info;
        }
        p_next = (*info).p_next;
    }
    std::ptr::null_mut()
}
