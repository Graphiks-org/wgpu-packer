#[allow(clippy::missing_safety_doc)]

use crate::conv::map_surface_configuration;
use std::{mem, sync::Arc};

use crate::conv;
use crate::error::handle_error;
use crate::follow_chain;
use crate::native;
use crate::objects::*;
use crate::utils::make_slice;

// Surface methods

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceConfigure(
    surface: native::WGPUSurface,
    config: Option<&native::WGPUSurfaceConfiguration>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceConfigure",
        (),
        || {

        let surface = surface.as_ref().expect("invalid surface");
        let config = config.expect("invalid config");
        let device = config
            .device
            .as_ref()
            .expect("invalid device for surface configuration");

        let surface_config = follow_chain!(map_surface_configuration(
            (config),
            WGPUSType_SurfaceConfigurationExtras => native::WGPUSurfaceConfigurationExtras
        ));

        // No packer lock is held across the engine call: the error below
        // goes to the device error sink, whose callback may re-enter the
        // surface API.
        match surface.inner.configure(&device.inner, &surface_config) {
            // wgpu.h hands this error back instead of routing it: it is
            // reported like any engine error (current scope or uncaptured
            // error handler). A configure validation error leaves the
            // surface unconfigured — getCurrentTexture then reports Error
            // through its out-status. Never a process abort.
            Err(cause) => {
                handle_error(&device.error_sink, cause, None, "wgpuSurfaceConfigure");
                *surface.data.lock() = None;
                surface.frames.release_current();
            }
            Ok(()) => {
                let error_sink = device.error_sink.clone();
                let mut surface_data_guard = surface.data.lock();
                *surface_data_guard = Some(SurfaceData {
                    error_sink,
                    texture_data: TextureData {
                        usage: config.usage,
                        dimension: native::WGPUTextureDimension_2D,
                        format: config.format,
                        mip_level_count: 1,
                        size: native::WGPUExtent3D {
                            width: config.width,
                            height: config.height,
                            depthOrArrayLayers: 1,
                        },
                        sample_count: 1,
                        texture_binding_view_dimension: conv::resolve_texture_binding_view_dimension(
                            native::WGPUTextureDimension_2D,
                            1,
                            1,
                            None,
                        ),
                    },
                });
                drop(surface_data_guard);
                // A (re)configured surface has acquired no frame.
                surface.frames.release_current();
            }
        };
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceGetCapabilities(
    surface: native::WGPUSurface,
    adapter: native::WGPUAdapter,
    capabilities: Option<&mut native::WGPUSurfaceCapabilities>,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceGetCapabilities",
        native::WGPUStatus_Error,
        || {

        let adapter = adapter.as_ref().expect("invalid adapter");
        let surface = surface.as_ref().expect("invalid surface");
        let capabilities = capabilities.expect("invalid return pointer \"capabilities\"");

        let caps = match surface.inner.get_capabilities(&adapter.inner) {
            Ok(caps) => caps,
            Err(
                wgc::instance::GetSurfaceSupportError::FailedToRetrieveSurfaceCapabilitiesForAdapter,
            ) => wgt::SurfaceCapabilities::default(),
            Err(cause) => {
                log::warn!("Surface Capabilities error: {}", cause);
                return native::WGPUStatus_Error;
            }
        };

        capabilities.usages =
            conv::to_native_texture_usage_flags(caps.usages) as native::WGPUTextureUsage;

        let formats = caps
            .formats
            .iter()
            // some texture formats are not in webgpu.h and
            // conv::to_native_texture_format returns None for them.
            // so, filter them out.
            .filter_map(|f| conv::to_native_texture_format(*f))
            .collect::<Vec<_>>();

        // Writing over a struct that still owns arrays (a
    // second call without FreeMembers in between) leaks them — say so.
    if !capabilities.formats.is_null()
        || !capabilities.presentModes.is_null()
        || !capabilities.alphaModes.is_null()
    {
        log::warn!(
            "wgpuSurfaceGetCapabilities: the out struct still owns arrays \
             (call wgpuSurfaceCapabilitiesFreeMembers between calls) — leaked"
        );
    }
    if !formats.is_empty() {
            let mut array = formats.into_boxed_slice();
            capabilities.formats = array.as_mut_ptr();
            capabilities.formatCount = array.len();
            mem::forget(array);
        } else {
            capabilities.formats = std::ptr::null_mut();
            capabilities.formatCount = 0;
        }

        let present_modes = caps
            .present_modes
            .iter()
            .filter_map(|f| conv::to_native_present_mode(*f))
            .collect::<Vec<_>>();

        if !present_modes.is_empty() {
            let mut array = present_modes.into_boxed_slice();
            capabilities.presentModes = array.as_mut_ptr();
            capabilities.presentModeCount = array.len();
            mem::forget(array);
        } else {
            capabilities.presentModes = std::ptr::null_mut();
            capabilities.presentModeCount = 0;
        }

        let alpha_modes = caps
            .alpha_modes
            .iter()
            .map(|f| conv::to_native_composite_alpha_mode(*f))
            .collect::<Vec<_>>();

        if !alpha_modes.is_empty() {
            let mut array = alpha_modes.into_boxed_slice();
            capabilities.alphaModes = array.as_mut_ptr();
            capabilities.alphaModeCount = array.len();
            mem::forget(array);
        } else {
            capabilities.alphaModes = std::ptr::null_mut();
            capabilities.alphaModeCount = 0;
        }

        // The chained color-space capabilities, one node per chain.
        unsafe { fill_surface_capabilities_color_spaces(&caps, capabilities.nextInChain) };

        native::WGPUStatus_Success
        },
    )
}

/// Fills every WGPUSurfaceCapabilitiesColorSpaces node of a surface
/// capabilities OUT-chain: one entry per format the surface supports and
/// webgpu.h can name, with its color spaces. The array is owned by the
/// consumer (wgpuSurfaceCapabilitiesColorSpacesFreeMembers).
pub(crate) unsafe fn fill_surface_capabilities_color_spaces(
    caps: &wgt::SurfaceCapabilities,
    chain: *mut native::WGPUChainedStruct,
) {
    let mut link = chain;
    while let Some(current) = unsafe { link.as_ref() } {
        if current.sType == native::WGPUSType_SurfaceCapabilitiesColorSpaces {
            let node = link as *mut native::WGPUSurfaceCapabilitiesColorSpaces;
            let entries: Box<[native::WGPUSurfaceFormatCapabilities]> = caps
                .format_capabilities
                .iter()
                .filter_map(|entry| {
                    conv::to_native_texture_format(entry.format).map(|format| {
                        native::WGPUSurfaceFormatCapabilities {
                            format,
                            colorSpaces: entry.color_spaces.bits(),
                        }
                    })
                })
                .collect();
            unsafe {
                // Writing over a node that still owns its array (a second
                // call without FreeMembers in between) leaks it — say so.
                if !(*node).formatCapabilities.is_null() && (*node).formatCapabilityCount > 0 {
                    log::warn!(
                        "wgpuSurfaceGetCapabilities: a color-space node still owns its array \
                         (call wgpuSurfaceCapabilitiesColorSpacesFreeMembers between calls) — leaked"
                    );
                }
                // No entry: no pointer, like the sibling arrays.
                (*node).formatCapabilityCount = entries.len();
                (*node).formatCapabilities = if entries.is_empty() {
                    std::ptr::null()
                } else {
                    entries.as_ptr()
                };
                mem::forget(entries);
            }
        }
        link = current.next;
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceCapabilitiesColorSpacesFreeMembers(
    capabilities: native::WGPUSurfaceCapabilitiesColorSpaces,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceCapabilitiesColorSpacesFreeMembers",
        (),
        || {

        if !capabilities.formatCapabilities.is_null() && capabilities.formatCapabilityCount > 0 {
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
                capabilities.formatCapabilities as *mut native::WGPUSurfaceFormatCapabilities,
                capabilities.formatCapabilityCount,
            )))
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceGetCurrentTexture(
    surface: native::WGPUSurface,
    surface_texture: Option<&mut native::WGPUSurfaceTexture>,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceGetCurrentTexture",
        (),
        || {

        let surface = surface.as_ref().expect("invalid surface");
        let surface_texture = surface_texture.expect("invalid return pointer \"surface_texture\"");

        // A copy, then the lock goes: the engine call may report an error
        // to the consumer's handler, which may re-enter the surface API.
        let configured = surface.data.lock().as_ref().map(|surface_data| {
            (surface_data.texture_data, surface_data.error_sink.clone())
        });
        let Some((texture_data, error_sink)) = configured else {
            // webgpu.h: an unconfigured (or deconfigured) surface is a
            // validation error reported through the out-status, not a
            // process abort. There is no configured device to report it to.
            log::error!("wgpuSurfaceGetCurrentTexture: surface is not configured");
            surface_texture.texture = std::ptr::null_mut();
            surface_texture.status = native::WGPUSurfaceGetCurrentTextureStatus_Error;
            return;
        };

        match surface.inner.get_current_texture() {
            Ok(wgc::present::SurfaceOutput { status, texture }) => {
                surface_texture.status = match status {
                    wgt::SurfaceStatus::Good => {
                        native::WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal
                    }
                    wgt::SurfaceStatus::Suboptimal => {
                        native::WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal
                    }
                    wgt::SurfaceStatus::Timeout => native::WGPUSurfaceGetCurrentTextureStatus_Timeout,
                    wgt::SurfaceStatus::Outdated => native::WGPUSurfaceGetCurrentTextureStatus_Outdated,
                    wgt::SurfaceStatus::Lost => native::WGPUSurfaceGetCurrentTextureStatus_Lost,
                    wgt::SurfaceStatus::Occluded => native::WGPUSurfaceGetCurrentTextureStatus_Occluded,
                    wgt::SurfaceStatus::Validation => {
                        log::error!("Surface validation error");
                        native::WGPUSurfaceGetCurrentTextureStatus_Error
                    }
                };
                // One flag per frame: the frame decides of itself when it
                // goes (cf. SurfaceFrames).
                surface_texture.texture = match texture {
                    Some(inner) => {
                        let presented = surface.frames.acquired();
                        Arc::into_raw(Arc::new(WGPUTextureImpl {
                            inner,
                            data: texture_data,
                            frame: Some(SurfaceFrame {
                                surface: surface.inner.clone(),
                                frames: surface.frames.clone(),
                                presented,
                            }),
                        }))
                    }
                    None => std::ptr::null_mut(),
                };
            }
            // wgpu.h hands this error back instead of routing it (a second
            // acquisition without a presentation, a lost device...): it is
            // reported like any engine error, and the out-status stays the
            // C answer.
            Err(cause) => {
                handle_error(&error_sink, cause, None, "wgpuSurfaceGetCurrentTexture");
                surface_texture.texture = std::ptr::null_mut();
                surface_texture.status = native::WGPUSurfaceGetCurrentTextureStatus_Error;
            }
        };
        },
    )
}

/// Presents the surface's current texture, declaring the rectangles that
/// changed since the previous present (none for a full present). Shared by
/// wgpuSurfacePresent and wgpuSurfacePresentWithDamage.
fn present(surface: &WGPUSurfaceImpl, damage_rects: &[wgt::Rect<u32>]) -> native::WGPUStatus {
    // The current frame's flag is set BEFORE presenting: wgpu-core takes the
    // image away from the surface during present, so a frame released
    // between the two lines must not try to give it back.
    surface.frames.mark_presented();

    match surface.inner.present_with_damage(damage_rects) {
        // Honest statuses: this header revision's WGPUStatus
        // has no SuccessSuboptimal — Suboptimal stays Success with a
        // log, the degraded states report Error.
        Ok(wgt::SurfaceStatus::Good) => native::WGPUStatus_Success,
        Ok(wgt::SurfaceStatus::Suboptimal) => {
            log::warn!("Presentation suboptimal");
            native::WGPUStatus_Success
        }
        Ok(status) => {
            log::error!("Presentation degraded: {status:?}");
            native::WGPUStatus_Error
        }
        Err(cause) => {
            log::warn!("Presentation error: {}", cause);
            native::WGPUStatus_Error
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfacePresent(surface: native::WGPUSurface) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuSurfacePresent",
        native::WGPUStatus_Error,
        || {

        let surface = surface.as_ref().expect("invalid surface");
        present(surface, &[])
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfacePresentWithDamage(
    surface: native::WGPUSurface,
    damage_rects: *const native::WGPUNativeRect,
    damage_rect_count: usize,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuSurfacePresentWithDamage",
        native::WGPUStatus_Error,
        || {

        let surface = surface.as_ref().expect("invalid surface");
        let rects: Vec<wgt::Rect<u32>> = make_slice(damage_rects, damage_rect_count)
            .iter()
            .map(|rect| wgt::Rect {
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
            })
            .collect();
        present(surface, &rects)
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceUnconfigure(surface: native::WGPUSurface) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceUnconfigure",
        (),
        || {

        let surface = surface.as_ref().expect("invalid surface");
        drop(surface.data.lock().take()); // drop SurfaceData, lock released
        // No frame is current any more: a frame handle that outlives the
        // unconfiguration gives nothing back (cf. SurfaceFrames).
        surface.frames.release_current();
        surface.inner.unconfigure();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceAddRef(surface: native::WGPUSurface) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceAddRef",
        (),
        || {

        assert!(!surface.is_null(), "invalid surface");
        Arc::increment_strong_count(surface);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceRelease(surface: native::WGPUSurface) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceRelease",
        (),
        || {

        assert!(!surface.is_null(), "invalid surface");
        Arc::decrement_strong_count(surface);
        },
    )
}

// SurfaceCapabilities methods

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceCapabilitiesFreeMembers(
    capabilities: native::WGPUSurfaceCapabilities,
) {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceCapabilitiesFreeMembers",
        (),
        || {

        if !capabilities.formats.is_null() && capabilities.formatCount > 0 {
            drop(Vec::from_raw_parts(
                capabilities.formats as *mut native::WGPUTextureFormat,
                capabilities.formatCount,
                capabilities.formatCount,
            ));
        }
        if !capabilities.presentModes.is_null() && capabilities.presentModeCount > 0 {
            drop(Vec::from_raw_parts(
                capabilities.presentModes as *mut native::WGPUPresentMode,
                capabilities.presentModeCount,
                capabilities.presentModeCount,
            ));
        }
        if !capabilities.alphaModes.is_null() && capabilities.alphaModeCount > 0 {
            drop(Vec::from_raw_parts(
                capabilities.alphaModes as *mut native::WGPUCompositeAlphaMode,
                capabilities.alphaModeCount,
                capabilities.alphaModeCount,
            ));
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceGetDisplayHdrInfo(
    adapter: native::WGPUAdapter,
    surface: native::WGPUSurface,
    info: *mut native::WGPUDisplayHdrInfo,
) -> native::WGPUStatus {
    crate::ffi_utils::contain_entry(
        "wgpuSurfaceGetDisplayHdrInfo",
        native::WGPUStatus_Error,
        || {
        let surface = surface.as_ref().expect("invalid surface");
        let adapter = adapter.as_ref().expect("invalid adapter");
        let info = info.as_mut().expect("invalid return pointer \"info\"");

        let hdr = surface.inner.display_hdr_info(&adapter.inner);

        fn f(v: Option<f32>) -> f32 {
            v.unwrap_or(f32::NAN)
        }
        fn opt2(v: Option<[f32; 2]>) -> [f32; 2] {
            v.unwrap_or([f32::NAN, f32::NAN])
        }

        *info = native::WGPUDisplayHdrInfo {
            nextInChain: std::ptr::null(),
            luminance: native::WGPUDisplayLuminance {
                maxNits: f(hdr.luminance.and_then(|l| l.max_nits)),
                maxFullFrameNits: f(hdr.luminance.and_then(|l| l.max_full_frame_nits)),
                minNits: f(hdr.luminance.and_then(|l| l.min_nits)),
                sdrWhiteNits: f(hdr.luminance.and_then(|l| l.sdr_white_nits)),
            },
            headroom: native::WGPUDisplayHeadroom {
                current: f(hdr.headroom.and_then(|h| h.current)),
                potential: f(hdr.headroom.and_then(|h| h.potential)),
            },
            chromaticity: native::WGPUDisplayChromaticity {
                red: opt2(hdr.chromaticity.and_then(|c| c.red)),
                green: opt2(hdr.chromaticity.and_then(|c| c.green)),
                blue: opt2(hdr.chromaticity.and_then(|c| c.blue)),
                white: opt2(hdr.chromaticity.and_then(|c| c.white)),
            },
            coarse: native::WGPUDisplayCoarseRange {
                highDynamicRange: hdr
                    .coarse
                    .and_then(|c| c.high_dynamic_range)
                    .map(|b| b as i32)
                    .unwrap_or(-1),
                gamut: hdr
                    .coarse
                    .and_then(|c| c.gamut)
                    .map(|g| match g {
                        wgt::DisplayGamut::Srgb => native::WGPUNativeDisplayGamut_Srgb as i32,
                        wgt::DisplayGamut::DisplayP3 => native::WGPUNativeDisplayGamut_DisplayP3 as i32,
                        wgt::DisplayGamut::Rec2020 => native::WGPUNativeDisplayGamut_Rec2020 as i32,
                        // non_exhaustive upstream: an unknown gamut stays unknown.
                        _ => -1,
                    })
                    .unwrap_or(-1),
            },
            bitsPerColor: hdr.bits_per_color.unwrap_or(0) as u32,
        };
        native::WGPUStatus_Success
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The color-space OUT-chain of wgpuSurfaceGetCapabilities: every
    /// WGPUSType_SurfaceCapabilitiesColorSpaces node of the chain gets one
    /// entry per format the surface supports, after the nodes it does not
    /// know; the array is freed by FreeMembers.
    #[test]
    fn color_spaces_chain_is_filled_per_format() {
        let caps = wgt::SurfaceCapabilities {
            formats: vec![
                wgt::TextureFormat::Bgra8Unorm,
                wgt::TextureFormat::Rgba16Float,
            ],
            format_capabilities: vec![
                wgt::SurfaceFormatCapabilities {
                    format: wgt::TextureFormat::Bgra8Unorm,
                    color_spaces: wgt::SurfaceColorSpaces::SRGB | wgt::SurfaceColorSpaces::EXTENDED_SRGB,
                },
                wgt::SurfaceFormatCapabilities {
                    format: wgt::TextureFormat::Rgba16Float,
                    color_spaces: wgt::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR
                        | wgt::SurfaceColorSpaces::BT2100_PQ,
                },
            ],
            present_modes: Vec::new(),
            alpha_modes: Vec::new(),
            usages: wgt::TextureUsages::RENDER_ATTACHMENT,
        };

        let mut node = native::WGPUSurfaceCapabilitiesColorSpaces {
            chain: native::WGPUChainedStruct {
                next: std::ptr::null_mut(),
                sType: native::WGPUSType_SurfaceCapabilitiesColorSpaces,
            },
            formatCapabilityCount: 0,
            formatCapabilities: std::ptr::null(),
        };
        // A node the function does not know, ahead of the right one.
        let mut unrelated = native::WGPUChainedStruct {
            next: &mut node.chain,
            sType: 0x0003FFFF,
        };
        unsafe { fill_surface_capabilities_color_spaces(&caps, &mut unrelated) };

        assert_eq!(node.formatCapabilityCount, 2);
        let entries =
            unsafe { std::slice::from_raw_parts(node.formatCapabilities, node.formatCapabilityCount) };
        assert_eq!(entries[0].format, native::WGPUTextureFormat_BGRA8Unorm);
        assert_eq!(
            entries[0].colorSpaces,
            (wgt::SurfaceColorSpaces::SRGB | wgt::SurfaceColorSpaces::EXTENDED_SRGB).bits()
        );
        assert_eq!(entries[1].format, native::WGPUTextureFormat_RGBA16Float);
        assert_eq!(
            entries[1].colorSpaces,
            (wgt::SurfaceColorSpaces::EXTENDED_SRGB_LINEAR | wgt::SurfaceColorSpaces::BT2100_PQ)
                .bits()
        );
        // The chain nodes are untouched.
        assert_eq!(unrelated.sType, 0x0003FFFF);
        assert_eq!(node.chain.sType, native::WGPUSType_SurfaceCapabilitiesColorSpaces);
        assert!(node.chain.next.is_null());

        // Freed without double free: the count and the pointer are what
        // FreeMembers reads.
        unsafe { wgpuSurfaceCapabilitiesColorSpacesFreeMembers(node) };
    }
}
