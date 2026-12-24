// How fast a version of ODM answers a real mouse on a real screen, and how much memory it takes.
//   compare.exe <ODM.exe> <its data folder> <name> <pictures folder>
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net;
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
    File.WriteAllText(Path.Combine(a[1], "settings.json"), "{\"downloadRoot\":\"C:\\\\x\",\"theme\":\"" + (a.Length > 4 ? a[4] : "light") + "\",\"autoCheckUpdates\":false" + (name == "delete" ? ",\"confirmNew\":false" : "") + "}");
    if (name == "tour" || name == "delete") File.Delete(Path.Combine(a[1], "view.json")); // it offers the media engine again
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
    keybd((byte)(name == "tour" || name == "delete" ? 0x0D : 0x1B));
    Thread.Sleep(1200);
    Shot("active");
    foreach (var at in new[] { new Point(230, 20), new Point(60, H - 60), new Point(W - 80, 60) })
      using (var b = Grab(new Rectangle(at.X, at.Y, 1, 1))) Console.WriteLine(" background at " + at + ": " + b.GetPixel(0, 0));
    if (name == "delete") { Deleting(a[1]); Kill(); return; }
    if (name == "tour") { Tour(w, a[5], a[1]); Kill(); return; }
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

  // ---------- every window of the version without web pages, and one real download asked for by "the browser" ----------
  const string Token = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out Box b);
  struct Box { public int L, T, R, B; }

  static string Ask(string route, string body) {
    var r = (HttpWebRequest)WebRequest.Create("http://127.0.0.1:6812/api/" + route);
    r.Method = "POST"; r.ContentType = "application/json"; r.Timeout = 90000;
    r.Headers.Add("Origin", "chrome-extension://abcdefghijklmnopabcdefghijklmnop");
    r.Headers.Add("X-ODM-Token", Token);
    using (var to = new StreamWriter(r.GetRequestStream())) to.Write(body);
    try { using (var from = new StreamReader(r.GetResponse().GetResponseStream())) return from.ReadToEnd(); }
    catch (WebException e) { return e.Response == null ? e.Message : new StreamReader(e.Response.GetResponseStream()).ReadToEnd(); }
  }
  /// Waits for the window with this title (a part of it) of the app.
  static Box Named(string title, int seconds) {
    var ids = new HashSet<uint>(Process.GetProcessesByName(Path.GetFileNameWithoutExtension(exe)).Select(p => (uint)p.Id));
    var b = new Box();
    for (int i = 0; i < seconds * 5 && b.R == 0; i++, Thread.Sleep(200))
      EnumWindows((w, _) => {
        uint pid; GetWindowThreadProcessId(w, out pid);
        var s = new StringBuilder(300); GetWindowText(w, s, 300);
        if (ids.Contains(pid) && IsWindowVisible(w) && s.ToString().Contains(title)) GetWindowRect(w, out b);
        return b.R == 0;
      }, IntPtr.Zero);
    Console.WriteLine(" window \"" + title + "\": " + (b.R == 0 ? "MISSING" : (b.R - b.L) + " x " + (b.B - b.T)));
    Thread.Sleep(700);
    return b;
  }
  static string Sha(string file) {
    using (var f = File.OpenRead(file)) using (var h = System.Security.Cryptography.SHA256.Create()) return BitConverter.ToString(h.ComputeHash(f));
  }

  static void Tour(IntPtr main, string original, string data) {
    var right = W - 8;
    Click(right - 48, 146); Thread.Sleep(1500); Shot("cards");
    Console.WriteLine(" memory with cards: " + Memory());
    Click(486, 65); Thread.Sleep(900);
    foreach (var tab in Enumerable.Range(0, 7)) { Click(150, 118 + 36 * tab); Thread.Sleep(900); Shot("options" + tab); }
    keybd(0x1B); Thread.Sleep(400);
    Click(430, 65); Thread.Sleep(900); Shot("schedule"); keybd(0x1B); Thread.Sleep(400);
    Click(68, 65); Thread.Sleep(900); Shot("add"); keybd(0x1B); Thread.Sleep(400);

    Console.WriteLine(" before it is allowed: " + Ask("download", "{\"url\":\"https://example.com/a.zip\"}"));
    Console.WriteLine(" pair: " + Ask("pair", "{\"token\":\"" + Token + "\",\"browser\":\"Google Chrome\"}"));
    var b = Named("Connect a browser", 10); Shot("pair");
    Click(b.R - 8 - 20 - 112 - 8 - 56, b.B - 8 - 30); Thread.Sleep(800);
    Console.WriteLine(" pair again: " + Ask("pair", "{\"token\":\"" + Token + "\",\"browser\":\"Google Chrome\"}"));

    var url = "https://github.com/omarchereef/omni-download-manager/releases/latest/download/ODM-Setup-x64.exe";
    Console.WriteLine(" download: " + Ask("download", "{\"url\":\"" + url + "\"}"));
    Named("Download file info", 20); Shot("info");
    keybd(0x0D); Thread.Sleep(500); Named("ODM-Setup", 10); Shot("progress");
    Named("Download complete", 90); Shot("complete");
    var got = Directory.Exists("C:\\x") ? Directory.GetFiles("C:\\x", "ODM-Setup*.exe", SearchOption.AllDirectories).FirstOrDefault() : null;
    Console.WriteLine(" file: " + (got == null ? "MISSING" : got + (Sha(got) == Sha(original) ? ", the same as the original" : ", DIFFERENT")));

    var tools = Path.Combine(data, "tools");
    for (int i = 0; i < 90 && !(Directory.Exists(tools) && Directory.GetFiles(tools, "*.exe", SearchOption.AllDirectories).Length >= 3); i++) Thread.Sleep(2000);
    Console.WriteLine(" media engine: " + (Directory.Exists(tools) ? string.Join(", ", Directory.GetFiles(tools, "*.exe", SearchOption.AllDirectories).Select(Path.GetFileName)) : "MISSING"));
    Thread.Sleep(3000); Shot("engine");
    foreach (var page in new[] { "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "https://vimeo.com/1084537", "https://archive.org/details/BigBuckBunny_124" }) {
      var r = Ask("probe", "{\"pageUrl\":\"" + page + "\"}");
      Console.WriteLine(" qualities of " + page + ": " + r.Substring(0, Math.Min(400, r.Length)));
    }
    Console.WriteLine(" memory at the end: " + Memory());
  }

  // ---------- deleting: finished, running, stopped, and videos ----------
  static void Pair() {
    Ask("pair", "{\"token\":\"" + Token + "\",\"browser\":\"Google Chrome\"}");
    var b = Named("Connect a browser", 10);
    Click(b.R - 8 - 20 - 112 - 8 - 56, b.B - 8 - 30); Thread.Sleep(800);
  }
  static int Listed(string data) {
    Thread.Sleep(900);
    return System.Text.RegularExpressions.Regex.Matches(File.ReadAllText(Path.Combine(data, "downloads.json")), "\"created\"").Count;
  }
  /// The memory of ODM and of every program it started.
  static string Parts() {
    var all = new ManagementObjectSearcher("select ProcessId, ParentProcessId, Name from Win32_Process").Get().Cast<ManagementObject>()
      .Select(o => new { Id = (uint)o["ProcessId"], Parent = (uint)o["ParentProcessId"], Name = (string)o["Name"] }).ToList();
    var ids = new HashSet<uint>(all.Where(p => p.Name == Path.GetFileName(exe)).Select(p => p.Id));
    for (int n = 0; n != ids.Count;) { n = ids.Count; foreach (var p in all) if (ids.Contains(p.Parent)) ids.Add(p.Id); }
    var one = new List<string>();
    foreach (ManagementObject o in new ManagementObjectSearcher("select Name, IDProcess, WorkingSetPrivate from Win32_PerfRawData_PerfProc_Process").Get())
      if (ids.Contains((uint)o["IDProcess"])) one.Add(string.Format("{0} {1:0} MB", o["Name"], Convert.ToDouble(o["WorkingSetPrivate"]) / 1048576));
    return string.Join(", ", one);
  }
  static void Deleting(string data) {
    var tools = Path.Combine(data, "tools");
    for (int i = 0; i < 60 && !(Directory.Exists(tools) && Directory.GetFiles(tools, "*.exe").Length >= 4); i++) Thread.Sleep(2000);
    Thread.Sleep(3000); keybd(0x1B); Thread.Sleep(500);
    Pair();
    Console.WriteLine(" memory before: " + Parts());
    var plain = "{\"url\":\"http://127.0.0.1:8099/N.mp4\",\"fileName\":\"N.mp4\"}";
    var video = "{\"url\":\"http://127.0.0.1:8099/pageN.html\",\"pageUrl\":\"http://127.0.0.1:8099/pageN.html\",\"title\":\"Clip N\",\"ext\":\"mp4\",\"formatId\":\"best\",\"kind\":\"video\"}";
    int step = 0;
    foreach (var how in new[] { "plain", "plain, cancelled first", "video", "video, cancelled first", "video", "finished with its file", "finished with its file", "plain", "video", "finished" }) {
      step++;
      int start = Listed(data);
      bool finished = how.StartsWith("finished");
      if (!finished) {
        var isVideo = how.StartsWith("video");
        Ask(isVideo ? "media-download" : "download", (isVideo ? video : plain).Replace("N", step.ToString()));
        if (step == 3) for (int i = 0; i < 6; i++) { Thread.Sleep(700); Console.WriteLine(" memory while a video downloads: " + Parts()); }
        Thread.Sleep(isVideo ? 7000 : 2500);
      }
      Shot(step + "a");
      if (how.Contains("cancelled")) { var b = Named("" + step + ".mp4", 3); if (b.R == 0) b = Named("Clip " + step, 3); Click(b.R - 8 - 20 - 56, b.B - 8 - 30); Thread.Sleep(900); }
      int added = Listed(data);
      // the free part of the first row, then Delete in the row of commands, then the answer
      if (how == "finished with its file") Directory.CreateDirectory("C:\\x");
      Click(W - 60, 200); Thread.Sleep(300); Click(300, H - 100); Thread.Sleep(200);
      Click(W - 60, 243); Thread.Sleep(400); Click(288, 65); Thread.Sleep(700); Shot(step + "b");
      Click(560, 418); Thread.Sleep(500); Shot(step + "c");
      Thread.Sleep(1500);
      int left = Listed(data);
      if (left != added - 1) { Environment.ExitCode = 1; Console.Write(" NOT DELETED"); }
      Console.WriteLine(" " + step + " " + how + ": " + start + ", with the new one " + added + ", after deleting " + left + "; answers: " + Ask("status", "{}"));
      Shot(step + "d");
      if (step == 3) Console.WriteLine(" memory once it is deleted: " + Parts());
    }
    Thread.Sleep(4000);
    Console.WriteLine(" memory after: " + Parts());
    if (File.Exists(Path.Combine(data, "crash.txt"))) Console.WriteLine(File.ReadAllText(Path.Combine(data, "crash.txt")));
  }
}
