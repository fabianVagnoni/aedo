// On-device check helpers for Local Voice (Windows only). Loaded by
// scripts/ondevice/lv.ps1 through Add-Type. Test harness only: key and mouse
// injection (SendInput), window-only capture, Notepad text polling, master
// volume, and virtual-desktop membership.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace LV
{
    public static class Native
    {
        [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
        [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr extra; }
        [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
        [StructLayout(LayoutKind.Explicit)] struct UNION { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
        [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public UNION u; }

        [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] inputs, int size);
        [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);
        [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
        [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
        [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
        delegate bool EnumProc(IntPtr h, IntPtr l);
        [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc f, IntPtr l);
        [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
        [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hgt, bool repaint);
        [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, StringBuilder l);
        [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
        [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr v);

        public static void DpiAware() { try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } catch { } }

        static bool IsExtended(ushort vk)
        {
            return vk == 0x5B || vk == 0x5C || (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E || vk == 0xA3 || vk == 0xA5;
        }
        static INPUT Key(ushort vk, bool up)
        {
            var i = new INPUT { type = 1 };
            i.u.ki.vk = vk;
            i.u.ki.scan = (ushort)MapVirtualKey(vk, 0);
            i.u.ki.flags = (up ? 2u : 0u) | (IsExtended(vk) ? 1u : 0u);
            return i;
        }
        static void Send(params INPUT[] ins) { SendInput((uint)ins.Length, ins, Marshal.SizeOf(typeof(INPUT))); }
        public static void Down(int vk) { Send(Key((ushort)vk, false)); }
        public static void Up(int vk) { Send(Key((ushort)vk, true)); }
        public static void Tap(int vk) { Send(Key((ushort)vk, false), Key((ushort)vk, true)); }

        /// Types text as Unicode key events, one char per SendInput call.
        public static void TypeText(string s, int delayMs)
        {
            foreach (char c in s)
            {
                var d = new INPUT { type = 1 }; d.u.ki.scan = c; d.u.ki.flags = 4;
                var u = new INPUT { type = 1 }; u.u.ki.scan = c; u.u.ki.flags = 4 | 2;
                Send(d, u);
                if (delayMs > 0) Thread.Sleep(delayMs);
            }
        }

        public static void Click(int x, int y)
        {
            SetCursorPos(x, y);
            var d = new INPUT { type = 0 }; d.u.mi.dwFlags = 2;
            var u = new INPUT { type = 0 }; u.u.mi.dwFlags = 4;
            Send(d); Thread.Sleep(40); Send(u);
        }

        public class Win
        {
            public IntPtr Hwnd; public uint Pid; public string Title; public string Class; public RECT Rect; public bool Visible;
            public override string ToString()
            {
                return string.Format("0x{0:X} pid={1} vis={2} class='{3}' title='{4}' rect=({5},{6},{7},{8})",
                    Hwnd.ToInt64(), Pid, Visible, Class, Title, Rect.L, Rect.T, Rect.R, Rect.B);
            }
        }
        public static Win Describe(IntPtr h)
        {
            var w = new Win { Hwnd = h };
            uint pid; GetWindowThreadProcessId(h, out pid); w.Pid = pid;
            var sb = new StringBuilder(512); GetWindowText(h, sb, 512); w.Title = sb.ToString();
            var cb = new StringBuilder(256); GetClassName(h, cb, 256); w.Class = cb.ToString();
            RECT r; GetWindowRect(h, out r); w.Rect = r; w.Visible = IsWindowVisible(h);
            return w;
        }
        public static List<Win> TopWindows(uint pid)
        {
            var list = new List<Win>();
            EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) list.Add(Describe(h)); return true; }, IntPtr.Zero);
            return list;
        }
        public static IntPtr FindChild(IntPtr parent, string cls)
        {
            IntPtr found = IntPtr.Zero;
            EnumChildWindows(parent, (h, l) => { var cb = new StringBuilder(256); GetClassName(h, cb, 256); if (cb.ToString() == cls) { found = h; return false; } return true; }, IntPtr.Zero);
            return found;
        }
        public static Win Foreground() { return Describe(GetForegroundWindow()); }

        public static int TextLen(IntPtr edit) { return SendMessage(edit, 0x000E, IntPtr.Zero, IntPtr.Zero).ToInt32(); }
        public static string Text(IntPtr edit)
        {
            int n = TextLen(edit); var sb = new StringBuilder(n + 2);
            SendMessage(edit, 0x000D, new IntPtr(n + 1), sb); return sb.ToString();
        }

        /// Window-only capture (PrintWindow, PW_RENDERFULLCONTENT): nothing behind the window.
        public static void CaptureWindow(IntPtr h, string path)
        {
            RECT r; GetWindowRect(h, out r);
            int w = r.R - r.L, ht = r.B - r.T;
            using (var bmp = new Bitmap(w, ht, PixelFormat.Format32bppArgb))
            {
                using (var g = Graphics.FromImage(bmp))
                {
                    IntPtr hdc = g.GetHdc();
                    PrintWindow(h, hdc, 2);
                    g.ReleaseHdc(hdc);
                }
                bmp.Save(path, ImageFormat.Png);
            }
        }
        /// Screen-region capture: the caller is responsible for the region
        /// containing only allowed content.
        public static void CaptureRegion(int x, int y, int w, int h, string path)
        {
            using (var bmp = new Bitmap(w, h))
            {
                using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(x, y, 0, 0, new Size(w, h));
                bmp.Save(path, ImageFormat.Png);
            }
        }

        /// One hold trial: Ctrl down, Win down, wait leadMs, play the WAV, wait
        /// tailMs, Win up, Ctrl up. Then poll the edit control until its text
        /// length stops being baseLen (or timeoutMs). Returns
        /// "press_to_play_ms;release_to_paste_ms;final_len" (paste -1 on timeout).
        public static string HoldTrial(string wav, int leadMs, int tailMs, IntPtr edit, int timeoutMs)
        {
            var player = new System.Media.SoundPlayer(wav); player.Load();
            int baseLen = edit == IntPtr.Zero ? 0 : TextLen(edit);
            var sw = Stopwatch.StartNew();
            Down(0xA2); Down(0x5B);
            if (leadMs > 0) Thread.Sleep(leadMs);
            double play = sw.Elapsed.TotalMilliseconds;
            player.PlaySync();
            if (tailMs > 0) Thread.Sleep(tailMs);
            Up(0x5B); Up(0xA2);
            double rel = sw.Elapsed.TotalMilliseconds;
            double paste = -1; int len = baseLen;
            if (edit != IntPtr.Zero)
            {
                while (sw.Elapsed.TotalMilliseconds - rel < timeoutMs)
                {
                    len = TextLen(edit);
                    if (len != baseLen) { paste = sw.Elapsed.TotalMilliseconds - rel; break; }
                    Thread.Sleep(2);
                }
                // let the paste settle
                Thread.Sleep(150); len = TextLen(edit);
            }
            player.Dispose();
            return string.Format(System.Globalization.CultureInfo.InvariantCulture, "{0:F1};{1:F1};{2}", play, paste, len);
        }
    }

    // ---- Core Audio master volume ----
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorCom { }
    [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceEnumerator
    {
        int EnumAudioEndpoints(int flow, int mask, out IntPtr devices);
        int GetDefaultAudioEndpoint(int flow, int role, out IMMDevice dev);
    }
    [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDevice
    {
        int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o);
        int OpenPropertyStore(int access, out IntPtr store);
        int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
    }
    [Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioEndpointVolume
    {
        int RegisterControlChangeNotify(IntPtr p);
        int UnregisterControlChangeNotify(IntPtr p);
        int GetChannelCount(out uint c);
        int SetMasterVolumeLevel(float l, ref Guid g);
        int SetMasterVolumeLevelScalar(float l, ref Guid g);
        int GetMasterVolumeLevel(out float l);
        int GetMasterVolumeLevelScalar(out float l);
        int SetChannelVolumeLevel(uint c, float l, ref Guid g);
        int SetChannelVolumeLevelScalar(uint c, float l, ref Guid g);
        int GetChannelVolumeLevel(uint c, out float l);
        int GetChannelVolumeLevelScalar(uint c, out float l);
        int SetMute([MarshalAs(UnmanagedType.Bool)] bool m, ref Guid g);
        int GetMute([MarshalAs(UnmanagedType.Bool)] out bool m);
    }
    public static class Audio
    {
        static IMMDevice Dev(int flow)
        {
            var e = (IMMDeviceEnumerator)new MMDeviceEnumeratorCom(); IMMDevice d;
            Marshal.ThrowExceptionForHR(e.GetDefaultAudioEndpoint(flow, 0, out d)); return d;
        }
        static IAudioEndpointVolume Vol(int flow)
        {
            var iid = typeof(IAudioEndpointVolume).GUID; object o;
            Marshal.ThrowExceptionForHR(Dev(flow).Activate(ref iid, 23, IntPtr.Zero, out o));
            return (IAudioEndpointVolume)o;
        }
        /// flow: 0 = render (speakers), 1 = capture (mic)
        public static string DefaultId(int flow) { string id; Dev(flow).GetId(out id); return id; }
        public static float Get(int flow) { float v; Vol(flow).GetMasterVolumeLevelScalar(out v); return v; }
        public static bool Muted(int flow) { bool m; Vol(flow).GetMute(out m); return m; }
        public static void Set(int flow, float v) { var g = Guid.Empty; Vol(flow).SetMasterVolumeLevelScalar(v, ref g); }
        public static void SetMute(int flow, bool m) { var g = Guid.Empty; Vol(flow).SetMute(m, ref g); }
    }

    // ---- Virtual desktops (documented IVirtualDesktopManager) ----
    [ComImport, Guid("aa509086-5ca9-4c25-8f95-589d3c07b48a")] class VirtualDesktopManagerCom { }
    [Guid("a5cd92ff-29be-454c-8d04-d82879fb3f1b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IVirtualDesktopManager
    {
        int IsWindowOnCurrentVirtualDesktop(IntPtr h, [MarshalAs(UnmanagedType.Bool)] out bool on);
        int GetWindowDesktopId(IntPtr h, out Guid id);
        int MoveWindowToDesktop(IntPtr h, ref Guid id);
    }
    public static class VDesk
    {
        public static bool OnCurrent(IntPtr h)
        {
            var m = (IVirtualDesktopManager)new VirtualDesktopManagerCom(); bool on;
            Marshal.ThrowExceptionForHR(m.IsWindowOnCurrentVirtualDesktop(h, out on)); return on;
        }
        public static Guid DesktopOf(IntPtr h)
        {
            var m = (IVirtualDesktopManager)new VirtualDesktopManagerCom(); Guid g;
            Marshal.ThrowExceptionForHR(m.GetWindowDesktopId(h, out g)); return g;
        }
    }
}
