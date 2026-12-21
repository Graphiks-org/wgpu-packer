use std::sync::Arc;

use crate::native;
use crate::new_userdata;
use crate::utils::str_into_string_view;

// ShaderModule methods

#[no_mangle]
pub unsafe extern "C" fn wgpuShaderModuleAddRef(shader_module: native::WGPUShaderModule) {
    crate::ffi_utils::contain_entry(
        "wgpuShaderModuleAddRef",
        (),
        || {

        assert!(!shader_module.is_null(), "invalid shader module");
        Arc::increment_strong_count(shader_module);
        },
    )
}
#[no_mangle]
pub unsafe extern "C" fn wgpuShaderModuleRelease(shader_module: native::WGPUShaderModule) {
    crate::ffi_utils::contain_entry(
        "wgpuShaderModuleRelease",
        (),
        || {

        assert!(!shader_module.is_null(), "invalid shader module");
        Arc::decrement_strong_count(shader_module);
        },
    )
}

/// Reports the diagnostics wgpu-core kept on the module at creation
/// (webgpu.h `wgpuShaderModuleGetCompilationInfo`). A module that compiled
/// cleanly reports an empty message list with `Success`.
#[no_mangle]
pub unsafe extern "C" fn wgpuShaderModuleGetCompilationInfo(
    shader_module: native::WGPUShaderModule,
    mut callback_info: native::WGPUCompilationInfoCallbackInfo,
) -> native::WGPUFuture {
    crate::ffi_utils::contain_entry(
        "wgpuShaderModuleGetCompilationInfo",
        native::WGPUFuture { id: 0 },
        || {

        let shader_module = shader_module.as_ref().expect("invalid shader module");
        crate::future::normalize_callback_mode(&mut callback_info.mode);
        crate::future::validate_callback_mode(callback_info.mode);
        let callback = callback_info.callback.expect("invalid callback");
        let userdata = new_userdata!(callback_info);

        // The payload must be Send, and raw pointers are not: carry plain values
        // and build the C structs inside the closure. A message without a
        // source location reports every position as 0.
        let messages: Vec<(String, native::WGPUCompilationMessageType, u64, u64, u64, u64)> =
            match &shader_module.inner {
                Some(inner) => inner
                    .compilation_info()
                    .messages
                    .iter()
                    .map(|m| {
                        let (line, pos, offset, length) = match m.location {
                            Some(location) => (
                                u64::from(location.line_number),
                                u64::from(location.line_position),
                                u64::from(location.offset),
                                u64::from(location.length),
                            ),
                            None => (0, 0, 0, 0),
                        };
                        let message_type = match m.message_type {
                            wgt::CompilationMessageType::Error => {
                                native::WGPUCompilationMessageType_Error
                            }
                            wgt::CompilationMessageType::Warning => {
                                native::WGPUCompilationMessageType_Warning
                            }
                            wgt::CompilationMessageType::Info => {
                                native::WGPUCompilationMessageType_Info
                            }
                        };
                        (m.message.clone(), message_type, line, pos, offset, length)
                    })
                    .collect(),
                None => Vec::new(),
            };

        // Synchronous resolution: the diagnostics are already known. The
        // future is registered once everything is in hand: a call that does
        // not reach this point leaves no pending future behind.
        let future_id = crate::future::register(
            &shader_module.instance.instance,
            callback_info.mode,
            crate::future::Source::Cpu,
        );

        crate::future::complete(
            future_id,
            Box::new(move || {
                let c_messages: Vec<native::WGPUCompilationMessage> = messages
                    .iter()
                    .map(|(text, kind, line, pos, offset, length)| native::WGPUCompilationMessage {
                        nextInChain: std::ptr::null_mut(),
                        message: str_into_string_view(text),
                        type_: *kind,                        lineNum: *line,
                        linePos: *pos,
                        offset: *offset,
                        length: *length,
                    })
                    .collect();
                let info = native::WGPUCompilationInfo {
                    nextInChain: std::ptr::null_mut(),
                    messageCount: c_messages.len(),
                    messages: if c_messages.is_empty() {
                        std::ptr::null()
                    } else {
                        c_messages.as_ptr()
                    },
                };
                callback(
                    native::WGPUCompilationInfoRequestStatus_Success,
                    &info,
                    userdata.get_1(),
                    userdata.get_2(),
                );
            }),
        );

        native::WGPUFuture { id: future_id }
        },
    )
}
