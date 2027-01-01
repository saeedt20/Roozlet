"""Use the published 0.6.0, then install the new version over the running program."""
import datetime, json, os, pathlib, sqlite3, subprocess, sys, time

old, new = sys.argv[1:3]
rooz = pathlib.Path(os.environ["LOCALAPPDATA"]) / "Programs/Roozlet/bin/rooz.exe"
home = pathlib.Path(os.environ["APPDATA"]) / "rooz"


def version():
    return subprocess.run([str(rooz), "--version"], capture_output=True, text=True).stdout.strip()


def start():
    subprocess.Popen([str(rooz), "--calendar"])
    time.sleep(6)


def stop():
    subprocess.run([str(rooz), "--quit"])
    time.sleep(2)


def running():
    return subprocess.run(["tasklist", "/fi", "imagename eq rooz.exe", "/nh"], capture_output=True, text=True).stdout.count("rooz.exe")


subprocess.run([old, "/S"], check=True)
print("UPGRADE old", version())
home.mkdir(parents=True, exist_ok=True)
(home / "config.json").write_text(json.dumps({"schema_version": 1, "language": "en", "digits": "persian", "appearance": {"style": "seasonal", "season": "spring", "theme": "light", "text_scale": 1.1}, "window": {"position": [300, 200], "locked": True}}))
start()
subprocess.run([str(rooz), "--personal"])
time.sleep(2)
stop()
database = next(path for path in pathlib.Path(os.environ["APPDATA"]).rglob("*") if path.suffix in (".db", ".sqlite", ".sqlite3") and "ooz" in str(path))
store = sqlite3.connect(database)
store.execute("insert into items values('t1','Synthetic upgrade note','Body',?,'note','none',0,'09:00',0)", (datetime.date.today().isoformat(),))
store.commit()
store.close()
before = json.loads((home / "config.json").read_text(encoding="utf-8"))
start()
print("UPGRADE running before", running())
print("UPGRADE installer", subprocess.run([new, "/S"]).returncode)
print("UPGRADE new", version(), "running after", running())
start()
print("UPGRADE started", running())
stop()
print("UPGRADE stopped", running())
after = json.loads((home / "config.json").read_text(encoding="utf-8"))
print("UPGRADE preferences unchanged", before == after, {key for key in before | after if before.get(key) != after.get(key)})
print("UPGRADE notes", sqlite3.connect(database).execute("select title, body from items").fetchall())
(home / "config.json").unlink()
