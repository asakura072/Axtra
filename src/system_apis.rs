//! Signatures shared by the frontend and the Rust system API adapters.

macro_rules! system_apis {
    ($emit:ident) => {
        $emit! {
            kernel32(Windows, "kernel32", windows, "system", [#[link(name = "kernel32")]]) {
                types [Dword, Bool32, Handle, Lpdword, LargeInteger, LargeIntegerPtr, Ulonglong, Lpvoid, Lpcvoid, Lpoverlapped];
                1000 ax_sys_GetCurrentProcessId GetCurrentProcessId() -> Dword;
                1001 ax_sys_GetCurrentThreadId GetCurrentThreadId() -> Dword;
                1002 ax_sys_GetCurrentProcess GetCurrentProcess() -> Handle;
                1003 ax_sys_GetCurrentThread GetCurrentThread() -> Handle;
                1004 ax_sys_GetTickCount GetTickCount() -> Dword;
                1005 ax_sys_GetTickCount64 GetTickCount64() -> Ulonglong;
                1006 ax_sys_Sleep Sleep(milliseconds: Dword) -> Void;
                1007 ax_sys_GetLastError GetLastError() -> Dword;
                1008 ax_sys_SetLastError SetLastError(code: Dword) -> Void;
                1009 ax_sys_GetStdHandle GetStdHandle(kind: Dword) -> Handle;
                1010 ax_sys_CloseHandle CloseHandle(handle: Handle) -> Bool32;
                1011 ax_sys_GetConsoleMode GetConsoleMode(handle: Handle, mode: Lpdword) -> Bool32;
                1012 ax_sys_SetConsoleMode SetConsoleMode(handle: Handle, mode: Dword) -> Bool32;
                1013 ax_sys_QueryPerformanceCounter QueryPerformanceCounter(count: LargeIntegerPtr) -> Bool32;
                1014 ax_sys_QueryPerformanceFrequency QueryPerformanceFrequency(frequency: LargeIntegerPtr) -> Bool32;
                1015 ax_sys_WriteFile WriteFile(handle: Handle, buffer: Lpcvoid, size: Dword, written: Lpdword, overlapped: Lpoverlapped) -> Bool32;
                1016 ax_sys_ReadFile ReadFile(handle: Handle, buffer: Lpvoid, size: Dword, read: Lpdword, overlapped: Lpoverlapped) -> Bool32;
                1017 ax_sys_GetCurrentProcessorNumber GetCurrentProcessorNumber() -> Dword;
            }
            user32(Windows, "user32", windows, "system", []) {
                types [Hwnd, Bool32, Dword, Lpdword, Lpcwstr, WinUint];
                1020 ax_sys_user32_GetDesktopWindow GetDesktopWindow() -> Hwnd;
                1021 ax_sys_user32_GetForegroundWindow GetForegroundWindow() -> Hwnd;
                1022 ax_sys_user32_IsWindow IsWindow(window: Hwnd) -> Bool32;
                1023 ax_sys_user32_GetWindowThreadProcessId GetWindowThreadProcessId(window: Hwnd, pid: Lpdword) -> Dword;
                1024 ax_sys_user32_MessageBoxW MessageBoxW(parent: Hwnd, text: Lpcwstr, caption: Lpcwstr, style: WinUint) -> Int;
            }
            unistd(Posix, "unistd", any(target_os = "linux", target_os = "macos"), "C", [
                #[cfg_attr(target_os = "linux", link(name = "c"))]
                #[cfg_attr(target_os = "macos", link(name = "System"))]
            ]) {
                types [Pid, Uid, Gid, Size, Ssize, VoidPtr, ConstVoidPtr];
                1030 ax_sys_getpid getpid() -> Pid;
                1031 ax_sys_getppid getppid() -> Pid;
                1032 ax_sys_getuid getuid() -> Uid;
                1033 ax_sys_geteuid geteuid() -> Uid;
                1034 ax_sys_getgid getgid() -> Gid;
                1035 ax_sys_getegid getegid() -> Gid;
                1036 ax_sys_read read(fd: Int, buffer: VoidPtr, count: Size) -> Ssize;
                1037 ax_sys_write write(fd: Int, buffer: ConstVoidPtr, count: Size) -> Ssize;
                1038 ax_sys_close close(fd: Int) -> Int;
                1039 ax_sys_dup dup(fd: Int) -> Int;
                1040 ax_sys_dup2 dup2(fd: Int, new_fd: Int) -> Int;
                1041 ax_sys_isatty isatty(fd: Int) -> Int;
                1042 ax_sys_getpagesize getpagesize() -> Int;
            }
            linux_libc(Linux, "libc", target_os = "linux", "C", [#[link(name = "c")]]) {
                types [Pid];
                1050 ax_sys_gettid gettid() -> Pid;
            }
            mach(Macos, "mach", target_os = "macos", "C", [#[link(name = "System")]]) {
                types [Uint64];
                1060 ax_sys_mach_absolute_time mach_absolute_time() -> Uint64;
                1061 ax_sys_mach_continuous_time mach_continuous_time() -> Uint64;
            }
        }
    };
}

pub(crate) use system_apis;
