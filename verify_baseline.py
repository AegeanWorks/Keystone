"""Read-only verification of the historical baseline at commit 92c98bf."""
import subprocess

COMMIT = "92c98bf"


def git(*args):
    return subprocess.run(
        ["git", *args], capture_output=True, text=True, check=True,
        encoding="utf-8", errors="replace", timeout=30,
    ).stdout


files = [p for p in git("ls-tree", "-r", "--name-only", COMMIT, "--", "keystone").splitlines() if p.endswith(".py")]
print("python_files:", len(files))
total = 0
sizes = []
for path in files:
    text = git("show", f"{COMMIT}:{path}")
    lines = len(text.splitlines())
    total += lines
    sizes.append((lines, path))
print("python_lines:", total)
for lines, path in sorted(sizes, reverse=True)[:3]:
    print("largest:", lines, path)
tests = [p for p in git("ls-tree", "-r", "--name-only", COMMIT, "--", "tests").splitlines() if "/test_" in p and p.endswith(".py")]
print("test_files:", len(tests))
try:
    adr = git("show", f"{COMMIT}:.aikit/decisions.md")
    print("adr_lines:", len(adr.splitlines()), "crlf:", adr.count("\r\n"))
except subprocess.CalledProcessError:
    print("adr missing")
