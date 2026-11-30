#!/usr/bin/python3
"""Run the same validation as the installed Roozlet binary."""
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[1]
raise SystemExit(subprocess.call([str(root / "scripts/dev-run.sh"), "--check-data"]))
