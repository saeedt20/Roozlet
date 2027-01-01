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


def window(title):
    """The handle and place of the window whose title ends with these words."""
    found = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def visit(handle, _):
        text = ctypes.create_unicode_buffer(200)
        user.GetWindowTextW(ctypes.c_void_p(handle), text, 200)
        if user.IsWindowVisible(ctypes.c_void_p(handle)) and text.value.endswith(title):
            place = wintypes.RECT()
            user.GetWindowRect(ctypes.c_void_p(handle), ctypes.byref(place))
            found.append((handle, (place.left, place.top, place.right, place.bottom)))
        return True

    user.EnumWindows(visit, None)
    return found[0] if found else (None, None)


def run(command, wait=2.5):
    subprocess.Popen([str(PROGRAM), command])
    time.sleep(wait)


def key(code):
    user.keybd_event(code, 0, 0, 0)
    user.keybd_event(code, 0, 2, 0)


def click(x, y, button=2):
    user.SetCursorPos(int(x), int(y))
    time.sleep(0.05)
    user.mouse_event(button, 0, 0, 0, 0)
    user.mouse_event(button * 2, 0, 0, 0, 0)


def watch(name, action, seconds=0.6):
    """Record the screen during an effect and count the pictures that differ."""
    action()
    start, frames = time.time(), []
    while time.time() - start < seconds:
        frames.append((time.time() - start, grab()))
    changes = [now for before, now in zip(frames, frames[1:]) if before[1][2] != now[1][2]]
    last = changes[-1][0] if changes else 0
    print(f"{name}: {len(changes)} different pictures until {last * 1000:.0f} ms ({len(frames)} taken)")
    for index in range(0, len(changes), max(1, len(changes) // 4)):
        save(f"{name}-{index}", changes[index][1])


CALENDAR, SETTINGS = "\u062a\u0642\u0648\u06cc\u0645", "\u062a\u0646\u0638\u06cc\u0645\u0627\u062a"
PAGE_DOWN, PAGE_UP, LEFT = 0x22, 0x21, 0x25
sys.stdout.reconfigure(encoding="utf-8")
print(sys.getwindowsversion(), user.GetSystemMetrics(0), user.GetSystemMetrics(1))
# Put the runner's console away and show a plain desktop.
subprocess.run(["powershell", "-c", "(New-Object -ComObject Shell.Application).MinimizeAll()"])
time.sleep(1)
run("--calendar", 8)
user.SetCursorPos(5, 600)
time.sleep(1)
save("1-calendar", grab())
handle, place = window(CALENDAR)
print("calendar", place)
watch("next-month", lambda: key(PAGE_DOWN))
watch("previous-month", lambda: key(PAGE_UP))
watch("next-day", lambda: key(LEFT))
time.sleep(0.5)
watch("minimize", lambda: user.ShowWindowAsync(ctypes.c_void_p(handle), 6))
time.sleep(0.5)
watch("restore", lambda: user.ShowWindowAsync(ctypes.c_void_p(handle), 9))
time.sleep(0.5)
watch("maximize", lambda: user.ShowWindowAsync(ctypes.c_void_p(handle), 3))
time.sleep(1)
save("2-maximized", grab())
user.ShowWindowAsync(ctypes.c_void_p(handle), 9)
time.sleep(1)
watch("to-settings", lambda: subprocess.Popen([str(PROGRAM), "--settings"]), 1.2)
time.sleep(1)
save("3-settings", grab())
left, top, right, bottom = window(SETTINGS)[1]
watch("toggle", lambda: click(left + 327, top + 259))
time.sleep(0.5)
save("4-toggled", grab())
watch("tab", lambda: click(left + 484, top + 65))
time.sleep(0.5)
save("5-desktop-settings", grab())
key(0x1B)
time.sleep(1)
key(0x24)  # Home
time.sleep(0.6)
save("6-first-day", grab())
user.keybd_event(0x10, 0, 0, 0)
key(0x79)
user.keybd_event(0x10, 0, 2, 0)
time.sleep(0.8)
save("7-picker", grab())
key(0x1B)
time.sleep(0.5)
user.keybd_event(0x11, 0, 0, 0)
key(0x4E)
user.keybd_event(0x11, 0, 2, 0)
time.sleep(1.5)
save("8-note", grab())
place = window("\u0627\u0641\u0632\u0648\u062f\u0646")[1]
print("dialog", place)
if place:
    click((place[0] + place[2]) / 2, place[1] + 168)
    time.sleep(0.8)
    save("8-note-choice", grab())
    key(0x1B)
    time.sleep(0.5)
key(0x1B)
time.sleep(0.8)
key(0x1B)
time.sleep(0.8)
card = window("\u0648\u06cc\u062c\u062a")[1]
print("card", card)
x, y = (card[0] + card[2]) / 2, card[1] + 60


def front():
    text = ctypes.create_unicode_buffer(200)
    handle = ctypes.c_void_p(user.GetForegroundWindow())
    user.GetWindowTextW(handle, text, 200)
    kind = ctypes.create_unicode_buffer(200)
    user.GetClassNameW(handle, kind, 200)
    return handle.value, text.value, kind.value


user.WindowFromPoint.restype = ctypes.c_void_p


def popups():
    found = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def visit(handle, _):
        kind = ctypes.create_unicode_buffer(200)
        handle = ctypes.c_void_p(handle)
        user.GetClassNameW(handle, kind, 200)
        if kind.value.startswith("gdkWindow") and user.IsWindowVisible(handle):
            place = wintypes.RECT()
            user.GetWindowRect(handle, ctypes.byref(place))
            found.append((handle.value, kind.value[9:], place.left, place.top, place.right, place.bottom))
        return True

    user.EnumWindows(visit, None)
    return found, front()[0], user.GetAsyncKeyState(0x1B)


def trace(name, hold):
    user.SetCursorPos(int(x) + 5, int(y))
    time.sleep(0.5)
    print(name, "before", popups())
    start, last = time.time(), None
    user.mouse_event(8, 0, 0, 0, 0)
    released = False
    while time.time() - start < 1.2:
        if not released and time.time() - start >= hold:
            user.mouse_event(16, 0, 0, 0, 0)
            released = True
        now = popups()
        if now != last:
            print(name, f"{(time.time() - start) * 1000:.0f} ms", now)
            last = now
        time.sleep(0.004)
    save(f"9-card-menu-{name}", grab())
    key(0x1B)
    time.sleep(0.5)




def state(name):
    now = popups()
    print("state", name, "menu open:", any(w[1] == "Temp" and w[5] - w[3] > 300 for w in now[0]), now)


def open_menu():
    user.SetCursorPos(int(x) + 5, int(y))
    time.sleep(0.3)
    click(x, y, 8)
    time.sleep(0.6)


trace("quick", 0)
trace("held", 0.09)
open_menu()
state("before Escape")
key(0x1B)
time.sleep(0.5)
state("after Escape")
open_menu()
state("before a click on the desktop")
click(300, 650)
time.sleep(0.5)
state("after a click on the desktop")
open_menu()
state("from the desktop")
key(0x28)
key(0x0D)  # The first item opens the calendar.
time.sleep(1.5)
print("front after the first item", front())
user.SetWindowPos(ctypes.c_void_p(window(CALENDAR)[0]), None, 0, 100, 660, 600, 4)
time.sleep(0.8)
print("front with the calendar", front())
click(900, 200, 8)
time.sleep(0.6)
state("beside the calendar")
save("9-menu-beside", grab())
key(0x1B)
time.sleep(0.5)
click(x, y)
click(x, y)
time.sleep(2)
print("front after double click", front())
save("9-opened", grab())
subprocess.run(["taskkill", "/f", "/im", "rooz.exe"])
settings = Path(os.environ["APPDATA"]) / "rooz/config.json"
print(settings, settings.exists())
settings.write_text('{"language":"en","digits":"latin","appearance":{"theme":"light","season":"summer"}}')
run("--calendar", 6)
user.SetCursorPos(5, 600)
time.sleep(0.5)
save("10-light", grab())
run("--settings", 2)
save("11-light-settings", grab())
