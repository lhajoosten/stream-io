using System;
using System.Runtime.InteropServices;
using System.Text;

public static class FixedMediaSmokeNative
{
    [DllImport("user32.dll")] private static extern IntPtr GetMenu(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr GetSubMenu(IntPtr menu, int index);
    [DllImport("user32.dll")] private static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] private static extern uint GetMenuItemID(IntPtr menu, int index);
    [DllImport("user32.dll")] private static extern uint GetMenuState(IntPtr menu, uint index, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int GetMenuStringW(IntPtr menu, uint index, StringBuilder text, int length, uint flags);
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, UIntPtr wparam, IntPtr lparam,
        uint flags, uint timeout, out UIntPtr result);

    private static string Label(IntPtr menu, uint index) {
        const uint ByPosition = 0x400;
        var name = new StringBuilder(96);
        var length = GetMenuStringW(menu, index, name, name.Capacity, ByPosition);
        if (length <= 0 || length >= name.Capacity - 1)
            throw new InvalidOperationException("Missing or truncated fixed menu label.");
        return name.ToString();
    }

    private static uint PreviewCommand(IntPtr menu, uint index, string expected) {
        var id = GetMenuItemID(menu, (int)index);
        if (Label(menu, index) != expected || id == 0 || id > 0xffff)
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
        SendPreview(ownedJob, handle, play, false);
    }

    public static void SendPrivate(DesktopSmokeNative ownedJob, long handle, bool play) {
        SendPreview(ownedJob, handle, play, true);
    }

    private static IntPtr DiagnosticsPanel(IntPtr menu) {
        const uint ByPosition = 0x400, DisabledOrGray = 3;
        var connection = GetSubMenu(menu, 1);
        var panel = GetSubMenu(connection, 0);
        if (GetMenuItemCount(menu) != 2 || Label(menu, 0) != "Fixed offline preview" ||
            Label(menu, 1) != "Connection" || GetMenuItemCount(connection) != 1 ||
            (GetMenuState(menu, 1, ByPosition) & DisabledOrGray) != 0 ||
            (GetMenuState(connection, 0, ByPosition) & DisabledOrGray) != 0 ||
            Label(connection, 0) != "Diagnostics" || GetMenuItemCount(panel) != 11)
            throw new InvalidOperationException("Missing private Connection > Diagnostics menu.");
        return panel;
    }

    public static string[] Diagnostics(DesktopSmokeNative ownedJob, long handle) {
        var panel = DiagnosticsPanel(GetMenu(OwnedWindow(ownedJob, handle)));
        var rows = new string[11];
        const uint ByPosition = 0x400, DisabledOrGray = 3;
        for (uint i = 0; i < rows.Length; i++) {
            var state = GetMenuState(panel, i, ByPosition);
            if (state == uint.MaxValue || (state & DisabledOrGray) == 0 || GetSubMenu(panel, (int)i) != IntPtr.Zero)
                throw new InvalidOperationException("Expected read-only diagnostic rows.");
            rows[i] = Label(panel, i);
        }
        OwnedWindow(ownedJob, handle);
        return rows;
    }

    private static void SendPreview(DesktopSmokeNative ownedJob, long handle, bool play, bool privatePreview) {
        var window = OwnedWindow(ownedJob, handle);
        var child = ownedJob.Child;
        var menu = GetMenu(window);
        var group = GetSubMenu(menu, 0);
        if (menu == IntPtr.Zero || group == IntPtr.Zero ||
            GetMenuItemCount(menu) != (privatePreview ? 2 : 1) || GetMenuItemCount(group) != 2)
            throw new InvalidOperationException("Unexpected fixed media probe menu.");
        if (privatePreview) DiagnosticsPanel(menu);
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
