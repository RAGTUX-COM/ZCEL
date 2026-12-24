// The scenes of make-metafiles.ps1, drawn through GDI into metafiles and
// played by GDI into bitmaps. Everything drawn is made up here: lines,
// shapes, computed bitmaps and words in Arial, Times New Roman and
// Courier New.
using System;
using System.Text;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;

namespace ZcelOracle {
public static class Metafiles {
    public const int W = 480, H = 360;

    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct PT { public int X, Y; public PT(int x, int y) { X = x; Y = y; } }
    [StructLayout(LayoutKind.Sequential)] public struct XFORM { public float A, B, C, D, E, F; }
    [StructLayout(LayoutKind.Sequential)] public struct LOGBRUSH { public uint Style; public uint Color; public IntPtr Hatch; }
    [StructLayout(LayoutKind.Sequential)] public struct TRIVERTEX { public int X, Y; public ushort R, G, B, A; }
    [StructLayout(LayoutKind.Sequential)] public struct GRECT { public uint A, B; }
    [StructLayout(LayoutKind.Sequential)] public struct GTRI { public uint A, B, C; }

    const string G = "gdi32.dll", M = "msimg32.dll", U = "user32.dll";
    [DllImport(U)] static extern IntPtr GetDC(IntPtr w);
    [DllImport(U)] static extern int ReleaseDC(IntPtr w, IntPtr dc);
    [DllImport(U)] static extern int FillRect(IntPtr dc, ref RECT r, IntPtr b);
    [DllImport(U)] static extern bool InvertRect(IntPtr dc, ref RECT r);
    [DllImport(G)] static extern int GetDeviceCaps(IntPtr dc, int i);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern IntPtr CreateEnhMetaFileW(IntPtr dc, string f, ref RECT r, string d);
    [DllImport(G)] static extern IntPtr CloseEnhMetaFile(IntPtr dc);
    [DllImport(G)] static extern uint GetEnhMetaFileBits(IntPtr e, uint n, byte[] b);
    [DllImport(G)] static extern IntPtr SetEnhMetaFileBits(uint n, byte[] b);
    [DllImport(G)] static extern bool PlayEnhMetaFile(IntPtr dc, IntPtr e, ref RECT r);
    [DllImport(G)] static extern bool DeleteEnhMetaFile(IntPtr e);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern IntPtr CreateMetaFileW(string f);
    [DllImport(G)] static extern IntPtr CloseMetaFile(IntPtr dc);
    [DllImport(G)] static extern uint GetMetaFileBitsEx(IntPtr m, uint n, byte[] b);
    [DllImport(G)] static extern IntPtr SetMetaFileBitsEx(uint n, byte[] b);
    [DllImport(G)] static extern bool PlayMetaFile(IntPtr dc, IntPtr m);
    [DllImport(G)] static extern bool DeleteMetaFile(IntPtr m);
    [DllImport(G)] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
    [DllImport(G)] static extern bool DeleteObject(IntPtr o);
    [DllImport(G)] static extern IntPtr GetStockObject(int i);
    [DllImport(G)] static extern IntPtr CreatePen(int s, int w, uint c);
    [DllImport(G)] static extern IntPtr ExtCreatePen(uint s, uint w, ref LOGBRUSH b, uint n, uint[] d);
    [DllImport(G)] static extern IntPtr CreateSolidBrush(uint c);
    [DllImport(G)] static extern IntPtr CreateHatchBrush(int h, uint c);
    [DllImport(G)] static extern IntPtr CreateDIBPatternBrushPt(byte[] dib, uint usage);
    [DllImport(G)] static extern bool MoveToEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern bool LineTo(IntPtr dc, int x, int y);
    [DllImport(G)] static extern bool Rectangle(IntPtr dc, int l, int t, int r, int b);
    [DllImport(G)] static extern bool RoundRect(IntPtr dc, int l, int t, int r, int b, int w, int h);
    [DllImport(G)] static extern bool Ellipse(IntPtr dc, int l, int t, int r, int b);
    [DllImport(G)] static extern bool Arc(IntPtr dc, int l, int t, int r, int b, int x1, int y1, int x2, int y2);
    [DllImport(G)] static extern bool ArcTo(IntPtr dc, int l, int t, int r, int b, int x1, int y1, int x2, int y2);
    [DllImport(G)] static extern bool Pie(IntPtr dc, int l, int t, int r, int b, int x1, int y1, int x2, int y2);
    [DllImport(G)] static extern bool Chord(IntPtr dc, int l, int t, int r, int b, int x1, int y1, int x2, int y2);
    [DllImport(G)] static extern bool AngleArc(IntPtr dc, int x, int y, uint r, float a, float s);
    [DllImport(G)] static extern int SetArcDirection(IntPtr dc, int d);
    [DllImport(G)] static extern bool Polygon(IntPtr dc, PT[] p, int n);
    [DllImport(G)] static extern bool Polyline(IntPtr dc, PT[] p, int n);
    [DllImport(G)] static extern bool PolylineTo(IntPtr dc, PT[] p, uint n);
    [DllImport(G)] static extern bool PolyPolygon(IntPtr dc, PT[] p, int[] c, int n);
    [DllImport(G)] static extern bool PolyBezier(IntPtr dc, PT[] p, uint n);
    [DllImport(G)] static extern bool PolyBezierTo(IntPtr dc, PT[] p, uint n);
    [DllImport(G)] static extern int SetPolyFillMode(IntPtr dc, int m);
    [DllImport(G)] static extern int SetROP2(IntPtr dc, int m);
    [DllImport(G)] static extern int SetBkMode(IntPtr dc, int m);
    [DllImport(G)] static extern uint SetBkColor(IntPtr dc, uint c);
    [DllImport(G)] static extern uint SetTextColor(IntPtr dc, uint c);
    [DllImport(G)] static extern uint SetTextAlign(IntPtr dc, uint a);
    [DllImport(G)] static extern int SetTextCharacterExtra(IntPtr dc, int e);
    [DllImport(G)] static extern bool SetTextJustification(IntPtr dc, int e, int n);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern bool ExtTextOutW(IntPtr dc, int x, int y, uint o, ref RECT r, string s, int n, int[] dx);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern bool ExtTextOutW(IntPtr dc, int x, int y, uint o, IntPtr r, string s, int n, int[] dx);
    [DllImport(G, CharSet = CharSet.Ansi)] static extern bool ExtTextOutA(IntPtr dc, int x, int y, uint o, IntPtr r, string s, int n, int[] dx);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern bool TextOutW(IntPtr dc, int x, int y, string s, int n);
    [DllImport(G, CharSet = CharSet.Unicode)] static extern IntPtr CreateFontW(int h, int w, int e, int o, int wt, uint i, uint u, uint s, uint cs, uint op, uint cp, uint q, uint pf, string f);
    [DllImport(G)] static extern int SaveDC(IntPtr dc);
    [DllImport(G)] static extern bool RestoreDC(IntPtr dc, int n);
    [DllImport(G)] static extern int IntersectClipRect(IntPtr dc, int l, int t, int r, int b);
    [DllImport(G)] static extern int ExcludeClipRect(IntPtr dc, int l, int t, int r, int b);
    [DllImport(G)] static extern int OffsetClipRgn(IntPtr dc, int x, int y);
    [DllImport(G)] static extern int SelectClipRgn(IntPtr dc, IntPtr r);
    [DllImport(G)] static extern int ExtSelectClipRgn(IntPtr dc, IntPtr r, int m);
    [DllImport(G)] static extern IntPtr CreateEllipticRgn(int l, int t, int r, int b);
    [DllImport(G)] static extern IntPtr CreateRectRgn(int l, int t, int r, int b);
    [DllImport(G)] static extern bool FillRgn(IntPtr dc, IntPtr r, IntPtr b);
    [DllImport(G)] static extern bool FrameRgn(IntPtr dc, IntPtr r, IntPtr b, int w, int h);
    [DllImport(G)] static extern bool InvertRgn(IntPtr dc, IntPtr r);
    [DllImport(G)] static extern bool BeginPath(IntPtr dc);
    [DllImport(G)] static extern bool EndPath(IntPtr dc);
    [DllImport(G)] static extern bool CloseFigure(IntPtr dc);
    [DllImport(G)] static extern bool StrokePath(IntPtr dc);
    [DllImport(G)] static extern bool FillPath(IntPtr dc);
    [DllImport(G)] static extern bool StrokeAndFillPath(IntPtr dc);
    [DllImport(G)] static extern bool FlattenPath(IntPtr dc);
    [DllImport(G)] static extern bool WidenPath(IntPtr dc);
    [DllImport(G)] static extern bool SelectClipPath(IntPtr dc, int m);
    [DllImport(G)] static extern int SetMapMode(IntPtr dc, int m);
    [DllImport(G)] static extern bool SetWindowOrgEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern bool SetWindowExtEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern bool SetViewportOrgEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern bool SetViewportExtEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern bool ScaleWindowExtEx(IntPtr dc, int a, int b, int c, int d, IntPtr p);
    [DllImport(G)] static extern int SetGraphicsMode(IntPtr dc, int m);
    [DllImport(G)] static extern bool SetWorldTransform(IntPtr dc, ref XFORM x);
    [DllImport(G)] static extern bool ModifyWorldTransform(IntPtr dc, ref XFORM x, int m);
    [DllImport(G)] static extern bool SetMiterLimit(IntPtr dc, float l, IntPtr p);
    [DllImport(G)] static extern int SetStretchBltMode(IntPtr dc, int m);
    [DllImport(G)] static extern bool SetBrushOrgEx(IntPtr dc, int x, int y, IntPtr p);
    [DllImport(G)] static extern uint SetPixel(IntPtr dc, int x, int y, uint c);
    [DllImport(G)] static extern bool PatBlt(IntPtr dc, int x, int y, int w, int h, uint r);
    [DllImport(G)] static extern bool BitBlt(IntPtr dc, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint r);
    [DllImport(G)] static extern bool StretchBlt(IntPtr dc, int x, int y, int w, int h, IntPtr s, int sx, int sy, int sw, int sh, uint r);
    [DllImport(G)] static extern bool PlgBlt(IntPtr dc, PT[] p, IntPtr s, int sx, int sy, int sw, int sh, IntPtr m, int mx, int my);
    [DllImport(G)] static extern int StretchDIBits(IntPtr dc, int x, int y, int w, int h, int sx, int sy, int sw, int sh, byte[] bits, byte[] info, uint usage, uint rop);
    [DllImport(G)] static extern int SetDIBitsToDevice(IntPtr dc, int x, int y, uint w, uint h, int sx, int sy, uint start, uint lines, byte[] bits, byte[] info, uint usage);
    [DllImport(G)] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport(G)] static extern bool DeleteDC(IntPtr dc);
    [DllImport(G)] static extern IntPtr CreateDIBSection(IntPtr dc, byte[] info, uint usage, out IntPtr bits, IntPtr sec, uint off);
    [DllImport(M)] static extern bool GradientFill(IntPtr dc, TRIVERTEX[] v, uint nv, GRECT[] m, uint nm, uint mode);
    [DllImport(M)] static extern bool GradientFill(IntPtr dc, TRIVERTEX[] v, uint nv, GTRI[] m, uint nm, uint mode);
    [DllImport(M)] static extern bool AlphaBlend(IntPtr dc, int x, int y, int w, int h, IntPtr s, int sx, int sy, int sw, int sh, uint f);
    [DllImport(M)] static extern bool TransparentBlt(IntPtr dc, int x, int y, int w, int h, IntPtr s, int sx, int sy, int sw, int sh, uint c);
    [DllImport(G)] static extern bool GdiFlush();

    const uint RED = 0x2030C0, GREEN = 0x40A030, BLUE = 0xC06020, YELLOW = 0x30D0F0, BLACK = 0, GREY = 0x909090, WHITE = 0xFFFFFF;
    const uint COPY = 0x00CC0020, AND = 0x008800C6, PAINT = 0x00EE0086, INVERT = 0x00660046;
    static readonly IntPtr Z = IntPtr.Zero;

    // ---- Help ------------------------------------------------------------

    static void With(IntPtr dc, IntPtr o, Action draw) {
        IntPtr old = SelectObject(dc, o);
        draw();
        SelectObject(dc, old);
        DeleteObject(o);
    }
    static IntPtr Geo(uint style, uint width, uint color, params uint[] dash) {
        LOGBRUSH b = new LOGBRUSH { Style = 0, Color = color };
        return ExtCreatePen(0x10000 | style, width, ref b, (uint)dash.Length, dash.Length == 0 ? null : dash);
    }
    static IntPtr Font(string face, int height, int weight = 400, int tenths = 0, bool italic = false, bool under = false, bool strike = false, int width = 0) {
        return CreateFontW(height, width, tenths, tenths, weight, italic ? 1u : 0, under ? 1u : 0, strike ? 1u : 0, 0, 0, 0, 4, 0, face);
    }
    static PT[] Star(int cx, int cy, int r) {
        PT[] p = new PT[5];
        for (int i = 0; i < 5; i++) {
            double a = -Math.PI / 2 + i * 4 * Math.PI / 5;
            p[i] = new PT((int)Math.Round(cx + r * Math.Cos(a)), (int)Math.Round(cy + r * Math.Sin(a)));
        }
        return p;
    }
    static void Text(IntPtr dc, int x, int y, string s) { ExtTextOutW(dc, x, y, 0, Z, s, s.Length, null); }

    // A bitmap header, with its colours, for `bpp` bits a dot.
    static byte[] Info(int w, int h, int bpp, params uint[] colors) {
        MemoryStream m = new MemoryStream(); BinaryWriter o = new BinaryWriter(m);
        o.Write(40); o.Write(w); o.Write(h); o.Write((short)1); o.Write((short)bpp);
        o.Write(0); o.Write(0); o.Write(3780); o.Write(3780); o.Write(colors.Length); o.Write(0);
        foreach (uint c in colors) o.Write(c);
        return m.ToArray();
    }
    // The dots of a picture of w by h: a ramp across and down with a disc.
    static uint Dot(int x, int y, int w, int h) {
        double dx = x + 0.5 - w / 2.0, dy = y + 0.5 - h / 2.0;
        if (dx * dx + dy * dy < w * h / 9.0) return 0xF0C020;
        return (uint)(x * 255 / (w - 1)) << 16 | (uint)(y * 255 / (h - 1)) << 8 | 0x60;
    }
    static byte[] Bits(int w, int h, int bpp, bool down) {
        int stride = (w * bpp + 31) / 32 * 4;
        byte[] b = new byte[stride * h];
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
            uint c = Dot(x, y, w, h);
            int at = (down ? y : h - 1 - y) * stride;
            byte r = (byte)(c >> 16), g = (byte)(c >> 8), l = (byte)c;
            switch (bpp) {
                case 32: b[at + x * 4] = l; b[at + x * 4 + 1] = g; b[at + x * 4 + 2] = r; b[at + x * 4 + 3] = 255; break;
                case 24: b[at + x * 3] = l; b[at + x * 3 + 1] = g; b[at + x * 3 + 2] = r; break;
                case 16: { int v = (r >> 3) << 10 | (g >> 3) << 5 | l >> 3; b[at + x * 2] = (byte)v; b[at + x * 2 + 1] = (byte)(v >> 8); break; }
                case 8: b[at + x] = (byte)((r / 64) * 4 + g / 64); break;
                case 4: b[at + x / 2] |= (byte)((r / 64 * 4 + g / 64) << (x % 2 == 0 ? 4 : 0)); break;
                case 1: if (r + g > 255) b[at + x / 8] |= (byte)(0x80 >> x % 8); break;
            }
        }
        return b;
    }
    static uint[] Sixteen() {
        uint[] c = new uint[16];
        for (uint i = 0; i < 16; i++) c[i] = (i / 4 * 85) << 16 | (i % 4 * 85) << 8 | 0x60;
        return c;
    }
    // Draws with a memory DC holding a 32-bit picture `dot` gives, blue first.
    static void Memory(int w, int h, Func<int, int, uint> dot, Action<IntPtr> use) {
        IntPtr bits, dc = CreateCompatibleDC(Z);
        IntPtr bmp = CreateDIBSection(dc, Info(w, -h, 32), 0, out bits, Z, 0);
        int[] all = new int[w * h];
        for (int i = 0; i < all.Length; i++) all[i] = unchecked((int)dot(i % w, i / w));
        Marshal.Copy(all, 0, bits, all.Length);
        IntPtr old = SelectObject(dc, bmp);
        use(dc);
        SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc);
    }

    // ---- The scenes --------------------------------------------------------

    static void Lines(IntPtr dc) {
        for (int i = 0; i < 6; i++) {
            int w = new[] { 0, 1, 2, 3, 6, 11 }[i], y = 14 + i * 16;
            With(dc, CreatePen(0, w, i % 2 == 0 ? BLACK : BLUE), () => { MoveToEx(dc, 12, y, Z); LineTo(dc, 150, y); LineTo(dc, 190, y + 14); });
        }
        for (int i = 0; i < 5; i++) {
            int y = 14 + i * 18;
            With(dc, CreatePen(i, 1, RED), () => { MoveToEx(dc, 220, y, Z); LineTo(dc, 450, y); });
        }
        SetBkMode(dc, 1);
        uint[] caps = { 0x000, 0x100, 0x200 }, joins = { 0x0000, 0x1000, 0x2000 };
        for (int i = 0; i < 3; i++) {
            int x = 30 + i * 150;
            With(dc, Geo(caps[i] | joins[i], 14, GREEN), () => Polyline(dc, new[] { new PT(x, 200), new PT(x + 40, 130), new PT(x + 80, 200) }, 3));
            With(dc, Geo(1 | caps[i], 6, BLACK), () => { MoveToEx(dc, x, 230, Z); LineTo(dc, x + 110, 230); });
            With(dc, Geo((uint)(2 + i), 4, BLUE), () => { MoveToEx(dc, x, 250, Z); LineTo(dc, x + 110, 262); });
        }
        With(dc, Geo(7 | 0x200, 5, RED, 20, 10, 5, 10), () => { MoveToEx(dc, 30, 285, Z); LineTo(dc, 440, 285); });
        With(dc, Geo(0x2000, 8, BLACK), () => {
            With(dc, CreateSolidBrush(YELLOW), () => { Rectangle(dc, 30, 305, 130, 345); Polygon(dc, new[] { new PT(160, 345), new PT(220, 300), new PT(280, 345) }, 3); });
        });
        With(dc, CreatePen(6, 9, GREEN), () => { Rectangle(dc, 310, 305, 440, 345); });
    }

    static void Fills(IntPtr dc) {
        SelectObject(dc, GetStockObject(7));
        SetBkColor(dc, YELLOW);
        for (int i = 0; i < 6; i++) {
            int x = 10 + i * 78;
            SetBkMode(dc, i % 2 == 0 ? 2 : 1);
            With(dc, CreateHatchBrush(i, BLUE), () => Rectangle(dc, x, 10, x + 68, 70));
        }
        With(dc, CreateSolidBrush(RED), () => {
            SetPolyFillMode(dc, 1); Polygon(dc, Star(70, 135, 55), 5);
            SetPolyFillMode(dc, 2); Polygon(dc, Star(190, 135, 55), 5);
        });
        PT[] two = { new PT(260, 85), new PT(340, 85), new PT(340, 180), new PT(260, 180), new PT(280, 105), new PT(320, 105), new PT(320, 160), new PT(280, 160) };
        SetPolyFillMode(dc, 1);
        With(dc, CreateSolidBrush(GREEN), () => PolyPolygon(dc, two, new[] { 4, 4 }, 2));
        byte[] info = Info(8, 8, 24), bits = Bits(8, 8, 24, false), dib = new byte[info.Length + bits.Length];
        info.CopyTo(dib, 0); bits.CopyTo(dib, info.Length);
        With(dc, CreateDIBPatternBrushPt(dib, 0), () => Rectangle(dc, 360, 85, 460, 180));
        SelectObject(dc, GetStockObject(8));
        With(dc, CreateSolidBrush(BLUE), () => { Rectangle(dc, 10, 200, 100, 280); Ellipse(dc, 110, 200, 200, 280); RoundRect(dc, 210, 200, 330, 280, 40, 30); });
        SelectObject(dc, GetStockObject(7));
        SelectObject(dc, GetStockObject(5));
        Rectangle(dc, 340, 200, 460, 280);
        RECT r = new RECT { L = 10, T = 290, R = 240, B = 350 };
        IntPtr b = CreateSolidBrush(GREY); FillRect(dc, ref r, b); DeleteObject(b);
        With(dc, CreateHatchBrush(4, RED), () => PatBlt(dc, 250, 290, 210, 60, 0x00F00021));
    }

    static void Curves(IntPtr dc) {
        With(dc, CreatePen(0, 3, BLACK), () => {
            With(dc, CreateSolidBrush(YELLOW), () => {
                Ellipse(dc, 10, 10, 150, 90);
                Pie(dc, 160, 10, 300, 110, 300, 60, 200, 10);
                Chord(dc, 310, 10, 450, 110, 320, 100, 440, 20);
                RoundRect(dc, 10, 110, 150, 190, 50, 50);
            });
            Arc(dc, 160, 110, 300, 210, 160, 160, 300, 170);
            SetArcDirection(dc, 2);
            Arc(dc, 310, 110, 450, 210, 310, 160, 450, 170);
            SetArcDirection(dc, 1);
        });
        With(dc, CreatePen(0, 2, RED), () => {
            PolyBezier(dc, new[] { new PT(10, 280), new PT(60, 180), new PT(110, 380), new PT(160, 280), new PT(210, 180), new PT(260, 380), new PT(300, 260) }, 7);
            MoveToEx(dc, 320, 240, Z); ArcTo(dc, 340, 230, 440, 290, 340, 260, 440, 260);
            LineTo(dc, 460, 330);
            MoveToEx(dc, 330, 320, Z); AngleArc(dc, 380, 320, 28, 30, 270);
        });
        With(dc, CreatePen(0, 1, BLUE), () => {
            MoveToEx(dc, 10, 340, Z);
            PolylineTo(dc, new[] { new PT(60, 310), new PT(110, 350), new PT(160, 310), new PT(210, 350) }, 4);
            PolyBezierTo(dc, new[] { new PT(240, 320), new PT(270, 320), new PT(300, 350) }, 3);
        });
    }

    static void Paths(IntPtr dc) {
        With(dc, Geo(0, 5, BLACK), () => With(dc, CreateSolidBrush(GREEN), () => {
            BeginPath(dc);
            MoveToEx(dc, 20, 100, Z); PolyBezierTo(dc, new[] { new PT(20, 20), new PT(140, 20), new PT(140, 100) }, 3); LineTo(dc, 80, 150); CloseFigure(dc);
            Ellipse(dc, 60, 60, 100, 100);
            EndPath(dc); SetPolyFillMode(dc, 1); StrokeAndFillPath(dc);
            BeginPath(dc); Rectangle(dc, 170, 20, 290, 140); Rectangle(dc, 200, 50, 260, 110); EndPath(dc); FillPath(dc);
            BeginPath(dc); MoveToEx(dc, 320, 30, Z); LineTo(dc, 450, 60); LineTo(dc, 330, 130); EndPath(dc); StrokePath(dc);
        }));
        SaveDC(dc);
        BeginPath(dc); Polygon(dc, Star(110, 260, 95), 5); EndPath(dc);
        SetPolyFillMode(dc, 2); SelectClipPath(dc, 5);
        for (int i = 0; i < 24; i++) { int y = 160 + i * 9; With(dc, CreatePen(0, 5, i % 2 == 0 ? RED : BLUE), () => { MoveToEx(dc, 5, y, Z); LineTo(dc, 220, y + 20); }); }
        RestoreDC(dc, -1);
        With(dc, Geo(0x1000, 30, 0), () => {
            BeginPath(dc); MoveToEx(dc, 260, 330, Z); LineTo(dc, 340, 190); LineTo(dc, 420, 330); EndPath(dc); WidenPath(dc);
        });
        SetPolyFillMode(dc, 2);
        With(dc, CreateSolidBrush(BLUE), () => FillPath(dc));
        SetBkMode(dc, 1);
        With(dc, Font("Arial", -60, 700), () => { BeginPath(dc); Text(dc, 230, 150, "Path"); EndPath(dc); });
        With(dc, CreatePen(0, 1, RED), () => StrokePath(dc));
    }

    static void Clips(IntPtr dc) {
        Action<uint> field = c => { IntPtr b = CreateSolidBrush(c); RECT r = new RECT { L = 0, T = 0, R = W, B = H }; FillRect(dc, ref r, b); DeleteObject(b); };
        SaveDC(dc); IntersectClipRect(dc, 10, 10, 150, 110); ExcludeClipRect(dc, 50, 40, 110, 80); field(RED); RestoreDC(dc, -1);
        IntPtr e = CreateEllipticRgn(170, 10, 310, 110), q = CreateRectRgn(240, 60, 330, 130);
        SaveDC(dc); SelectClipRgn(dc, e); field(GREEN); RestoreDC(dc, -1);
        for (int m = 1; m <= 4; m++) {
            int x = m == 1 ? 160 : m == 2 ? -160 : m == 3 ? -5 : 155, y = m == 1 ? 0 : 130;
            SaveDC(dc);
            IntPtr a = CreateEllipticRgn(170 + x, 10 + y, 270 + x, 90 + y), b = CreateRectRgn(220 + x, 50 + y, 300 + x, 110 + y);
            SelectClipRgn(dc, a); ExtSelectClipRgn(dc, b, m); field(BLUE);
            RestoreDC(dc, -1); DeleteObject(a); DeleteObject(b);
        }
        DeleteObject(e); DeleteObject(q);
        SaveDC(dc); IntersectClipRect(dc, 20, 260, 120, 340); OffsetClipRgn(dc, 40, 5); field(GREY); RestoreDC(dc, -1);
        SaveDC(dc); SaveDC(dc); IntersectClipRect(dc, 200, 260, 260, 340); SaveDC(dc); IntersectClipRect(dc, 220, 280, 300, 360);
        field(YELLOW); RestoreDC(dc, 1); With(dc, CreateSolidBrush(RED), () => Rectangle(dc, 290, 270, 340, 340));
        IntPtr g = CreateEllipticRgn(360, 260, 460, 345), k = CreateSolidBrush(GREEN);
        // Excel leaves out what FillRgn fills, so it is not asked to.
        SelectClipRgn(dc, g); RECT r = new RECT { L = 0, T = 0, R = W, B = H }; FillRect(dc, ref r, k); SelectClipRgn(dc, Z);
        DeleteObject(k); k = CreateSolidBrush(BLACK); FrameRgn(dc, g, k, 5, 5); DeleteObject(k); DeleteObject(g);
    }

    static void Mapping(IntPtr dc) {
        SaveDC(dc);
        SetMapMode(dc, 8); SetWindowOrgEx(dc, -1000, -1000, Z); SetWindowExtEx(dc, 2000, 2000, Z); SetViewportOrgEx(dc, 10, 10, Z); SetViewportExtEx(dc, 200, 100, Z);
        With(dc, CreatePen(0, 100, BLUE), () => { Rectangle(dc, -1000, -1000, 1000, 1000); MoveToEx(dc, -900, 900, Z); LineTo(dc, 900, -900); });
        ScaleWindowExtEx(dc, 2, 1, 2, 1, Z);
        With(dc, CreateSolidBrush(RED), () => Ellipse(dc, 0, 0, 1000, 1000));
        RestoreDC(dc, -1); SaveDC(dc);
        SetMapMode(dc, 7); SetWindowExtEx(dc, 100, 100, Z); SetViewportExtEx(dc, 200, -100, Z); SetViewportOrgEx(dc, 330, 110, Z);
        With(dc, CreatePen(0, 4, GREEN), () => { Ellipse(dc, -40, 0, 40, 80); MoveToEx(dc, 0, 0, Z); LineTo(dc, 60, 90); });
        RestoreDC(dc, -1); SaveDC(dc);
        SetGraphicsMode(dc, 2);
        for (int i = 0; i < 6; i++) {
            double a = i * Math.PI / 6;
            XFORM m = new XFORM { A = (float)Math.Cos(a), B = (float)Math.Sin(a), C = -(float)Math.Sin(a), D = (float)Math.Cos(a), E = 110, F = 240 };
            SetWorldTransform(dc, ref m);
            With(dc, CreatePen(0, 2, i % 2 == 0 ? RED : BLUE), () => { SelectObject(dc, GetStockObject(5)); Rectangle(dc, -90, -20, 90, 20); });
        }
        XFORM s = new XFORM { A = 1, B = 0, C = 0.5f, D = 1, E = 230, F = 170 };
        SetWorldTransform(dc, ref s);
        With(dc, CreateSolidBrush(YELLOW), () => Rectangle(dc, 0, 0, 100, 80));
        s = new XFORM { A = 2, B = 0, C = 0, D = 0.5f, E = 0, F = 0 };
        ModifyWorldTransform(dc, ref s, 2);
        With(dc, CreateHatchBrush(3, BLACK), () => Ellipse(dc, 0, 200, 100, 330));
        ModifyWorldTransform(dc, ref s, 1);
        RestoreDC(dc, -1);
        SetMapMode(dc, 4);
        With(dc, CreatePen(0, 10, GREEN), () => { MoveToEx(dc, 1000, -900, Z); LineTo(dc, 1240, -700); });
    }

    static void Words(IntPtr dc) {
        SetBkMode(dc, 1);
        int y = 8;
        foreach (int h in new[] { -11, -13, -16, -24, 32 }) { With(dc, Font("Arial", h), () => Text(dc, 10, y, "Quarterly sales 1,234.50")); y += Math.Abs(h) + 8; }
        With(dc, Font("Times New Roman", -20, 700), () => Text(dc, 10, 146, "Bold Times"));
        With(dc, Font("Times New Roman", -20, 400, 0, true), () => Text(dc, 130, 146, "Italic Times"));
        With(dc, Font("Courier New", -18), () => Text(dc, 260, 146, "Courier 0123"));
        With(dc, Font("Arial", -18, 400, 0, false, true), () => Text(dc, 10, 176, "Underlined"));
        With(dc, Font("Arial", -18, 400, 0, false, false, true), () => Text(dc, 120, 176, "Struck out"));
        With(dc, Font("Arial", -18, 400, 0, false, false, false, 14), () => Text(dc, 230, 176, "Wide letters"));
        SetTextColor(dc, RED);
        With(dc, Font("Arial", -16), () => {
            string s = "Spaced"; ExtTextOutW(dc, 10, 206, 0, Z, s, s.Length, new[] { 20, 25, 20, 25, 20, 25 });
            SetTextCharacterExtra(dc, 4); Text(dc, 170, 206, "Extra space"); SetTextCharacterExtra(dc, 0);
        });
        SetTextColor(dc, BLACK);
        for (int i = 0; i < 8; i++) With(dc, Font("Arial", -13, 400, i * 450), () => Text(dc, 400, 270, "   turned " + i * 45));
        With(dc, CreatePen(0, 1, GREY), () => { MoveToEx(dc, 160, 235, Z); LineTo(dc, 160, 350); MoveToEx(dc, 10, 330, Z); LineTo(dc, 300, 330); });
        With(dc, Font("Arial", -16), () => {
            SetTextAlign(dc, 0); Text(dc, 160, 236, "Left");
            SetTextAlign(dc, 6); Text(dc, 160, 256, "Centred words");
            SetTextAlign(dc, 2); Text(dc, 160, 276, "Right words");
            SetTextAlign(dc, 24); Text(dc, 20, 330, "Base gy");
            SetTextAlign(dc, 8); Text(dc, 90, 330, "Foot gy");
            SetTextAlign(dc, 0); Text(dc, 170, 330, "Top gy");
            SetBkMode(dc, 2); SetBkColor(dc, YELLOW); Text(dc, 170, 296, "On yellow");
            RECT r = new RECT { L = 250, T = 236, R = 310, B = 262 };
            SetBkColor(dc, GREEN); ExtTextOutW(dc, 240, 240, 6, ref r, "Cut to a box", 12, null);
        });
        SetBkMode(dc, 1); SetTextAlign(dc, 1); MoveToEx(dc, 230, 60, Z);
        With(dc, Font("Arial", -14), () => { Text(dc, 0, 0, "One "); Text(dc, 0, 0, "after "); Text(dc, 0, 0, "another"); });
        SetTextAlign(dc, 0);
        With(dc, Font("Arial", -20), () => Text(dc, 340, 10, "\u00C4\u00F1\u0416\u03A9 \u20AC\u00BD"));
    }

    static void White(IntPtr dc) { SelectObject(dc, GetStockObject(0)); PatBlt(dc, 0, 0, W, H, 0x00F00021); }

    // On white, since Excel turns the bare page round into grey.
    static void Pictures(IntPtr dc) {
        White(dc);
        int[] bpp = { 32, 24, 16, 8, 4, 1 };
        for (int i = 0; i < 6; i++) {
            uint[] c = bpp[i] == 1 ? new uint[] { 0x204080, 0xFFE0A0 } : bpp[i] <= 8 ? Sixteen() : new uint[0];
            StretchDIBits(dc, 10 + i * 78, 10, 64, 48, 0, 0, 16, 12, Bits(16, 12, bpp[i], false), Info(16, 12, bpp[i], c), 0, COPY);
        }
        StretchDIBits(dc, 10, 70, 64, 48, 0, 0, 16, 12, Bits(16, 12, 24, true), Info(16, -12, 24), 0, COPY);
        StretchDIBits(dc, 88, 70, 64, 48, 2, 1, 8, 6, Bits(16, 12, 24, false), Info(16, 12, 24), 0, COPY);
        StretchDIBits(dc, 230, 118, -64, -48, 0, 0, 16, 12, Bits(16, 12, 24, false), Info(16, 12, 24), 0, COPY);
        SetDIBitsToDevice(dc, 244, 80, 60, 40, 0, 0, 0, 40, Bits(60, 40, 24, false), Info(60, 40, 24), 0);
        SetStretchBltMode(dc, 4);
        StretchDIBits(dc, 320, 70, 60, 48, 0, 0, 100, 80, Bits(100, 80, 24, false), Info(100, 80, 24), 0, COPY);
        SetStretchBltMode(dc, 3);
        Memory(40, 30, (x, y) => Dot(x, y, 40, 30), m => {
            BitBlt(dc, 400, 70, 40, 30, m, 0, 0, COPY);
            StretchBlt(dc, 10, 130, 120, 60, m, 0, 0, 40, 30, COPY);
            PlgBlt(dc, new[] { new PT(150, 130), new PT(230, 140), new PT(170, 190) }, m, 0, 0, 40, 30, Z, 0, 0);
        });
        // An icon's way: the ground cut out by a mask, the picture put in.
        IntPtr g = CreateSolidBrush(YELLOW); RECT r = new RECT { L = 260, T = 125, R = 460, B = 195 }; FillRect(dc, ref r, g); DeleteObject(g);
        Func<int, int, bool> disc = (x, y) => (x - 15.5) * (x - 15.5) + (y - 15.5) * (y - 15.5) < 200;
        Memory(32, 32, (x, y) => disc(x, y) ? 0u : 0xFFFFFF, m => BitBlt(dc, 270, 140, 32, 32, m, 0, 0, AND));
        Memory(32, 32, (x, y) => disc(x, y) ? Dot(x, y, 32, 32) : 0, m => { BitBlt(dc, 270, 140, 32, 32, m, 0, 0, PAINT); BitBlt(dc, 310, 140, 32, 32, m, 0, 0, INVERT); });
        // On the bare page, too.
        Memory(32, 32, (x, y) => disc(x, y) ? 0u : 0xFFFFFF, m => BitBlt(dc, 20, 210, 32, 32, m, 0, 0, AND));
        Memory(32, 32, (x, y) => disc(x, y) ? Dot(x, y, 32, 32) : 0, m => BitBlt(dc, 20, 210, 32, 32, m, 0, 0, INVERT));
        Memory(32, 32, (x, y) => disc(x, y) ? 0x3030C0u : 0xFF00FF, m => TransparentBlt(dc, 350, 135, 48, 48, m, 0, 0, 32, 32, 0xFF00FF));
        Memory(32, 32, (x, y) => Dot(x, y, 32, 32), m => AlphaBlend(dc, 80, 210, 60, 60, m, 0, 0, 32, 32, 128u << 16));
        Memory(64, 64, (x, y) => { uint a = (uint)(x * 4); return a << 24 | a << 16 | (a / 3) << 8; }, m => AlphaBlend(dc, 160, 210, 90, 60, m, 0, 0, 64, 64, 255u << 16 | 1u << 24));
        With(dc, CreateSolidBrush(BLUE), () => PatBlt(dc, 270, 210, 60, 60, 0x005A0049));
        r = new RECT { L = 300, T = 230, R = 400, B = 290 }; InvertRect(dc, ref r);
        for (int i = 0; i < 40; i++) SetPixel(dc, 20 + i * 5, 300 + i % 3 * 5, RED);
        PatBlt(dc, 420, 210, 40, 40, 0x42);
    }

    static void Gradients(IntPtr dc) {
        TRIVERTEX a = new TRIVERTEX { X = 10, Y = 10, R = 0xFF00, G = 0x2000, B = 0 }, b = new TRIVERTEX { X = 230, Y = 110, R = 0, G = 0x4000, B = 0xFF00 };
        GRECT[] one = { new GRECT { A = 0, B = 1 } };
        GradientFill(dc, new[] { a, b }, 2, one, 1, 0);
        a.X += 240; b.X += 230;
        GradientFill(dc, new[] { a, b }, 2, one, 1, 1);
        TRIVERTEX[] v = { new TRIVERTEX { X = 20, Y = 340, R = 0xFF00 }, new TRIVERTEX { X = 120, Y = 130, G = 0xFF00 }, new TRIVERTEX { X = 220, Y = 340, B = 0xFF00 }, new TRIVERTEX { X = 260, Y = 130, R = 0xFF00, G = 0xFF00 } };
        GradientFill(dc, v, 4, new[] { new GTRI { A = 0, B = 1, C = 2 }, new GTRI { A = 1, B = 2, C = 3 } }, 2, 2);
        for (int i = 0; i < 18; i++) { int x = 300 + i * 9; With(dc, CreateSolidBrush((uint)(i * 14) << 8 | 0x4000A0), () => { SelectObject(dc, GetStockObject(8)); Rectangle(dc, x, 140, x + 10, 340); }); }
    }

    static void Mixing(IntPtr dc) {
        for (int i = 0; i < 6; i++) { int x = i * 80; With(dc, CreateSolidBrush(new[] { RED, GREEN, BLUE, YELLOW, GREY, WHITE }[i]), () => { SelectObject(dc, GetStockObject(8)); Rectangle(dc, x, 0, x + 81, H); }); }
        for (int m = 1; m <= 16; m++) {
            int y = 4 + (m - 1) * 22; SetROP2(dc, m);
            With(dc, CreateSolidBrush(0x60C0F0), () => Rectangle(dc, 10, y, 380, y + 16));
            With(dc, CreatePen(0, 5, 0x804020), () => { MoveToEx(dc, 400, y + 8, Z); LineTo(dc, 470, y + 8); });
        }
        SetROP2(dc, 13);
    }

    // A chart as an Office program would copy one: everything at once.
    static void Chart(IntPtr dc) {
        SetGraphicsMode(dc, 2); SetMapMode(dc, 8); SetWindowExtEx(dc, W * 20, H * 20, Z); SetViewportExtEx(dc, W, H, Z);
        SetBkMode(dc, 1);
        IntPtr white = CreateSolidBrush(WHITE); RECT all = new RECT { L = 0, T = 0, R = W * 20, B = H * 20 }; FillRect(dc, ref all, white); DeleteObject(white);
        With(dc, Font("Arial", -360, 700), () => { SetTextAlign(dc, 6); Text(dc, W * 10, 200, "Sales by region"); });
        With(dc, Font("Arial", -200), () => {
            for (int i = 0; i <= 5; i++) {
                int y = 6000 - i * 940;
                With(dc, Geo(0, 15, 0xD9D9D9), () => { MoveToEx(dc, 1200, y, Z); LineTo(dc, 7200, y); });
                SetTextAlign(dc, 2 | 24); Text(dc, 1080, y + 70, (i * 20).ToString());
            }
            uint[] tint = { 0xC47244, 0x317DED, 0xA5A5A5 };
            string[] names = { "North", "South", "East", "West" };
            for (int g = 0; g < 4; g++) {
                for (int s = 0; s < 3; s++) {
                    int h = 900 + (g * 7 + s * 5) % 11 * 340, x = 1450 + g * 1500 + s * 340;
                    IntPtr b = CreateSolidBrush(tint[s]); RECT r = new RECT { L = x, T = 6000 - h, R = x + 300, B = 6000 }; FillRect(dc, ref r, b); DeleteObject(b);
                }
                SetTextAlign(dc, 6); Text(dc, 1950 + g * 1500, 6150, names[g]);
            }
            for (int s = 0; s < 3; s++) {
                IntPtr b = CreateSolidBrush(tint[s]); RECT r = new RECT { L = 7600, T = 2600 + s * 400, R = 7760, B = 2760 + s * 400 }; FillRect(dc, ref r, b); DeleteObject(b);
                SetTextAlign(dc, 24); Text(dc, 7880, 2760 + s * 400, "Series " + (s + 1));
            }
        });
        With(dc, Geo(0x1000, 60, 0x00C0FF), () => { BeginPath(dc); MoveToEx(dc, 1950, 3800, Z); LineTo(dc, 3450, 2900); LineTo(dc, 4950, 3300); LineTo(dc, 6450, 2000); EndPath(dc); StrokePath(dc); });
        With(dc, Font("Arial", -200, 400, 900), () => { SetTextAlign(dc, 6 ); Text(dc, 300, 3650, "Thousands"); });
    }

    // What the older kind has the records for.
    static void Old(IntPtr dc) {
        SetMapMode(dc, 8); SetWindowOrgEx(dc, 0, 0, Z); SetWindowExtEx(dc, W, H, Z);
        White(dc); SetBkMode(dc, 1);
        With(dc, CreatePen(0, 3, BLACK), () => With(dc, CreateSolidBrush(YELLOW), () => {
            Rectangle(dc, 10, 10, 110, 80); Ellipse(dc, 120, 10, 220, 80); RoundRect(dc, 230, 10, 330, 80, 30, 30);
            Pie(dc, 340, 10, 460, 110, 460, 60, 360, 10); Chord(dc, 10, 90, 110, 160, 20, 150, 100, 100);
            Arc(dc, 120, 90, 220, 160, 120, 125, 220, 125);
        }));
        SelectObject(dc, GetStockObject(8));
        SetPolyFillMode(dc, 1); With(dc, CreateSolidBrush(RED), () => Polygon(dc, Star(280, 140, 50), 5));
        PT[] two = { new PT(350, 120), new PT(450, 120), new PT(450, 190), new PT(350, 190), new PT(370, 135), new PT(430, 135), new PT(430, 175), new PT(370, 175) };
        With(dc, CreateSolidBrush(GREEN), () => PolyPolygon(dc, two, new[] { 4, 4 }, 2));
        With(dc, CreateHatchBrush(5, BLUE), () => Rectangle(dc, 10, 170, 110, 240));
        SelectObject(dc, GetStockObject(7));
        With(dc, CreatePen(1, 1, RED), () => { MoveToEx(dc, 120, 180, Z); LineTo(dc, 220, 180); Polyline(dc, new[] { new PT(120, 200), new PT(170, 230), new PT(220, 200) }, 3); });
        With(dc, Font("Arial", -18), () => { TextOutW(dc, 10, 250, "Placeable", 9); SetTextAlign(dc, 2); TextOutW(dc, 220, 250, "Right", 5); SetTextAlign(dc, 0); });
        With(dc, Font("Times New Roman", -24, 700, 300), () => { SetTextColor(dc, BLUE); TextOutW(dc, 240, 300, "Turned", 6); });
        SetTextColor(dc, BLACK);
        With(dc, Font("Arial", -14), () => { string s = "Spaced out"; ExtTextOutW(dc, 10, 280, 0, Z, s, s.Length, new[] { 14, 14, 14, 14, 14, 14, 14, 14, 14, 14 }); });
        StretchDIBits(dc, 350, 210, 100, 70, 0, 0, 16, 12, Bits(16, 12, 24, false), Info(16, 12, 24), 0, COPY);
        SaveDC(dc); IntersectClipRect(dc, 20, 310, 120, 345); With(dc, CreateSolidBrush(BLUE), () => Ellipse(dc, 10, 300, 130, 355)); RestoreDC(dc, -1);
        SetROP2(dc, 7); With(dc, CreateSolidBrush(WHITE), () => Rectangle(dc, 300, 250, 400, 340)); SetROP2(dc, 13);
        PatBlt(dc, 150, 310, 60, 30, 0x42);
    }

    static readonly Dictionary<string, Action<IntPtr>> Scenes = new Dictionary<string, Action<IntPtr>> {
        { "lines", Lines }, { "fills", Fills }, { "curves", Curves }, { "paths", Paths }, { "clips", Clips }, { "mapping", Mapping },
        { "words", Words }, { "pictures", Pictures }, { "gradients", Gradients }, { "mixing", Mixing }, { "chart", Chart },
    };

    // ---- Making them -------------------------------------------------------

    static byte[] Emf(Action<IntPtr> draw) {
        IntPtr screen = GetDC(Z);
        // The frame in hundredths of a millimetre of the reference device.
        Func<int, int, int, int> mm = (v, size, res) => (int)Math.Round(v * 100.0 * GetDeviceCaps(screen, size) / GetDeviceCaps(screen, res));
        RECT r = new RECT { L = 0, T = 0, R = mm(W, 4, 8), B = mm(H, 6, 10) };
        IntPtr dc = CreateEnhMetaFileW(screen, null, ref r, null);
        draw(dc);
        IntPtr e = CloseEnhMetaFile(dc);
        ReleaseDC(Z, screen);
        byte[] b = new byte[GetEnhMetaFileBits(e, 0, null)];
        GetEnhMetaFileBits(e, (uint)b.Length, b); DeleteEnhMetaFile(e);
        return b;
    }

    static byte[] Wmf(Action<IntPtr> draw) {
        IntPtr dc = CreateMetaFileW(null); draw(dc); IntPtr m = CloseMetaFile(dc);
        byte[] b = new byte[GetMetaFileBitsEx(m, 0, null)];
        GetMetaFileBitsEx(m, (uint)b.Length, b); DeleteMetaFile(m);
        MemoryStream s = new MemoryStream(); BinaryWriter o = new BinaryWriter(s);
        ushort[] head = { 0xCDD7, 0x9AC6, 0, 0, 0, W, H, 96, 0, 0 }; ushort sum = 0;
        foreach (ushort w in head) { o.Write(w); sum ^= w; }
        o.Write(sum); o.Write(b);
        return s.ToArray();
    }

    static void Both(Graphics d) {
        d.FillEllipse(Brushes.SteelBlue, 20, 20, 200, 140);
        using (Pen p = new Pen(Color.Firebrick, 6)) { d.DrawBezier(p, 20, 300, 160, 160, 300, 380, 460, 200); d.DrawRectangle(p, 250, 30, 180, 120); }
        using (LinearGradientBrush b = new LinearGradientBrush(new Rectangle(30, 200, 150, 120), Color.Gold, Color.DarkGreen, 0f)) d.FillRectangle(b, 30, 200, 150, 120);
        using (Font f = new Font("Arial", 24, GraphicsUnit.Pixel)) d.DrawString("Both kinds", f, Brushes.Black, 270, 70);
    }

    // What PowerPoint writes: shapes as paths, see-through, with dashes and
    // gradients of its own, and text through GDI between them.
    static void Slide(Graphics d) {
        using (GraphicsPath arrow = new GraphicsPath()) using (Pen p = new Pen(Color.MidnightBlue, 4)) {
            arrow.AddPolygon(new[] { new PointF(20, 60), new PointF(160, 60), new PointF(160, 20), new PointF(230, 90), new PointF(160, 160), new PointF(160, 120), new PointF(20, 120) });
            using (LinearGradientBrush b = new LinearGradientBrush(new Rectangle(20, 20, 210, 140), Color.SteelBlue, Color.White, 90f)) {
                b.GammaCorrection = true;
                b.Blend = new Blend { Factors = new[] { 0f, 0.1f, 0.6f, 1f }, Positions = new[] { 0f, 0.3f, 0.7f, 1f } };
                d.FillPath(b, arrow);
            }
            d.DrawPath(p, arrow);
        }
        using (Pen p = new Pen(Color.DarkSlateGray, 8)) using (Brush b = new SolidBrush(Color.FromArgb(128, Color.Teal))) {
            d.FillRectangle(Brushes.Orange, 250, 80, 90, 60);
            p.DashPattern = new[] { 4f, 3f };
            d.FillEllipse(b, 260, 20, 200, 140); d.DrawEllipse(p, 260, 20, 200, 140);
            d.DrawLine(p, 20, 180, 235, 180); p.DashStyle = DashStyle.Dash; d.DrawLine(p, 260, 180, 460, 180); d.DrawRectangle(p, 400, 210, 60, 100);
        }
        GraphicsState was = d.Save();
        d.TranslateTransform(120, 260); d.RotateTransform(-20); d.ScaleTransform(1.5f, 1);
        d.SetClip(new Rectangle(-50, -40, 100, 70));
        using (LinearGradientBrush b = new LinearGradientBrush(new Rectangle(-60, -60, 120, 120), Color.Red, Color.Blue, 30f)) {
            b.InterpolationColors = new ColorBlend { Colors = new[] { Color.Red, Color.Gold, Color.Blue }, Positions = new[] { 0f, 0.4f, 1f } };
            d.FillEllipse(b, -60, -60, 120, 120);
        }
        d.Restore(was);
        using (Region r = new Region(new Rectangle(260, 200, 180, 120))) using (GraphicsPath hole = new GraphicsPath()) {
            hole.AddEllipse(310, 230, 80, 60); r.Exclude(hole);
            d.SetClip(r, CombineMode.Replace); d.FillRectangle(Brushes.OliveDrab, 0, 0, W, H); d.ResetClip();
        }
        IntPtr dc = d.GetHdc();
        SetBkMode(dc, 1); With(dc, Font("Arial", -22), () => TextOutW(dc, 40, 78, "Arrow text", 10));
        d.ReleaseHdc(dc);
        using (Pen p = new Pen(Color.Firebrick, 3)) d.DrawLines(p, new[] { new Point(20, 340), new Point(240, 330), new Point(460, 345) });
    }

    // GDI+'s own metafiles.
    static byte[] Plus(EmfType type, Action<Graphics> draw) {
        using (Bitmap page = new Bitmap(1, 1)) using (Graphics g = Graphics.FromImage(page)) {
            IntPtr dc = g.GetHdc(); MemoryStream s = new MemoryStream();
            using (Metafile m = new Metafile(s, dc, new Rectangle(0, 0, W, H), MetafileFrameUnit.Pixel, type)) {
                using (Graphics d = Graphics.FromImage(m)) {
                    d.SmoothingMode = SmoothingMode.AntiAlias;
                    draw(d);
                }
            }
            g.ReleaseHdc(dc);
            return s.ToArray();
        }
    }

    // The screen's own dots, whatever this process is told of its scale.
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);

    public static Dictionary<string, byte[]> All() {
        SetThreadDpiAwarenessContext((IntPtr)(-4));
        Dictionary<string, byte[]> all = new Dictionary<string, byte[]>();
        foreach (KeyValuePair<string, Action<IntPtr>> s in Scenes) all[s.Key + ".emf"] = Emf(s.Value);
        all["old.wmf"] = Wmf(Old);
        all["dual.emf"] = Plus(EmfType.EmfPlusDual, Both);
        all["slide.emf"] = Plus(EmfType.EmfPlusDual, Slide);
        all["plus-only.emf"] = Plus(EmfType.EmfPlusOnly, Both);
        return all;
    }

    // `file` as GDI plays it, w by h, on white.
    public static Bitmap Play(byte[] file, int w, int h) {
        Bitmap page = new Bitmap(w, h, PixelFormat.Format32bppRgb);
        IntPtr bits, dc = CreateCompatibleDC(Z);
        IntPtr bmp = CreateDIBSection(dc, Info(w, -h, 32), 0, out bits, Z, 0), old = SelectObject(dc, bmp);
        PatBlt(dc, 0, 0, w, h, 0x00FF0062);
        RECT r = new RECT { L = 0, T = 0, R = w, B = h };
        if (BitConverter.ToUInt32(file, 0) == 0x9AC6CDD7) {
            byte[] body = new byte[file.Length - 22]; Array.Copy(file, 22, body, 0, body.Length);
            IntPtr m = SetMetaFileBitsEx((uint)body.Length, body);
            SetMapMode(dc, 8); SetViewportExtEx(dc, w, h, Z);
            PlayMetaFile(dc, m); DeleteMetaFile(m);
        } else {
            IntPtr e = SetEnhMetaFileBits((uint)file.Length, file); PlayEnhMetaFile(dc, e, ref r); DeleteEnhMetaFile(e);
        }
        GdiFlush();
        BitmapData d = page.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppRgb);
        int[] all = new int[w * h]; Marshal.Copy(bits, all, 0, all.Length); Marshal.Copy(all, 0, d.Scan0, all.Length); page.UnlockBits(d);
        SelectObject(dc, old); DeleteObject(bmp); DeleteDC(dc);
        return page;
    }

    // A picture as text: a line with its size and `n`, then for each `n`
    // by `n` dots their mean, three digits of red, green and blue, a row to
    // a line; `*5` after one says it comes five times.
    public static string Grid(Bitmap from, int n) {
        StringBuilder to = new StringBuilder(from.Width + " " + from.Height + " " + n + "\n");
        for (int y = 0; y < from.Height / n; y++) {
            string last = null; int times = 0;
            Action end = () => { if (times > 0) to.Append(last).Append(times > 1 ? "*" + times : "").Append(' '); };
            for (int x = 0; x < from.Width / n; x++) {
                int r = 0, g = 0, b = 0;
                for (int j = 0; j < n; j++) for (int i = 0; i < n; i++) {
                    Color c = from.GetPixel(x * n + i, y * n + j); int white = 255 - c.A;
                    r += c.R * c.A / 255 + white; g += c.G * c.A / 255 + white; b += c.B * c.A / 255 + white;
                }
                Func<int, string> digit = v => ((v * 15 + n * n * 127) / (n * n * 255)).ToString("x");
                string now = digit(r) + digit(g) + digit(b);
                if (now == last) times++; else { end(); last = now; times = 1; }
            }
            end(); to.Length--; to.Append('\n');
        }
        return to.ToString();
    }
}
}
