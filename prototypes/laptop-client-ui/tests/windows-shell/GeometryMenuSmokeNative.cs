using System;
using System.Runtime.InteropServices;
using System.Text;

public static class GeometryMenuSmokeNative
{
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
    public static void Run(DesktopSmokeNative ownedJob, long handle) {
        var child = ownedJob.Child;
        if (child == null || child.HasExited || ownedJob.ActiveProcesses() == 0 ||
            !DesktopSmokeNative.OwnsWindow(handle, child.Id))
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
            if (child.HasExited || !DesktopSmokeNative.OwnsWindow(handle, child.Id))
                throw new InvalidOperationException("The owned menu target changed.");
            UIntPtr result;
            const uint WmCommand = 0x111, AbortIfHungAndBlock = 3;
            if (SendMessageTimeoutW(window, WmCommand, new UIntPtr(command), IntPtr.Zero, AbortIfHungAndBlock,
                750, out result) == IntPtr.Zero)
                throw new InvalidOperationException("Owned native menu command timed out.");
        }
    }
}
