#!/usr/bin/env python3
"""Turn an Everyday export into a timelapse video, with every face held in the same place.

    python3 make-video.py MANIFEST_URL -o timelapse.mp4 --fps 12 --dates --music song.mp3

MANIFEST_URL is the `manifest_url` that Everyday's get_export tool returns (a saved copy of the
file works too). Needs ffmpeg and Pillow (`pip install pillow`); HEIC originals also need
`pip install pillow-heif`. The pictures are only downloaded here, never sent anywhere.
"""

import argparse
import http.client
import io
import json
import math
import os
import shutil
import subprocess
import sys
import threading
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

    manifest = read_manifest(options.manifest)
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
    # Finished under another name, so a run that stops halfway never leaves half a video.
    folder, name = os.path.split(options.output)
    unfinished = os.path.join(folder, f"unfinished-{name}")
    command += ["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-movflags", "+faststart", unfinished]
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
    if written:
        os.replace(unfinished, options.output)
    return written, skipped


def in_order(manifest, options):
    """Downloads and draws several pictures at once, but yields them in playback order."""
    workers = min(8, (os.cpu_count() or 2) * 2)
    remaining = iter(manifest["frames"])
    links = Links(options.manifest)
    with ThreadPoolExecutor(workers) as pool:
        window = deque()
        while True:
            while len(window) < workers * 2:
                frame = next(remaining, None)
                if frame is None:
                    break
                window.append((frame, pool.submit(draw, frame, manifest["track"], options, links)))
            if not window:
                return
            frame, job = window.popleft()
            error = job.exception()
            if isinstance(error, SystemExit):
                raise error
            yield frame, error or job.result()


def draw(frame, track, options, links):
    picture = Image.open(io.BytesIO(links.read(frame["url"])))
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


class Links:
    """The pictures' links last an hour; a long video asks the manifest for fresh ones."""

    def __init__(self, manifest):
        self.manifest = manifest
        self.fresh = {}
        self.lock = threading.Lock()

    def read(self, url):
        picture = url.split("?")[0]
        tried = self.fresh.get(picture, url)
        try:
            return read(tried)
        except urllib.error.HTTPError as error:
            if error.code != 403:
                raise
        with self.lock:
            if self.fresh.get(picture, url) == tried:
                frames = read_manifest(self.manifest)["frames"]
                self.fresh = {frame["url"].split("?")[0]: frame["url"] for frame in frames}
        return read(self.fresh.get(picture, url))


def read_manifest(source):
    try:
        return json.loads(read(source))
    except urllib.error.HTTPError as error:
        if error.code in (403, 410):
            raise SystemExit("This export is over. Ask Everyday for a new one.") from None
        raise


def read(source):
    if not source.startswith(("https://", "http://")):
        with open(source, "rb") as file:
            return file.read()
    for attempt in range(4):
        try:
            with urllib.request.urlopen(source, timeout=60) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            if attempt == 3 or (error.code < 500 and error.code != 429):
                raise
        except (urllib.error.URLError, http.client.HTTPException, TimeoutError, ConnectionError):
            if attempt == 3:
                raise
        time.sleep(2**attempt)


def explain(frame, error):
    if frame["file"].lower().endswith((".heic", ".heif")) and pillow_heif is None:
        return "HEIC picture; run: pip install pillow-heif"
    return str(error) or type(error).__name__


if __name__ == "__main__":
    main()
