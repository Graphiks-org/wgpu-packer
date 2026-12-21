//! Ray tracing: acceleration structures, ray-tracing pipelines and ray
//! tracing passes (wgpu 31). The ray QUERY side happens in shaders (the
//! RayQuery feature).
//! Everything here requires the experimental opt-in + the RT features.

use crate::{
    api::device::map_compute_state,
    conv,
    error::{handle_error, observe_engine_call},
    native,
    objects::{
        WGPUBindGroupLayoutImpl, WGPUBlasImpl, WGPURayTracingPassEncoderImpl,
        WGPURayTracingPipelineImpl,
    },
    utils::{make_slice, string_view_into_label, string_view_into_str},
};
use std::sync::Arc;

// The C enum types are `u32` on some targets and `i32` on others (clang
// default per target): taking the native enum type keeps both compiling.
fn map_as_flags(flags: native::WGPUNativeAsFlags) -> wgt::AccelerationStructureFlags {
    wgt::AccelerationStructureFlags::from_bits_retain(flags as u8)
}

fn map_geometry_flags(
    flags: native::WGPUNativeAsGeometryFlags,
) -> wgt::AccelerationStructureGeometryFlags {
    wgt::AccelerationStructureGeometryFlags::from_bits_retain(flags as u8)
}

/// The C callback + userdata copies for wgpuBlasPrepareCompactAsync.
/// Raw pointers are not Send: the closure only forwards them back to C,
/// never dereferences them (same contract as every CallbackInfo).
struct CompactUserdata {
    callback: unsafe extern "C" fn(
        native::WGPUBool,
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
    ),
    u1: *mut core::ffi::c_void,
    u2: *mut core::ffi::c_void,
}
unsafe impl Send for CompactUserdata {}

/// Maps the C size descriptors to wgt's enum, keeping the descriptors
/// alive for the duration of the call.
unsafe fn map_blas_sizes(
    sizes: &native::WGPUBlasGeometrySizeDescriptors,
) -> wgt::BlasGeometrySizeDescriptors {
    match sizes.type_ {
        0 => wgt::BlasGeometrySizeDescriptors::Triangles {
            descriptors: make_slice(sizes.triangleGeometries, sizes.triangleGeometryCount)
                .iter()
                .map(|size| wgt::BlasTriangleGeometrySizeDescriptor {
                    vertex_format: conv::map_vertex_format(size.vertexFormat)
                        .expect("invalid vertex format for BLAS geometry size"),
                    vertex_count: size.vertexCount,
                    index_format: match size.indexFormat {
                        native::WGPUIndexFormat_Undefined => None,
                        format => Some(
                            conv::map_index_format(format)
                                .expect("invalid index format for BLAS geometry size"),
                        ),
                    },
                    index_count: (size.indexCount != u32::MAX).then_some(size.indexCount),
                    flags: map_geometry_flags(size.flags),
                })
                .collect(),
        },
        1 => wgt::BlasGeometrySizeDescriptors::AABBs {
            descriptors: make_slice(sizes.aabbGeometries, sizes.aabbGeometryCount)
                .iter()
                .map(|size| wgt::BlasAABBGeometrySizeDescriptor {
                    primitive_count: size.primitiveCount,
                    flags: map_geometry_flags(size.flags),
                })
                .collect(),
        },
        _ => panic!("invalid BLAS geometry type (0 = triangles, 1 = AABBs)"),
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateBlas(
    device: native::WGPUDevice,
    descriptor: Option<&native::WGPUBlasDescriptor>,
    sizes: Option<&native::WGPUBlasGeometrySizeDescriptors>,
) -> native::WGPUBlas {
    crate::ffi_utils::contain_entry("wgpuDeviceCreateBlas", std::ptr::null(), || {
        let device = device.as_ref().expect("invalid device");
        let descriptor = descriptor.expect("invalid descriptor");
        let sizes = sizes.expect("invalid geometry size descriptors");

        let desc = wgt::CreateBlasDescriptor {
            label: string_view_into_label(descriptor.label),
            flags: map_as_flags(descriptor.flags),
            update_mode: match descriptor.updateMode {
                native::WGPUNativeAsUpdateMode_PreferUpdate => {
                    wgt::AccelerationStructureUpdateMode::PreferUpdate
                }
                _ => wgt::AccelerationStructureUpdateMode::Build,
            },
        };
        let wgt_sizes = map_blas_sizes(sizes);

        // wgpu-core returns the error instead of routing it: the packer keeps
        // the C contract of the nullable return.
        match device.inner.create_blas(&desc, wgt_sizes) {
            (blas, None) => Arc::into_raw(Arc::new(WGPUBlasImpl {
                inner: blas,
                error_sink: device.error_sink.clone(),
            })),
            (_, Some(cause)) => {
                handle_error(
                    &device.error_sink,
                    cause,
                    desc.label,
                    "wgpuDeviceCreateBlas",
                );
                std::ptr::null()
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueCompactBlas(
    queue: native::WGPUQueue,
    blas: native::WGPUBlas,
) -> native::WGPUBlas {
    crate::ffi_utils::contain_entry("wgpuQueueCompactBlas", std::ptr::null_mut(), || {
        let queue = queue.as_ref().expect("invalid queue");
        let blas = blas.as_ref().expect("invalid blas");

        // wgpu-core returns the error instead of routing it: the packer
        // keeps the C contract of the nullable return, and reports.
        let (compacted, error) = queue.queue.inner.compact_blas(&blas.inner);
        match error {
            None => Arc::into_raw(Arc::new(WGPUBlasImpl {
                inner: compacted,
                error_sink: queue.error_sink.clone(),
            })),
            Some(cause) => {
                handle_error(&queue.error_sink, cause, None, "wgpuQueueCompactBlas");
                std::ptr::null_mut()
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateTlas(
    device: native::WGPUDevice,
    descriptor: Option<&native::WGPUTlasDescriptor>,
) -> native::WGPUTlas {
    crate::ffi_utils::contain_entry("wgpuDeviceCreateTlas", std::ptr::null(), || {
        let device = device.as_ref().expect("invalid device");
        let descriptor = descriptor.expect("invalid descriptor");

        let desc = wgt::CreateTlasDescriptor {
            label: string_view_into_label(descriptor.label),
            flags: map_as_flags(descriptor.flags),
            update_mode: match descriptor.updateMode {
                native::WGPUNativeAsUpdateMode_PreferUpdate => {
                    wgt::AccelerationStructureUpdateMode::PreferUpdate
                }
                _ => wgt::AccelerationStructureUpdateMode::Build,
            },
            max_instances: descriptor.maxInstances,
        };

        // wgpu-core returns the error instead of routing it: the packer keeps
        // the C contract of the nullable return.
        match device.inner.create_tlas(&desc) {
            (tlas, None) => Arc::into_raw(Arc::new(crate::objects::WGPUTlasImpl { inner: tlas })),
            (_, Some(cause)) => {
                handle_error(
                    &device.error_sink,
                    cause,
                    desc.label,
                    "wgpuDeviceCreateTlas",
                );
                std::ptr::null()
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBlasAddRef(blas: native::WGPUBlas) {
    crate::ffi_utils::contain_entry("wgpuBlasAddRef", (), || {
        assert!(!blas.is_null(), "invalid blas");
        Arc::increment_strong_count(blas);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBlasRelease(blas: native::WGPUBlas) {
    crate::ffi_utils::contain_entry("wgpuBlasRelease", (), || {
        assert!(!blas.is_null(), "invalid blas");
        Arc::decrement_strong_count(blas);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTlasAddRef(tlas: native::WGPUTlas) {
    crate::ffi_utils::contain_entry("wgpuTlasAddRef", (), || {
        assert!(!tlas.is_null(), "invalid tlas");
        Arc::increment_strong_count(tlas);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTlasRelease(tlas: native::WGPUTlas) {
    crate::ffi_utils::contain_entry("wgpuTlasRelease", (), || {
        assert!(!tlas.is_null(), "invalid tlas");
        Arc::decrement_strong_count(tlas);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBlasPrepareCompactAsync(
    blas: native::WGPUBlas,
    callback: Option<
        unsafe extern "C" fn(
            native::WGPUBool,
            *mut core::ffi::c_void,
            *mut core::ffi::c_void,
        ),
    >,
    userdata1: *mut core::ffi::c_void,
    userdata2: *mut core::ffi::c_void,
) -> u64 {
    crate::ffi_utils::contain_entry("wgpuBlasPrepareCompactAsync", 0, || {
        let blas = blas.as_ref().expect("invalid blas");

        // The wgc callback is a boxed FnOnce over the compact result; wrap
        // the C callback + userdata copies. Raw pointers are not Send: the
        // closure only forwards them back to C, never dereferences them.

        let closure: Option<wgc::resource::BlasCompactCallback> = callback.map(|callback| {
            let userdata = CompactUserdata {
                callback,
                u1: userdata1,
                u2: userdata2,
            };
            // The C callback only learns `ok`: the cause of a failed size
            // query goes to the device error sink (current scope or
            // uncaptured error handler).
            let error_sink = blas.error_sink.clone();
            let boxed: wgc::resource::BlasCompactCallback =
                Box::new(move |result: wgc::resource::BlasPrepareCompactResult| {
                    // Moving the WHOLE binding (not its fields) makes the
                    // closure capture the struct itself, whose Send impl
                    // covers the raw pointers (RFC 2229 disjoint captures
                    // would otherwise bypass it).
                    let ud = userdata;
                    let ok = match result {
                        Ok(()) => true,
                        Err(cause) => {
                            handle_error(&error_sink, cause, None, "wgpuBlasPrepareCompactAsync");
                            false
                        }
                    };
                    (ud.callback)(ok as native::WGPUBool, ud.u1, ud.u2);
                });
            boxed
        });

        // wgpu-core hands a refusal back instead of routing it, and has
        // already passed it to the callback closure, which reported it:
        // the call answers 0. Without a callback nothing reported yet.
        let had_callback = callback.is_some();
        match blas.inner.prepare_compact_async(closure) {
            Ok(index) => index,
            Err(cause) => {
                if !had_callback {
                    handle_error(&blas.error_sink, cause, None, "wgpuBlasPrepareCompactAsync");
                }
                0
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBlasReadyForCompaction(blas: native::WGPUBlas) -> native::WGPUBool {
    crate::ffi_utils::contain_entry("wgpuBlasReadyForCompaction", false as native::WGPUBool, || {
        let blas = blas.as_ref().expect("invalid blas");
        match blas.inner.ready_for_compaction() {
            Ok(ready) => ready as native::WGPUBool,
            // A BLAS that is not valid is not ready either; the cause goes
            // to the device error sink (wgpu-core hands it back unrouted).
            Err(cause) => {
                handle_error(&blas.error_sink, cause, None, "wgpuBlasReadyForCompaction");
                false as native::WGPUBool
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderBuildAccelerationStructures(
    command_encoder: native::WGPUCommandEncoder,
    blas_entries: *const native::WGPUBlasBuildEntry,
    blas_entry_count: usize,
    tlas_packages: *const native::WGPUTlasPackage,
    tlas_package_count: usize,
) {
    crate::ffi_utils::contain_entry(
        "wgpuCommandEncoderBuildAccelerationStructures",
        (),
        || {
        let encoder = command_encoder.as_ref().expect("invalid command encoder");

        // wgc's build entries BORROW the size descriptors: materialize
        // them per entry (kept alive in these vectors), then zip with the
        // buffer bindings of the C descriptors.
        // Pass 1: materialize every entry's size descriptors (wgc's build
        // entries BORROW them). Pass 2 borrows the stable vectors.
        let entries = make_slice(blas_entries, blas_entry_count);
        let triangle_sizes: Vec<Option<Vec<wgt::BlasTriangleGeometrySizeDescriptor>>> = entries
            .iter()
            .map(|entry| {
                (entry.type_ == 0).then(|| {
                    make_slice(entry.triangleGeometries, entry.triangleGeometryCount)
                        .iter()
                        .map(|size| wgt::BlasTriangleGeometrySizeDescriptor {
                            vertex_format: conv::map_vertex_format(size.size.vertexFormat)
                                .expect("invalid vertex format for BLAS geometry"),
                            vertex_count: size.size.vertexCount,
                            index_format: match size.size.indexFormat {
                                native::WGPUIndexFormat_Undefined => None,
                                format => Some(
                                    conv::map_index_format(format)
                                        .expect("invalid index format for BLAS geometry"),
                                ),
                            },
                            index_count: (size.size.indexCount != u32::MAX)
                                .then_some(size.size.indexCount),
                            flags: map_geometry_flags(size.size.flags),
                        })
                        .collect()
                })
            })
            .collect();
        let aabb_sizes: Vec<Option<Vec<wgt::BlasAABBGeometrySizeDescriptor>>> = entries
            .iter()
            .map(|entry| {
                (entry.type_ == 1).then(|| {
                    make_slice(entry.aabbGeometries, entry.aabbGeometryCount)
                        .iter()
                        .map(|size| wgt::BlasAABBGeometrySizeDescriptor {
                            primitive_count: size.size.primitiveCount,
                            flags: map_geometry_flags(size.size.flags),
                        })
                        .collect()
                })
            })
            .collect();

        let mut blas: Vec<wgc::ray_tracing::BlasBuildEntry> = Vec::with_capacity(blas_entry_count);
        for (index, entry) in entries.iter().enumerate() {
            let blas_handle = entry.blas.as_ref().expect("invalid blas handle");
            match entry.type_ {
                0 => {
                    let sizes = triangle_sizes[index]
                        .as_ref()
                        .expect("triangle sizes materialized in pass 1");
                    let geometries: Vec<wgc::ray_tracing::BlasTriangleGeometry> = make_slice(
                        entry.triangleGeometries,
                        entry.triangleGeometryCount,
                    )
                    .iter()
                    .zip(sizes.iter())
                    .map(|(geometry, size)| wgc::ray_tracing::BlasTriangleGeometry {
                        size,
                        vertex_buffer: geometry
                            .vertexBuffer
                            .as_ref()
                            .expect("invalid vertex buffer for BLAS geometry")
                            .inner
                            .clone(),
                        index_buffer: geometry.indexBuffer.as_ref().map(|buffer| buffer.inner.clone()),
                        transform_buffer: geometry.transformBuffer.as_ref().map(|b| b.inner.clone()),
                        first_vertex: geometry.firstVertex,
                        vertex_stride: geometry.vertexStride,
                        first_index: (geometry.firstIndex != u32::MAX)
                            .then_some(geometry.firstIndex),
                        transform_buffer_offset: (geometry.transformBufferOffset != u64::MAX)
                            .then_some(geometry.transformBufferOffset),
                    })
                    .collect();
                    blas.push(wgc::ray_tracing::BlasBuildEntry {
                        blas: blas_handle.inner.clone(),
                        geometries: wgc::ray_tracing::BlasGeometries::TriangleGeometries(
                            Box::new(geometries.into_iter()),
                        ),
                    });
                }
                1 => {
                    let sizes = aabb_sizes[index]
                        .as_ref()
                        .expect("AABB sizes materialized in pass 1");
                    let geometries: Vec<wgc::ray_tracing::BlasAabbGeometry> = make_slice(
                        entry.aabbGeometries,
                        entry.aabbGeometryCount,
                    )
                    .iter()
                    .zip(sizes.iter())
                    .map(|(geometry, size)| wgc::ray_tracing::BlasAabbGeometry {
                        size,
                        stride: geometry.stride,
                        aabb_buffer: geometry
                            .aabbBuffer
                            .as_ref()
                            .expect("invalid AABB buffer for BLAS geometry")
                            .inner
                            .clone(),
                        primitive_offset: geometry.primitiveOffset,
                    })
                    .collect();
                    blas.push(wgc::ray_tracing::BlasBuildEntry {
                        blas: blas_handle.inner.clone(),
                        geometries: wgc::ray_tracing::BlasGeometries::AabbGeometries(
                            Box::new(geometries.into_iter()),
                        ),
                    });
                }
                _ => panic!("invalid BLAS geometry type (0 = triangles, 1 = AABBs)"),
            }
        }

        let tlas: Vec<wgc::ray_tracing::ArcTlasPackage> =
            make_slice(tlas_packages, tlas_package_count)
                .iter()
                .map(|package| {
                    let tlas_handle = package.tlas.as_ref().expect("invalid tlas handle");
                    let instances: Vec<Option<wgc::ray_tracing::ArcTlasInstance>> =
                        make_slice(package.instances, package.instanceCount)
                            .iter()
                            .map(|instance| {
                                instance.blas.as_ref().map(|blas_handle| {
                                    wgc::ray_tracing::OwnedTlasInstance {
                                        blas: blas_handle.inner.clone(),
                                        transform: instance.transform,
                                        custom_data: instance.customData,
                                        mask: instance.mask,
                                        intersection_index: instance.intersectionIndex,
                                        flags: wgt::AccelerationStructureInstanceFlags::from_bits_retain(
                                            instance.flags as u8,
                                        ),
                                    }
                                })
                            })
                            .collect();
                    wgc::ray_tracing::OwnedTlasPackage {
                        tlas: tlas_handle.inner.clone(),
                        instances,
                        lowest_unmodified: package.lowestUnmodified,
                    }
                })
                .collect();

        // Validation errors are routed by wgpu-core to the device error bridge.
        encoder.inner.build_acceleration_structures(blas.into_iter(), tlas);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderMarkAccelerationStructuresBuilt(
    command_encoder: native::WGPUCommandEncoder,
    blas: *const native::WGPUBlas,
    blas_count: usize,
    tlas: *const native::WGPUTlas,
    tlas_count: usize,
) {
    crate::ffi_utils::contain_entry(
        "wgpuCommandEncoderMarkAccelerationStructuresBuilt",
        (),
        || {
        let _ = (command_encoder, blas, blas_count, tlas, tlas_count);

        // Records nothing. wgpu 31 tracks the builds of
        // wgpuCommandEncoderBuildAccelerationStructures itself: the mark
        // only serves builds encoded through the raw HAL encoder, which this
        // packer does not expose. Forwarded, it would make wgpu-core panic
        // on an encoder that received any regular command ("Mixing the wgpu
        // encoding API with the raw encoding API is not permitted"), or
        // declare built the structures of an encoder that never built them.
        // The symbol stays for the C ABI.
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            log::warn!(
                "wgpuCommandEncoderMarkAccelerationStructuresBuilt records nothing: \
                 wgpuCommandEncoderBuildAccelerationStructures tracks its builds \
                 itself; the mark only serves raw HAL encoder builds, which this \
                 packer does not expose"
            );
        });
        },
    )
}

// ---------------------------------------------------------------------------
// External textures (native video path).
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateExternalTexture(
    device: native::WGPUDevice,
    descriptor: Option<&native::WGPUExternalTextureDescriptor>,
    planes: *const native::WGPUTextureView,
    plane_count: usize,
) -> native::WGPUExternalTexture {
    crate::ffi_utils::contain_entry(
        "wgpuDeviceCreateExternalTexture",
        std::ptr::null(),
        || {
        let device = device.as_ref().expect("invalid device");
        let descriptor = descriptor.expect("invalid descriptor");

        fn map_format(format: native::WGPUNativeExternalTextureFormat) -> wgt::ExternalTextureFormat {
            match format {
                native::WGPUNativeExternalTextureFormat_Rgba => wgt::ExternalTextureFormat::Rgba,
                native::WGPUNativeExternalTextureFormat_Nv12 => wgt::ExternalTextureFormat::Nv12,
                native::WGPUNativeExternalTextureFormat_Yu12 => wgt::ExternalTextureFormat::Yu12,
                _ => panic!("invalid external texture format"),
            }
        }

        let desc = wgt::ExternalTextureDescriptor {
            label: string_view_into_label(descriptor.label),
            width: descriptor.width,
            height: descriptor.height,
            format: map_format(descriptor.format),
            yuv_conversion_matrix: descriptor.yuvConversionMatrix,
            gamut_conversion_matrix: descriptor.gamutConversionMatrix,
            src_transfer_function: wgt::ExternalTextureTransferFunction {
                a: descriptor.srcTransferFunction.a,
                b: descriptor.srcTransferFunction.b,
                g: descriptor.srcTransferFunction.g,
                k: descriptor.srcTransferFunction.k,
            },
            dst_transfer_function: wgt::ExternalTextureTransferFunction {
                a: descriptor.dstTransferFunction.a,
                b: descriptor.dstTransferFunction.b,
                g: descriptor.dstTransferFunction.g,
                k: descriptor.dstTransferFunction.k,
            },
            sample_transform: descriptor.sampleTransform,
            load_transform: descriptor.loadTransform,
        };

        let plane_views: Vec<Arc<wgc::resource::TextureView>> = make_slice(planes, plane_count)
            .iter()
            .map(|plane| {
                plane
                    .as_ref()
                    .expect("invalid texture view for external texture plane")
                    .inner
                    .clone()
            })
            .collect();

        // wgpu-core routes the creation error itself: the Observe guard keeps
        // the C contract of the nullable return.
        let (external_texture, failed) =
            observe_engine_call(|| device.inner.create_external_texture(&desc, &plane_views));
        if failed || !device.inner.is_valid() {
            return std::ptr::null();
        }
        Arc::into_raw(Arc::new(crate::objects::WGPUExternalTextureImpl {
            inner: external_texture,
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuExternalTextureDestroy(
    external_texture: native::WGPUExternalTexture,
) {
    crate::ffi_utils::contain_entry("wgpuExternalTextureDestroy", (), || {
        let external_texture = external_texture
            .as_ref()
            .expect("invalid external texture");
        external_texture.inner.destroy();
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuExternalTextureAddRef(
    external_texture: native::WGPUExternalTexture,
) {
    crate::ffi_utils::contain_entry("wgpuExternalTextureAddRef", (), || {
        assert!(
            !external_texture.is_null(),
            "invalid external texture"
        );
        Arc::increment_strong_count(external_texture);
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuExternalTextureRelease(
    external_texture: native::WGPUExternalTexture,
) {
    crate::ffi_utils::contain_entry("wgpuExternalTextureRelease", (), || {
        assert!(
            !external_texture.is_null(),
            "invalid external texture"
        );
        Arc::decrement_strong_count(external_texture);
    })
}

// Ray tracing pipelines and passes (wgpu 31).
// Everything below requires the experimental opt-in and the
// RayTracingPipelines feature; wgpu-core validates both itself.

/// The live wgpu-core pass behind a C handle.
fn ray_tracing_pass(
    pass: &WGPURayTracingPassEncoderImpl,
) -> &mut wgc::command::RayTracingPass {
    unsafe { pass.encoder.as_mut() }.expect("invalid ray tracing pass encoder")
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateRayTracingPipeline(
    device: native::WGPUDevice,
    descriptor: Option<&native::WGPURayTracingPipelineDescriptor>,
) -> native::WGPURayTracingPipeline {
    crate::ffi_utils::contain_entry(
        "wgpuDeviceCreateRayTracingPipeline",
        std::ptr::null(),
        || {

        let device = device.as_ref().expect("invalid device");
        let descriptor = descriptor.expect("invalid descriptor");

        let desc = wgc::ray_tracing_pipeline::RayTracingPipelineDescriptor {
            label: string_view_into_label(descriptor.label),
            layout: unsafe { descriptor.layout.as_ref() }.map(|layout| layout.inner.clone()),
            ray_generation: unsafe { map_compute_state(&descriptor.rayGeneration) },
            miss: unsafe { map_compute_state(&descriptor.miss) },
            intersections: make_slice(descriptor.intersections, descriptor.intersectionCount)
                .iter()
                .map(|intersection| {
                    wgc::ray_tracing_pipeline::RayTracingIntersectionDescriptor::Triangle {
                        closest_hit: unsafe { map_compute_state(&intersection.closestHit) },
                        any_hit: unsafe { intersection.anyHit.as_ref() }
                            .map(|any_hit| unsafe { map_compute_state(any_hit) }),
                    }
                })
                .collect(),
            max_recursion_depth: descriptor.maxRecursionDepth,
            cache: unsafe { descriptor.cache.as_ref() }.map(|cache| cache.inner.clone()),
        };

        // wgpu-core returns the error instead of routing it: the packer
        // keeps the C contract of the nullable return, and reports.
        match device.inner.create_ray_tracing_pipeline(desc) {
            (pipeline, None) => Arc::into_raw(Arc::new(WGPURayTracingPipelineImpl {
                inner: pipeline,
                error_sink: device.error_sink.clone(),
            })),
            (_, Some(cause)) => {
                handle_error(
                    &device.error_sink,
                    cause,
                    None,
                    "wgpuDeviceCreateRayTracingPipeline",
                );
                std::ptr::null()
            }
        }
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPipelineGetBindGroupLayout(
    pipeline: native::WGPURayTracingPipeline,
    group_index: u32,
) -> native::WGPUBindGroupLayout {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPipelineGetBindGroupLayout",
        std::ptr::null(),
        || {

        let pipeline = pipeline.as_ref().expect("invalid ray tracing pipeline");

        // wgpu-core hands the lookup error back (an out-of-range index)
        // with an invalid placeholder layout: the packer reports it.
        let (bind_group_layout, error) = pipeline.inner.get_bind_group_layout(group_index);
        if let Some(cause) = error {
            handle_error(
                &pipeline.error_sink,
                cause,
                None,
                "wgpuRayTracingPipelineGetBindGroupLayout",
            );
        }

        Arc::into_raw(Arc::new(WGPUBindGroupLayoutImpl {
            inner: bind_group_layout,
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPipelineAddRef(pipeline: native::WGPURayTracingPipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPipelineAddRef",
        (),
        || {

        assert!(!pipeline.is_null(), "invalid ray tracing pipeline");
        Arc::increment_strong_count(pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPipelineRelease(pipeline: native::WGPURayTracingPipeline) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPipelineRelease",
        (),
        || {

        assert!(!pipeline.is_null(), "invalid ray tracing pipeline");
        Arc::decrement_strong_count(pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderBeginRayTracingPass(
    command_encoder: native::WGPUCommandEncoder,
    descriptor: Option<&native::WGPURayTracingPassDescriptor>,
) -> native::WGPURayTracingPassEncoder {
    crate::ffi_utils::contain_entry(
        "wgpuCommandEncoderBeginRayTracingPass",
        std::ptr::null(),
        || {

        let command_encoder = command_encoder.as_ref().expect("invalid command encoder");
        let desc = match descriptor {
            Some(descriptor) => wgc::command::RayTracingPassDescriptor {
                label: string_view_into_label(descriptor.label),
            },
            None => wgc::command::RayTracingPassDescriptor { label: None },
        };

        // Pass-dominant validation errors are routed by wgpu-core to the
        // device error bridge.
        let pass = command_encoder.inner.begin_ray_tracing_pass(&desc);
        Arc::into_raw(Arc::new(WGPURayTracingPassEncoderImpl {
            encoder: Box::into_raw(Box::new(pass)),
        }))
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderSetPipeline(
    pass: native::WGPURayTracingPassEncoder,
    pipeline: native::WGPURayTracingPipeline,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderSetPipeline",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");
        let pipeline = pipeline
            .as_ref()
            .expect("invalid ray tracing pipeline")
            .inner
            .clone();

        ray_tracing_pass(pass).set_pipeline(pipeline);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderSetBindGroup(
    pass: native::WGPURayTracingPassEncoder,
    group_index: u32,
    bind_group: native::WGPUBindGroup,
    dynamic_offset_count: usize,
    dynamic_offsets: *const u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderSetBindGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");
        let bind_group = bind_group.as_ref().map(|bg| bg.inner.clone());

        ray_tracing_pass(pass).set_bind_group(
            group_index,
            bind_group,
            make_slice(dynamic_offsets, dynamic_offset_count),
        );
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderSetImmediates(
    pass: native::WGPURayTracingPassEncoder,
    offset: u32,
    data: *const core::ffi::c_void,
    size: usize,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderSetImmediates",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).set_immediates(offset, make_slice(data as *const u8, size));
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderTraceRays(
    pass: native::WGPURayTracingPassEncoder,
    width: u32,
    height: u32,
    depth: u32,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderTraceRays",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).trace_rays(width, height, depth);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderTraceRaysIndirect(
    pass: native::WGPURayTracingPassEncoder,
    indirect_buffer: native::WGPUBuffer,
    indirect_offset: u64,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderTraceRaysIndirect",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");
        let indirect_buffer = indirect_buffer
            .as_ref()
            .expect("invalid indirect buffer")
            .inner
            .clone();

        ray_tracing_pass(pass).trace_rays_indirect(indirect_buffer, indirect_offset);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderPushDebugGroup(
    pass: native::WGPURayTracingPassEncoder,
    group_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderPushDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).push_debug_group(string_view_into_str(group_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderPopDebugGroup(
    pass: native::WGPURayTracingPassEncoder,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderPopDebugGroup",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).pop_debug_group();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderInsertDebugMarker(
    pass: native::WGPURayTracingPassEncoder,
    marker_label: native::WGPUStringView,
) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderInsertDebugMarker",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).insert_debug_marker(string_view_into_str(marker_label).unwrap_or(""), 0);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderEnd(pass: native::WGPURayTracingPassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderEnd",
        (),
        || {

        let pass = pass.as_ref().expect("invalid ray tracing pass");

        ray_tracing_pass(pass).end();
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderAddRef(pass: native::WGPURayTracingPassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderAddRef",
        (),
        || {

        assert!(!pass.is_null(), "invalid ray tracing pass");
        Arc::increment_strong_count(pass);
        },
    )
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRayTracingPassEncoderRelease(pass: native::WGPURayTracingPassEncoder) {
    crate::ffi_utils::contain_entry(
        "wgpuRayTracingPassEncoderRelease",
        (),
        || {

        assert!(!pass.is_null(), "invalid ray tracing pass");
        Arc::decrement_strong_count(pass);
        },
    )
}
