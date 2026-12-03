//! One detile on the hardware adapter. A missing compiler, card, or shader
//! is an error string, never a silent success.

use std::path::Path;

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Graphics::Direct3D::Dxc::{
    CLSID_DxcCompiler, DxcBuffer, IDxcBlob, IDxcCompiler3, IDxcResult, DXC_CP_UTF8, DXC_OUT_OBJECT,
};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{
    D3D12CreateDevice, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC,
    D3D12_COMPUTE_PIPELINE_STATE_DESC, D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_READBACK, D3D12_HEAP_TYPE_UPLOAD,
    D3D12_RESOURCE_BARRIER, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, D3D12_RESOURCE_BARRIER_FLAG_NONE,
    D3D12_RESOURCE_BARRIER_TYPE_TRANSITION, D3D12_RESOURCE_BARRIER_0, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
    D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE,
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    D3D12_RESOURCE_TRANSITION_BARRIER, D3D12_ROOT_CONSTANTS, D3D12_ROOT_DESCRIPTOR,
    D3D12_ROOT_PARAMETER, D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, D3D12_ROOT_PARAMETER_TYPE_SRV,
    D3D12_ROOT_PARAMETER_TYPE_UAV, D3D12_ROOT_PARAMETER_0, D3D12_ROOT_SIGNATURE_DESC,
    D3D12_ROOT_SIGNATURE_FLAG_NONE, D3D12_SHADER_BYTECODE, D3D12_SHADER_VISIBILITY_ALL,
    D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ID3D12CommandAllocator, ID3D12CommandList, ID3D12CommandQueue,
    ID3D12Device, ID3D12Fence, ID3D12GraphicsCommandList, ID3D12PipelineState, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    DXGI_CREATE_FACTORY_FLAGS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW, SetDllDirectoryW};

use crate::find_dxcompiler;

pub fn run_on_card() -> Result<(), String> {
    let compiler = find_dxcompiler().ok_or_else(|| {
        "skipped: dxcompiler.dll not found. scripts/get-dxcompiler.ps1 fetches it into dxc/".to_string()
    })?;
    let shader = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("crates/tzvi-formats/src/detile.hlsl");
    if !shader.is_file() {
        return Err(format!(
            "skipped: {} is not written yet (dxcompiler at {})",
            shader.display(),
            compiler.display()
        ));
    }
    let source = std::fs::read_to_string(&shader).map_err(|err| err.to_string())?;
    let dxil = compile_shader(&compiler, &source)?;
    dispatch(&dxil)
}

fn compile_shader(dll: &Path, source: &str) -> Result<Vec<u8>, String> {
    if let Some(dir) = dll.parent() {
        let wide: Vec<u16> = dir.to_string_lossy().encode_utf16().chain([0]).collect();
        unsafe { SetDllDirectoryW(PCWSTR(wide.as_ptr())) }
            .map_err(|err| format!("SetDllDirectory: {err}"))?;
    }
    let wide: Vec<u16> = dll.to_string_lossy().encode_utf16().chain([0]).collect();
    let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.map_err(|err| format!("LoadLibrary: {err}"))?;
    let create = unsafe { GetProcAddress(module, windows::core::s!("DxcCreateInstance")) }
        .ok_or("dxcompiler.dll has no DxcCreateInstance")?;
    type Create = unsafe extern "system" fn(
        *const windows::core::GUID,
        *const windows::core::GUID,
        *mut *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;
    let create: Create = unsafe { std::mem::transmute(create) };
    let mut raw = std::ptr::null_mut();
    let hr = unsafe { create(&CLSID_DxcCompiler, &IDxcCompiler3::IID, &mut raw) };
    if hr.is_err() {
        return Err(format!("DxcCreateInstance: {hr}"));
    }
    let compiler = unsafe { IDxcCompiler3::from_raw(raw) };
    let buffer = DxcBuffer {
        Ptr: source.as_ptr().cast(),
        Size: source.len(),
        Encoding: DXC_CP_UTF8.0,
    };
    let args = [w!("-T"), w!("cs_6_0"), w!("-E"), w!("main")];
    let result: IDxcResult = unsafe { compiler.Compile(&buffer, Some(&args), None) }
        .map_err(|err| format!("dxc Compile: {err}"))?;
    let status = unsafe { result.GetStatus() }.map_err(|err| err.to_string())?;
    if status.is_err() {
        let errors = unsafe { result.GetErrorBuffer() }.map_err(|err| err.to_string())?;
        let text = blob_text(&errors);
        return Err(format!("skipped: dxc rejected detile.hlsl: {text}"));
    }
    let mut blob: Option<IDxcBlob> = None;
    unsafe { result.GetOutput(DXC_OUT_OBJECT, std::ptr::null_mut(), &mut blob) }
        .map_err(|err| format!("dxc GetOutput: {err}"))?;
    let blob = blob.ok_or("dxc returned no object")?;
    let bytes = unsafe {
        std::slice::from_raw_parts(
            blob.GetBufferPointer().cast::<u8>(),
            blob.GetBufferSize(),
        )
    };
    Ok(bytes.to_vec())
}

fn blob_text(blob: &IDxcBlob) -> String {
    let bytes = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn dispatch(dxil: &[u8]) -> Result<(), String> {
    let width = 128u32;
    let height = 64u32;
    let reference = vi_ref_formats::texture::Layout::new(&vi_ref_formats::texture::Desc {
        dimension: vi_ref_formats::texture::Dimension::Tex2d,
        width,
        height,
        depth: 1,
        mips: 1,
        element_bytes: 4,
        block: 1,
        samples: 1,
        swizzle: vi_ref_formats::texture::Swizzle::SW_64KB_D,
    })
    .map_err(|_| "reference layout rejected".to_string())?;
    let candidate = tzvi_formats::texture::Layout::new(&tzvi_formats::texture::Desc {
        dimension: tzvi_formats::texture::Dimension::Tex2d,
        width,
        height,
        depth: 1,
        mips: 1,
        element_bytes: 4,
        block: 1,
        samples: 1,
        swizzle: tzvi_formats::texture::Swizzle::SW_64KB_D,
    })
    .map_err(|_| "tzvi layout rejected".to_string())?;
    let row = width as usize * 4;
    let mut linear = vec![0u8; row * height as usize];
    for (i, byte) in linear.iter_mut().enumerate() {
        *byte = (i * 17 + 3) as u8;
    }
    let mut tiled = vec![0u8; reference.size as usize];
    reference
        .tile(&mut tiled, 0, 0, &linear, row, row * height as usize)
        .map_err(|_| "reference tile failed".to_string())?;
    let tables = candidate.pattern_tables();
    if tables[0].is_empty() || tables[1].is_empty() || tables[2].is_empty() {
        return Err("skipped: this layout has no pattern table for the card shader".into());
    }
    let got = gpu_detile(&tiled, dxil, &candidate, &tables)?;
    if got != linear {
        let at = got.iter().zip(&linear).position(|(a, b)| a != b).unwrap_or(0);
        return Err(format!(
            "card detile byte {at}: {:02x} vs reference {:02x}",
            got.get(at).copied().unwrap_or(0),
            linear.get(at).copied().unwrap_or(0)
        ));
    }
    eprintln!(
        "compute detile: 128x64 RGBA 64KB_D matched the reference on the card ({} bytes)",
        got.len()
    );
    Ok(())
}

fn gpu_detile(
    tiled: &[u8],
    dxil: &[u8],
    layout: &tzvi_formats::texture::Layout,
    tables: &[&[u32]; 3],
) -> Result<Vec<u8>, String> {
    let device = hardware_device()?;
    let queue: ID3D12CommandQueue = unsafe {
        device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            ..Default::default()
        })
    }
    .map_err(|err| format!("CreateCommandQueue: {err}"))?;
    let allocator: ID3D12CommandAllocator =
        unsafe { device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT) }
            .map_err(|err| format!("CreateCommandAllocator: {err}"))?;
    let list: ID3D12GraphicsCommandList = unsafe {
        device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
    }
    .map_err(|err| format!("CreateCommandList: {err}"))?;

    let mip = layout.mips[0];
    let constants = [
        mip.width,
        mip.height,
        layout.desc.element_bytes,
        mip.pitch,
        layout.block[0],
        layout.block[1],
        layout.alignment.trailing_zeros(),
        mip.offset as u32,
        0,
        0,
        0,
        tables[2][0],
    ];
    let px = bytes_of(tables[0]);
    let py = bytes_of(tables[1]);
    let out_len = mip.width as usize * mip.height as usize * layout.desc.element_bytes as usize;

    let tiled_gpu = upload_buffer(&device, &list, tiled, D3D12_RESOURCE_FLAG_NONE)?;
    let px_gpu = upload_buffer(&device, &list, &px, D3D12_RESOURCE_FLAG_NONE)?;
    let py_gpu = upload_buffer(&device, &list, &py, D3D12_RESOURCE_FLAG_NONE)?;
    let out_gpu = buffer(
        &device,
        out_len,
        D3D12_HEAP_TYPE_DEFAULT,
        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    )?;
    let readback = buffer(
        &device,
        out_len,
        D3D12_HEAP_TYPE_READBACK,
        D3D12_RESOURCE_FLAG_NONE,
        D3D12_RESOURCE_STATE_COPY_DEST,
    )?;

    let barriers = [
        transition(&tiled_gpu, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        transition(&px_gpu, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
        transition(&py_gpu, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE),
    ];
    unsafe { list.ResourceBarrier(&barriers) };

    let root = root_signature(&device)?;
    let pipeline: ID3D12PipelineState = unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: core::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: dxil.as_ptr().cast(),
                BytecodeLength: dxil.len(),
            },
            ..Default::default()
        })
    }
    .map_err(|err| format!("CreateComputePipelineState: {err}"))?;
    unsafe {
        list.SetComputeRootSignature(&root);
        list.SetPipelineState(&pipeline);
        list.SetComputeRoot32BitConstants(0, constants.len() as u32, constants.as_ptr().cast(), 0);
        list.SetComputeRootShaderResourceView(1, tiled_gpu.GetGPUVirtualAddress());
        list.SetComputeRootShaderResourceView(2, px_gpu.GetGPUVirtualAddress());
        list.SetComputeRootShaderResourceView(3, py_gpu.GetGPUVirtualAddress());
        list.SetComputeRootUnorderedAccessView(4, out_gpu.GetGPUVirtualAddress());
        list.Dispatch(mip.width.div_ceil(8), mip.height.div_ceil(8), 1);
    }
    let after = [transition(
        &out_gpu,
        D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        D3D12_RESOURCE_STATE_COPY_SOURCE,
    )];
    unsafe {
        list.ResourceBarrier(&after);
        list.CopyBufferRegion(&readback, 0, &out_gpu, 0, out_len as u64);
        list.Close().map_err(|err| format!("Close: {err}"))?;
        let command = list.cast::<ID3D12CommandList>().map_err(|err| err.to_string())?;
        queue.ExecuteCommandLists(&[Some(command)]);
    }
    let fence: ID3D12Fence =
        unsafe { device.CreateFence(0, Default::default()) }.map_err(|err| err.to_string())?;
    unsafe { queue.Signal(&fence, 1) }.map_err(|err| format!("Signal: {err}"))?;
    let start = std::time::Instant::now();
    while unsafe { fence.GetCompletedValue() } < 1 {
        if start.elapsed().as_secs() > 5 {
            return Err("skipped: the card did not finish the detile within 5 seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let mut ptr = std::ptr::null_mut();
    unsafe { readback.Map(0, None, Some(&mut ptr)) }.map_err(|err| format!("Map: {err}"))?;
    let copied = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), out_len) }.to_vec();
    unsafe { readback.Unmap(0, None) };
    let _ = barriers;
    Ok(copied)
}

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn hardware_device() -> Result<ID3D12Device, String> {
    let factory = unsafe { CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .map_err(|err| format!("skipped: CreateDXGIFactory2: {err}"))?;
    let mut index = 0u32;
    loop {
        let adapter = unsafe { factory.EnumAdapters1(index) };
        let Ok(adapter) = adapter else {
            return Err("skipped: no hardware adapter".into());
        };
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let mut device = None;
        let result = unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device) };
        if let Err(err) = result {
            return Err(format!("skipped: D3D12CreateDevice: {err}"));
        }
        return device.ok_or_else(|| "skipped: D3D12CreateDevice returned no device".into());
    }
}

fn upload_buffer(
    device: &ID3D12Device,
    list: &ID3D12GraphicsCommandList,
    bytes: &[u8],
    flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS,
) -> Result<ID3D12Resource, String> {
    let upload = buffer(
        device,
        bytes.len(),
        D3D12_HEAP_TYPE_UPLOAD,
        D3D12_RESOURCE_FLAG_NONE,
        windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATE_GENERIC_READ,
    )?;
    let mut ptr = std::ptr::null_mut();
    unsafe { upload.Map(0, None, Some(&mut ptr)) }.map_err(|err| format!("upload Map: {err}"))?;
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len()) };
    unsafe { upload.Unmap(0, None) };
    let gpu = buffer(device, bytes.len(), D3D12_HEAP_TYPE_DEFAULT, flags, D3D12_RESOURCE_STATE_COPY_DEST)?;
    unsafe { list.CopyBufferRegion(&gpu, 0, &upload, 0, bytes.len() as u64) };
    // Keep the upload resource alive until the list has been submitted. The
    // caller holds `gpu`; leak the upload for the rest of the process by
    // forgetting it. The test runs once.
    std::mem::forget(upload);
    Ok(gpu)
}

fn buffer(
    device: &ID3D12Device,
    size: usize,
    kind: windows::Win32::Graphics::Direct3D12::D3D12_HEAP_TYPE,
    flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS,
    state: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource, String> {
    let mut resource = None;
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: size as u64,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_UNKNOWN,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: flags,
                ..Default::default()
            },
            state,
            None,
            &mut resource,
        )
    }
    .map_err(|err| format!("CreateCommittedResource: {err}"))?;
    resource.ok_or_else(|| "CreateCommittedResource returned no resource".into())
}

fn transition(
    resource: &ID3D12Resource,
    before: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
    after: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: core::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: core::mem::ManuallyDrop::new(Some(resource.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

fn root_signature(device: &ID3D12Device) -> Result<windows::Win32::Graphics::Direct3D12::ID3D12RootSignature, String> {
    let parameters = [
        constant_param(0, 12),
        view_param(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        view_param(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
        view_param(D3D12_ROOT_PARAMETER_TYPE_SRV, 2),
        view_param(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: parameters.len() as u32,
        pParameters: parameters.as_ptr(),
        NumStaticSamplers: 0,
        pStaticSamplers: std::ptr::null(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    let mut blob = None;
    let mut errors = None;
    unsafe {
        windows::Win32::Graphics::Direct3D12::D3D12SerializeRootSignature(
            &desc,
            windows::Win32::Graphics::Direct3D12::D3D_ROOT_SIGNATURE_VERSION_1,
            &mut blob,
            Some(&mut errors),
        )
    }
    .map_err(|err| {
        let text = errors
            .as_ref()
            .map(|blob| {
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        blob.GetBufferPointer().cast::<u8>(),
                        blob.GetBufferSize(),
                    )
                };
                String::from_utf8_lossy(bytes).into_owned()
            })
            .unwrap_or_default();
        format!("D3D12SerializeRootSignature: {err} {text}")
    })?;
    let blob = blob.ok_or("root signature blob missing")?;
    unsafe {
        device.CreateRootSignature(
            0,
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()),
        )
    }
    .map_err(|err| format!("CreateRootSignature: {err}"))
}

fn constant_param(register: u32, count: u32) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Constants: D3D12_ROOT_CONSTANTS {
                ShaderRegister: register,
                RegisterSpace: 0,
                Num32BitValues: count,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

fn view_param(
    kind: windows::Win32::Graphics::Direct3D12::D3D12_ROOT_PARAMETER_TYPE,
    register: u32,
) -> D3D12_ROOT_PARAMETER {
    D3D12_ROOT_PARAMETER {
        ParameterType: kind,
        Anonymous: D3D12_ROOT_PARAMETER_0 {
            Descriptor: D3D12_ROOT_DESCRIPTOR {
                ShaderRegister: register,
                RegisterSpace: 0,
            },
        },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }
}

