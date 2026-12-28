#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import queue
import re
import shutil
import subprocess
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

import numpy as np


def run(cmd, env=None, timeout=10, cwd=None):
    return subprocess.run(cmd, env=env, text=True, capture_output=True, timeout=timeout, cwd=cwd)


def sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def percentile(values, percentile_value):
    if not values:
        return None
    return round(float(np.percentile(np.array(values, dtype=float), percentile_value, method="linear")), 3)


def summarize(samples):
    latencies = [sample["paint_latency_ms"] for sample in samples if sample.get("paint_latency_ms") is not None]
    brackets = [sample["input_bracket_ms"] for sample in samples if sample.get("input_bracket_ms") is not None]
    return {
        "samples": len(samples),
        "measured": len(latencies),
        "missed": len(samples) - len(latencies),
        "input_bracket_p50_ms": percentile(brackets, 50),
        "input_bracket_max_ms": round(max(brackets), 3) if brackets else None,
        "p50_ms": percentile(latencies, 50),
        "p95_ms": percentile(latencies, 95),
        "p99_ms": percentile(latencies, 99),
        "min_ms": round(min(latencies), 3) if latencies else None,
        "max_ms": round(max(latencies), 3) if latencies else None,
        "mean_ms": round(float(np.mean(latencies)), 3) if latencies else None,
    }


class FrameCapture:
    def __init__(self, x, y, width, height, fps, stderr_path):
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.fps = fps
        self.frame_size = width * height * 3
        self.frames = []
        self.stderr_path = stderr_path
        self.process = None
        self.thread = None
        self.stopped = threading.Event()

    def start(self):
        stderr = open(self.stderr_path, "wb")
        self.stderr_file = stderr
        cmd = [
            "ffmpeg",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-video_size",
            f"{self.width}x{self.height}",
            "-framerate",
            str(self.fps),
            "-i",
            f":0.0+{self.x},{self.y}",
            "-vf",
            f"fps={self.fps}",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ]
        self.process = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=stderr)
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()

    def _read_exactly(self, size):
        data = b""
        while len(data) < size:
            chunk = self.process.stdout.read(size - len(data))
            if not chunk:
                return None
            data += chunk
        return data

    def _read(self):
        while not self.stopped.is_set():
            data = self._read_exactly(self.frame_size)
            if data is None:
                return
            timestamp = time.perf_counter()
            self.frames.append((timestamp, data))

    def analyze(self):
        raw_frames = self.frames
        self.raw_frame_count = len(raw_frames)
        self.first_frame_time = raw_frames[0][0] if raw_frames else None
        self.last_frame_time = raw_frames[-1][0] if raw_frames else None
        analyzed = []
        previous = None
        for timestamp, data in raw_frames:
            frame = np.frombuffer(data, dtype=np.uint8).reshape((self.height, self.width, 3))
            if previous is None:
                analyzed.append({"time": timestamp, "diff_pixels": 0, "bbox_width": 0, "bbox_height": 0})
            else:
                diff = np.any(np.abs(frame.astype(np.int16) - previous.astype(np.int16)) > 18, axis=2)
                count = int(diff.sum())
                if count:
                    ys, xs = np.nonzero(diff)
                    bbox_width = int(xs.max() - xs.min() + 1)
                    bbox_height = int(ys.max() - ys.min() + 1)
                else:
                    bbox_width = 0
                    bbox_height = 0
                analyzed.append(
                    {
                        "time": timestamp,
                        "diff_pixels": count,
                        "bbox_width": bbox_width,
                        "bbox_height": bbox_height,
                    }
                )
            previous = frame
        self.frames = analyzed
        return analyzed

    def stop(self):
        self.stopped.set()
        if self.process and self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=2)
        if self.thread:
            self.thread.join(timeout=2)
        if hasattr(self, "stderr_file"):
            self.stderr_file.close()


class XdotoolSender:
    def __init__(self):
        env = dict(os.environ)
        env["DISPLAY"] = ":0"
        self.process = subprocess.Popen(
            ["stdbuf", "-o0", "xdotool", "-"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=env,
        )
        self.acks = queue.Queue()
        self.thread = threading.Thread(target=self._read_stdout, daemon=True)
        self.thread.start()

    def _read_stdout(self):
        for line in iter(self.process.stdout.readline, b""):
            self.acks.put((time.perf_counter(), line.decode(errors="replace").strip()))

    def _write(self, command):
        self.process.stdin.write((command + "\n").encode())
        self.process.stdin.flush()

    def _ack(self, timeout=2):
        return self.acks.get(timeout=timeout)[0]

    def drain_acks(self):
        while True:
            try:
                self.acks.get_nowait()
            except queue.Empty:
                return

    def click(self, x, y):
        self._write(f"mousemove {x} {y}")
        self._write("click 1")
        self._write("getactivewindow")
        self._ack()

    def key(self, key):
        self._write(f"key --delay 0 {key}")
        self._write("getactivewindow")
        return self._ack()

    def measured_key(self, key):
        self.drain_acks()
        started = time.perf_counter()
        self._write(f"key --delay 0 {key}")
        self._write("getactivewindow")
        acked = self._ack()
        midpoint = (started + acked) / 2.0
        uncertainty = (acked - started) / 2.0
        return {
            "key": key,
            "write_time": started,
            "ack_time": acked,
            "input_time": midpoint,
            "input_bracket_ms": round((acked - started) * 1000.0, 3),
            "input_uncertainty_ms": round(uncertainty * 1000.0, 3),
        }

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            try:
                self.process.wait(timeout=1)
            except subprocess.TimeoutExpired:
                pass


def cleanup_processes():
    subprocess.run("pkill -x aerie 2>/dev/null || true", shell=True)
    subprocess.run("pkill -x weston 2>/dev/null || true", shell=True)
    subprocess.run("pkill -f '^xdotool -$' 2>/dev/null || true", shell=True)
    time.sleep(0.4)


def weston_window(width, height):
    deadline = time.time() + 8
    env = dict(os.environ)
    env["DISPLAY"] = ":0"
    needle = "Weston Compositor - screen0"
    while time.time() < deadline:
        result = run(["xwininfo", "-root", "-tree"], env=env)
        for line in result.stdout.splitlines():
            if needle not in line:
                continue
            match = re.search(r"(0x[0-9a-f]+)", line)
            if not match:
                continue
            window_id = match.group(1)
            info = run(["xwininfo", "-id", window_id], env=env).stdout
            width_match = re.search(r"Width: (\d+)", info)
            height_match = re.search(r"Height: (\d+)", info)
            x_match = re.search(r"Absolute upper-left X:\s+(-?\d+)", info)
            y_match = re.search(r"Absolute upper-left Y:\s+(-?\d+)", info)
            if width_match and height_match and x_match and y_match:
                actual_width = int(width_match.group(1))
                actual_height = int(height_match.group(1))
                if actual_width == width and actual_height == height:
                    return {
                        "id": window_id,
                        "x": int(x_match.group(1)),
                        "y": int(y_match.group(1)),
                        "width": actual_width,
                        "height": actual_height,
                    }
        time.sleep(0.2)
    raise RuntimeError(f"Weston window {width}x{height} did not appear")


def wait_for_health(timeout=15):
    deadline = time.time() + timeout
    while time.time() < deadline:
        result = subprocess.run(
            ["curl", "-sf", "http://127.0.0.1:41595/api/health"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        if result.returncode == 0:
            return True
        time.sleep(0.15)
    return False


def capture_window(window, output_path):
    env = dict(os.environ)
    env["DISPLAY"] = ":0"
    result = subprocess.run(
        ["import", "-window", window["id"], str(output_path)],
        env=env,
        capture_output=True,
        text=True,
        timeout=10,
    )
    if result.returncode != 0:
        raise RuntimeError(f"window capture failed: {result.stderr}")


def stop_process(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=2)


def measure_run(args, width, height, scale, state, repetition, run_dir):
    physical_width = width * scale
    physical_height = height * scale
    cleanup_processes()
    base_env = dict(os.environ)
    base_env["XDG_RUNTIME_DIR"] = "/run/user/1000"
    weston_log_path = run_dir / "weston.log"
    app_log_path = run_dir / "aerie.log"
    with open(weston_log_path, "wb") as weston_log:
        weston = subprocess.Popen(
            [
                "weston",
                "--backend=x11-backend.so",
                "--shell=kiosk-shell.so",
                "--socket=wayland-aerie",
                f"--width={width}",
                f"--height={height}",
                f"--scale={scale}",
            ],
            stdout=weston_log,
            stderr=weston_log,
            env=base_env,
        )
    try:
        window = weston_window(physical_width, physical_height)
        x11_env = dict(os.environ)
        x11_env["DISPLAY"] = ":0"
        subprocess.run(["xdotool", "windowmove", window["id"], "0", "0"], env=x11_env, capture_output=True)
        subprocess.run(["xdotool", "windowactivate", window["id"]], env=x11_env, capture_output=True)
        subprocess.run(["xdotool", "windowfocus", window["id"]], env=x11_env, capture_output=True)
        time.sleep(0.2)
        refreshed = weston_window(physical_width, physical_height)
        window.update(refreshed)
    except Exception:
        stop_process(weston)
        raise

    app_env = dict(os.environ)
    app_env.pop("DISPLAY", None)
    app_env.update(
        {
            "LANG": "ru_RU.UTF-8",
            "WAYLAND_DISPLAY": "wayland-aerie",
            "XDG_RUNTIME_DIR": "/run/user/1000",
            "XDG_DATA_HOME": args.data_home,
        }
    )
    app_started = time.perf_counter()
    with open(app_log_path, "wb") as app_log:
        app = subprocess.Popen(
            [args.binary],
            cwd=args.repo,
            stdout=app_log,
            stderr=app_log,
            env=app_env,
        )

    capture = None
    sender = None
    result = {
        "width": width,
        "height": height,
        "scale": scale,
        "physical_width": physical_width,
        "physical_height": physical_height,
        "state": state,
        "repetition": repetition,
        "weston_window": window,
    }
    try:
        ready = wait_for_health()
        result["api_health_ready"] = ready
        result["api_health_ms"] = round((time.perf_counter() - app_started) * 1000.0, 3)
        if not ready:
            raise RuntimeError("Aerie API health endpoint did not become ready")

        sender = XdotoolSender()
        narrow_sidebar = width < 1100
        logical_crop_x = 0 if narrow_sidebar else 220
        logical_crop_width = 420
        logical_crop_height = 45

        time.sleep(1.5 if state == "cold" else 0.8)
        sender.key("ctrl+f")
        time.sleep(0.35)

        if state == "warm":
            for key in ["b", "e", "n", "c", "h"]:
                sender.key(key)
                time.sleep(0.12)
            time.sleep(0.6)
            for _ in range(10):
                sender.key("BackSpace")
                time.sleep(0.025)
            time.sleep(0.45)
            sender.key("ctrl+f")
            time.sleep(0.25)

        capture = FrameCapture(
            window["x"] + round(logical_crop_x * scale),
            window["y"],
            round(logical_crop_width * scale),
            round(logical_crop_height * scale),
            args.fps,
            run_dir / "ffmpeg.log",
        )
        capture.start()
        time.sleep(0.35)
        measurement_start_time = time.perf_counter()
        keys = ["b", "e", "n", "c", "h", "minus", "0", "0", "0", "0", "0", "0"][: args.keys_per_run]
        samples = []
        for key in keys:
            sample = sender.measured_key(key)
            samples.append(sample)
            time.sleep(args.key_interval_ms / 1000.0)
        time.sleep(args.settle_ms / 1000.0)
        capture.stop()
        capture.analyze()

        frames = [frame for frame in capture.frames if frame["time"] >= measurement_start_time]
        min_pixels = max(10, round(10 * scale * scale))
        min_width = max(4, round(4 * scale))
        min_height = max(6, round(6 * scale))
        measured_samples = []
        for sample in samples:
            hit = None
            for frame in frames:
                if frame["time"] < sample["input_time"]:
                    continue
                if (
                    frame["diff_pixels"] >= min_pixels
                    and frame["bbox_width"] >= min_width
                    and frame["bbox_height"] >= min_height
                ):
                    hit = frame
                    break
            measured = dict(sample)
            measured["input_time_offset_ms"] = None
            if hit:
                measured["paint_latency_ms"] = round((hit["time"] - sample["input_time"]) * 1000.0, 3)
                measured["paint_frame"] = {
                    "diff_pixels": hit["diff_pixels"],
                    "bbox_width": hit["bbox_width"],
                    "bbox_height": hit["bbox_height"],
                }
            else:
                measured["paint_latency_ms"] = None
                measured["paint_frame"] = None
            measured_samples.append(measured)

        result["samples"] = measured_samples
        result["summary"] = summarize(measured_samples)
        result["capture"] = {
            "fps": args.fps,
            "x": window["x"] + round(logical_crop_x * scale),
            "y": window["y"],
            "width": round(logical_crop_width * scale),
            "height": round(logical_crop_height * scale),
            "frame_count_total": capture.raw_frame_count,
            "frames_after_measurement_start": len(frames),
            "first_frame_offset_ms": round((capture.first_frame_time - measurement_start_time) * 1000.0, 3)
            if capture.first_frame_time is not None
            else None,
            "last_frame_offset_ms": round((capture.last_frame_time - measurement_start_time) * 1000.0, 3)
            if capture.last_frame_time is not None
            else None,
            "capture_span_ms": round((capture.last_frame_time - capture.first_frame_time) * 1000.0, 3)
            if capture.first_frame_time is not None and capture.last_frame_time is not None
            else 0.0,
            "effective_fps": round(
                (capture.raw_frame_count - 1) / (capture.last_frame_time - capture.first_frame_time),
                3,
            )
            if capture.first_frame_time is not None
            and capture.last_frame_time is not None
            and capture.last_frame_time > capture.first_frame_time
            else None,
            "detection": {
                "method": "frame-to-frame RGB diff in search toolbar crop after ffmpeg fps downsampling inside the search-input crop; glyph-like bounding box excludes caret-only blinks",
                "channel_threshold": 18,
                "min_diff_pixels": min_pixels,
                "min_bbox_width": min_width,
                "min_bbox_height": min_height,
            },
        }

        screenshot_path = run_dir / "screen.png"
        capture_window(window, screenshot_path)
        result["screenshot"] = {
            "file": str(screenshot_path),
            "sha256": sha256_file(screenshot_path),
        }
        return result
    except Exception as error:
        result["error"] = repr(error)
        return result
    finally:
        if capture:
            capture.stop()
        if sender:
            sender.close()
        stop_process(app)
        stop_process(weston)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", default="/home/ubuntu/repos/Aerie")
    parser.add_argument("--binary", default="/home/ubuntu/repos/Aerie/target/release/aerie")
    parser.add_argument("--data-home", default="/tmp/aerie-10k-data")
    parser.add_argument("--output", required=True)
    parser.add_argument("--fps", type=int, default=120)
    parser.add_argument("--keys-per-run", type=int, default=12)
    parser.add_argument("--key-interval-ms", type=int, default=300)
    parser.add_argument("--settle-ms", type=int, default=800)
    parser.add_argument("--sizes", default=None, help="comma-separated WIDTHxHEIGHT[@SCALE], for example 1280x800@2")
    parser.add_argument("--states", default="cold,warm")
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--quick", action="store_true")
    args = parser.parse_args()

    repo = Path(args.repo)
    output = Path(args.output)
    output.mkdir(parents=True, exist_ok=True)

    git_head = run(["git", "rev-parse", "HEAD"], timeout=5, cwd=repo).stdout.strip() if (repo / ".git").exists() else None
    git_dirty = bool(run(["git", "status", "--porcelain"], timeout=5, cwd=repo).stdout.strip()) if (repo / ".git").exists() else None
    if args.sizes:
        configs = []
        for item in args.sizes.split(","):
            size_part, _, scale_part = item.partition("@")
            width_text, height_text = size_part.lower().split("x", 1)
            configs.append((int(width_text), int(height_text), int(scale_part or "1")))
    else:
        configs = [(800, 600, 1), (1280, 800, 1), (1920, 1080, 1), (1280, 800, 2)]
    if args.quick:
        configs = [(800, 600, 1)]
    states = [state.strip() for state in args.states.split(",") if state.strip()]
    repetitions = list(range(1, args.repetitions + 1))

    all_results = []
    for width, height, scale in configs:
        for state in states:
            for repetition in repetitions:
                run_dir = output / f"{width}x{height}-scale{scale}-{state}-r{repetition}"
                run_dir.mkdir(parents=True, exist_ok=True)
                print(f"measuring {width}x{height} scale{scale} {state} r{repetition}", flush=True)
                started = time.time()
                result = measure_run(args, width, height, scale, state, repetition, run_dir)
                result["wall_duration_s"] = round(time.time() - started, 3)
                with open(run_dir / "result.json", "w") as handle:
                    json.dump(result, handle, indent=2)
                all_results.append(result)
                print(
                    "  ",
                    result.get("summary") or result.get("error"),
                    flush=True,
                )

    summaries = []
    for width, height, scale in configs:
        for state in states:
            matching = [
                result
                for result in all_results
                if result["width"] == width and result["height"] == height and result["scale"] == scale and result["state"] == state
            ]
            samples = [sample for result in matching for sample in result.get("samples", [])]
            summary = summarize(samples)
            summary.update({"width": width, "height": height, "scale": scale, "state": state, "repetitions": len(matching)})
            summary["repetition_summaries"] = [
                {"repetition": result["repetition"], **result.get("summary", {})} for result in matching
            ]
            summaries.append(summary)

    manifest = {
        "generated_at": datetime.now(timezone.utc).isoformat(),
        "git": {"head": git_head, "dirty": git_dirty},
        "binary": {"path": args.binary, "sha256": sha256_file(args.binary)},
        "library": {"data_home": args.data_home, "expected_assets": 10000},
        "methodology": {
            "input": "X11 key injection into nested Weston/X11 window through persistent xdotool stdin; key --delay 0 followed by getactivewindow acknowledgement brackets the injected key command",
            "paint": "ffmpeg x11grab raw RGB capture of the toolbar search-input crop, bounded through an fps filter; first glyph-like frame-to-frame diff after input midpoint",
            "clock": "one Python process/perf_counter for input acknowledgements and capture-frame receipt",
            "not_measured": "No compositor presentation timestamp or hardware scanout timestamp; results are input-to-captured-screen-pixel-change, not literal display presentation latency",
        },
        "tools": {
            "weston": run(["weston", "--version"]).stdout.strip(),
            "ffmpeg": run(["ffmpeg", "-version"]).stdout.splitlines()[0],
            "xdotool": run(["xdotool", "version"]).stdout.strip(),
        },
        "summaries": summaries,
        "runs": all_results,
    }
    manifest_path = output / "input-latency-matrix.json"
    with open(manifest_path, "w") as handle:
        json.dump(manifest, handle, indent=2)
    manifest_hash = sha256_file(manifest_path)
    with open(output / "SHA256SUMS", "w") as handle:
        handle.write(f"{manifest_hash}  input-latency-matrix.json\n")
        for result in all_results:
            screenshot = result.get("screenshot")
            if screenshot:
                rel = os.path.relpath(screenshot["file"], output)
                handle.write(f"{screenshot['sha256']}  {rel}\n")
    print(json.dumps({"output": str(output), "summaries": summaries}, indent=2))


if __name__ == "__main__":
    main()
