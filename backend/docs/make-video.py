#!/usr/bin/env python3
"""Turn an Everyday export into a timelapse video, with every face held in the same place.

    python3 make-video.py MANIFEST_URL -o timelapse.mp4 --fps 12 --dates --music song.mp3

MANIFEST_URL is the `manifest_url` that Everyday's get_export tool returns (a saved copy of the
file works too). Needs ffmpeg and Pillow (`pip install pillow`); HEIC originals also need
`pip install pillow-heif`. The pictures are only downloaded here, never sent anywhere.
"""

import argparse
import io
import json
import math
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections import deque
from concurrent.futures import ThreadPoolExecutor
from datetime import date

try:
    from PIL import Image, ImageDraw, ImageFont, ImageOps
except ImportError:
    sys.exit("Pillow is missing. Run: pip install pillow")

try:
    import pillow_heif

    pillow_heif.register_heif_opener()
except ImportError:
    pillow_heif = None


def main():
    options = parse_options()
    if not shutil.which("ffmpeg"):
        sys.exit("ffmpeg is missing. Install it, then run this again.")

    manifest = json.loads(read(options.manifest))
    frames = manifest["frames"]
    if not frames:
        sys.exit("This export has no pictures.")
    if manifest.get("waiting"):
        print(f"{manifest['waiting']} pictures are still on their way from the phone and won't be in the video.")

    written, skipped = write_video(manifest, options)
    for problem in skipped[:10]:
        print(f"Skipped {problem}")
    if len(skipped) > 10:
        print(f"...and {len(skipped) - 10} more.")
    if not written:
        sys.exit("No picture could be used, so there is no video.")
    print(f"{options.output}: {written} pictures, {written / options.fps:.1f} seconds.")


def parse_options():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("manifest", help="the export's manifest_url, or a saved manifest file")
    parser.add_argument("-o", "--output", default="timelapse.mp4")
    parser.add_argument("--fps", type=float, default=12, help="pictures per second (default 12)")
    parser.add_argument("--size", type=size, default=(1080, 1440), help="WIDTHxHEIGHT (default 1080x1440)")
    parser.add_argument("--dates", action="store_true", help="show each picture's date")
    parser.add_argument("--music", help="an audio file, looped to the length of the video")
    parser.add_argument("--no-align", action="store_true", help="don't move faces, only fill the frame")
    options = parser.parse_args()
    if not 0 < options.fps <= 60:
        parser.error("--fps must be between 0 and 60")
    if options.music and not os.path.isfile(options.music):
        parser.error(f"no such file: {options.music}")
    return options


def size(text):
    try:
        width, height = (int(part) for part in text.lower().split("x"))
    except ValueError:
        raise argparse.ArgumentTypeError("use WIDTHxHEIGHT, for example 1080x1920")
    if not (16 <= width <= 4320 and 16 <= height <= 4320):
        raise argparse.ArgumentTypeError("each side must be between 16 and 4320")
    # H.264 needs even sides.
    return width // 2 * 2, height // 2 * 2


def write_video(manifest, options):
    width, height = options.size
    command = ["ffmpeg", "-y", "-loglevel", "error"]
    command += ["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{width}x{height}", "-r", str(options.fps), "-i", "-"]
    if options.music:
        command += ["-stream_loop", "-1", "-i", options.music, "-map", "0:v", "-map", "1:a", "-c:a", "aac", "-shortest"]
    command += ["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-movflags", "+faststart", options.output]
    ffmpeg = subprocess.Popen(command, stdin=subprocess.PIPE)

    written, skipped = 0, []
    try:
        for frame, picture in in_order(manifest, options):
            if isinstance(picture, Exception):
                skipped.append(f"{frame['taken_on']}: {explain(frame, picture)}")
                continue
            ffmpeg.stdin.write(picture)
            written += 1
        ffmpeg.stdin.close()
    except BrokenPipeError:
        pass
    if ffmpeg.wait() != 0:
        sys.exit("ffmpeg could not write the video (see its message above).")
    return written, skipped


def in_order(manifest, options):
    """Downloads and draws several pictures at once, but yields them in playback order."""
    workers = min(8, (os.cpu_count() or 2) * 2)
    remaining = iter(manifest["frames"])
    with ThreadPoolExecutor(workers) as pool:
        window = deque()
        while True:
            while len(window) < workers * 2:
                frame = next(remaining, None)
                if frame is None:
                    break
                window.append((frame, pool.submit(draw, frame, manifest["track"], options)))
            if not window:
                return
            frame, job = window.popleft()
            error = job.exception()
            if isinstance(error, SystemExit):
                raise error
            yield frame, error or job.result()


def draw(frame, track, options):
    picture = Image.open(io.BytesIO(read(frame["url"])))
    picture = ImageOps.exif_transpose(picture).convert("RGB")
    a, b, tx, ty = placement(frame.get("alignment"), track, picture.size, options)

    # Shrink by a whole factor first: resampling alone would shimmer from frame to frame.
    factor = max(1, int(1 / math.hypot(a, b)))
    if factor > 1:
        full = picture.size
        picture = picture.reduce(factor)
        a, b = a * full[0] / picture.width, b * full[0] / picture.width

    # Pillow wants the way back, from the video to the picture.
    scale = a * a + b * b
    back = (a / scale, b / scale, -(a * tx + b * ty) / scale, -b / scale, a / scale, (b * tx - a * ty) / scale)
    canvas = picture.transform(options.size, Image.Transform.AFFINE, back, Image.Resampling.BICUBIC)
    if options.dates:
        caption(canvas, date.fromisoformat(frame["taken_on"]))
    return canvas.tobytes()


def placement(alignment, track, picture, options):
    """Where the picture goes: x' = a·x − b·y + tx, y' = b·x + a·y + ty.

    The same maths as the app (AlignmentMath.swift): the eyes land on the track's guides, level,
    and spaced like the guides' eye-to-mouth distance. Without a usable face, fill the frame.
    """
    width, height = options.size
    if alignment and is_plausible(alignment) and not options.no_align:
        guides = track["guides"]
        left, right = alignment["left_eye"], alignment["right_eye"]
        x, y = left["x"] * picture[0], left["y"] * picture[1]
        dx, dy = right["x"] * picture[0] - x, right["y"] * picture[1] - y
        ratio = 0.8 if track["subject"] == "pet" else 1.0
        spacing = (guides["mouth_y"] - guides["eyes_y"]) * height * ratio
        a = spacing * dx / (dx * dx + dy * dy)
        b = -spacing * dy / (dx * dx + dy * dy)
        target_x, target_y = guides["center_x"] * width - spacing / 2, guides["eyes_y"] * height
        return a, b, target_x - (a * x - b * y), target_y - (b * x + a * y)

    scale = max(width / picture[0], height / picture[1])
    return scale, 0.0, (width - picture[0] * scale) / 2, (height - picture[1] * scale) / 2


def is_plausible(alignment):
    dx = alignment["right_eye"]["x"] - alignment["left_eye"]["x"]
    dy = alignment["right_eye"]["y"] - alignment["left_eye"]["y"]
    return alignment["confidence"] >= 0.3 and math.hypot(dx, dy) >= 0.02 and abs(math.atan2(dy, dx)) <= math.pi / 3


def caption(canvas, day):
    font = ImageFont.load_default(canvas.height // 32)
    middle, bottom = canvas.width // 2, canvas.height - canvas.height // 18
    ImageDraw.Draw(canvas).text(
        (middle, bottom), f"{day.day} {day:%b %Y}", font=font, anchor="mm", fill="white",
        stroke_width=max(1, canvas.height // 480), stroke_fill="black",
    )


def read(source):
    if not source.startswith(("https://", "http://")):
        with open(source, "rb") as file:
            return file.read()
    for attempt in range(4):
        try:
            with urllib.request.urlopen(source, timeout=60) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            if error.code in (403, 410):
                raise SystemExit("This link no longer works. Run this again; if it still fails, the export is over: ask for a new one.") from None
            if attempt == 3 or (error.code < 500 and error.code != 429):
                raise
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if attempt == 3:
                raise
        time.sleep(2**attempt)


def explain(frame, error):
    if frame["file"].lower().endswith((".heic", ".heif")) and pillow_heif is None:
        return "HEIC picture; run: pip install pillow-heif"
    return str(error) or type(error).__name__


if __name__ == "__main__":
    main()
