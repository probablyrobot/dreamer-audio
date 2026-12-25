#!/usr/bin/env python3
"""Measure ngspice on the reference circuits in fixtures/spice.

For each circuit: the operating point, an AC sweep from 10 Hz to 100 kHz, and
a transient run of audio at 48 kHz times an oversampling factor, run as a
batch subprocess and, with --library, through libngspice as well. Prints a
Markdown table and, with --json FILE, writes the numbers.

    tools/ngspice-bench.py [--seconds 1] [--oversampling 4 8] [--library PATH]

Nothing here is used by the program; it is how the numbers on the ngspice
spike were taken, kept so they can be taken again on other hardware.
"""

import argparse
import ctypes
import json
import pathlib
import platform
import re
import subprocess
import tempfile
import threading
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
SPICE = ROOT / "fixtures" / "spice"
MODELS = ROOT / "crates" / "core" / "models" / "generic.lib"

# A plucked low A that is struck again half way, as a function of `time`.
PLUCK = (
    "(exp(-4*time)*(sin(6.2832*110*time)+0.5*sin(6.2832*220*time)"
    "+0.3*sin(6.2832*330*time)+0.15*sin(6.2832*1320*time))"
    "+u(time-0.5)*exp(-4*(time-0.5))*(sin(6.2832*146.8*time)+0.4*sin(6.2832*440.5*time)))"
)
# Programme material for a power amplifier: bass, midrange and treble at once.
MUSIC = "(0.5*sin(6.2832*55*time)+0.35*sin(6.2832*1000*time)+0.15*sin(6.2832*7000*time))"

CIRCUITS = {
    "overdrive": {"file": "overdrive.cir", "out": "out", "signal": f"0.2*{PLUCK}"},
    "tube-amp": {"file": "tube-amp.cir", "out": "spk", "signal": f"0.1*{PLUCK}"},
    "power-amp": {"file": "power-amp.cir", "out": "spk", "signal": f"1.2*{MUSIC}"},
}

TROUBLE = re.compile(
    r"timestep too small|singular matrix|stepping failed|aborted|no convergence|"
    r"iteration limit|fatal|error",
    re.IGNORECASE,
)


def deck(name, analysis, raw=None):
    """A complete deck: the models, the circuit, a source and one analysis."""
    circuit = CIRCUITS[name]
    out = circuit["out"]
    lines = [
        f"* {name}: {analysis}",
        f".include {MODELS}",
        f".include {SPICE / circuit['file']}",
    ]
    if analysis.startswith("tran"):
        lines.append(f"BSIG in 0 V={circuit['signal']}")
    else:
        lines.append("VSIG in 0 DC 0 AC 1")
    lines += [f".save v({out})", ".control", "set noaskquit", analysis]
    if raw:
        lines += ["set filetype=binary", f"write {raw} v({out})"]
    lines += ["rusage all", ".endc", ".end", ""]
    return "\n".join(lines)


def statistics(text):
    """The counters `rusage all` prints, and any line that reads like trouble."""
    found = {}
    for key, label in [
        ("accepted", "Accepted timepoints"),
        ("rejected", "Rejected timepoints"),
        ("iterations", "Total iterations"),
        ("equations", "Circuit Equations"),
    ]:
        match = re.search(rf"{label}\s*=\s*(\d+)", text)
        if match:
            found[key] = int(match.group(1))
    trouble = sorted({line.strip() for line in text.splitlines() if TROUBLE.search(line)})
    if trouble:
        found["trouble"] = trouble
    return found


def run_subprocess(ngspice, name, analysis, directory):
    path = pathlib.Path(directory) / f"{name}.cir"
    raw = pathlib.Path(directory) / f"{name}.raw"
    path.write_text(deck(name, analysis, raw if analysis.startswith("tran") else None))
    started = time.perf_counter()
    done = subprocess.run([ngspice, "-b", str(path)], capture_output=True, text=True)
    result = statistics(done.stdout + done.stderr)
    result["seconds"] = round(time.perf_counter() - started, 3)
    result["exit"] = done.returncode
    return result


class Library:
    """libngspice, loaded once: it holds one circuit per process."""

    def __init__(self, path):
        self.lib = ctypes.CDLL(path)
        self.lines = []
        self.exit_asked = None
        send_char = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_void_p)
        send_stat = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_void_p)
        on_exit = ctypes.CFUNCTYPE(
            ctypes.c_int, ctypes.c_int, ctypes.c_bool, ctypes.c_bool, ctypes.c_int, ctypes.c_void_p
        )
        running = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_bool, ctypes.c_int, ctypes.c_void_p)
        self.finished = threading.Event()

        def printed(text, _id, _user):
            self.lines.append(text.decode(errors="replace"))
            return 0

        def exited(status, immediate, on_quit, _id, _user):
            self.exit_asked = {"status": status, "immediate": immediate, "quit": on_quit}
            return 0

        def background(not_running, _id, _user):
            if not_running:
                self.finished.set()
            else:
                self.finished.clear()
            return 0

        # Kept on the object so they outlive the call.
        self.callbacks = (
            send_char(printed),
            send_stat(lambda *_: 0),
            on_exit(exited),
            running(background),
        )
        self.lib.ngSpice_Init(
            self.callbacks[0], self.callbacks[1], self.callbacks[2], None, None, self.callbacks[3], None
        )

    def command(self, text):
        return self.lib.ngSpice_Command(text.encode())

    def run(self, name, analysis, directory):
        path = pathlib.Path(directory) / f"{name}-lib.cir"
        # The analysis is started in the background, as a program would, so
        # the deck itself only loads the circuit.
        text = deck(name, analysis).split(".control")[0] + ".end\n"
        path.write_text(text)
        self.lines.clear()
        started = time.perf_counter()
        self.command(f"source {path}")
        self.finished.clear()
        self.command(f"bg_{analysis}")
        self.finished.wait()
        seconds = time.perf_counter() - started
        self.command("rusage all")
        result = statistics("\n".join(self.lines))
        result["seconds"] = round(seconds, 3)
        return result

    def cancel(self, name, analysis, directory, after=0.5):
        """Start a run, halt it after a while, and time the halt."""
        path = pathlib.Path(directory) / f"{name}-cancel.cir"
        path.write_text(deck(name, analysis).split(".control")[0] + ".end\n")
        self.lines.clear()
        self.command(f"source {path}")
        self.finished.clear()
        self.command(f"bg_{analysis}")
        time.sleep(after)
        asked = time.perf_counter()
        self.command("bg_halt")
        self.finished.wait(timeout=30)
        halted = time.perf_counter() - asked
        self.command("rusage accept")
        return {"halt_seconds": round(halted, 4), **statistics("\n".join(self.lines))}


def cancel_subprocess(ngspice, name, analysis, directory, after=0.5):
    path = pathlib.Path(directory) / f"{name}-kill.cir"
    path.write_text(deck(name, analysis))
    process = subprocess.Popen(
        [ngspice, "-b", str(path)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    time.sleep(after)
    asked = time.perf_counter()
    process.terminate()
    process.wait()
    return {"halt_seconds": round(time.perf_counter() - asked, 4)}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--ngspice", default="ngspice")
    parser.add_argument("--library", help="path of libngspice, to measure it as well")
    parser.add_argument("--seconds", type=float, default=1.0)
    parser.add_argument("--oversampling", type=int, nargs="+", default=[4, 8])
    parser.add_argument("--circuits", nargs="+", default=list(CIRCUITS))
    parser.add_argument("--json")
    arguments = parser.parse_args()

    version = subprocess.run([arguments.ngspice, "--version"], capture_output=True, text=True)
    version = next((l.strip("* ").strip() for l in version.stdout.splitlines() if "ngspice-" in l), "?")
    report = {
        "ngspice": version,
        "machine": f"{platform.machine()} {platform.system()} {platform.release()}",
        "seconds_of_audio": arguments.seconds,
        "runs": [],
    }
    analyses = [("op", "op"), ("ac", "ac dec 100 10 100k")]
    for factor in arguments.oversampling:
        step = 1 / (48000 * factor)
        analyses.append((f"tran {factor}x", f"tran {step:.9g} {arguments.seconds:g} 0 {step:.9g}"))

    library = Library(arguments.library) if arguments.library else None
    with tempfile.TemporaryDirectory() as directory:
        for name in arguments.circuits:
            for label, analysis in analyses:
                row = {"circuit": name, "analysis": label}
                row["subprocess"] = run_subprocess(arguments.ngspice, name, analysis, directory)
                if library:
                    row["library"] = library.run(name, analysis, directory)
                report["runs"].append(row)
                print(json.dumps(row), flush=True)
        long_run = f"tran {1 / (48000 * 8):.9g} 10 0 {1 / (48000 * 8):.9g}"
        report["cancel"] = {
            "subprocess": cancel_subprocess(arguments.ngspice, "power-amp", long_run, directory)
        }
        if library:
            report["cancel"]["library"] = library.cancel("power-amp", long_run, directory)
            report["library_exit_asked"] = library.exit_asked

    print()
    print(f"{report['ngspice']}, {report['machine']}, {arguments.seconds:g} s of audio at 48 kHz")
    print()
    print("| Circuit | Analysis | Subprocess | Library | Accepted | Rejected | Iterations | Trouble |")
    print("| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |")
    for row in report["runs"]:
        sub = row["subprocess"]
        lib = row.get("library", {})
        print(
            f"| {row['circuit']} | {row['analysis']} | {sub['seconds']:.2f} s | "
            f"{lib.get('seconds', float('nan')):.2f} s | {sub.get('accepted', '')} | "
            f"{sub.get('rejected', '')} | {sub.get('iterations', '')} | "
            f"{'; '.join(sub.get('trouble', [])) or 'none'} |"
        )
    print()
    print("cancel:", json.dumps(report["cancel"]))
    if arguments.json:
        pathlib.Path(arguments.json).write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
