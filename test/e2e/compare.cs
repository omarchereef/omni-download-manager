// How fast a version of ODM answers a real mouse on a real screen, and how much memory it takes.
//   compare.exe <ODM.exe> <its data folder> <name> <pictures folder>
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Management;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class Compare {
  [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
  delegate bool Each(IntPtr w, IntPtr p);
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr w, int x, int y, int cx, int cy, bool paint);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w, uint m, IntPtr a, IntPtr b);

  const int W = 1010, H = 720;
  static string exe, name, shots;

  static void Move(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); }
  static void Click(int x, int y) { Move(x, y); Thread.Sleep(60); mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero); }
  static Bitmap Grab(Rectangle r) {
    var b = new Bitmap(r.Width, r.Height, PixelFormat.Format32bppRgb);
    using (var g = Graphics.FromImage(b)) g.CopyFromScreen(r.X, r.Y, 0, 0, r.Size);
    return b;
  }
  static void Shot(string what) { using (var b = Grab(new Rectangle(0, 0, 1024, 768))) b.Save(Path.Combine(shots, name + "-" + what + ".png")); }
  static long Hash(Rectangle r) {
    using (var b = Grab(r)) {
      var d = b.LockBits(new Rectangle(0, 0, r.Width, r.Height), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
      var p = new int[r.Width * r.Height];
      Marshal.Copy(d.Scan0, p, 0, p.Length);
      b.UnlockBits(d);
      long h = 17;
      foreach (int c in p) h = h * 31 + (c & 0xffffff);
      return h;
    }
  }
  static IntPtr Window() {
    var ids = new HashSet<uint>(Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe)).Select(p => (uint)p.Id));
    IntPtr found = IntPtr.Zero;
    EnumWindows((w, _) => {
      uint pid; GetWindowThreadProcessId(w, out pid);
      var s = new StringBuilder(200); GetWindowText(w, s, 200);
      if (ids.Contains(pid) && IsWindowVisible(w) && s.ToString().StartsWith("Omni Download Manager")) found = w;
      return found == IntPtr.Zero;
    }, IntPtr.Zero);
    return found;
  }
  /// When the picture changed after `act`, in milliseconds.
  static List<double> Changes(Rectangle r, int ms, Action act) {
    var seen = new List<double>();
    long last = Hash(r);
    var clock = Stopwatch.StartNew();
    act();
    while (clock.ElapsedMilliseconds < ms) {
      long h = Hash(r);
      if (h != last) { seen.Add(clock.Elapsed.TotalMilliseconds); last = h; }
    }
    return seen;
  }
  static string Sum(List<double> v) {
    if (v.Count == 0) return "never";
    v.Sort();
    return string.Format("middle {0:0} ms, worst {1:0} ms ({2}x)", v[v.Count / 2], v[v.Count - 1], v.Count);
  }
  /// What Task Manager shows: private memory in RAM, of the program and everything it started.
  static string Memory() {
    var all = new ManagementObjectSearcher("select ProcessId, ParentProcessId, Name from Win32_Process").Get().Cast<ManagementObject>()
      .Select(o => new { Id = (uint)o["ProcessId"], Parent = (uint)o["ParentProcessId"], Name = (string)o["Name"] }).ToList();
    var ids = new HashSet<uint>(all.Where(p => p.Name == Path.GetFileName(exe)).Select(p => p.Id));
    for (int n = 0; n != ids.Count;) { n = ids.Count; foreach (var p in all) if (ids.Contains(p.Parent)) ids.Add(p.Id); }
    double sum = 0;
    foreach (ManagementObject o in new ManagementObjectSearcher("select IDProcess, WorkingSetPrivate from Win32_PerfRawData_PerfProc_Process").Get())
      if (ids.Contains((uint)o["IDProcess"])) sum += Convert.ToDouble(o["WorkingSetPrivate"]);
    return string.Format("{0:0} MB in {1} processes", sum / 1048576, ids.Count);
  }
  static void Kill() {
    var k = Process.Start(new ProcessStartInfo("taskkill", "/IM " + Path.GetFileName(exe) + " /T /F") { UseShellExecute = false, RedirectStandardError = true, RedirectStandardOutput = true });
    k.WaitForExit();
  }

  static void Main(string[] a) {
    SetProcessDPIAware();
    exe = Path.GetFullPath(a[0]); name = a[2]; shots = a[3];
    Kill();
    Thread.Sleep(1500);
    Directory.CreateDirectory(a[1]);
    var list = Enumerable.Range(0, 300).Select(i => string.Format("{{\"id\":\"x{0}\",\"kind\":\"http\",\"url\":\"https://a.test/{0}\",\"finalUrl\":null,\"fileName\":\"{1}\",\"savePath\":\"C:\\\\x\\\\{0}.zip\",\"dir\":\"C:\\\\x\",\"category\":\"compressed\",\"size\":{2},\"downloaded\":{2},\"status\":\"completed\",\"created\":{3},\"completedAt\":{3},\"segments\":[],\"headers\":{{}}}}",
      i, i % 3 == 1 ? "\u0635\u0648\u0631 \u0627\u0644\u0631\u062d\u0644\u0629 " + i + ".zip" : "file-" + i + ".zip", 1000000 + i * 7777, 1000000000000 + i * 60000L));
    File.WriteAllText(Path.Combine(a[1], "downloads.json"), "[" + string.Join(",", list) + "]");
    File.WriteAllText(Path.Combine(a[1], "settings.json"), "{\"downloadRoot\":\"C:\\\\x\",\"theme\":\"" + (a.Length > 4 ? a[4] : "light") + "\",\"autoCheckUpdates\":false}");
    var clock = Stopwatch.StartNew();
    Process.Start(new ProcessStartInfo(exe) { UseShellExecute = false });
    while (Window() == IntPtr.Zero && clock.ElapsedMilliseconds < 30000) Thread.Sleep(10);
    IntPtr w = Window();
    Console.WriteLine("\n==== " + name);
    if (w == IntPtr.Zero) { Console.WriteLine(" no window"); Shot("missing"); Kill(); return; }
    Console.WriteLine(" window after " + clock.ElapsedMilliseconds + " ms");
    Thread.Sleep(4000);
    MoveWindow(w, 0, 0, W, H, true);
    Thread.Sleep(1500);
    Click(W / 2, H - 14); // the status bar: nothing to press there
    Thread.Sleep(600);
    // the first start of 1.x offers the media engine: Esc closes it
    keybd(0x1B);
    Thread.Sleep(1200);
    Shot("active");
    foreach (var at in new[] { new Point(230, 20), new Point(60, H - 60), new Point(W - 80, 60) })
      using (var b = Grab(new Rectangle(at.X, at.Y, 1, 1))) Console.WriteLine(" background at " + at + ": " + b.GetPixel(0, 0));
    if (a.Length > 5) { Kill(); return; } // only the picture was wanted
    Console.WriteLine(" memory with the window: " + Memory());

    var rows = new Rectangle(300, 330, 260, 110);
    var hover = new List<double>();
    for (int i = 0; i < 12; i++) {
      Move(420, 80); Thread.Sleep(350);
      int y = 350 + i % 2 * 60;
      var c = Changes(rows, 250, () => Move(420, y));
      if (c.Count > 0) hover.Add(c[0]);
    }
    Console.WriteLine(" hover colour begins: " + Sum(hover));
    Shot("hover");

    var first = new List<double>(); var last = new List<double>(); var frames = new List<double>();
    Move(420, 380); Thread.Sleep(400);
    for (int i = 0; i < 12; i++) {
      int down = i < 8 ? -120 : 120;
      var c = Changes(rows, 500, () => mouse_event(0x800, 0, 0, down, UIntPtr.Zero));
      if (c.Count > 0) { first.Add(c[0]); last.Add(c[c.Count - 1]); frames.Add(c.Count); }
      Thread.Sleep(100);
    }
    Console.WriteLine(" one wheel step, list begins to move: " + Sum(first));
    Console.WriteLine(" one wheel step, list stands still again: " + Sum(last));
    var many = Changes(rows, 1500, () => new Thread(() => { for (int i = 0; i < 45; i++) { mouse_event(0x800, 0, 0, -120, UIntPtr.Zero); Thread.Sleep(30); } }).Start());
    var gaps = many.Skip(1).Zip(many, (x, y) => x - y).ToList();
    Console.WriteLine(" 45 wheel steps: " + many.Count + " pictures in 1.5 s, time between two: " + Sum(gaps));
    Shot("scrolled");

    Move(W - 200, 60); Thread.Sleep(300);
    foreach (int wait in new[] { 0, 1200 }) {
      Move(W - 32, 18); Thread.Sleep(wait == 0 ? 150 : wait);
      using (var b = Grab(new Rectangle(W - 45, 10, 1, 1))) Console.WriteLine(" close button after " + (wait + 150) + " ms: " + b.GetPixel(0, 0));
    }
    Shot("close");
    Move(420, 380);
    Thread.Sleep(3000);
    Console.WriteLine(" memory after scrolling: " + Memory());
    PostMessage(w, 0x10, IntPtr.Zero, IntPtr.Zero);
    Thread.Sleep(6000);
    Console.WriteLine(" memory in the tray: " + Memory());
    Kill();
  }
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  static void keybd(byte k) { keybd_event(k, 0, 0, UIntPtr.Zero); keybd_event(k, 0, 2, UIntPtr.Zero); }
}
