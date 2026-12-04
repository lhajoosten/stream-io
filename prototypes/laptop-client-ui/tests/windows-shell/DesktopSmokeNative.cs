using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public sealed class DesktopSmokeNative : IDisposable
{
    private SafeFileHandle job;
    public Process Child { get; private set; }

    [StructLayout(LayoutKind.Sequential)]
    private struct StartupInfo {
        public int Size;
        public IntPtr Reserved, Desktop, Title;
        public int X, Y, Width, Height, CharsX, CharsY, Fill, Flags;
        public short Show, Reserved2;
        public IntPtr ReservedBytes, Input, Output, Error;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ProcessInfo {
        public IntPtr Process, Thread;
        public uint Pid, Tid;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobLimits {
        public long ProcessTime, JobTime;
        public uint Flags;
        public UIntPtr MinWorking, MaxWorking;
        public uint ProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass, SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobExtendedLimits {
        public JobLimits Limits;
        public ulong ReadOps, WriteOps, OtherOps, ReadBytes, WriteBytes, OtherBytes;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct JobAccounting {
        public long UserTime, KernelTime, PeriodUserTime, PeriodKernelTime;
        public uint PageFaults, TotalProcesses, ActiveProcesses, TerminatedProcesses;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeFileHandle CreateJobObjectW(IntPtr attributes, IntPtr name);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(SafeFileHandle h, int kind, ref JobExtendedLimits data, int size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool QueryInformationJobObject(SafeFileHandle h, int kind, out JobAccounting data, int size, IntPtr returnLength);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(SafeFileHandle h, IntPtr process);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CreateProcessW(string application, StringBuilder command, IntPtr processAttributes, IntPtr threadAttributes, bool inherit, uint flags, IntPtr environment, string directory, ref StartupInfo startup, out ProcessInfo info);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool TerminateProcess(IntPtr h, uint exitCode);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern uint ResumeThread(IntPtr h);
    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(IntPtr h);

    [DllImport("user32.dll")] private static extern IntPtr GetProcessWindowStation();
    [DllImport("user32.dll")] private static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] private static extern bool CloseDesktop(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern bool GetUserObjectInformationW(IntPtr h, int index, IntPtr data, uint length, out uint needed);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("wtsapi32.dll", CharSet = CharSet.Unicode)]
    private static extern bool WTSQuerySessionInformationW(IntPtr server, int session, int information, out IntPtr buffer, out int size);
    [DllImport("wtsapi32.dll")] private static extern void WTSFreeMemory(IntPtr h);

    private static string ObjectName(IntPtr handle) {
        if (handle == IntPtr.Zero) return null;
        var buffer = Marshal.AllocHGlobal(1024);
        try {
            uint needed;
            return GetUserObjectInformationW(handle, 2, buffer, 1024, out needed)
                ? Marshal.PtrToStringUni(buffer) : null; // UOI_NAME
        } finally { Marshal.FreeHGlobal(buffer); }
    }

    public static bool InteractiveDesktop() {
        int session = Process.GetCurrentProcess().SessionId;
        if (session == 0) return false;
        IntPtr state;
        int length;
        if (!WTSQuerySessionInformationW(IntPtr.Zero, session, 8, out state, out length)) return false;
        try {
            if (length != 4 || Marshal.ReadInt32(state) != 0) return false; // WTSActive
        } finally { WTSFreeMemory(state); }

        var station = GetProcessWindowStation();
        if (ObjectName(station) != "WinSta0") return false;
        var flags = Marshal.AllocHGlobal(12);
        try {
            uint needed;
            if (station == IntPtr.Zero ||
                !GetUserObjectInformationW(station, 1, flags, 12, out needed) ||
                (Marshal.ReadInt32(flags, 8) & 1) == 0) return false; // UOI_FLAGS / WSF_VISIBLE
        } finally { Marshal.FreeHGlobal(flags); }

        var input = OpenInputDesktop(0, false, 1); // DESKTOP_READOBJECTS
        if (input == IntPtr.Zero) return false;
        try {
            var current = ObjectName(GetThreadDesktop(GetCurrentThreadId()));
            return current == "Default" && current == ObjectName(input);
        } finally { CloseDesktop(input); }
    }

    public static bool OwnsWindow(long handle, int pid) {
        uint owner;
        return handle != 0 &&
            GetWindowThreadProcessId(new IntPtr(handle), out owner) != 0 &&
            owner == (uint)pid;
    }

    [DllImport("user32.dll")] private static extern IntPtr GetMenu(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr GetSubMenu(IntPtr menu, int index);
    [DllImport("user32.dll")] private static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] private static extern uint GetMenuItemID(IntPtr menu, int index);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetMenuStringW(IntPtr menu, uint index, StringBuilder text, int length, uint flags);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, UIntPtr wparam, IntPtr lparam,
        uint flags, uint timeout, out UIntPtr result);

    private static uint PreviewCommand(IntPtr menu, uint index, string expected) {
        const uint ByPosition = 0x400;
        var name = new StringBuilder(32);
        var length = GetMenuStringW(menu, index, name, name.Capacity, ByPosition);
        var id = GetMenuItemID(menu, (int)index);
        if (length != expected.Length || name.ToString() != expected || id == 0 || id > 0xffff)
            throw new InvalidOperationException("Unexpected fixed native menu command.");
        return id;
    }

    // Test harness only. There are no caller-supplied PID, command IDs, or
    // names: this object already owns the exact process inside its Job.
    public void RunPreviewMenuActions(long handle) {
        if (job == null || job.IsInvalid || Child == null || Child.HasExited || !OwnsWindow(handle, Child.Id))
            throw new InvalidOperationException("Native menu target is not the owned Job child.");
        var window = new IntPtr(handle);
        var menu = GetMenu(window);
        var group = GetSubMenu(menu, 0);
        if (menu == IntPtr.Zero || group == IntPtr.Zero || GetMenuItemCount(menu) != 1 || GetMenuItemCount(group) != 2)
            throw new InvalidOperationException("Unexpected fixed probe menu shape.");
        var start = PreviewCommand(group, 0, "Start preview intent");
        var stop = PreviewCommand(group, 1, "Stop preview intent");
        if (start == stop) throw new InvalidOperationException("Duplicate menu command IDs.");
        foreach (var command in new[] {start, start, stop, stop, start, stop}) {
            if (Child.HasExited || !OwnsWindow(handle, Child.Id))
                throw new InvalidOperationException("The owned menu target changed.");
            UIntPtr result;
            const uint WmCommand = 0x111, AbortIfHungAndBlock = 3;
            if (SendMessageTimeoutW(window, WmCommand, new UIntPtr(command), IntPtr.Zero, AbortIfHungAndBlock,
                750, out result) == IntPtr.Zero)
                throw new InvalidOperationException("Owned native menu command timed out.");
        }
    }

    public void Start(string image, string directory) {
        // Put the child in a kill-on-close job before its first instruction.
        // Failure to confine it is a hard stop, not an unrestricted fallback.
        job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
        if (job.IsInvalid) throw new Win32Exception();
        var limits = new JobExtendedLimits();
        limits.Limits.Flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if (!SetInformationJobObject(job, 9, ref limits, Marshal.SizeOf(limits)))
            throw new Win32Exception();
        var startup = new StartupInfo();
        startup.Size = Marshal.SizeOf(startup);
        ProcessInfo info;
        var command = new StringBuilder("\"" + image + "\"");
        if (!CreateProcessW(image, command, IntPtr.Zero, IntPtr.Zero, false, 4,
                            IntPtr.Zero, directory, ref startup, out info))
            throw new Win32Exception();
        try {
            if (!AssignProcessToJobObject(job, info.Process)) throw new Win32Exception();
            Child = Process.GetProcessById((int)info.Pid);
            // Retain the process handle before a fast normal exit can race observation.
            if (Child.SafeHandle.IsInvalid) throw new InvalidOperationException("Could not hold the owned process handle.");
            if (ResumeThread(info.Thread) == uint.MaxValue) throw new Win32Exception();
        } catch {
            TerminateProcess(info.Process, 1);
            throw;
        } finally {
            CloseHandle(info.Thread);
            CloseHandle(info.Process);
        }
    }

    public uint ActiveProcesses() {
        JobAccounting data;
        if (!QueryInformationJobObject(job, 1, out data, Marshal.SizeOf(typeof(JobAccounting)), IntPtr.Zero))
            throw new Win32Exception();
        return data.ActiveProcesses;
    }

    public void Dispose() {
        if (job != null) job.Dispose();
        if (Child != null) Child.Dispose();
    }
}
