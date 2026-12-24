//! Safe wrappers around the Win32 calls used for launching and measuring.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::ptr::{null, null_mut};
use std::{io, slice};

use anyhow::{Context, Result, bail};
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_BAD_LENGTH, ERROR_MORE_DATA, FILETIME, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, HWND,
    INVALID_HANDLE_VALUE, LPARAM, RECT, SetHandleInformation,
};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W, Process32FirstW,
    Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEM_MAPPED, MEMORY_BASIC_INFORMATION, PAGE_GUARD, VirtualQueryEx,
};
use windows_sys::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows_sys::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2, PSAPI_WORKING_SET_EX_INFORMATION, QueryWorkingSetEx,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetSystemMetrics, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    MB_ICONERROR, MB_ICONINFORMATION, MB_SETFOREGROUND, MessageBoxW, SM_CXSCREEN, SM_CYSCREEN, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetWindowPos, WM_NULL,
};
use windows_sys::core::BOOL;

const PAGE: usize = 4096;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this type's creators and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn narrow(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|&c| c == 0).next().unwrap_or_default())
}

fn last_error(what: &str) -> anyhow::Error {
    anyhow::Error::new(io::Error::last_os_error()).context(what.to_owned())
}

fn open(pid: u32, access: u32) -> Result<Handle> {
    // SAFETY: no pointers are passed; a null result is checked.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        return Err(last_error("Could not open the process"));
    }
    Ok(Handle(handle))
}

/// Stops children from inheriting this program's redirected output, which would keep `hala > file` waiting.
pub fn keep_own_output() {
    for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: changes one flag on this process's own standard handles; an invalid handle only fails.
        unsafe { SetHandleInformation(GetStdHandle(stream), HANDLE_FLAG_INHERIT, 0) };
    }
}

/// A job holds a process and everything it starts. Windows ends them all when the job is closed.
pub struct Job(Handle);

impl Job {
    pub fn new(child: &Child) -> Result<Self> {
        // SAFETY: null attributes and name are allowed; the result is checked.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(last_error("Could not create a job object"));
        }
        let job = Self(Handle(handle));
        // SAFETY: a zeroed limit structure is valid, and its size is passed with it.
        let done = unsafe {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0
                && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0
        };
        if !done {
            return Err(last_error("Could not track the engine processes"));
        }
        Ok(job)
    }

    pub fn pids(&self) -> Result<Vec<u32>> {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: two u32 counts, then the ids as usize.
        let mut buffer = vec![0usize; 1 + 1024];
        // SAFETY: the buffer is aligned for usize and its size in bytes is passed.
        let ok = unsafe {
            QueryInformationJobObject(
                self.0.0,
                JobObjectBasicProcessIdList,
                buffer.as_mut_ptr().cast(),
                (buffer.len() * size_of::<usize>()) as u32,
                null_mut(),
            )
        };
        // SAFETY: only reads the thread's last error code.
        if ok == 0 && unsafe { GetLastError() } != ERROR_MORE_DATA {
            return Err(last_error("Could not list the engine processes"));
        }
        let listed = buffer[0] >> 32;
        Ok(buffer[1..].iter().take(listed).map(|&pid| pid as u32).collect())
    }

    pub fn terminate(&self) {
        // SAFETY: the job handle is valid for the lifetime of self.
        unsafe { TerminateJobObject(self.0.0, 1) };
    }
}

#[derive(Debug, Clone)]
pub struct ProcessEntry {
    pub parent: u32,
    pub threads: u64,
    pub name: String,
}

pub fn processes() -> Result<HashMap<u32, ProcessEntry>> {
    // SAFETY: the snapshot handle is checked and closed; dwSize is set as the API requires.
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_error("Could not list processes"));
        }
        let snapshot = Handle(handle);
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = HashMap::new();
        let mut more = Process32FirstW(snapshot.0, &raw mut entry) != 0;
        while more {
            let name = narrow(&entry.szExeFile);
            let threads = u64::from(entry.cntThreads);
            found.insert(entry.th32ProcessID, ProcessEntry { parent: entry.th32ParentProcessID, threads, name });
            more = Process32NextW(snapshot.0, &raw mut entry) != 0;
        }
        Ok(found)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Memory {
    pub private_working_set: u64,
    pub commit: u64,
    pub working_set: u64,
    pub peak_commit: u64,
}

/// One call returns all figures, so they belong to the same moment.
pub fn memory(pid: u32) -> Result<Memory> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    // SAFETY: the EX2 structure starts with PROCESS_MEMORY_COUNTERS and its real size is passed.
    let counters = unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(process.0, (&raw mut counters).cast(), counters.cb) == 0 {
            return Err(last_error("Private working set unavailable (needs Windows 10 22H2 or newer)"));
        }
        counters
    };
    Ok(Memory {
        private_working_set: counters.PrivateWorkingSetSize as u64,
        commit: counters.PrivateUsage as u64,
        working_set: counters.WorkingSetSize as u64,
        peak_commit: counters.PeakPagefileUsage as u64,
    })
}

/// Processor time used so far, in 100 ns ticks.
pub fn cpu_ticks(pid: u32) -> Result<u64> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: four valid FILETIME pointers.
    if unsafe { GetProcessTimes(process.0, created, exited, kernel, user) } == 0 {
        return Err(last_error("Could not read processor time"));
    }
    let ticks = |time: &FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Ok(ticks(kernel) + ticks(user))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GpuUse {
    pub bytes: u64,
    pub instances: u64,
}

/// `\GPU Process Memory(*)\Total Committed`, added by its English name so it works on every Windows language.
pub struct GpuCounter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

fn pdh(status: u32, what: &str) -> Result<()> {
    if status != 0 {
        bail!("{what} (PDH 0x{status:08X})");
    }
    Ok(())
}

impl GpuCounter {
    pub fn open() -> Result<Self> {
        let path = wide(r"\GPU Process Memory(*)\Total Committed");
        let mut gpu = Self { query: null_mut(), counter: null_mut() };
        // SAFETY: the out-pointers and the zero-terminated path live across the calls.
        unsafe {
            pdh(PdhOpenQueryW(null(), 0, &raw mut gpu.query), "Could not open a counter query")?;
            pdh(
                PdhAddEnglishCounterW(gpu.query, path.as_ptr(), 0, &raw mut gpu.counter),
                "The GPU Process Memory counter is not available",
            )?;
        }
        Ok(gpu)
    }

    /// Committed GPU memory per process. No instances at all means the counter failed, not that nothing uses the GPU.
    pub fn read(&self) -> Result<HashMap<u32, GpuUse>> {
        let mut size = 0;
        let mut count = 0;
        // SAFETY: the first call only asks for the size; the second gets a buffer of that size, aligned for the items.
        // The names point into the same buffer, which outlives the loop.
        unsafe {
            pdh(PdhCollectQueryData(self.query), "Could not read the GPU counter")?;
            let status =
                PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_LARGE, &raw mut size, &raw mut count, null_mut());
            if status != PDH_MORE_DATA {
                pdh(status, "Could not size the GPU counter")?;
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if size > 0 {
                pdh(
                    PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_LARGE, &raw mut size, &raw mut count, items),
                    "Could not read the GPU counter values",
                )?;
            }
            let mut found: HashMap<u32, GpuUse> = HashMap::new();
            for item in slice::from_raw_parts(items, if size > 0 { count as usize } else { 0 }) {
                let length = (0..).take_while(|&i| *item.szName.add(i) != 0).count();
                let name = String::from_utf16_lossy(slice::from_raw_parts(item.szName, length));
                let Some(pid) = name.strip_prefix("pid_").and_then(|rest| rest.split('_').next()?.parse().ok()) else {
                    continue;
                };
                if !matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
                    bail!("A GPU counter value is invalid (PDH 0x{:08X})", item.FmtValue.CStatus);
                }
                let used = found.entry(pid).or_default();
                used.bytes += item.FmtValue.Anonymous.largeValue.max(0) as u64;
                used.instances += 1;
            }
            if found.is_empty() {
                bail!("counter set returned no process instances");
            }
            Ok(found)
        }
    }
}

impl Drop for GpuCounter {
    fn drop(&mut self) {
        // SAFETY: closes the query opened in `open`; a null query is ignored with an error code.
        unsafe { PdhCloseQuery(self.query) };
    }
}

#[derive(Debug, Clone)]
pub struct Module {
    pub name: String,
    pub path: String,
    pub base: usize,
    pub size: u64,
}

pub fn modules(pid: u32) -> Result<Vec<Module>> {
    // SAFETY: the snapshot handle is checked and closed; dwSize is set as the API requires.
    unsafe {
        let mut handle = INVALID_HANDLE_VALUE;
        // ERROR_BAD_LENGTH means the module list changed during the call; Microsoft says to retry.
        for _ in 0..10 {
            handle = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid);
            if handle != INVALID_HANDLE_VALUE || GetLastError() != ERROR_BAD_LENGTH {
                break;
            }
        }
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_error("Could not list loaded modules"));
        }
        let snapshot = Handle(handle);
        let mut entry: MODULEENTRY32W = zeroed();
        entry.dwSize = size_of::<MODULEENTRY32W>() as u32;
        let mut found = Vec::new();
        let mut more = Module32FirstW(snapshot.0, &raw mut entry) != 0;
        while more {
            found.push(Module {
                name: narrow(&entry.szModule),
                path: narrow(&entry.szExePath),
                base: entry.modBaseAddr as usize,
                size: u64::from(entry.modBaseSize),
            });
            more = Module32NextW(snapshot.0, &raw mut entry) != 0;
        }
        Ok(found)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Image,
    Mapped,
    Private,
}

/// One allocation: its committed size and how much of it is resident and private.
#[derive(Debug, Clone, Copy)]
pub struct Block {
    pub base: usize,
    pub kind: BlockKind,
    /// Has a guard page, so it is most likely a thread stack.
    pub guard: bool,
    pub resident: u64,
    pub committed: u64,
}

pub fn memory_blocks(pid: u32) -> Result<Vec<Block>> {
    let process = open(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)?;
    let mut blocks: HashMap<usize, Block> = HashMap::new();
    let mut address = 0usize;
    loop {
        // SAFETY: only queries the other process; the structure size is passed.
        let region = unsafe {
            let mut region: MEMORY_BASIC_INFORMATION = zeroed();
            let size = size_of::<MEMORY_BASIC_INFORMATION>();
            if VirtualQueryEx(process.0, address as *const c_void, &raw mut region, size) == 0 {
                break;
            }
            region
        };
        let base = region.BaseAddress as usize;
        if region.State == MEM_COMMIT {
            let block = blocks.entry(region.AllocationBase as usize).or_insert(Block {
                base: region.AllocationBase as usize,
                kind: match region.Type {
                    MEM_IMAGE => BlockKind::Image,
                    MEM_MAPPED => BlockKind::Mapped,
                    _ => BlockKind::Private,
                },
                guard: false,
                resident: 0,
                committed: 0,
            });
            block.committed += region.RegionSize as u64;
            block.guard |= region.Protect & PAGE_GUARD != 0;
            block.resident += private_resident(&process, base, region.RegionSize)?;
        }
        address = base + region.RegionSize;
    }
    Ok(blocks.into_values().collect())
}

fn private_resident(process: &Handle, base: usize, size: usize) -> Result<u64> {
    let addresses: Vec<usize> = (base..base + size).step_by(PAGE).collect();
    let mut resident = 0;
    for chunk in addresses.chunks(65_536) {
        let mut pages: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = chunk
            .iter()
            .map(|&page| PSAPI_WORKING_SET_EX_INFORMATION { VirtualAddress: page as *mut c_void, ..Default::default() })
            .collect();
        let bytes = size_of_val(pages.as_slice()) as u32;
        // SAFETY: the array and its size in bytes match.
        if unsafe { QueryWorkingSetEx(process.0, pages.as_mut_ptr().cast(), bytes) } == 0 {
            return Err(last_error("Could not read the working set"));
        }
        for page in &pages {
            // SAFETY: every variant of the union is plain bits. Bit 0 = valid, bit 15 = shareable.
            let flags = unsafe { page.VirtualAttributes.Flags };
            if flags & 1 != 0 && flags & 0x8000 == 0 {
                resident += PAGE as u64;
            }
        }
    }
    Ok(resident)
}

pub fn os_version() -> String {
    // SAFETY: the structure size is set as the API requires.
    let info = unsafe {
        let mut info: OSVERSIONINFOW = zeroed();
        info.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&raw mut info);
        info
    };
    format!("Microsoft Windows NT {}.{}.{}.0", info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
}

/// A top-level window.
#[derive(Debug, Clone, Copy)]
pub struct Window(HWND);

struct Search {
    pid: u32,
    found: Option<Window>,
}

unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
    // SAFETY: `main_window` passes a pointer to a live Search and EnumWindows calls back on the same thread.
    unsafe {
        let search = &mut *(search as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &raw mut pid);
        if pid == search.pid && GetWindow(window, GW_OWNER).is_null() && IsWindowVisible(window) != 0 {
            search.found = Some(Window(window));
            return 0;
        }
    }
    1
}

/// The first visible window without an owner, the same rule as .NET's `MainWindowHandle`.
pub fn main_window(pid: u32) -> Option<Window> {
    let mut search = Search { pid, found: None };
    // SAFETY: `search` outlives the synchronous call.
    unsafe { EnumWindows(Some(visit), &raw mut search as LPARAM) };
    search.found
}

impl Window {
    pub fn responds(self) -> bool {
        let mut result = 0;
        // SAFETY: WM_NULL has no effect; a stale window handle only makes the call fail.
        unsafe { SendMessageTimeoutW(self.0, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 5000, &raw mut result) != 0 }
    }

    /// Moves a window that hangs off the screen back into the work area, and shrinks it if it is too large.
    pub fn fit_to_screen(self) {
        // SAFETY: plain window queries; every result is checked before use.
        unsafe {
            let mut window = RECT::default();
            let monitor = MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetWindowRect(self.0, &raw mut window) == 0
                || monitor.is_null()
                || GetMonitorInfoW(monitor, &raw mut info) == 0
            {
                return;
            }
            if let Some((x, y, width, height, resize)) = fitted(window, info.rcWork) {
                let keep_size = if resize { 0 } else { SWP_NOSIZE };
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | keep_size;
                SetWindowPos(self.0, null_mut(), x, y, width, height, flags);
            }
        }
    }
}

/// New position and size, or `None` when the window already fits.
fn fitted(window: RECT, area: RECT) -> Option<(i32, i32, i32, i32, bool)> {
    let (width, height) = (window.right - window.left, window.bottom - window.top);
    let (room_x, room_y) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 || room_x <= 0 || room_y <= 0 {
        return None;
    }
    let (new_width, new_height) = (width.min(room_x), height.min(room_y));
    let resize = (new_width, new_height) != (width, height);
    let inside = window.left >= area.left
        && window.top >= area.top
        && window.right <= area.right
        && window.bottom <= area.bottom;
    if inside && !resize {
        return None;
    }
    Some((area.left + (room_x - new_width) / 2, area.top + (room_y - new_height) / 2, new_width, new_height, resize))
}

/// Main screen size in logical (96 DPI) pixels, the unit of the engine's `--window-size`.
pub fn screen_size() -> (i32, i32) {
    // SAFETY: no arguments that can be invalid.
    let (width, height, dpi) =
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetDpiForSystem().max(96) as i32) };
    (width * 96 / dpi, height * 96 / dpi)
}

pub fn message_box(text: &str, error: bool) {
    let (text, title) = (wide(text), wide("Hala Browser"));
    let icon = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    // SAFETY: both strings are zero-terminated and outlive the call.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), icon | MB_SETFOREGROUND) };
}

pub fn gpu_counter() -> Result<GpuCounter> {
    GpuCounter::open().context("GPU")
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn moves_only_windows_that_do_not_fit() {
        let area = rect(0, 0, 1366, 728);
        assert_eq!(fitted(rect(10, 10, 1010, 700), area), None);
        assert_eq!(fitted(rect(182, 182, 1356, 842), area), Some((96, 34, 1174, 660, false)));
        assert_eq!(fitted(rect(0, 0, 2000, 900), area), Some((0, 0, 1366, 728, true)));
    }

    #[test]
    fn reads_this_process() {
        let pid = process::id();
        let memory = memory(pid).unwrap();
        assert!(memory.private_working_set > 0 && memory.private_working_set <= memory.working_set);
        assert!(memory.commit > 0 && memory.peak_commit >= memory.commit);
        assert!(processes().unwrap()[&pid].threads > 0);
        assert!(modules(pid).unwrap().iter().any(|m| m.name.eq_ignore_ascii_case("ntdll.dll")));
        let resident: u64 = memory_blocks(pid).unwrap().iter().map(|block| block.resident).sum();
        assert!(resident > 0);
    }

    #[test]
    fn a_job_lists_and_ends_its_processes() {
        let mut child = process::Command::new("ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(process::Stdio::null())
            .spawn()
            .unwrap();
        let job = Job::new(&child).unwrap();
        assert!(job.pids().unwrap().contains(&child.id()));
        let started = std::time::Instant::now();
        drop(job);
        child.wait().unwrap();
        assert!(started.elapsed().as_secs() < 10, "closing the job ended a 60 second ping");
    }
}
