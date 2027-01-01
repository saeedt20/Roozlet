#!/usr/bin/env python3
"""Start the installed Roozlet on Windows and take pictures of its windows."""

import ctypes, os, struct, subprocess, sys, time, zlib
from ctypes import wintypes
from pathlib import Path

user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
for function in (user.GetDC, user.GetWindowDC, gdi.CreateCompatibleDC, gdi.CreateCompatibleBitmap, gdi.SelectObject, user.FindWindowW):
    function.restype = ctypes.c_void_p
user.SetProcessDPIAware()
OUT = Path(sys.argv[1])
OUT.mkdir(parents=True, exist_ok=True)
PROGRAM = Path(os.environ["LOCALAPPDATA"]) / "Programs/Roozlet/bin/rooz.exe"


def grab():
    width, height = user.GetSystemMetrics(0), user.GetSystemMetrics(1)
    screen = ctypes.c_void_p(user.GetDC(None))
    memory = ctypes.c_void_p(gdi.CreateCompatibleDC(screen))
    bitmap = ctypes.c_void_p(gdi.CreateCompatibleBitmap(screen, width, height))
    gdi.SelectObject(memory, bitmap)
    gdi.BitBlt(memory, 0, 0, width, height, screen, 0, 0, 0x40CC0020)
    header = struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
    data = ctypes.create_string_buffer(width * height * 4)
    gdi.GetDIBits(memory, bitmap, 0, height, data, ctypes.create_string_buffer(header + bytes(1024)), 0)
    gdi.DeleteObject(bitmap)
    gdi.DeleteDC(memory)
    user.ReleaseDC(None, screen)
    return width, height, data.raw


def save(name, picture):
    width, height, data = picture
    rgb = bytearray(width * height * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = data[2::4], data[1::4], data[0::4]
    rows = b"".join(b"\0" + rgb[y * width * 3 : (y + 1) * width * 3] for y in range(height))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    head = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    (OUT / f"{name}.png").write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b"")
    )


user.SystemParametersInfoW(20, 0, None, 0)
save("0-desktop", grab())
subprocess.Popen([str(PROGRAM), "--calendar"])
frames = []
start = time.time()
while time.time() - start < 12:
    frames.append((time.time() - start, grab()))
    time.sleep(0.25)
save("1-calendar", frames[-1][1])
subprocess.Popen([str(PROGRAM), "--settings"])
time.sleep(4)
save("2-settings", grab())
print(sys.getwindowsversion(), user.GetSystemMetrics(0), user.GetSystemMetrics(1), len(frames))
