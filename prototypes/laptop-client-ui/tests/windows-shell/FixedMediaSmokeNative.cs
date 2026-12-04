using System;
using System.Runtime.InteropServices;
using System.Text;

public static class FixedMediaSmokeNative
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

    [StructLayout(LayoutKind.Sequential)]
    private struct WindowRect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr window, out WindowRect rect);
    [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr window, IntPtr after,
        int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] private static extern bool ShowWindowAsync(IntPtr window, int command);

    private static IntPtr OwnedWindow(DesktopSmokeNative ownedJob, long handle) {
        var child = ownedJob.Child;
        if (child == null || child.HasExited || ownedJob.ActiveProcesses() == 0 ||
            !DesktopSmokeNative.OwnsWindow(handle, child.Id))
            throw new InvalidOperationException("Fixed media target is not the owned Job child.");
        return new IntPtr(handle);
    }

    public static void Resize(DesktopSmokeNative ownedJob, long handle) {
        var window = OwnedWindow(ownedJob, handle);
        WindowRect original;
        const uint NoMoveNoZOrderNoActivateAsync = 0x4016;
        if (!GetWindowRect(window, out original) ||
            !SetWindowPos(window, IntPtr.Zero, 0, 0, checked(original.Right - original.Left + 80),
                checked(original.Bottom - original.Top + 60), NoMoveNoZOrderNoActivateAsync))
            throw new InvalidOperationException("Could not request the fixed owned media resize.");
    }

    public static void Visibility(DesktopSmokeNative ownedJob, long handle, bool minimized) {
        const int Minimize = 6, Restore = 9;
        if (!ShowWindowAsync(OwnedWindow(ownedJob, handle), minimized ? Minimize : Restore))
            throw new InvalidOperationException("Could not request the fixed owned media visibility transition.");
    }

    // The test runner supplies only a fixed intent on its own child.
    public static void Send(DesktopSmokeNative ownedJob, long handle, bool play) {
        var window = OwnedWindow(ownedJob, handle);
        var child = ownedJob.Child;
        var menu = GetMenu(window);
        var group = GetSubMenu(menu, 0);
        if (menu == IntPtr.Zero || group == IntPtr.Zero || GetMenuItemCount(menu) != 1 || GetMenuItemCount(group) != 2)
            throw new InvalidOperationException("Unexpected fixed media probe menu.");
        var start = PreviewCommand(group, 0, "Play fixed test clip");
        var stop = PreviewCommand(group, 1, "Stop fixed test clip");
        if (start == stop || child.HasExited || !DesktopSmokeNative.OwnsWindow(handle, child.Id))
            throw new InvalidOperationException("Fixed media owner or menu changed.");
        UIntPtr result;
        const uint WmCommand = 0x111, AbortIfHungAndBlock = 3;
        if (SendMessageTimeoutW(window, WmCommand, new UIntPtr(play ? start : stop), IntPtr.Zero,
            AbortIfHungAndBlock, 750, out result) == IntPtr.Zero)
            throw new InvalidOperationException("Owned fixed media menu command timed out.");
    }
}
