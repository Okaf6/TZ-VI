//! One 16 MiB section opened as a heap on the hardware adapter.
//!
//! The CPU writes the view. The card copies those bytes into a readback
//! buffer. The two are compared. No `UpdateTileMappings`: that call into
//! a heap opened from a section removed the device.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{
    D3D12CreateDevice, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_QUEUE_DESC,
    D3D12_HEAP_FLAG_NONE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_DIMENSION_BUFFER, D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER,
    D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_FLAG_NONE,
    D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
    ID3D12CommandAllocator, ID3D12CommandList, ID3D12CommandQueue, ID3D12Device, ID3D12Device3,
    ID3D12Fence, ID3D12GraphicsCommandList, ID3D12Heap, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS,
};
use windows::core::Interface;

use crate::commit;

const COPY: usize = 1 << 20;

pub fn probe_section() -> Result<String, String> {
    let before = commit::commit_left();
    let mut piece = commit::commit_piece().map_err(|err| format!("SEC_COMMIT section: {err}"))?;
    let created = piece.log.clone();
    let device = hardware_device()?;
    let name = adapter_name()?;
    let heap: ID3D12Heap = unsafe {
        device
            .cast::<ID3D12Device3>()
            .map_err(|err| format!("ID3D12Device3: {err}"))?
            .OpenExistingHeapFromFileMapping(HANDLE(piece.handle()))
            .map_err(|err| format!("OpenExistingHeapFromFileMapping: {err}"))?
    };
    let desc = unsafe { heap.GetDesc() };
    let mut placed = None;
    unsafe {
        device
            .CreatePlacedResource(
                &heap,
                0,
                &buffer_desc(
                    COPY as u64,
                    D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ),
                D3D12_RESOURCE_STATE_COMMON,
                None,
                &mut placed,
            )
            .map_err(|err| format!("CreatePlacedResource: {err}"))?;
    }
    let placed = placed.ok_or("CreatePlacedResource returned no buffer")?;
    for (i, byte) in piece.as_mut_slice()[..COPY].iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(31).wrapping_add(7);
    }
    let copied = copy_out(&device, &placed, COPY)?;
    let open = commit::commit_left();
    let removed = unsafe { device.GetDeviceRemovedReason() };
    if removed.is_err() {
        return Err(format!("the device was removed: {removed:?}"));
    }
    let view = &piece.as_slice()[..COPY];
    if copied != view {
        let mismatch = copied.iter().zip(view).filter(|(a, b)| a != b).count();
        return Err(format!("the card's copy differs in {mismatch} of {COPY} bytes"));
    }
    drop(placed);
    drop(heap);
    drop(piece);
    let closed = commit::commit_left();
    Ok(format!(
        "{created}\n\
         adapter: {name}\n\
         heap: {} KiB, type {} (4 = custom), CPU pages {} (3 = write-back), pool {} (1 = the PC's memory), flags {:#x}\n\
         CPU wrote {COPY} bytes, the card copied them, all {COPY} matched\n\
         commit left {} MiB before the section, {} MiB with it open, {} MiB after it closed",
        desc.SizeInBytes >> 10,
        desc.Properties.Type.0,
        desc.Properties.CPUPageProperty.0,
        desc.Properties.MemoryPoolPreference.0,
        desc.Flags.0,
        before >> 20,
        open >> 20,
        closed >> 20,
    ))
}

fn buffer_desc(size: u64, flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Alignment: 0,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
    }
}

fn copy_out(device: &ID3D12Device, source: &ID3D12Resource, size: usize) -> Result<Vec<u8>, String> {
    let queue: ID3D12CommandQueue = unsafe {
        device
            .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })
            .map_err(|err| format!("CreateCommandQueue: {err}"))?
    };
    let allocator: ID3D12CommandAllocator = unsafe {
        device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .map_err(|err| format!("CreateCommandAllocator: {err}"))?
    };
    let list: ID3D12GraphicsCommandList = unsafe {
        device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .map_err(|err| format!("CreateCommandList: {err}"))?
    };
    let readback = committed(device, size)?;
    unsafe { list.CopyBufferRegion(&readback, 0, source, 0, size as u64) };
    unsafe { list.Close().map_err(|err| format!("Close: {err}"))? };
    let command = list.cast::<ID3D12CommandList>().map_err(|err| err.to_string())?;
    unsafe { queue.ExecuteCommandLists(&[Some(command)]) };
    let fence: ID3D12Fence =
        unsafe { device.CreateFence(0, Default::default()) }.map_err(|err| err.to_string())?;
    unsafe { queue.Signal(&fence, 1) }.map_err(|err| format!("Signal: {err}"))?;
    let start = std::time::Instant::now();
    while unsafe { fence.GetCompletedValue() } < 1 {
        if start.elapsed().as_secs() > 5 {
            return Err("the card did not finish the copy within 5 seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let mut ptr = std::ptr::null_mut();
    unsafe { readback.Map(0, None, Some(&mut ptr)) }.map_err(|err| format!("readback Map: {err}"))?;
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
    unsafe { readback.Unmap(0, None) };
    Ok(bytes)
}

fn committed(device: &ID3D12Device, size: usize) -> Result<ID3D12Resource, String> {
    let mut resource = None;
    unsafe {
        device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &buffer_desc(size as u64, D3D12_RESOURCE_FLAG_NONE),
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut resource,
            )
            .map_err(|err| format!("readback buffer: {err}"))?;
    }
    resource.ok_or_else(|| "readback buffer was not created".into())
}

fn hardware_device() -> Result<ID3D12Device, String> {
    let factory = unsafe { CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .map_err(|err| format!("CreateDXGIFactory2: {err}"))?;
    let mut index = 0u32;
    loop {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            return Err("no hardware adapter".into());
        };
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let mut device = None;
        unsafe { D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device) }
            .map_err(|err| format!("D3D12CreateDevice: {err}"))?;
        return device.ok_or_else(|| "D3D12CreateDevice returned no device".into());
    }
}

fn adapter_name() -> Result<String, String> {
    let factory = unsafe { CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) }
        .map_err(|err| format!("CreateDXGIFactory2: {err}"))?;
    let mut index = 0u32;
    loop {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            return Err("no hardware adapter".into());
        };
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let len = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
        return Ok(String::from_utf16_lossy(&desc.Description[..len]));
    }
}
