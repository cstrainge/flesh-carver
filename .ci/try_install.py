"""Installs flesh-carver from its packages, outside of the repository, and tries it."""
import os, pathlib, subprocess, sys, tarfile, tempfile, time
repo = pathlib.Path(sys.argv[1]).resolve(); extra = sys.argv[2:]
def run(*a, **k):
    print("+", *a, flush=True); return subprocess.run([str(x) for x in a], check=True, **k)
run("cargo", "package", "--workspace", "--no-verify", "--locked", cwd=repo)
base = pathlib.Path(tempfile.mkdtemp(prefix="fc-install-"))
at = {}
for f in (repo / "target/package").glob("flesh-*.crate"):
    with tarfile.open(f) as t: t.extractall(base / "src", filter="data")
    at[f.name[:-len("-0.0.0.crate")]] = (base / "src" / f.name[:-6]).as_posix()
assert len(at) == 7, at
patch = [x for n, p in at.items() if n != "flesh-carver" for x in ("--config", f'patch.crates-io.{n}.path="{p}"')]
work = base / "empty"; work.mkdir()
env = {k: v for k, v in os.environ.items() if not k.startswith("CARGO_MANIFEST")}
env["CARGO_TARGET_DIR"] = str(base / "target")
t = time.time()
run("cargo", "install", "--path", at["flesh-carver"], "--root", base / "root", *extra, *patch, cwd=work, env=env)
print("installed in", round(time.time() - t), "s")
exe = base / "root/bin" / ("flesh-carver.exe" if os.name == "nt" else "flesh-carver")
beast = (repo / "crates/flesh-viewport/tests/fixtures/beast.flesh").read_text(encoding="utf-8")
(work / "beast.flesh").write_text(beast, encoding="utf-8")
print("old head in it:", "shape = deer" in beast)
run(exe, "--help", cwd=work, env=env)
run(exe, "info", "beast.flesh", cwd=work, env=env)
run(exe, "export", "beast.flesh", "--out", "beast.fbx", cwd=work, env=env)
print("fbx bytes", (work / "beast.fbx").stat().st_size)
print("commit in program:", subprocess.check_output(["git", "rev-parse", "--short=10", "HEAD"], cwd=repo).strip() in exe.read_bytes())
print("ALL GOOD", exe)
