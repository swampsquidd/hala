// Hala Browser launcher.
// Starts the bundled Servo-based engine (engine\HalaEngine.exe) with a
// dedicated profile folder and a branded new-tab page, keeps the engine's
// first window fully on screen, then waits for it to exit.
// Compiled with the .NET Framework 4.x C# compiler that ships with Windows.

using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

[assembly: System.Reflection.AssemblyTitle("Hala Browser")]
[assembly: System.Reflection.AssemblyDescription("Hala Browser - an independent web browser powered by Servo")]
[assembly: System.Reflection.AssemblyCompany("Hala Browser")]
[assembly: System.Reflection.AssemblyProduct("Hala Browser")]
[assembly: System.Reflection.AssemblyCopyright("Engine: The Servo Project Developers (MPL-2.0)")]
[assembly: System.Reflection.AssemblyVersion("1.0.0.0")]
[assembly: System.Reflection.AssemblyFileVersion("1.0.0.0")]

namespace HalaBrowser
{
    internal static class Program
    {
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int MessageBoxW(IntPtr hWnd, string text, string caption, uint type);

        [DllImport("user32.dll")]
        private static extern int GetSystemMetrics(int nIndex);

        private const uint MB_OK = 0x00000000;
        private const uint MB_ICONERROR = 0x00000010;
        private const uint MB_SETFOREGROUND = 0x00010000;
        private const int SM_CXSCREEN = 0;
        private const int SM_CYSCREEN = 1;

        // Engine options that consume the following argument when written without "=".
        private static readonly string[] ValueOptions = new string[]
        {
            "--config-dir", "--prefs-file", "--user-agent", "-u", "--user-stylesheet",
            "--userscripts", "--devtools", "--webdriver", "--certificate-path", "--host-file",
            "--local-script-source", "--profiler-trace-path", "--screen-size", "--shaders",
            "--tracing-filter", "--layout-threads", "-y", "--window-size", "--pref",
            "--device-pixel-ratio", "--bhm", "--output", "-o", "--profile", "-p",
            "--debug", "-Z", "--content-process"
        };

        [STAThread]
        private static int Main(string[] args)
        {
            string exeDir = AppDomain.CurrentDomain.BaseDirectory;
            string engineDir = Path.Combine(exeDir, "engine");
            string enginePath = Path.Combine(engineDir, "HalaEngine.exe");
            if (!File.Exists(enginePath))
            {
                Fail("Hala Browser could not find its engine:\n\n" + enginePath +
                     "\n\nKeep the HalaBrowser folder intact - HalaBrowser.exe and the \"engine\" folder must stay together.");
                return 2;
            }

            // Each user gets a persistent, branded profile folder that survives moving the app.
            string profileDir = Path.Combine(
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "HalaBrowser"),
                "Profile");
            try
            {
                Directory.CreateDirectory(profileDir);
            }
            catch (Exception)
            {
                // If the directory cannot be created the engine will report the problem itself.
            }

            // Work out whether the caller already supplied a URL/file, profile dir or window size.
            bool hasTarget = false;
            bool hasWindowSize = false;
            bool hasConfigDir = false;
            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i];
                if (a == "--")
                {
                    if (i + 1 < args.Length) hasTarget = true;
                    continue;
                }
                if (a.StartsWith("--window-size", StringComparison.Ordinal)) hasWindowSize = true;
                if (a == "--config-dir" || a.StartsWith("--config-dir=", StringComparison.Ordinal)) hasConfigDir = true;
                if (a.StartsWith("-", StringComparison.Ordinal))
                {
                    if (Array.IndexOf(ValueOptions, a) >= 0) i++;
                    continue;
                }
                hasTarget = true;
            }

            StringBuilder cmd = new StringBuilder();
            if (!hasConfigDir)
            {
                AppendArg(cmd, "--config-dir");
                AppendArg(cmd, profileDir);
            }

            if (!hasWindowSize)
            {
                // Logical pixels (this process is DPI-unaware, like the engine's window sizing).
                int screenW = GetSystemMetrics(SM_CXSCREEN);
                int screenH = GetSystemMetrics(SM_CYSCREEN);
                int w = 1360;
                int h = 880;
                if (screenW > 0 && screenH > 0)
                {
                    int maxW = (int)(screenW * 0.86);
                    int maxH = (int)(screenH * 0.86);
                    if (w > maxW) w = maxW;
                    if (h > maxH) h = maxH;
                    if (w < 800) w = 800;
                    if (h < 600) h = 600;
                }
                AppendArg(cmd, "--window-size=" + w.ToString() + "x" + h.ToString());
            }

            for (int i = 0; i < args.Length; i++) AppendArg(cmd, args[i]);
            if (!hasTarget) AppendArg(cmd, "servo:newtab");

            ProcessStartInfo psi = new ProcessStartInfo();
            psi.FileName = enginePath;
            psi.Arguments = cmd.ToString();
            psi.WorkingDirectory = engineDir;
            psi.UseShellExecute = false;

            Process proc;
            try
            {
                proc = Process.Start(psi);
            }
            catch (Exception ex)
            {
                Fail("Hala Browser could not start its engine.\n\n" + ex.Message);
                return 3;
            }
            if (proc == null)
            {
                Fail("Hala Browser could not start its engine.");
                return 3;
            }

            // Windows sometimes cascades a new window partly off-screen. Once the engine's
            // first window exists, slide it back into view if it does not fit the monitor.
            int enginePid = proc.Id;
            Thread fitter = new Thread(delegate() { FitWindowToMonitor(proc, enginePid); });
            fitter.IsBackground = true;
            fitter.Start();

            proc.WaitForExit();
            return proc.ExitCode;
        }

        private static void Fail(string message)
        {
            MessageBoxW(IntPtr.Zero, message, "Hala Browser", MB_OK | MB_ICONERROR | MB_SETFOREGROUND);
        }

        // Quote one argument using the CommandLineToArgvW / MSVC rules.
        private static void AppendArg(StringBuilder sb, string arg)
        {
            if (sb.Length > 0) sb.Append(' ');
            bool needsQuotes = arg.Length == 0;
            foreach (char c in arg)
            {
                if (c == ' ' || c == '\t' || c == '\n' || c == '\v' || c == '"')
                {
                    needsQuotes = true;
                    break;
                }
            }
            if (!needsQuotes)
            {
                sb.Append(arg);
                return;
            }
            sb.Append('"');
            int backslashes = 0;
            foreach (char c in arg)
            {
                if (c == '\\')
                {
                    backslashes++;
                    continue;
                }
                if (c == '"')
                {
                    sb.Append('\\', backslashes * 2 + 1);
                    sb.Append('"');
                    backslashes = 0;
                    continue;
                }
                if (backslashes > 0)
                {
                    sb.Append('\\', backslashes);
                    backslashes = 0;
                }
                sb.Append(c);
            }
            if (backslashes > 0) sb.Append('\\', backslashes * 2);
            sb.Append('"');
        }

        // ------------------------------------------------------------------
        // Window placement helper
        // ------------------------------------------------------------------

        [StructLayout(LayoutKind.Sequential)]
        private struct RECT
        {
            public int Left, Top, Right, Bottom;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MONITORINFO
        {
            public int cbSize;
            public RECT rcMonitor;
            public RECT rcWork;
            public uint dwFlags;
        }

        private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EnumWindowsProc cb, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr hWnd);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetWindowTextLengthW(IntPtr hWnd);

        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);

        [DllImport("user32.dll")]
        private static extern IntPtr MonitorFromWindow(IntPtr hWnd, uint flags);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern bool GetMonitorInfoW(IntPtr hMonitor, ref MONITORINFO info);

        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int x, int y, int cx, int cy, uint flags);

        private const uint MONITOR_DEFAULTTONEAREST = 2;
        private const uint SWP_NOSIZE = 0x0001;
        private const uint SWP_NOZORDER = 0x0004;
        private const uint SWP_NOACTIVATE = 0x0010;
        private const uint SWP_NOOWNERZORDER = 0x0200;

        private static void FitWindowToMonitor(Process proc, int pid)
        {
            Stopwatch watch = Stopwatch.StartNew();
            while (watch.ElapsedMilliseconds < 25000)
            {
                if (proc.HasExited) return;
                IntPtr hwnd = FindEngineWindow((uint)pid);
                if (hwnd != IntPtr.Zero)
                {
                    // Give the toolkit a moment to finish its initial layout, then place once.
                    Thread.Sleep(200);
                    TryFit(hwnd);
                    return;
                }
                Thread.Sleep(120);
            }
        }

        private static IntPtr FindEngineWindow(uint pid)
        {
            IntPtr found = IntPtr.Zero;
            EnumWindows(delegate(IntPtr hWnd, IntPtr lParam)
            {
                uint wpid;
                GetWindowThreadProcessId(hWnd, out wpid);
                if (wpid != pid) return true;
                if (!IsWindowVisible(hWnd)) return true;
                if (GetWindowTextLengthW(hWnd) == 0) return true;
                RECT r;
                if (!GetWindowRect(hWnd, out r)) return true;
                int w = r.Right - r.Left;
                int h = r.Bottom - r.Top;
                if (w < 320 || h < 240) return true;
                found = hWnd;
                return false;
            }, IntPtr.Zero);
            return found;
        }

        private static void TryFit(IntPtr hwnd)
        {
            RECT r;
            if (!GetWindowRect(hwnd, out r)) return;
            int w = r.Right - r.Left;
            int h = r.Bottom - r.Top;
            if (w <= 0 || h <= 0) return;

            IntPtr monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if (monitor == IntPtr.Zero) return;
            MONITORINFO mi = new MONITORINFO();
            mi.cbSize = Marshal.SizeOf(typeof(MONITORINFO));
            if (!GetMonitorInfoW(monitor, ref mi)) return;

            int availW = mi.rcWork.Right - mi.rcWork.Left;
            int availH = mi.rcWork.Bottom - mi.rcWork.Top;
            if (availW <= 0 || availH <= 0) return;

            int newW = w > availW ? availW : w;
            int newH = h > availH ? availH : h;
            bool resize = newW != w || newH != h;
            bool inside = r.Left >= mi.rcWork.Left && r.Top >= mi.rcWork.Top &&
                          r.Right <= mi.rcWork.Right && r.Bottom <= mi.rcWork.Bottom;
            if (inside && !resize) return;

            int x = mi.rcWork.Left + (availW - newW) / 2;
            int y = mi.rcWork.Top + (availH - newH) / 2;
            uint flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            if (!resize) flags |= SWP_NOSIZE;
            SetWindowPos(hwnd, IntPtr.Zero, x, y, newW, newH, flags);
        }
    }
}
