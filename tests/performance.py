"""Windows Release workload. Run python tests/performance.py [build] at 100% DPI.
Uses a fresh workspace in .preview and writes results.json there. Do not interact
with the test window. CPU values are process milliseconds, memory is in MiB.
Optional --render skips I/O timings. --burst checks rapid task completion.
Use --steady to measure four consecutive 5-second board hover samples.
"""

import json
import subprocess
import sys
import time
import uuid
from pathlib import Path

root = Path(__file__).resolve().parents[1]
bin = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "build"
tmp = root / ".preview" / ("自动化 验证-" + str(uuid.uuid4()))
tmp.mkdir(parents=True)
print(tmp, flush=True)
arg = "--profile=" + str(tmp / "data")
launch = time.perf_counter()
app = subprocess.Popen(
    [bin / "TongyeRust.exe", arg, "--background"],
    stderr=open(tmp / "err.log", "wb"),
    creationflags=subprocess.CREATE_NO_WINDOW,
)
assert app.pid


def start():
    return subprocess.Popen(
        [bin / "TongyeRustMcp.exe", arg],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf8",
        creationflags=subprocess.CREATE_NO_WINDOW,
    )


try:
    for _ in range(200):
        time.sleep(0.03)
        assert app.poll() is None, (tmp / "err.log").read_text()
        with start() as probe:
            stdout, _ = probe.communicate(
                json.dumps(dict(jsonrpc="2.0", id=0, method="ping")) + "\n", timeout=8
            )
        if stdout:
            break
    else:
        raise TimeoutError("Desktop not ready")
    client = start()
    n = 0

    def msg(name, p=None):
        global n
        n += 1
        client.stdin.write(
            json.dumps(dict(jsonrpc="2.0", id=n, method=name, params=p or {})) + "\n"
        )
        client.stdin.flush()
        line = client.stdout.readline()
        assert line, client.stderr.read() if client.poll() is not None else "EOF"
        r = json.loads(line)
        assert r["id"] == n, r
        return r["result"]

    assert "tools" in msg("initialize")["capabilities"]
    tools = {t["name"]: t for t in msg("tools/list")["tools"]}
    assert len(tools) == 87

    def run(method, **args):
        fields = tools[method]["inputSchema"]["properties"]
        if "workspaceId" in fields:
            args.setdefault("workspaceId", space)
        if "requestId" in fields:
            args.setdefault("requestId", run("operations.new_request")["requestId"])
        response = msg("tools/call", dict(name=method, arguments=args))
        assert not response.get("isError"), response
        return response.get("structuredContent")

    space = run("workspaces.list")["workspaces"][0]["workspaceId"]
    import statistics as st
    import ctypes as ct
    from ctypes.wintypes import DWORD, RECT

    k = ct.windll.kernel32
    u = ct.windll.user32
    u.SetProcessDPIAware()
    handle = ct.c_void_p(int(app._handle))

    class Mem(ct.Structure):
        _fields_ = [("cb", DWORD), ("faults", DWORD)] + [
            (x, ct.c_size_t) for x in "peak working a b c d e f private".split()
        ]

    def sample():
        t = (ct.c_ulonglong * 4)()
        assert k.GetProcessTimes(handle, *[ct.byref(t, i * 8) for i in range(4)])
        m = Mem()
        m.cb = ct.sizeof(m)
        assert ct.windll.psapi.GetProcessMemoryInfo(handle, ct.byref(m), m.cb)
        return ((t[2] + t[3]) / 10000, m.working / 1048576, m.private / 1048576)

    result = {}

    def phase(name, func, seconds=3):
        t0 = time.perf_counter()
        old = sample()[0]
        n = 0
        while time.perf_counter() - t0 < seconds:
            func(n)
            n += 1
            time.sleep(max(0, t0 + n / 60 - time.perf_counter()))
        cpu, ws, mem = sample()
        result[name] = dict(
            cpu=round(cpu - old, 1), ws=round(ws, 1), private=round(mem, 1), events=n
        )
        print(name, result[name], flush=True)

    def bench(name, func, n):
        data = []
        for i in range(n + 2):
            t0 = time.perf_counter()
            func(i)
            if i >= 2:
                data.append((time.perf_counter() - t0) * 1000)
        result[name] = dict(
            median=round(st.median(data), 2), p90=round(sorted(data)[int(n * 0.9)], 2)
        )
        print(name, result[name], flush=True)

    result["startup"] = round((time.perf_counter() - launch) * 1000)
    print("ready ms", result["startup"], flush=True)
    overview = run("workspace.overview")
    assert not overview["count"]

    def seed():
        for j, column in enumerate(overview["columns"][:3]):
            f = tmp / f"tasks{j}.csv"
            f.write_text(
                "标题,描述,标签\n"
                + "".join(
                    f"任务 Test {i:05} 设计和操作测试,项目内容,{i % 15}验收\n"
                    for i in range(j, 10000, 3)
                ),
                encoding="utf-8",
            )
            imp = str(uuid.uuid4())
            plan = run(
                "imports.read", importId=imp, path=str(f), columnId=column["id"]
            )["plan"]
            run("imports.preview", importId=imp, plan=plan)
            run("imports.commit", importId=imp, plan=plan)
        assert run("workspace.overview")["count"] == 10000
        print("seeded", tmp)

    def show_board():
        run("app.set_visible", visible=True)
        time.sleep(1)
        wins = []

        def enum(hwnd, _):
            pid = DWORD()
            u.GetWindowThreadProcessId(hwnd, ct.byref(pid))
            if pid.value == app.pid and u.IsWindowVisible(hwnd):
                rc = RECT()
                u.GetWindowRect(hwnd, ct.byref(rc))
                if rc.right - rc.left > 800:
                    wins.append(hwnd)
            return True

        u.EnumWindows(ct.WINFUNCTYPE(ct.c_int, ct.c_int, ct.c_int)(enum), 0)
        hwnd = wins[0]
        u.SetWindowPos(hwnd, 0, 0, 0, 1280, 754, 22)
        time.sleep(1.3)
        return hwnd

    if "--burst" in sys.argv:
        lane = overview["columns"][0]["id"]
        for i in range(8):
            run("tasks.create", title=f"连续任务{i}", columnId=lane)
        hwnd = show_board()
        time.sleep(1.5)
        for i in range(8):
            pos = 232 + (138 + i * 52) * 65536
            for event, buttons in [(512, 0), (513, 1), (514, 0)]:
                assert u.PostMessageW(hwnd, event, buttons, pos)
            time.sleep(0.009)
        time.sleep(0.8)
        for _ in range(100):
            if not run("app.status")["busy"]:
                break
            time.sleep(0.05)
        items = run("tasks.list", columnId=lane)["items"]
        count = sum(t["completed"] for t in items)
        print(f"burst: {count}/8", flush=True)
        run("app.quit")
        app.wait(12)
        client.communicate(timeout=8)
        assert count == 8, "One or more clicks were lost"
        sys.exit(0)

    seed()
    key = run("tasks.list", query="09998")["items"][0]["id"]
    anchors = [run("tasks.list", query=q)["items"][0] for q in ("00003", "09997")]

    def move_task(i):
        # Far-apart anchors force an order change on every drop.
        dest = anchors[i % 2]
        run("tasks.move", id=key, columnId=dest["columnId"],
            beforeId=dest["id"], isManual=True)

    def edit(i):
        run("tasks.update", id=key, field="completed", value=bool(i % 2))

    def query(i):
        run("tasks.list", query="missing")

    def chinese(i):
        run("tasks.list", query="未命中")

    if "--probe" in sys.argv:
        # A controller alternates two isolated processes so disk contention
        # affects both versions in the same time interval.
        print("probe ready", flush=True)
        for line in sys.stdin:
            name, i = json.loads(line)
            t0 = time.perf_counter()
            {"edit": edit, "move": move_task, "query": query, "chinese": chinese}[name](i)
            print((time.perf_counter() - t0) * 1000, flush=True)
        run("app.quit")
        app.wait(12)
        client.communicate(timeout=8)
        sys.exit(0)

    if "--render" not in sys.argv and "--steady" not in sys.argv:
        bench("query", query, 25)
        bench("chinese", chinese, 25)
        bench("edit", edit, 24)
        bench("move", move_task, 24)
    time.sleep(1)
    phase("background", lambda i: None, 2)
    hwnd = show_board()
    phase("idle", lambda i: None)

    def move(i):
        x = 230 + (i // 15 % 3) * 340
        y = 135 + int(480 * abs((i % 56) / 28 - 1))
        u.PostMessageW(hwnd, 512, 0, x + 65536 * y)

    phase("same_row", lambda i: u.PostMessageW(hwnd, 512, 0, 252 + (i % 10) + 65536*141))
    assert not u.IsIconic(hwnd)
    if "--steady" in sys.argv:
        phase("warmup", move, 2)
        for i in range(4):
            phase(f"hover{i}", move, 5)
        (tmp / "results.json").write_text(json.dumps(result, indent=2))
        run("app.quit")
        assert app.wait(12) == 0
        client.communicate(timeout=8)
        sys.exit(0)
    if "--presentmon" in sys.argv:
        monitor = Path(sys.argv[sys.argv.index("--presentmon") + 1]).resolve()
        with (tmp / "presentmon.log").open("wb") as log:
            capture = subprocess.Popen([
                monitor, "--process_id", str(app.pid),
                "--session_name", "Tongye-" + str(app.pid),
                "--timed", "6", "--terminate_after_timed", "--no_console_stats",
                "--output_file", tmp / "frames.csv", "--v1_metrics",
            ], creationflags=subprocess.CREATE_NO_WINDOW, stdout=log, stderr=log)
            time.sleep(0.5)
            phase("hover", move, 5)
            assert capture.wait(timeout=12) == 0, (tmp / "presentmon.log").read_text(errors="replace")
    else:
        phase("hover", move, 5)
    assert not u.IsIconic(hwnd)
    time.sleep(0.5)
    for event, v in [(512, 0), (513, 1), (514, 0)]:
        u.PostMessageW(hwnd, event, v, 800 + 65536 * 31)
        time.sleep(0.08)
    for ch in "Test":
        u.PostMessageW(hwnd, 258, ord(ch), 1)
        time.sleep(0.16)
    time.sleep(0.7)
    phase("match", move, 5)
    time.sleep(0.5)
    run("note.set_visible", visible=True)
    time.sleep(1.5)
    phase("island", lambda i: None)
    run("app.set_visible", visible=False)
    time.sleep(1)
    phase("only_island", lambda i: None)
    run("note.set_visible", visible=False)
    time.sleep(2)
    phase("hidden", lambda i: None)
    run("app.set_visible", visible=True)
    time.sleep(1.0)
    assert run("app.status")["visible"]
    phase("resumed", lambda i: None, 1)
    (tmp / "results.json").write_text(json.dumps(result, indent=2))
    run("app.quit")
    assert app.wait(12) == 0
    client.communicate(timeout=8)
finally:
    if app.poll() is None:
        app.terminate()
        app.wait(8)
