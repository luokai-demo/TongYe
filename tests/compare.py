"""Compare two local Release directories on one drive, alternating per operation."""
import json
import statistics
import subprocess
import sys
import uuid
from pathlib import Path

script = Path(__file__).with_name("performance.py").resolve()
out = script.parents[1] / ".preview" / ("paired-" + str(uuid.uuid4()))
out.mkdir(parents=True)
print(out, flush=True)
before, after = sys.argv[1:3]
count = int(sys.argv[3]) if len(sys.argv) > 3 else 144
if count < 1:
    raise ValueError("Expected a positive sample count")
workers = []
samples = {}
try:
    for binary in (before, after):
        w = subprocess.Popen(
            [sys.executable, "-u", script, binary, "--probe"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )
        workers.append(w)
        for line in w.stdout:
            if line.strip() == "probe ready":
                break
        else:
            raise RuntimeError("Could not start " + binary)
    for name in ("query", "chinese", "edit", "move"):
        samples[name] = data = [[], []]
        for i in range(count + 4):
            for j in (i % 2, 1 - i % 2):
                w = workers[j]
                w.stdin.write(json.dumps([name, i]) + "\n")
                w.stdin.flush()
                ms = float(w.stdout.readline())
                if i >= 4:
                    data[j].append(ms)
        for label, row in zip(("before", "after"), data):
            print(name, label, "median", round(statistics.median(row), 3),
                  "p95", round(sorted(row)[int(len(row)*.95)], 3), flush=True)
        (out / "results.json").write_text(json.dumps(samples, indent=2))
finally:
    for w in workers:
        w.stdin.close()
        try:
            w.wait(20)
        except subprocess.TimeoutExpired:
            w.terminate()
            w.wait(8)
        if w.returncode:
            print("Probe failed:", w.returncode, file=sys.stderr)
if any(w.returncode for w in workers):
    raise RuntimeError("A worker exited abnormally")
