"""Runs docs/make-video.py on pictures whose "eyes" are two coloured dots, then checks in the
finished video that the dots sit on the guides in every frame. Needs ffmpeg and Pillow:

    python3 tests/make_video_test.py
"""

import json
import math
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

SCRIPT = Path(__file__).parent.parent / "docs" / "make-video.py"
WIDTH, HEIGHT = 540, 720
GUIDES = {"center_x": 0.5, "eyes_y": 0.42, "mouth_y": 0.64, "visible": True}
RED, BLUE = (230, 20, 20), (20, 20, 230)


class MakeVideo(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def frame(self, index, left, right, picture=(1500, 2000), orientation=None, **alignment):
        """`left` and `right` are where the eyes are, as fractions of the upright picture."""
        image = Image.new("RGB", picture, (90, 140, 90))
        draw = ImageDraw.Draw(image)
        for (x, y), color in ((left, RED), (right, BLUE)):
            x, y, r = x * picture[0], y * picture[1], picture[0] * 0.02
            draw.ellipse((x - r, y - r, x + r, y + r), fill=color)
        exif = Image.Exif()
        if orientation:
            # A phone stores the sensor's picture and notes "turn it clockwise to look at it".
            image = image.transpose(Image.Transpose.ROTATE_90)
            exif[0x0112] = orientation
        file = f"photos/{index:05}_2025-03-{index:02}.jpg"
        (self.folder / "photos").mkdir(exist_ok=True)
        image.save(self.folder / file, quality=95, exif=exif)
        return {
            "file": file,
            "taken_on": f"2025-03-{index:02}",
            "alignment": {
                "left_eye": dict(zip("xy", left)),
                "right_eye": dict(zip("xy", right)),
                "confidence": 0.9,
                **alignment,
            },
        }

    def make(self, frames, *options, subject="person"):
        (self.folder / "photos.json").write_text(
            json.dumps({"track": {"name": "Me", "subject": subject, "guides": GUIDES}, "frames": frames})
        )
        video = self.folder / "video.mp4"
        run = subprocess.run(
            [sys.executable, SCRIPT, self.folder, "-o", video, "--size", f"{WIDTH}x{HEIGHT}", *options],
            capture_output=True, text=True,
        )
        self.assertEqual(run.returncode, 0, run.stderr + run.stdout)
        raw = subprocess.run(
            ["ffmpeg", "-loglevel", "error", "-i", video, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
            capture_output=True, check=True,
        ).stdout
        length = WIDTH * HEIGHT * 3
        return run.stdout, [Image.frombytes("RGB", (WIDTH, HEIGHT), raw[i : i + length]) for i in range(0, len(raw), length)]

    def eyes(self, image):
        """The centre of the red dot and of the blue one."""
        found = []
        for near in (lambda r, g, b: r > 150 and b < 100, lambda r, g, b: b > 150 and r < 100):
            pixels = image.load()
            spots = [(x, y) for y in range(HEIGHT) for x in range(WIDTH) if near(*pixels[x, y])]
            self.assertTrue(spots, "an eye is outside the frame")
            found.append(tuple(sum(axis) / len(spots) for axis in zip(*spots)))
        return found

    def assert_eyes_on_guides(self, image, ratio=1.0):
        spacing = (GUIDES["mouth_y"] - GUIDES["eyes_y"]) * HEIGHT * ratio
        for (x, y), side in zip(self.eyes(image), (-1, 1)):
            self.assertLess(math.hypot(x - (WIDTH / 2 + side * spacing / 2), y - 0.42 * HEIGHT), 2)

    def test_faces_stay_in_place(self):
        frames = [
            self.frame(1, (0.40, 0.40), (0.60, 0.40)),
            self.frame(2, (0.25, 0.55), (0.40, 0.50)),  # to the side, smaller and tilted
            self.frame(3, (0.45, 0.30), (0.70, 0.38), picture=(3000, 4000)),
            self.frame(4, (0.40, 0.45), (0.60, 0.45), picture=(900, 1200), orientation=6),
        ]
        _, images = self.make(frames, "--fps", "10")
        self.assertEqual(len(images), 4)
        for image in images:
            self.assert_eyes_on_guides(image)

    def test_pets_have_closer_eyes(self):
        _, images = self.make([self.frame(1, (0.4, 0.4), (0.6, 0.42))], subject="pet")
        self.assert_eyes_on_guides(images[0], ratio=0.8)

    def test_a_doubtful_face_is_left_alone(self):
        frame = self.frame(1, (0.4, 0.4), (0.6, 0.4), confidence=0.1)
        _, images = self.make([frame])
        (left, _), (right, _) = self.eyes(images[0])
        self.assertAlmostEqual(left, 0.4 * WIDTH, delta=2)
        self.assertAlmostEqual(right, 0.6 * WIDTH, delta=2)

    def test_an_unreadable_picture_is_skipped_and_reported(self):
        broken = self.frame(2, (0.4, 0.4), (0.6, 0.4))
        (self.folder / broken["file"]).write_bytes(b"not a picture")
        output, images = self.make([self.frame(1, (0.4, 0.4), (0.6, 0.4)), broken], "--dates")
        self.assertEqual(len(images), 1)
        self.assertIn("Skipped 2025-03-02", output)

    def test_a_zip_left_packed_is_reported(self):
        frames = [self.frame(index, (0.4, 0.4), (0.6, 0.4)) for index in range(1, 4)]
        (self.folder / frames[1]["file"]).unlink()
        output, images = self.make(frames)
        self.assertEqual(len(images), 2)
        self.assertIn("1 of 3 pictures are not here", output)
        self.assertEqual([file.name for file in self.folder.glob("*.mp4")], ["video.mp4"])

    def test_it_works_from_the_unpacked_folder(self):
        self.make([self.frame(1, (0.4, 0.4), (0.6, 0.4))])
        script = shutil.copy(SCRIPT, self.folder)
        elsewhere = self.folder / "elsewhere"
        elsewhere.mkdir()
        run = subprocess.run([sys.executable, script, "--size", "90x120"], cwd=elsewhere, capture_output=True, text=True)
        self.assertEqual(run.returncode, 0, run.stderr + run.stdout)
        self.assertTrue((elsewhere / "timelapse.mp4").exists())

    def test_music_is_looped_to_the_length_of_the_video(self):
        song = self.folder / "song.wav"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=0.5", song], check=True)
        frames = [self.frame(index, (0.4, 0.4), (0.6, 0.4)) for index in range(1, 7)]
        self.make(frames, "--fps", "3", "--music", str(song))
        streams = json.loads(
            subprocess.run(
                ["ffprobe", "-loglevel", "error", "-show_streams", "-of", "json", self.folder / "video.mp4"],
                capture_output=True, check=True,
            ).stdout
        )["streams"]
        self.assertEqual({stream["codec_type"] for stream in streams}, {"video", "audio"})
        for stream in streams:
            self.assertAlmostEqual(float(stream["duration"]), 2, delta=0.4)


if __name__ == "__main__":
    unittest.main()
