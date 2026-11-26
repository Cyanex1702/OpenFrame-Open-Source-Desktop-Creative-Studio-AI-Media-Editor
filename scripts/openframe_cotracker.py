"""Track the center of a selected first-frame region with local CoTracker3."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

import numpy as np
import torch


def track(args):
    library = args.model.parent / "source"
    if not (library / "cotracker" / "predictor.py").is_file():
        raise RuntimeError("CoTracker3 source is missing. Run Setup-OpenFrame-Tracking.bat.")
    with args.model.open("rb") as model_file:
        if hashlib.file_digest(model_file, "sha256").hexdigest() != "2670d4562ed69326dda775a26e54883925cd11b6fc9b24cb7aa9f8078bce7834":
            raise RuntimeError("CoTracker3 checkpoint checksum did not match.")
    sys.path.insert(0, str(library))
    from cotracker.predictor import CoTrackerPredictor

    frames = subprocess.run(
        [args.ffmpeg, "-v", "error", "-nostdin", "-ss", str(args.start), "-i", args.input,
         "-t", str(args.duration), "-map", "0:V:0", "-vf",
         f"fps={args.rate},scale={args.width}:{args.height},setsar=1", "-pix_fmt", "rgb24",
         "-threads", "1", "-frames:v", "48", "-f", "rawvideo", "pipe:1"],
        capture_output=True, check=True, timeout=120,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    ).stdout
    video = np.frombuffer(frames, np.uint8).reshape(-1, args.height, args.width, 3)
    if len(video) < 2:
        raise ValueError("Choose a segment with at least two frames")
    x, y, w, h = map(float, args.region.split(","))
    query = torch.tensor([[[0, (x + w / 2) * (args.width - 1), (y + h / 2) * (args.height - 1)]]])
    torch.set_num_threads(4)
    tracker = CoTrackerPredictor(checkpoint=None, window_len=60).eval()
    tracker.model.load_state_dict(torch.load(args.model, map_location="cpu", weights_only=True))
    with torch.inference_mode():
        points, visibility = tracker(torch.from_numpy(video.copy()).permute(0, 3, 1, 2)[None].float(), queries=query)
    result = []
    for index, (point, visible) in enumerate(zip(points[0, :, 0], visibility[0, :, 0])):
        px, py = point.tolist()
        if bool(visible) and math.isfinite(px) and math.isfinite(py) and 0 <= px < args.width and 0 <= py < args.height:
            result.append({"x": px / args.width, "y": py / args.height, "confidence": 1,
                           "timeUs": round(index * 1_000_000 / args.rate)})
    print(json.dumps({"points": result, "frames": len(video)}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["cotracker"], required=True)
    parser.add_argument("--model", type=Path, required=True)
    for name in ["ffmpeg", "input", "output", "region"]:
        parser.add_argument("--" + name, required=True)
    for name in ["width", "height", "rate"]:
        parser.add_argument("--" + name, type=int, required=True)
    for name in ["start", "duration"]:
        parser.add_argument("--" + name, type=float, required=True)
    track(parser.parse_args())
