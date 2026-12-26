@echo off
setlocal
set "SKYWARD_LINE_DIR=%~dp0"
set "SKYWARD_BATFILE=%~f0"
set "SKYWARD_PSFILE=%TEMP%\skyward_lineflash_%RANDOM%_%RANDOM%.ps1"
powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "$raw=[IO.File]::ReadAllText($env:SKYWARD_BATFILE); $m='#__PS_'+'START__'; $i=$raw.IndexOf($m); if($i -lt 0){exit 2}; [IO.File]::WriteAllText($env:SKYWARD_PSFILE, $raw.Substring($i+$m.Length), (New-Object System.Text.UTF8Encoding($false)))"
if errorlevel 1 (
  echo Failed to prepare the PowerShell helper.
  exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%SKYWARD_PSFILE%" %*
set "RC=%ERRORLEVEL%"
del "%SKYWARD_PSFILE%" >nul 2>&1
exit /b %RC%

#__PS_START__
$ErrorActionPreference = "Stop"
$script:LineDir = $env:SKYWARD_LINE_DIR

$csharp = @'
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Security.Cryptography;
using System.Text;

public sealed class ManifestEntry
{
    public string Path;
    public bool Replaced;
}

public sealed class LinkEntry
{
    public string Name;
    public byte[] Target;
}

public sealed class OverlayData
{
    public string Codename;
    public Dictionary<string, byte[]> Files = new Dictionary<string, byte[]>();
    public List<LinkEntry> Links = new List<LinkEntry>();
    public byte[] Busybox;
    public List<string> BusyboxLinks = new List<string>();
    public List<ManifestEntry> Manifest;
}

public sealed class CpioEntry
{
    public string Name;
    public uint Mode;
    public uint Uid;
    public uint Gid;
    public uint Mtime;
    public uint Nlink;
    public uint DevMaj;
    public uint DevMin;
    public uint RdevMaj;
    public uint RdevMin;
    public byte[] Data = new byte[0];
}

public sealed class VendorParts
{
    public byte[] Header;
    public byte[] Dtb;
    public byte[] Bootconfig;
    public byte[] Table;
    public byte[][] Frames;
    public int RecoveryIndex;
    public byte[] Vbmeta;
    public int Desc;
}

public sealed class Fingerprint
{
    public uint Mode;
    public byte[] Digest;
}

public static class SkywardLineFlash
{
    public const int SIZE = 128 << 20;
    public const int PAGE = 4096;
    public const int BLK = 8 << 20;
    public const int HEADER_SIZE = 2128;
    public const int TABLE_SIZE = 324;
    public const int TABLE_NUM = 3;
    public const int ENTRY_SIZE = 108;
    public const int FOOTER_LEN = 64;
    public const int AVB_HEADER_LEN = 256;
    public const int RECOVERY_FRAGMENT = 2;
    public const string INIT_RC = "system/etc/init/hw/init.rc";
    public const string PROP_DEFAULT = "prop.default";
    public const string RECOVERY = "system/bin/recovery";
    public const string SYSTEM_INIT = "skyward/system-init";
    public const string CONFIG = "skyward/device.toml";
    public const string FONT = "skyward/MiSansVF.ttf";
    public const string MONO = "skyward/KirkMono-Regular.ttf";
    public const string MONO_LICENSE = "skyward/KirkMono-OFL.txt";
    public const string TASK_PROFILES = "system/etc/task_profiles.json";
    public const string MTP_RC = "system/etc/init/skyward-mtp.rc";
    public const string BUSYBOX = "system/bin/busybox";
    public const string OVERLAY = "skyward/overlay.manifest";
    public const string MANIFEST_HEADER = "skyward-overlay-v1";

    public static readonly string[] FILES = new string[] {
        RECOVERY, SYSTEM_INIT, CONFIG, FONT, MONO, MONO_LICENSE, TASK_PROFILES, MTP_RC
    };
    public static readonly string[] COMMANDS = new string[] {
        "system/bin/7za", "system/bin/avbctl", "system/bin/resetprop", "system/bin/unzip", "system/bin/zstd"
    };
    static readonly byte[] SERVICE_RECOVERY = Encoding.ASCII.GetBytes("service recovery /system/bin/recovery");
    static readonly byte[][] DROP_PROPS = new byte[][] {
        Encoding.ASCII.GetBytes("ro.build.version.release"),
        Encoding.ASCII.GetBytes("ro.build.version.security_patch"),
        Encoding.ASCII.GetBytes("ro.vendor.build.security_patch")
    };
    static readonly string Hex = "0123456789abcdef";

    static void Require(bool ok, string message)
    {
        if (!ok) throw new Exception(message);
    }

    public static string HashHex(byte[] data)
    {
        using (var sha = SHA256.Create())
            return BitConverter.ToString(sha.ComputeHash(data)).Replace("-", "").ToLowerInvariant();
    }

    static int Align(int n)
    {
        return (n + PAGE - 1) / PAGE * PAGE;
    }

    static uint ReadU32LE(byte[] b, int at)
    {
        Require(at >= 0 && at + 4 <= b.Length, "read u32 out of range");
        return (uint)(b[at] | (b[at + 1] << 8) | (b[at + 2] << 16) | (b[at + 3] << 24));
    }

    static uint ReadU32BE(byte[] b, int at)
    {
        Require(at >= 0 && at + 4 <= b.Length, "read u32 out of range");
        return ((uint)b[at] << 24) | ((uint)b[at + 1] << 16) | ((uint)b[at + 2] << 8) | b[at + 3];
    }

    static ulong ReadU64BE(byte[] b, int at)
    {
        Require(at >= 0 && at + 8 <= b.Length, "read u64 out of range");
        return ((ulong)b[at] << 56) | ((ulong)b[at + 1] << 48) | ((ulong)b[at + 2] << 40) | ((ulong)b[at + 3] << 32)
            | ((ulong)b[at + 4] << 24) | ((ulong)b[at + 5] << 16) | ((ulong)b[at + 6] << 8) | b[at + 7];
    }

    static void WriteU32LE(byte[] b, int at, uint v)
    {
        b[at] = (byte)v; b[at + 1] = (byte)(v >> 8); b[at + 2] = (byte)(v >> 16); b[at + 3] = (byte)(v >> 24);
    }

    static void WriteU32BE(byte[] b, int at, uint v)
    {
        b[at] = (byte)(v >> 24); b[at + 1] = (byte)(v >> 16); b[at + 2] = (byte)(v >> 8); b[at + 3] = (byte)v;
    }

    static void WriteU64BE(byte[] b, int at, ulong v)
    {
        b[at] = (byte)(v >> 56); b[at + 1] = (byte)(v >> 48); b[at + 2] = (byte)(v >> 40); b[at + 3] = (byte)(v >> 32);
        b[at + 4] = (byte)(v >> 24); b[at + 5] = (byte)(v >> 16); b[at + 6] = (byte)(v >> 8); b[at + 7] = (byte)v;
    }

    static byte[] Slice(byte[] b, int off, int len)
    {
        byte[] r = new byte[len];
        Array.Copy(b, off, r, 0, len);
        return r;
    }

    static bool EqualBytes(byte[] a, byte[] b)
    {
        if (a == null || b == null || a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++) if (a[i] != b[i]) return false;
        return true;
    }

    static bool EqualAscii(byte[] b, int off, int len, string text)
    {
        byte[] t = Encoding.ASCII.GetBytes(text);
        if (len != t.Length) return false;
        for (int i = 0; i < len; i++) if (b[off + i] != t[i]) return false;
        return true;
    }

    static bool ContainsBytes(byte[] data, byte[] needle)
    {
        if (needle.Length == 0) return true;
        for (int i = 0; i + needle.Length <= data.Length; i++)
        {
            bool ok = true;
            for (int j = 0; j < needle.Length; j++) if (data[i + j] != needle[j]) { ok = false; break; }
            if (ok) return true;
        }
        return false;
    }

    static byte[] Sha256Two(byte[] first, byte[] second, int secondCount)
    {
        using (var sha = SHA256.Create())
        {
            sha.TransformBlock(first, 0, first.Length, null, 0);
            sha.TransformFinalBlock(second, 0, secondCount);
            return sha.Hash;
        }
    }

    static void WriteHex(byte[] b, int at, uint v)
    {
        for (int i = at + 7; i >= at; i--) { b[i] = (byte)Hex[(int)(v & 0xF)]; v >>= 4; }
    }

    static uint ParseHex(byte[] b, int at)
    {
        uint v = 0;
        for (int i = 0; i < 8; i++)
        {
            byte c = b[at + i];
            uint d;
            if (c >= (byte)'0' && c <= (byte)'9') d = (uint)(c - '0');
            else if (c >= (byte)'a' && c <= (byte)'f') d = (uint)(c - 'a' + 10);
            else if (c >= (byte)'A' && c <= (byte)'F') d = (uint)(c - 'A' + 10);
            else throw new Exception("bad cpio header");
            v = (v << 4) | d;
        }
        return v;
    }

    static List<CpioEntry> ParseCpio(byte[] data)
    {
        var entries = new List<CpioEntry>();
        int i = 0;
        while (i + 110 <= data.Length && data[i] == (byte)'0' && data[i + 1] == (byte)'7' && data[i + 2] == (byte)'0' && data[i + 3] == (byte)'7' && data[i + 4] == (byte)'0' && data[i + 5] == (byte)'1')
        {
            uint mode = ParseHex(data, i + 14), uid = ParseHex(data, i + 22), gid = ParseHex(data, i + 30);
            uint nlink = ParseHex(data, i + 38), mtime = ParseHex(data, i + 46), size = ParseHex(data, i + 54);
            uint devmaj = ParseHex(data, i + 62), devmin = ParseHex(data, i + 70), rdevmaj = ParseHex(data, i + 78), rdevmin = ParseHex(data, i + 86);
            uint namesize = ParseHex(data, i + 94);
            Require(namesize >= 1 && i + 110 + namesize <= data.Length, "bad cpio name size");
            string name = Encoding.UTF8.GetString(data, i + 110, (int)namesize - 1);
            int s = i + 110 + (int)namesize;
            s += (4 - s % 4) % 4;
            Require(s + (int)size <= data.Length, "bad cpio body size");
            byte[] body = Slice(data, s, (int)size);
            i = s + (int)size;
            i += (4 - i % 4) % 4;
            if (name == "TRAILER!!!") break;
            var e = new CpioEntry();
            e.Name = name; e.Mode = mode; e.Uid = uid; e.Gid = gid; e.Mtime = mtime; e.Nlink = nlink;
            e.DevMaj = devmaj; e.DevMin = devmin; e.RdevMaj = rdevmaj; e.RdevMin = rdevmin; e.Data = body;
            entries.Add(e);
        }
        return entries;
    }

    static byte[] BuildCpio(List<CpioEntry> entries)
    {
        using (var ms = new MemoryStream())
        {
            for (int ino = 0; ino < entries.Count; ino++)
            {
                CpioEntry e = entries[ino];
                byte[] name = Encoding.UTF8.GetBytes(e.Name);
                byte[] h = new byte[110];
                for (int k = 0; k < 6; k++) h[k] = (byte)"070701"[k];
                WriteHex(h, 6, 300000u + (uint)ino);
                WriteHex(h, 14, e.Mode);
                WriteHex(h, 22, e.Uid);
                WriteHex(h, 30, e.Gid);
                WriteHex(h, 38, e.Nlink);
                WriteHex(h, 46, e.Mtime);
                WriteHex(h, 54, (uint)e.Data.Length);
                WriteHex(h, 62, e.DevMaj);
                WriteHex(h, 70, e.DevMin);
                WriteHex(h, 78, e.RdevMaj);
                WriteHex(h, 86, e.RdevMin);
                WriteHex(h, 94, (uint)(name.Length + 1));
                WriteHex(h, 102, 0);
                ms.Write(h, 0, h.Length);
                ms.Write(name, 0, name.Length);
                ms.WriteByte(0);
                while (ms.Length % 4 != 0) ms.WriteByte(0);
                ms.Write(e.Data, 0, e.Data.Length);
                while (ms.Length % 4 != 0) ms.WriteByte(0);
            }
            byte[] trailer = Encoding.ASCII.GetBytes("TRAILER!!!");
            byte[] th = new byte[110];
            for (int k = 0; k < 6; k++) th[k] = (byte)"070701"[k];
            WriteHex(th, 6, 0);
            WriteHex(th, 14, 0);
            WriteHex(th, 22, 0);
            WriteHex(th, 30, 0);
            WriteHex(th, 38, 1);
            WriteHex(th, 46, 0);
            WriteHex(th, 54, 0);
            WriteHex(th, 62, 0);
            WriteHex(th, 70, 0);
            WriteHex(th, 78, 0);
            WriteHex(th, 86, 0);
            WriteHex(th, 94, (uint)(trailer.Length + 1));
            WriteHex(th, 102, 0);
            ms.Write(th, 0, th.Length);
            ms.Write(trailer, 0, trailer.Length);
            ms.WriteByte(0);
            while (ms.Length % 4 != 0) ms.WriteByte(0);
            return ms.ToArray();
        }
    }

    static byte[] DecompressBlock(byte[] data, int off, int len)
    {
        int src = off, end = off + len;
        byte[] dst = new byte[BLK];
        int dp = 0;
        while (src < end)
        {
            byte token = data[src++];
            int lit = token >> 4;
            if (lit == 15)
            {
                byte b;
                do { Require(src < end, "bad LZ4 literals"); b = data[src++]; lit += b; } while (b == 255);
            }
            Require(src + lit <= end && dp + lit <= dst.Length, "bad LZ4 literal copy");
            for (int i = 0; i < lit; i++) dst[dp++] = data[src++];
            if (src >= end) break;
            Require(src + 2 <= end, "bad LZ4 offset");
            int offset = data[src] | (data[src + 1] << 8);
            src += 2;
            Require(offset > 0 && offset <= dp, "bad LZ4 match offset");
            int mlen = (token & 0x0F) + 4;
            if ((token & 0x0F) == 15)
            {
                byte b;
                do { Require(src < end, "bad LZ4 match length"); b = data[src++]; mlen += b; } while (b == 255);
            }
            Require(dp + mlen <= dst.Length, "bad LZ4 match copy");
            for (int i = 0; i < mlen; i++) dst[dp + i] = dst[dp - offset + i];
            dp += mlen;
        }
        return Slice(dst, 0, dp);
    }

    static byte[] Unframe(byte[] data)
    {
        Require(data.Length >= 4 && ReadU32LE(data, 0) == 0x184C2102u, "recovery fragment is not legacy LZ4");
        int p = 4;
        using (var output = new MemoryStream())
        {
            while (p < data.Length)
            {
                Require(p + 4 <= data.Length, "bad legacy LZ4 block length");
                uint n = ReadU32LE(data, p);
                p += 4;
                if (n == 0 && p == data.Length) break;
                Require(n > 0 && n <= (uint)(BLK + BLK / 255 + 16) && p + (int)n <= data.Length, "bad legacy LZ4 block");
                byte[] block = DecompressBlock(data, p, (int)n);
                output.Write(block, 0, block.Length);
                p += (int)n;
            }
            return output.ToArray();
        }
    }

    static int Hash4(byte[] src, int pos)
    {
        uint v = (uint)(src[pos] | (src[pos + 1] << 8) | (src[pos + 2] << 16) | (src[pos + 3] << 24));
        return (int)(((v * 2654435761u) >> 16) & 0xFFFF);
    }

    static void EmitLitOnly(MemoryStream o, byte[] src, int anchor, int end)
    {
        int lit = end - anchor;
        int code = lit < 15 ? lit : 15;
        o.WriteByte((byte)(code << 4));
        if (lit >= 15)
        {
            int rem = lit - 15;
            while (rem >= 255) { o.WriteByte(255); rem -= 255; }
            o.WriteByte((byte)rem);
        }
        o.Write(src, anchor, lit);
    }

    static void EmitSequence(MemoryStream o, byte[] src, int anchor, int ip, int offset, int mlen)
    {
        int lit = ip - anchor;
        int mc = mlen - 4;
        int lc = lit < 15 ? lit : 15;
        int mcode = mc < 15 ? mc : 15;
        o.WriteByte((byte)((lc << 4) | mcode));
        if (lit >= 15)
        {
            int rem = lit - 15;
            while (rem >= 255) { o.WriteByte(255); rem -= 255; }
            o.WriteByte((byte)rem);
        }
        o.Write(src, anchor, lit);
        o.WriteByte((byte)(offset & 0xFF));
        o.WriteByte((byte)((offset >> 8) & 0xFF));
        if (mc >= 15)
        {
            int rem = mc - 15;
            while (rem >= 255) { o.WriteByte(255); rem -= 255; }
            o.WriteByte((byte)rem);
        }
    }

    static byte[] CompressBlock(byte[] src)
    {
        int n = src.Length;
        if (n == 0) return new byte[0];
        int[] head = new int[65536];
        int[] prev = new int[n];
        for (int i = 0; i < head.Length; i++) head[i] = -1;
        int anchor = 0, ip = 0;
        int mflimit = n - 12;
        int matchlimit = n - 5;
        using (var o = new MemoryStream(n + n / 255 + 64))
        {
            while (ip < mflimit)
            {
                int h = Hash4(src, ip);
                int cand = head[h];
                prev[ip] = cand;
                head[h] = ip;
                int bestLen = 0, bestPos = 0;
                int limit = ip - 65535;
                if (limit < 0) limit = 0;
                int depth = 0;
                while (cand >= limit && depth < 64)
                {
                    if (src[cand] == src[ip] && src[cand + 1] == src[ip + 1] && src[cand + 2] == src[ip + 2] && src[cand + 3] == src[ip + 3])
                    {
                        int maxLen = matchlimit - ip;
                        int len = 4;
                        while (len < maxLen && src[cand + len] == src[ip + len]) len++;
                        if (len > bestLen) { bestLen = len; bestPos = cand; if (len == maxLen) break; }
                    }
                    int next = prev[cand];
                    if (next >= cand) break;
                    cand = next;
                    depth++;
                }
                if (bestLen >= 4)
                {
                    EmitSequence(o, src, anchor, ip, ip - bestPos, bestLen);
                    int matchEnd = ip + bestLen;
                    for (int p = ip + 1; p < matchEnd && p < mflimit; p++)
                    {
                        int hh = Hash4(src, p);
                        prev[p] = head[hh];
                        head[hh] = p;
                    }
                    ip = matchEnd;
                    anchor = ip;
                }
                else
                {
                    ip++;
                }
            }
            EmitLitOnly(o, src, anchor, n);
            return o.ToArray();
        }
    }

    static byte[] FrameLegacy(byte[] cpio)
    {
        using (var o = new MemoryStream())
        {
            byte[] magic = new byte[4];
            WriteU32LE(magic, 0, 0x184C2102u);
            o.Write(magic, 0, 4);
            for (int pos = 0; pos < cpio.Length; pos += BLK)
            {
                int len = Math.Min(BLK, cpio.Length - pos);
                byte[] chunk = Slice(cpio, pos, len);
                byte[] block = CompressBlock(chunk);
                byte[] lb = new byte[4];
                WriteU32LE(lb, 0, (uint)block.Length);
                o.Write(lb, 0, 4);
                o.Write(block, 0, block.Length);
            }
            return o.ToArray();
        }
    }

    static VendorParts ParseVendorBoot(byte[] image)
    {
        Require(image.Length == SIZE, "vendor_boot is " + image.Length + " bytes, not " + SIZE);
        Require(EqualAscii(image, 0, 8, "VNDRBOOT"), "not a vendor_boot image");
        Require(ReadU32LE(image, 8) == 4, "vendor_boot is not version 4");
        Require(ReadU32LE(image, 12) == PAGE, "vendor_boot page size is not 4096");
        int ramdiskSize = (int)ReadU32LE(image, 24);
        int headerSize = (int)ReadU32LE(image, 2096), dtbSize = (int)ReadU32LE(image, 2100);
        int tableSize = (int)ReadU32LE(image, 2112), tableNum = (int)ReadU32LE(image, 2116), entrySize = (int)ReadU32LE(image, 2120), bootSize = (int)ReadU32LE(image, 2124);
        Require(headerSize == HEADER_SIZE && dtbSize > 0 && bootSize > 0 && tableSize == TABLE_SIZE && tableNum == TABLE_NUM && entrySize == ENTRY_SIZE,
            "unsupported vendor_boot layout");
        int r = Align(headerSize);
        int d = Align(r + ramdiskSize);
        int t = Align(d + dtbSize);
        int b = Align(t + tableSize);
        int bodyLen = Align(b + bootSize);
        Require(bodyLen + FOOTER_LEN <= SIZE, "vendor_boot sections run past the partition");
        int footerAt = SIZE - FOOTER_LEN;
        Require(EqualAscii(image, footerAt, 4, "AVBf"), "no AVB footer in the vendor_boot");
        uint footerMajor = ReadU32BE(image, footerAt + 4), footerMinor = ReadU32BE(image, footerAt + 8);
        int length = (int)ReadU64BE(image, footerAt + 12);
        int vbmetaOffset = (int)ReadU64BE(image, footerAt + 20);
        int vbmetaSize = (int)ReadU64BE(image, footerAt + 28);
        Require(footerMajor == 1 && footerMinor == 0, "unsupported AVB footer version");
        Require(length == bodyLen, "AVB footer image size does not match the layout");
        Require(vbmetaOffset == bodyLen, "AVB footer vbmeta offset is not the image size");
        Require(vbmetaSize >= 256 && vbmetaSize <= SIZE, "AVB footer vbmeta has an invalid size");
        Require(vbmetaOffset + vbmetaSize <= footerAt && vbmetaOffset + vbmetaSize <= SIZE - PAGE
            && vbmetaOffset + Align(vbmetaSize) + PAGE <= SIZE, "vendor_boot vbmeta does not fit in the partition");
        byte[] vbmeta = Slice(image, vbmetaOffset, vbmetaSize);
        for (int i = vbmetaOffset + vbmetaSize; i < footerAt; i++) Require(image[i] == 0, "unexpected data after vendor_boot vbmeta");
        Require(EqualAscii(vbmeta, 0, 4, "AVB0"), "vendor_boot footer does not point at a vbmeta image");
        for (int i = 12; i < 20; i++) Require(vbmeta[i] == 0, "unexpected signed vendor_boot vbmeta");
        Require(ReadU32BE(vbmeta, 28) == 0, "unexpected signed vendor_boot vbmeta");
        int descOff = (int)ReadU64BE(vbmeta, 96);
        int desc = AVB_HEADER_LEN + descOff;
        Require(desc >= 0 && desc + 208 <= vbmeta.Length, "vendor_boot vbmeta has no hash descriptor");
        Require(ReadU64BE(vbmeta, desc) == 2 && ReadU64BE(vbmeta, desc + 8) == 192 && ReadU64BE(vbmeta, desc + 16) == (ulong)bodyLen,
            "unexpected vendor_boot hash descriptor");
        int nul = 0;
        while (nul < 32 && vbmeta[desc + 24 + nul] != 0) nul++;
        Require(nul == 6 && EqualAscii(vbmeta, desc + 24, 6, "sha256"), "vendor_boot hash descriptor is not SHA-256");
        Require(ReadU32BE(vbmeta, desc + 56) == 11 && ReadU32BE(vbmeta, desc + 60) == 32 && ReadU32BE(vbmeta, desc + 64) == 32,
            "unexpected vendor_boot hash descriptor fields");
        Require(EqualAscii(vbmeta, desc + 132, 11, "vendor_boot"), "vendor_boot hash descriptor names another partition");
        byte[] salt = Slice(vbmeta, desc + 143, 32);
        byte[] digest = Slice(vbmeta, desc + 175, 32);
        Require(EqualBytes(Sha256Two(salt, image, bodyLen), digest), "vendor_boot local AVB digest mismatch");

        byte[] table = Slice(image, t, tableSize);
        int[] kinds = new int[] { 1, RECOVERY_FRAGMENT, 0 };
        string[] names = new string[] { "", "recovery", "16K" };
        byte[][] frames = new byte[TABLE_NUM][];
        int recovery = -1;
        int covered = 0;
        for (int i = 0; i < TABLE_NUM; i++)
        {
            int at = i * entrySize;
            int len = (int)ReadU32LE(table, at), off = (int)ReadU32LE(table, at + 4), kind = (int)ReadU32LE(table, at + 8);
            int nameLen = 0;
            while (nameLen < 32 && table[at + 12 + nameLen] != 0) nameLen++;
            Require(len > 0 && off == covered && off + len <= ramdiskSize, "invalid vendor_boot fragment bounds");
            Require(kind == kinds[i] && nameLen == names[i].Length && EqualAscii(table, at + 12, nameLen, names[i]), "unexpected vendor_boot fragment table");
            if (kind == RECOVERY_FRAGMENT) recovery = i;
            frames[i] = Slice(image, r + off, len);
            covered += len;
        }
        Require(covered == ramdiskSize, "vendor_boot fragment table does not cover the ramdisk");
        Require(recovery >= 0, "vendor_boot has no recovery fragment");
        var parts = new VendorParts();
        parts.Header = Slice(image, 0, HEADER_SIZE);
        parts.Dtb = Slice(image, d, dtbSize);
        parts.Bootconfig = Slice(image, b, bootSize);
        parts.Table = table;
        parts.Frames = frames;
        parts.RecoveryIndex = recovery;
        parts.Vbmeta = vbmeta;
        parts.Desc = desc;
        return parts;
    }

    static byte[] Rebuild(VendorParts parts, byte[] recoveryFrame)
    {
        byte[][] frames = new byte[parts.Frames.Length][];
        for (int i = 0; i < frames.Length; i++) frames[i] = parts.Frames[i];
        frames[parts.RecoveryIndex] = recoveryFrame;
        byte[] table = (byte[])parts.Table.Clone();
        int total = 0;
        for (int i = 0; i < frames.Length; i++)
        {
            Require(frames[i].Length > 0, "empty vendor_boot fragment");
            WriteU32LE(table, i * ENTRY_SIZE, (uint)frames[i].Length);
            WriteU32LE(table, i * ENTRY_SIZE + 4, (uint)total);
            total += frames[i].Length;
        }
        byte[] header = (byte[])parts.Header.Clone();
        WriteU32LE(header, 24, (uint)total);
        int r = Align(parts.Header.Length);
        int d = Align(r + total);
        int t = Align(d + parts.Dtb.Length);
        int b = Align(t + table.Length);
        int length = Align(b + parts.Bootconfig.Length);
        int vbmetaOffset = Align(length);
        Require(vbmetaOffset + Align(parts.Vbmeta.Length) + PAGE <= SIZE, "the patched vendor_boot does not fit in " + SIZE + " bytes");
        byte[] outImg = new byte[SIZE];
        Array.Copy(header, 0, outImg, 0, header.Length);
        int pos = r;
        for (int i = 0; i < frames.Length; i++) { Array.Copy(frames[i], 0, outImg, pos, frames[i].Length); pos += frames[i].Length; }
        Array.Copy(parts.Dtb, 0, outImg, d, parts.Dtb.Length);
        Array.Copy(table, 0, outImg, t, table.Length);
        Array.Copy(parts.Bootconfig, 0, outImg, b, parts.Bootconfig.Length);
        byte[] vbmeta = (byte[])parts.Vbmeta.Clone();
        int desc = parts.Desc;
        WriteU64BE(vbmeta, desc + 16, (ulong)length);
        byte[] salt = Slice(vbmeta, desc + 143, 32);
        byte[] digest = Sha256Two(salt, outImg, length);
        Array.Copy(digest, 0, vbmeta, desc + 175, 32);
        Array.Copy(vbmeta, 0, outImg, vbmetaOffset, vbmeta.Length);
        int footer = SIZE - FOOTER_LEN;
        for (int i = 0; i < 4; i++) outImg[footer + i] = (byte)"AVBf"[i];
        WriteU32BE(outImg, footer + 4, 1);
        WriteU32BE(outImg, footer + 8, 0);
        WriteU64BE(outImg, footer + 12, (ulong)length);
        WriteU64BE(outImg, footer + 20, (ulong)vbmetaOffset);
        WriteU64BE(outImg, footer + 28, (ulong)vbmeta.Length);
        return outImg;
    }

    static CpioEntry FindEntry(List<CpioEntry> entries, string name)
    {
        for (int i = 0; i < entries.Count; i++) if (entries[i].Name == name) return entries[i];
        return null;
    }

    static void EnsureEntry(List<CpioEntry> entries, string name, uint mode, byte[] data)
    {
        CpioEntry e = FindEntry(entries, name);
        if (e != null)
        {
            uint kind = e.Mode & 0xF000u;
            Require(kind == 0x8000u || kind == 0xA000u, name + " in the recovery ramdisk is neither a file nor a link");
            e.Mode = mode;
            e.Data = data;
            return;
        }
        string[] parts = name.Split('/');
        string parent = "";
        for (int i = 0; i < parts.Length - 1; i++)
        {
            parent = parent.Length == 0 ? parts[i] : parent + "/" + parts[i];
            CpioEntry pe = FindEntry(entries, parent);
            if (pe != null)
                Require((pe.Mode & 0xF000u) == 0x4000u, parent + " in the recovery ramdisk is not a directory");
            else
            {
                var d = new CpioEntry();
                d.Name = parent; d.Mode = 0x41EDu; d.Nlink = 2;
                entries.Add(d);
            }
        }
        var ne = new CpioEntry();
        ne.Name = name; ne.Mode = mode; ne.Nlink = 1; ne.Data = data;
        entries.Add(ne);
    }

    static string CodenameFromConfig(byte[] data)
    {
        string text = Encoding.UTF8.GetString(data);
        string section = "";
        foreach (string raw in text.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n'))
        {
            string line = raw.Trim();
            if (line.Length == 0 || line.StartsWith("#")) continue;
            if (line.StartsWith("[") && line.EndsWith("]")) { section = line.Substring(1, line.Length - 2).Trim(); continue; }
            if (section != "device") continue;
            int eq = line.IndexOf('=');
            if (eq < 0) continue;
            string key = line.Substring(0, eq).Trim();
            if (key != "codename") continue;
            string val = line.Substring(eq + 1).Trim();
            if (val.Length >= 2 && val[0] == '"' && val[val.Length - 1] == '"')
                val = val.Substring(1, val.Length - 2).Replace("\\\"", "\"").Replace("\\\\", "\\");
            else if (val.StartsWith("'") && val.EndsWith("'") && val.Length >= 2)
                val = val.Substring(1, val.Length - 2);
            return val;
        }
        throw new Exception("read Skyward's device configuration: no device.codename");
    }

    static List<ManifestEntry> ParseManifest(byte[] data)
    {
        string text = Encoding.UTF8.GetString(data).Replace("\r\n", "\n").Replace('\r', '\n');
        string[] lines = text.Split('\n');
        Require(lines.Length > 0 && lines[0] == MANIFEST_HEADER, "unsupported Skyward overlay manifest");
        var entries = new List<ManifestEntry>();
        for (int i = 1; i < lines.Length; i++)
        {
            string line = lines[i].Trim();
            if (line.Length == 0 || line.StartsWith("#")) continue;
            int sp = line.IndexOf(' ');
            Require(sp > 0, "Skyward overlay manifest line has no path");
            string kind = line.Substring(0, sp);
            string path = line.Substring(sp + 1);
            Require(kind == "add" || kind == "replace", "unknown Skyward overlay manifest entry: " + kind);
            Require(path.Length > 0 && !path.StartsWith("/") && !path.EndsWith("/"), "bad path in Skyward overlay manifest: " + path);
            string[] bits = path.Split('/');
            for (int k = 0; k < bits.Length; k++)
                Require(bits[k].Length > 0 && bits[k] != "." && bits[k] != "..", "bad path in Skyward overlay manifest: " + path);
            var me = new ManifestEntry();
            me.Path = path; me.Replaced = kind == "replace";
            entries.Add(me);
        }
        return entries;
    }

    static bool IsCommandPath(string name)
    {
        for (int i = 0; i < COMMANDS.Length; i++) if (COMMANDS[i] == name) return true;
        return false;
    }

    public static OverlayData LoadOverlayDirectory(string dir)
    {
        var overlay = new OverlayData();
        foreach (string name in FILES)
        {
            string path = Path.Combine(dir, name.Replace('/', Path.DirectorySeparatorChar));
            Require(File.Exists(path), "Skyward overlay folder has no " + name);
            overlay.Files[name] = File.ReadAllBytes(path);
        }
        overlay.Codename = CodenameFromConfig(overlay.Files[CONFIG]);
        string bbPath = Path.Combine(dir, BUSYBOX.Replace('/', Path.DirectorySeparatorChar));
        if (File.Exists(bbPath)) overlay.Busybox = File.ReadAllBytes(bbPath);
        string manifestPath = Path.Combine(dir, OVERLAY.Replace('/', Path.DirectorySeparatorChar));
        Require(File.Exists(manifestPath), "Skyward overlay folder has no " + OVERLAY);
        overlay.Manifest = ParseManifest(File.ReadAllBytes(manifestPath));
        foreach (ManifestEntry me in overlay.Manifest)
        {
            if (overlay.Busybox != null && me.Path.StartsWith("system/bin/") && me.Path != BUSYBOX && !IsCommandPath(me.Path))
                overlay.BusyboxLinks.Add(me.Path);
        }
        foreach (string cmd in COMMANDS)
        {
            var le = new LinkEntry();
            le.Name = cmd;
            le.Target = Encoding.ASCII.GetBytes("recovery");
            overlay.Links.Add(le);
        }
        return overlay;
    }

    static List<CpioEntry> DecodeRecoveryEntries(byte[] image, out VendorParts parts)
    {
        parts = ParseVendorBoot(image);
        return ParseCpio(Unframe(parts.Frames[parts.RecoveryIndex]));
    }

    public static string GetSkywardCodename(byte[] image)
    {
        VendorParts parts;
        List<CpioEntry> entries = DecodeRecoveryEntries(image, out parts);
        CpioEntry cfg = FindEntry(entries, CONFIG);
        if (cfg == null) return null;
        return CodenameFromConfig(cfg.Data);
    }

    static OverlayData ExtractOverlay(byte[] image, out VendorParts parts, out List<CpioEntry> entries)
    {
        entries = DecodeRecoveryEntries(image, out parts);
        return ExtractOverlayEntries(entries);
    }

    static OverlayData ExtractOverlayEntries(List<CpioEntry> entries)
    {
        CpioEntry cfg = FindEntry(entries, CONFIG);
        Require(cfg != null, "the vendor_boot does not hold Skyward");
        var overlay = new OverlayData();
        overlay.Codename = CodenameFromConfig(cfg.Data);
        CpioEntry manifestEntry = FindEntry(entries, OVERLAY);
        overlay.Manifest = manifestEntry != null ? ParseManifest(manifestEntry.Data) : null;
        foreach (string name in FILES)
        {
            CpioEntry e = FindEntry(entries, name);
            Require(e != null, "Skyward vendor_boot has no " + name);
            overlay.Files[name] = e.Data;
        }
        foreach (string cmd in COMMANDS)
        {
            CpioEntry e = FindEntry(entries, cmd);
            byte[] target = (e != null && (e.Mode & 0xF000u) == 0xA000u && e.Data.Length > 0) ? e.Data : Encoding.ASCII.GetBytes("recovery");
            var le = new LinkEntry();
            le.Name = cmd; le.Target = target;
            overlay.Links.Add(le);
        }
        CpioEntry bb = FindEntry(entries, BUSYBOX);
        overlay.Busybox = bb != null ? bb.Data : null;
        if (bb != null)
        {
            foreach (CpioEntry e in entries)
                if (e.Name.StartsWith("system/bin/") && (e.Mode & 0xF000u) == 0xA000u && EqualBytes(e.Data, Encoding.ASCII.GetBytes("busybox")))
                    overlay.BusyboxLinks.Add(e.Name);
        }
        return overlay;
    }

    static Dictionary<string, Fingerprint> Fingerprints(List<CpioEntry> entries)
    {
        var d = new Dictionary<string, Fingerprint>();
        using (var sha = SHA256.Create())
        {
            foreach (CpioEntry e in entries)
            {
                var f = new Fingerprint();
                f.Mode = e.Mode;
                f.Digest = sha.ComputeHash(e.Data);
                d[e.Name] = f;
            }
        }
        return d;
    }

    static void CheckCodename(byte[] props, string expected)
    {
        byte[] prefix = Encoding.ASCII.GetBytes("ro.product.system.device=");
        var found = new List<byte[]>();
        int start = 0;
        while (start <= props.Length)
        {
            int end = Array.IndexOf(props, (byte)'\n', start);
            int stop = end < 0 ? props.Length : end;
            int lineEnd = stop;
            if (lineEnd > start && props[lineEnd - 1] == (byte)'\r') lineEnd--;
            if (lineEnd - start >= prefix.Length)
            {
                bool match = true;
                for (int i = 0; i < prefix.Length; i++) if (props[start + i] != prefix[i]) { match = false; break; }
                if (match) found.Add(Slice(props, start + prefix.Length, lineEnd - start - prefix.Length));
            }
            if (end < 0) break;
            start = end + 1;
        }
        Require(found.Count == 1 && EqualBytes(found[0], Encoding.ASCII.GetBytes(expected)), "the stock vendor_boot is not for " + expected);
    }

    static bool IsDropProp(byte[] key)
    {
        for (int i = 0; i < DROP_PROPS.Length; i++) if (EqualBytes(key, DROP_PROPS[i])) return true;
        return false;
    }

    static byte[] DropProps(byte[] props)
    {
        using (var o = new MemoryStream())
        {
            int start = 0;
            while (start < props.Length)
            {
                int end = Array.IndexOf(props, (byte)'\n', start);
                int lineEnd = end < 0 ? props.Length : end + 1;
                int eq = Array.IndexOf(props, (byte)'=', start, lineEnd - start);
                int keyEnd = eq < 0 ? lineEnd : eq;
                byte[] key = Slice(props, start, keyEnd - start);
                if (!IsDropProp(key)) o.Write(props, start, lineEnd - start);
                start = lineEnd;
            }
            return o.ToArray();
        }
    }

    static void StripOldOverlay(List<CpioEntry> entries, OverlayData old, OverlayData src)
    {
        var owned = new HashSet<string>();
        foreach (string name in src.Files.Keys) owned.Add(name);
        foreach (LinkEntry le in src.Links) owned.Add(le.Name);
        owned.Add(PROP_DEFAULT);
        owned.Add(OVERLAY);
        if (src.Busybox != null) owned.Add(BUSYBOX);
        foreach (string n in src.BusyboxLinks) owned.Add(n);
        if (old.Manifest != null)
        {
            foreach (ManifestEntry me in old.Manifest)
            {
                if (me.Replaced)
                {
                    if (!owned.Contains(me.Path))
                        throw new Exception("the old Skyward overlay replaced " + me.Path + ", which this overlay cannot restore");
                }
                else
                {
                    string path = me.Path;
                    entries.RemoveAll(delegate(CpioEntry e) { return e.Name == path; });
                }
            }
        }
        else
        {
            var known = new HashSet<string>();
            known.Add(SYSTEM_INIT); known.Add(CONFIG); known.Add(FONT); known.Add(MONO); known.Add(MONO_LICENSE);
            known.Add(TASK_PROFILES); known.Add(MTP_RC); known.Add(BUSYBOX); known.Add(OVERLAY);
            byte[] rec = Encoding.ASCII.GetBytes("recovery");
            byte[] bb = Encoding.ASCII.GetBytes("busybox");
            entries.RemoveAll(delegate(CpioEntry e)
            {
                if (known.Contains(e.Name)) return true;
                if ((e.Mode & 0xF000u) == 0xA000u && e.Name.StartsWith("system/bin/") && (EqualBytes(e.Data, rec) || EqualBytes(e.Data, bb))) return true;
                return false;
            });
        }
        entries.RemoveAll(delegate(CpioEntry e) { return e.Name == "skyward" || e.Name.StartsWith("skyward/"); });
    }

    static void WriteManifest(List<CpioEntry> entries, Dictionary<string, Fingerprint> before)
    {
        var changes = new List<ManifestEntry>();
        using (var sha = SHA256.Create())
        {
            foreach (CpioEntry e in entries)
            {
                if (e.Name == OVERLAY) continue;
                byte[] digest = sha.ComputeHash(e.Data);
                Fingerprint old;
                bool unchanged = before.TryGetValue(e.Name, out old) && old.Mode == e.Mode && EqualBytes(old.Digest, digest);
                if (!unchanged)
                {
                    var me = new ManifestEntry();
                    me.Path = e.Name;
                    me.Replaced = before.ContainsKey(e.Name);
                    changes.Add(me);
                }
            }
        }
        var self = new ManifestEntry();
        self.Path = OVERLAY; self.Replaced = before.ContainsKey(OVERLAY);
        changes.Add(self);
        changes.Sort(delegate(ManifestEntry a, ManifestEntry b) { return string.CompareOrdinal(a.Path, b.Path); });
        var text = new StringBuilder();
        text.Append(MANIFEST_HEADER).Append('\n');
        foreach (ManifestEntry me in changes)
            text.Append(me.Replaced ? "replace " : "add ").Append(me.Path).Append('\n');
        EnsureEntry(entries, OVERLAY, 0x81A4u, Encoding.UTF8.GetBytes(text.ToString()));
    }

    public static byte[] Patch(byte[] target, OverlayData src)
    {
        VendorParts parts;
        List<CpioEntry> entries = DecodeRecoveryEntries(target, out parts);
        OverlayData old = FindEntry(entries, CONFIG) != null ? ExtractOverlayEntries(entries) : null;
        CpioEntry init = FindEntry(entries, INIT_RC);
        Require(init != null && ContainsBytes(init.Data, SERVICE_RECOVERY), "the recovery init does not start the expected recovery service");
        CpioEntry props = FindEntry(entries, PROP_DEFAULT);
        Require(props != null, "the recovery ramdisk has no " + PROP_DEFAULT);
        CheckCodename(props.Data, src.Codename);
        byte[] filtered = DropProps(props.Data);
        if (old != null) StripOldOverlay(entries, old, src);
        Require(FindEntry(entries, CONFIG) == null, "the old Skyward overlay was not fully removed");
        Dictionary<string, Fingerprint> before = Fingerprints(entries);
        props = FindEntry(entries, PROP_DEFAULT);
        Require(props != null && (props.Mode & 0xF000u) == 0x8000u, PROP_DEFAULT + " is not a regular file");
        props.Data = filtered;
        EnsureEntry(entries, RECOVERY, 0x81EDu, src.Files[RECOVERY]);
        EnsureEntry(entries, SYSTEM_INIT, 0x81EDu, src.Files[SYSTEM_INIT]);
        EnsureEntry(entries, CONFIG, 0x81A4u, src.Files[CONFIG]);
        EnsureEntry(entries, FONT, 0x81A4u, src.Files[FONT]);
        EnsureEntry(entries, MONO, 0x81A4u, src.Files[MONO]);
        EnsureEntry(entries, MONO_LICENSE, 0x81A4u, src.Files[MONO_LICENSE]);
        EnsureEntry(entries, MTP_RC, 0x81A4u, src.Files[MTP_RC]);
        if (FindEntry(entries, TASK_PROFILES) == null) EnsureEntry(entries, TASK_PROFILES, 0x81A4u, src.Files[TASK_PROFILES]);
        foreach (LinkEntry le in src.Links) EnsureEntry(entries, le.Name, 0xA1FFu, le.Target);
        if (src.Busybox != null && FindEntry(entries, BUSYBOX) == null)
        {
            EnsureEntry(entries, BUSYBOX, 0x81EDu, src.Busybox);
            foreach (string name in src.BusyboxLinks)
                if (FindEntry(entries, name) == null) EnsureEntry(entries, name, 0xA1FFu, Encoding.ASCII.GetBytes("busybox"));
        }
        WriteManifest(entries, before);
        byte[] patched = Rebuild(parts, FrameLegacy(BuildCpio(entries)));
        ParseVendorBoot(patched);
        return patched;
    }
}
'@

Add-Type -TypeDefinition $csharp -Language CSharp | Out-Null

function Show-Usage {
  Write-Host @"
Usage: flash_skyward.bat [options]

Fetches vendor_boot over fastboot, applies the Skyward overlay files in
lineflash\overlay to the selected slots (replacing an old Skyward overlay or
applying to a stock vendor_boot while keeping its stock files), and flashes the
patched vendor_boot back. Without --slot an interactive menu asks for slot 1-4.

Options:
  --slot active|a|b|both  Target slot (repeatable; default: interactive menu)
  --fastboot <path>       fastboot executable (default: lineflash\bin\fastboot.exe)
  --serial <serial>       device serial for fastboot -s
  --overlay <dir>         Skyward overlay folder (default: lineflash\overlay)
  --keep <dir>            Save fetched .before.img and patched .after.img here
                          (default: lineflash\bak for real flashes)
  --no-keep               Do not keep the images (use a temporary folder)
  --log <path>            Log file (default: lineflash\flash_skyward.log)
  --no-log                Do not write a log file
  --dry-run               Patch and verify locally, do not flash
  --help                  Show this help

Requires Windows PowerShell 5.1+ (built in) and a fastboot/fastbootd that supports
fetch vendor_boot (Android 12+ fastboot fetch; unlocked phone).
"@
}

$Fastboot = $null
$Serial = $null
$OverlayDir = Join-Path $script:LineDir "overlay"
$Keep = $null
$KeepExplicit = $false
$NoKeep = $false
$DryRun = $false
$LogFile = $null
$NoLog = $false
$SlotSpec = @()
$i = 0
while ($i -lt $args.Count) {
  $a = [string]$args[$i]
  switch ($a) {
    "--help" { Show-Usage; exit 0 }
    "-h" { Show-Usage; exit 0 }
    "--dry-run" { $DryRun = $true }
    "--fastboot" { $i++; if ($i -ge $args.Count) { throw "--fastboot needs a path" }; $Fastboot = [string]$args[$i] }
    "--serial" { $i++; if ($i -ge $args.Count) { throw "--serial needs a value" }; $Serial = [string]$args[$i] }
    "--overlay" { $i++; if ($i -ge $args.Count) { throw "--overlay needs a path" }; $OverlayDir = [string]$args[$i] }
    "--keep" { $i++; if ($i -ge $args.Count) { throw "--keep needs a path" }; $Keep = [string]$args[$i]; $KeepExplicit = $true }
    "--no-keep" { $NoKeep = $true }
    "--log" { $i++; if ($i -ge $args.Count) { throw "--log needs a path" }; $LogFile = [string]$args[$i] }
    "--no-log" { $NoLog = $true }
    "--slot" {
      $i++; if ($i -ge $args.Count) { throw "--slot needs active, a, b or both" }
      $s = ([string]$args[$i]).ToLowerInvariant()
      if ($s -ne "active" -and $s -ne "a" -and $s -ne "b" -and $s -ne "both") { throw "--slot must be active, a, b or both" }
      $SlotSpec += $s
    }
    default { throw "unknown argument: $a (use --help)" }
  }
  $i++
}

if (-not $NoKeep -and -not $KeepExplicit -and -not $DryRun) {
  $Keep = Join-Path $script:LineDir "bak"
}

$script:LogPath = $null
if (-not $NoLog) {
  if ([string]::IsNullOrEmpty($LogFile)) { $LogFile = Join-Path $script:LineDir "flash_skyward.log" }
  try {
    $logFull = [IO.Path]::GetFullPath($LogFile)
    $logDir = [IO.Path]::GetDirectoryName($logFull)
    if ($logDir -and -not (Test-Path -LiteralPath $logDir)) { New-Item -ItemType Directory -Path $logDir -Force | Out-Null }
    [IO.File]::WriteAllText($logFull, "", (New-Object System.Text.UTF8Encoding($false)))
    $script:LogPath = $logFull
  } catch {
    Write-Host ("warning: cannot write log file " + $LogFile + ": " + $_.Exception.Message)
  }
}

function Write-Log {
  param([string]$Message, [string]$Level = "INFO")
  $stamp = [DateTime]::Now.ToString("yyyy-MM-dd HH:mm:ss")
  foreach ($one in ($Message -split "[\r\n]+")) {
    $line = "[$stamp] [$Level] $one"
    Write-Host $line
    if ($script:LogPath) {
      try { Add-Content -LiteralPath $script:LogPath -Value $line -Encoding UTF8 } catch { }
    }
  }
}

if ($script:LogPath) {
  Write-Log ("=== Skyward lineflash log ===")
  Write-Log ("arguments: " + ($args -join " "))
}

if ([string]::IsNullOrEmpty($Fastboot)) {
  $candidate = Join-Path $script:LineDir "bin\fastboot.exe"
  if (Test-Path -LiteralPath $candidate) { $Fastboot = $candidate } else { $Fastboot = "fastboot" }
}
if (-not (Test-Path -LiteralPath $Fastboot) -and -not (Get-Command $Fastboot -ErrorAction SilentlyContinue)) {
  throw "fastboot executable not found: $Fastboot"
}
if (-not (Test-Path -LiteralPath $OverlayDir)) { throw "Skyward overlay folder not found: $OverlayDir" }

function Invoke-Fastboot {
  param([string[]]$FbArgs, [switch]$Quiet)
  $all = @()
  if ($script:Serial) { $all += "-s"; $all += $script:Serial }
  $all += $FbArgs
  $shown = @($script:Fastboot) + $all
  Write-Log ("`$ " + ($shown -join " ")) "DEBUG"
  $output = & $script:Fastboot @all 2>&1 | Out-String
  $code = $LASTEXITCODE
  $trimmed = $output.Trim()
  if ($trimmed.Length -gt 0) {
    Write-Log $trimmed "DEBUG"
  } else {
    Write-Log "(no output)" "DEBUG"
  }
  return @{ Code = $code; Output = $output }
}

function Fetch-VendorBoot {
  param([string]$Slot, [string]$OutPath)
  $attempts = @(
    @("fetch", "vendor_boot_$Slot", $OutPath),
    @("--slot", $Slot, "fetch", "vendor_boot", $OutPath)
  )
  $errors = @()
  foreach ($fbArgs in $attempts) {
    if (Test-Path -LiteralPath $OutPath) { Remove-Item -LiteralPath $OutPath -Force }
    $r = Invoke-Fastboot -FbArgs $fbArgs -Quiet
    if ($r.Code -eq 0 -and (Test-Path -LiteralPath $OutPath) -and ((Get-Item -LiteralPath $OutPath).Length -eq 134217728)) {
      return
    }
    $errors += ("fastboot " + ($fbArgs -join " ") + ": " + $r.Output.Trim())
  }
  throw ("could not fetch vendor_boot_$Slot over fastboot (need fastbootd with fetch:vendor_boot support and an unlocked phone):`n  " + ($errors -join "`n  "))
}

$temp = $null
try {
  $r = Invoke-Fastboot -FbArgs @("devices") -Quiet
  $devices = @($r.Output -split "[\r\n]+" | Where-Object { $_ -match "`tfastboot(D)?$" })
  if ($devices.Count -eq 0) { throw "no fastboot device found; connect the phone in fastboot/fastbootd mode" }
  if ($devices.Count -gt 1 -and -not $Serial) { throw "$($devices.Count) fastboot devices found; pass --serial" }

  if ($Keep) {
    $work = [IO.Path]::GetFullPath($Keep)
    if (-not (Test-Path -LiteralPath $work)) { New-Item -ItemType Directory -Path $work -Force | Out-Null }
    Write-Log ("image backup folder: " + $work)
  } else {
    $temp = Join-Path ([IO.Path]::GetTempPath()) ("skyward-lineflash-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $temp -Force | Out-Null
    $work = $temp
    Write-Log "image backup: temporary folder (use --keep <dir> to save images)"
  }

  $overlay = [SkywardLineFlash]::LoadOverlayDirectory($OverlayDir)
  Write-Log ("Skyward overlay: " + $OverlayDir + " (for " + $overlay.Codename + ")")
  Write-Log ("fastboot: " + $Fastboot + $(if ($Serial) { " (serial " + $Serial + ")" } else { "" }))

  $currentSlot = $null
  $rCur = Invoke-Fastboot -FbArgs @("getvar", "current-slot") -Quiet
  $mCur = [regex]::Match($rCur.Output, "current-slot:\s*([ab])")
  if ($mCur.Success) { $currentSlot = $mCur.Groups[1].Value.ToLowerInvariant() }

  $Slots = @()
  if ($SlotSpec.Count -gt 0) {
    foreach ($spec in $SlotSpec) {
      if ($spec -eq "both") {
        foreach ($x in @("a", "b")) { if ($Slots -notcontains $x) { $Slots += $x } }
      } elseif ($spec -eq "active") {
        if (-not $currentSlot) { throw "could not read active slot with fastboot getvar current-slot" }
        if ($Slots -notcontains $currentSlot) { $Slots += $currentSlot }
      } else {
        if ($Slots -notcontains $spec) { $Slots += $spec }
      }
    }
  } else {
    Write-Log ""
    if ($currentSlot) { Write-Log "1. Active slot ($currentSlot)" } else { Write-Log "1. Active slot" }
    Write-Log "2. Slot A"
    Write-Log "3. Slot B"
    Write-Log "4. Both slots"
    while ($true) {
      $choice = (Read-Host "Select target (1-4)").Trim()
      if ($choice -eq "1") {
        if (-not $currentSlot) { throw "could not read active slot with fastboot getvar current-slot" }
        $Slots = @($currentSlot); break
      } elseif ($choice -eq "2") { $Slots = @("a"); break }
      elseif ($choice -eq "3") { $Slots = @("b"); break }
      elseif ($choice -eq "4") { $Slots = @("a", "b"); break }
      Write-Log "Please enter 1, 2, 3 or 4."
    }
  }
  Write-Log ("selected slots: " + ($Slots -join ", "))

  $targets = @()
  foreach ($slot in $Slots) {
    $beforePath = Join-Path $work "vendor_boot_$slot.before.img"
    Write-Log "fetching vendor_boot_$slot..."
    Fetch-VendorBoot -Slot $slot -OutPath $beforePath
    $bytes = [IO.File]::ReadAllBytes($beforePath)
    $codename = $null
    try { $codename = [SkywardLineFlash]::GetSkywardCodename($bytes) } catch { throw "slot ${slot}: $($_.Exception.Message)" }
    if ($null -eq $codename) {
      Write-Log "slot ${slot}: stock vendor_boot (will apply Skyward overlay and keep stock files)"
    } else {
      Write-Log "slot ${slot}: existing Skyward overlay for $codename (will replace it)"
    }
    $targets += @{ Slot = $slot; Bytes = $bytes; Existing = $codename; Before = $beforePath }
  }

  $patched = @()
  foreach ($item in $targets) {
    $slot = $item.Slot
    if ($item.Existing) {
      Write-Log "slot ${slot}: replacing old Skyward overlay with $($OverlayDir)..."
    } else {
      Write-Log "slot ${slot}: applying Skyward overlay to stock vendor_boot..."
    }
    $newBytes = [SkywardLineFlash]::Patch($item.Bytes, $overlay)
    $afterPath = Join-Path $work "vendor_boot_$slot.after.img"
    [IO.File]::WriteAllBytes($afterPath, $newBytes)
    Write-Log ("slot ${slot}: patched " + $afterPath + " sha256=" + [SkywardLineFlash]::HashHex($newBytes))
    $patched += @{ Slot = $slot; Path = $afterPath }
  }

  if ($DryRun) {
    Write-Log "dry run: not flashing"
    if (-not $Keep) { Write-Log "dry run output was temporary; pass --keep <dir> to keep patched images" }
    exit 0
  }

  foreach ($item in $patched) {
    $slot = $item.Slot
    Write-Log "flashing vendor_boot_$slot..."
    $r = Invoke-Fastboot -FbArgs @("flash", "vendor_boot_$slot", $item.Path)
    if ($r.Code -ne 0) { throw "fastboot flash vendor_boot_$slot failed with exit code $($r.Code)" }
    Write-Log "slot ${slot}: flashed"
  }
  Write-Log "done. Reboot to recovery to use the updated Skyward."
}
catch {
  Write-Log ("error: " + $_.Exception.Message)
  exit 1
}
finally {
  if ($temp -and (Test-Path -LiteralPath $temp)) { Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue }
}
