//! GameShift implicit Vulkan layer: records frame pacing of games for the Games tab.
//!
//! It never changes what the game renders or submits. Every entry point forwards to
//! the next layer/driver; bookkeeping errors or panics are swallowed so a failure can
//! only cost statistics, never the game. Exported names are prefixed (mapped in the
//! manifest) so no global `vk*` symbol is added to the game process.
#![allow(clippy::missing_safety_doc)]
mod loader;
pub mod recorder;

use ash::vk::{self, Handle};
use loader::{find_link, LayerDeviceLink, LayerInstanceLink, NegotiateLayerInterface};
use std::{
    collections::HashMap,
    ffi::{c_char, CStr},
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{LazyLock, RwLock},
};

#[derive(Clone, Copy)]
struct InstanceData {
    instance: vk::Instance,
    get_instance_proc_addr: vk::PFN_vkGetInstanceProcAddr,
    destroy_instance: Option<vk::PFN_vkDestroyInstance>,
    get_physical_device_properties: Option<vk::PFN_vkGetPhysicalDeviceProperties>,
}
#[derive(Clone, Copy)]
struct DeviceData {
    get_device_proc_addr: vk::PFN_vkGetDeviceProcAddr,
    destroy_device: Option<vk::PFN_vkDestroyDevice>,
    queue_present: Option<vk::PFN_vkQueuePresentKHR>,
    create_swapchain: Option<vk::PFN_vkCreateSwapchainKHR>,
    destroy_swapchain: Option<vk::PFN_vkDestroySwapchainKHR>,
}
/// Keyed by the loader dispatch-table pointer stored at the start of every dispatchable
/// handle: physical devices share their instance's key, queues their device's key.
static INSTANCES: LazyLock<RwLock<HashMap<usize, InstanceData>>> = LazyLock::new(Default::default);
static DEVICES: LazyLock<RwLock<HashMap<usize, DeviceData>>> = LazyLock::new(Default::default);

unsafe fn dispatch_key<H: Handle>(handle: H) -> usize {
    let pointer = handle.as_raw() as *const usize;
    if pointer.is_null() {
        0
    } else {
        *pointer
    }
}
fn guard<T>(fallback: T, work: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(fallback)
}
fn instance_data(key: usize) -> Option<InstanceData> {
    INSTANCES.read().ok()?.get(&key).copied()
}
fn device_data(key: usize) -> Option<DeviceData> {
    DEVICES.read().ok()?.get(&key).copied()
}
unsafe fn instance_fn<T: Copy>(gipa: vk::PFN_vkGetInstanceProcAddr, instance: vk::Instance, name: &CStr) -> Option<T> {
    let function = gipa(instance, name.as_ptr())?;
    Some(std::mem::transmute_copy(&function))
}
unsafe fn device_fn<T: Copy>(gdpa: vk::PFN_vkGetDeviceProcAddr, device: vk::Device, name: &CStr) -> Option<T> {
    let function = gdpa(device, name.as_ptr())?;
    Some(std::mem::transmute_copy(&function))
}
fn void<T: Copy>(function: T) -> vk::PFN_vkVoidFunction {
    // Function pointers only; every caller passes an `unsafe extern "system" fn`.
    unsafe { Some(std::mem::transmute_copy(&function)) }
}

unsafe extern "system" fn create_instance(
    info: *const vk::InstanceCreateInfo<'_>,
    allocator: *const vk::AllocationCallbacks<'_>,
    out: *mut vk::Instance,
) -> vk::Result {
    let link = if info.is_null() {
        std::ptr::null_mut()
    } else {
        find_link((*info).p_next, vk::StructureType::LOADER_INSTANCE_CREATE_INFO)
    };
    if link.is_null() || (*link).layer_info.is_null() {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    let layer = (*link).layer_info as *mut LayerInstanceLink;
    let Some(next_gipa) = (*layer).next_get_instance_proc_addr else {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    };
    let Some(next_create) = instance_fn::<vk::PFN_vkCreateInstance>(next_gipa, vk::Instance::null(), c"vkCreateInstance")
    else {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    };
    // Advance the chain for the next layer, as required by the loader interface.
    (*link).layer_info = (*layer).next as *mut _;
    let result = next_create(info, allocator, out);
    if result == vk::Result::SUCCESS {
        guard((), || {
            let instance = *out;
            let data = InstanceData {
                instance,
                get_instance_proc_addr: next_gipa,
                destroy_instance: instance_fn(next_gipa, instance, c"vkDestroyInstance"),
                get_physical_device_properties: instance_fn(next_gipa, instance, c"vkGetPhysicalDeviceProperties"),
            };
            if let Ok(mut map) = INSTANCES.write() {
                map.insert(dispatch_key(instance), data);
            }
        });
    }
    result
}
unsafe extern "system" fn destroy_instance(instance: vk::Instance, allocator: *const vk::AllocationCallbacks<'_>) {
    let key = dispatch_key(instance);
    let data = guard(None, || INSTANCES.write().ok()?.remove(&key));
    if let Some(destroy) = data.and_then(|d| d.destroy_instance) {
        destroy(instance, allocator);
    }
}
unsafe extern "system" fn create_device(
    physical: vk::PhysicalDevice,
    info: *const vk::DeviceCreateInfo<'_>,
    allocator: *const vk::AllocationCallbacks<'_>,
    out: *mut vk::Device,
) -> vk::Result {
    let link = if info.is_null() {
        std::ptr::null_mut()
    } else {
        find_link((*info).p_next, vk::StructureType::LOADER_DEVICE_CREATE_INFO)
    };
    if link.is_null() || (*link).layer_info.is_null() {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    let layer = (*link).layer_info as *mut LayerDeviceLink;
    let (Some(next_gipa), Some(next_gdpa)) =
        ((*layer).next_get_instance_proc_addr, (*layer).next_get_device_proc_addr)
    else {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    };
    let instance = instance_data(dispatch_key(physical));
    let parent = instance.map_or(vk::Instance::null(), |i| i.instance);
    let Some(next_create) = instance_fn::<vk::PFN_vkCreateDevice>(next_gipa, parent, c"vkCreateDevice") else {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    };
    (*link).layer_info = (*layer).next as *mut _;
    let result = next_create(physical, info, allocator, out);
    if result == vk::Result::SUCCESS {
        guard((), || {
            let device = *out;
            let data = DeviceData {
                get_device_proc_addr: next_gdpa,
                destroy_device: device_fn(next_gdpa, device, c"vkDestroyDevice"),
                queue_present: device_fn(next_gdpa, device, c"vkQueuePresentKHR"),
                create_swapchain: device_fn(next_gdpa, device, c"vkCreateSwapchainKHR"),
                destroy_swapchain: device_fn(next_gdpa, device, c"vkDestroySwapchainKHR"),
            };
            if let Ok(mut map) = DEVICES.write() {
                map.insert(dispatch_key(device), data);
            }
            if let Some(properties) = instance.and_then(|i| i.get_physical_device_properties) {
                let mut value = vk::PhysicalDeviceProperties::default();
                properties(physical, &mut value);
                if let Ok(name) = value.device_name_as_c_str() {
                    recorder::set_gpu(name.to_string_lossy().into_owned());
                }
            }
        });
    }
    result
}
unsafe extern "system" fn destroy_device(device: vk::Device, allocator: *const vk::AllocationCallbacks<'_>) {
    let key = dispatch_key(device);
    let data = guard(None, || DEVICES.write().ok()?.remove(&key));
    guard((), || recorder::flush(true, true));
    if let Some(destroy) = data.and_then(|d| d.destroy_device) {
        destroy(device, allocator);
    }
}
unsafe extern "system" fn queue_present(queue: vk::Queue, info: *const vk::PresentInfoKHR<'_>) -> vk::Result {
    let Some(next) = device_data(dispatch_key(queue)).and_then(|d| d.queue_present) else {
        return vk::Result::ERROR_DEVICE_LOST;
    };
    guard((), || {
        if !info.is_null() && (*info).swapchain_count > 0 && !(*info).p_swapchains.is_null() {
            recorder::present((*(*info).p_swapchains).as_raw());
        }
    });
    next(queue, info)
}
unsafe extern "system" fn create_swapchain(
    device: vk::Device,
    info: *const vk::SwapchainCreateInfoKHR<'_>,
    allocator: *const vk::AllocationCallbacks<'_>,
    out: *mut vk::SwapchainKHR,
) -> vk::Result {
    let Some(next) = device_data(dispatch_key(device)).and_then(|d| d.create_swapchain) else {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    };
    let result = next(device, info, allocator, out);
    if result == vk::Result::SUCCESS && !info.is_null() {
        guard((), || {
            let info = &*info;
            recorder::swapchain_created(
                (*out).as_raw(),
                info.image_extent.width,
                info.image_extent.height,
                format!("{:?}", info.present_mode),
            );
        });
    }
    result
}
unsafe extern "system" fn destroy_swapchain(
    device: vk::Device,
    swapchain: vk::SwapchainKHR,
    allocator: *const vk::AllocationCallbacks<'_>,
) {
    guard((), || recorder::swapchain_destroyed(swapchain.as_raw()));
    if let Some(next) = device_data(dispatch_key(device)).and_then(|d| d.destroy_swapchain) {
        next(device, swapchain, allocator);
    }
}

/// `vkGetDeviceProcAddr` of the layer. Extension commands are only intercepted when the
/// next level provides them (i.e. the extension is enabled), as the specification requires.
#[no_mangle]
pub unsafe extern "system" fn gameshift_layer_GetDeviceProcAddr(
    device: vk::Device,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    if name.is_null() {
        return None;
    }
    let Some(data) = device_data(dispatch_key(device)) else {
        return None;
    };
    match CStr::from_ptr(name).to_bytes() {
        b"vkGetDeviceProcAddr" => void(gameshift_layer_GetDeviceProcAddr as vk::PFN_vkGetDeviceProcAddr),
        b"vkDestroyDevice" => void(destroy_device as vk::PFN_vkDestroyDevice),
        b"vkQueuePresentKHR" if data.queue_present.is_some() => void(queue_present as vk::PFN_vkQueuePresentKHR),
        b"vkCreateSwapchainKHR" if data.create_swapchain.is_some() => {
            void(create_swapchain as vk::PFN_vkCreateSwapchainKHR)
        }
        b"vkDestroySwapchainKHR" if data.destroy_swapchain.is_some() => {
            void(destroy_swapchain as vk::PFN_vkDestroySwapchainKHR)
        }
        _ => (data.get_device_proc_addr)(device, name),
    }
}
/// `vkGetInstanceProcAddr` of the layer.
#[no_mangle]
pub unsafe extern "system" fn gameshift_layer_GetInstanceProcAddr(
    instance: vk::Instance,
    name: *const c_char,
) -> vk::PFN_vkVoidFunction {
    if name.is_null() {
        return None;
    }
    match CStr::from_ptr(name).to_bytes() {
        b"vkGetInstanceProcAddr" => return void(gameshift_layer_GetInstanceProcAddr as vk::PFN_vkGetInstanceProcAddr),
        b"vkCreateInstance" => return void(create_instance as vk::PFN_vkCreateInstance),
        _ => {}
    }
    if instance == vk::Instance::null() {
        return None;
    }
    let data = instance_data(dispatch_key(instance))?;
    match CStr::from_ptr(name).to_bytes() {
        b"vkDestroyInstance" => void(destroy_instance as vk::PFN_vkDestroyInstance),
        b"vkCreateDevice" => void(create_device as vk::PFN_vkCreateDevice),
        b"vkGetDeviceProcAddr" => void(gameshift_layer_GetDeviceProcAddr as vk::PFN_vkGetDeviceProcAddr),
        _ => (data.get_instance_proc_addr)(instance, name),
    }
}
/// Loader–layer interface negotiation (version 2: entry points handed over directly).
#[no_mangle]
pub unsafe extern "system" fn gameshift_layer_NegotiateLoaderLayerInterfaceVersion(
    interface: *mut NegotiateLayerInterface,
) -> vk::Result {
    if interface.is_null() || (*interface).s_type != loader::NEGOTIATE_INTERFACE_STRUCT {
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    if (*interface).loader_layer_interface_version >= 2 {
        (*interface).loader_layer_interface_version = 2;
        (*interface).get_instance_proc_addr = Some(gameshift_layer_GetInstanceProcAddr);
        (*interface).get_device_proc_addr = Some(gameshift_layer_GetDeviceProcAddr);
        (*interface).get_physical_device_proc_addr = std::ptr::null();
    }
    vk::Result::SUCCESS
}
