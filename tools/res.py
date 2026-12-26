"""Кладёт в exe иконку, манифест и версию. python res.py <exe> <ico>"""
import ctypes, struct, sys
from ctypes import wintypes as W
from PIL import Image, ImageDraw
exe, ico = sys.argv[1:3]
N = 1024
img = Image.new("RGB", (N, N))
img.putdata([(int(176 - 97 * t), int(140 - 33 * t), 255) for y in range(N) for x in range(N) for t in [(x + y) / (2 * N)]])
mask = Image.new("L", (N, N)); ImageDraw.Draw(mask).rounded_rectangle((20, 20, N - 21, N - 21), 280, fill=255)
img = img.convert("RGBA"); img.putalpha(mask); d = ImageDraw.Draw(img)
for i, h in enumerate((.14, .30, .20, .34, .12)):
    x = N / 2 + (i - 2) * N * .14; w = N * .04
    d.rounded_rectangle((x - w, N / 2 - h * N, x + w, N / 2 + h * N), w, fill="white")
img.resize((256, 256), Image.LANCZOS).save(ico, sizes=[(s, s) for s in (16, 20, 24, 32, 48, 64, 128, 256)])
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.BeginUpdateResourceW.restype = W.HANDLE
k.UpdateResourceW.argtypes = [W.HANDLE, ctypes.c_void_p, ctypes.c_void_p, W.WORD, ctypes.c_char_p, W.DWORD]
k.EndUpdateResourceW.argtypes = [W.HANDLE, W.BOOL]
h = k.BeginUpdateResourceW(exe, False)
def put(kind, id, data):
    if not k.UpdateResourceW(h, kind, id, 1033, data, len(data)): raise ctypes.WinError(ctypes.get_last_error())
raw = open(ico, "rb").read(); count = struct.unpack_from("<H", raw, 4)[0]
group = struct.pack("<HHH", 0, 1, count)
for i in range(count):
    e = struct.unpack_from("<BBBBHHII", raw, 6 + 16 * i)
    put(3, i + 1, raw[e[7]:e[7] + e[6]]); group += struct.pack("<BBBBHHIH", *e[:7], i + 1)
put(14, 1, group)
put(24, 1, b'''<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
</assembly>''')
def node(key, value=b"", text=None, kids=()):
    if text is not None: value = (text + "\0").encode("utf-16le")
    n = len(value) // 2 if text is not None else len(value)
    out = struct.pack("<HH", n, int(text is not None)) + (key + "\0").encode("utf-16le")
    pad = lambda b, o=2: b + b"\0" * (-(len(b) + o) % 4)
    out = pad(out) + value
    for c in kids: out = pad(out) + c
    return struct.pack("<H", len(out) + 2) + out
fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, 14 << 16, 0, 14 << 16, 0, 63, 0, 0x40004, 1, 0, 0, 0)
strings = [node(a, text=b) for a, b in (("FileDescription", "TuneStrip"), ("ProductName", "TuneStrip"), ("CompanyName", "pipojups"), ("LegalCopyright", "Copyright (c) 2026 pipojups, MIT License"), ("FileVersion", "14.0.0"), ("ProductVersion", "14.0.0"), ("OriginalFilename", "TuneStrip.exe"))]
put(16, 1, node("VS_VERSION_INFO", fixed, kids=[
    node("StringFileInfo", text="", kids=[node("040904B0", text="", kids=strings)]),
    node("VarFileInfo", text="", kids=[node("Translation", struct.pack("<HH", 0x409, 1200))])]))
if not k.EndUpdateResourceW(h, False): raise ctypes.WinError(ctypes.get_last_error())
