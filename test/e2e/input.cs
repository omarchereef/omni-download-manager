// Real mouse input and real screen colours, for speed.js.
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Threading;

static class Input {
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, int data, UIntPtr extra);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr w);
  [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
  static long Now() { return DateTimeOffset.UtcNow.ToUnixTimeMilliseconds(); }
  static void Move(int x, int y) { SetCursorPos(x, y); mouse_event(1, 1, 0, 0, UIntPtr.Zero); mouse_event(1, -1, 0, 0, UIntPtr.Zero); }

  static void Main(string[] a) {
    SetProcessDPIAware();
    int x = int.Parse(a[1]), y = int.Parse(a[2]);
    if (a[0] == "hover") { // come from the left like a hand would, stay, and watch one point: x y watchX watchY
      int wx = int.Parse(a[3]), wy = int.Parse(a[4]);
      IntPtr dc = GetDC(IntPtr.Zero);
      for (int i = 12; i > 0; i--) { Move(x - i * 12, y + i * 6); Thread.Sleep(8); }
      Move(x, y);
      long t = Now(); uint last = 0xffffffff;
      Console.WriteLine("at " + t);
      while (Now() - t < 1500) {
        uint c = GetPixel(dc, wx, wy);
        if (c != last) { Console.WriteLine((Now() - t) + " " + (c & 255) + "," + (c >> 8 & 255) + "," + (c >> 16 & 255)); last = c; }
        Thread.Sleep(4);
      }
    } else if (a[0] == "wheel") {
      Move(x, y); Thread.Sleep(400);
      Console.WriteLine("at " + Now());
      for (int i = 0; i < 12; i++) { mouse_event(0x800, 0, 0, -120, UIntPtr.Zero); Thread.Sleep(30); }
    } else if (a[0] == "click") {
      Move(x, y); Thread.Sleep(50);
      mouse_event(2, 0, 0, 0, UIntPtr.Zero); mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    } else if (a[0] == "shot") {
      var b = new Bitmap(1024, 768, PixelFormat.Format24bppRgb);
      using (var g = Graphics.FromImage(b)) g.CopyFromScreen(0, 0, 0, 0, b.Size);
      b.Save(a[3]);
    }
  }
}
