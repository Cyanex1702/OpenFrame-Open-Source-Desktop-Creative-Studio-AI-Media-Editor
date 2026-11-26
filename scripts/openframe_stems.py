import argparse
import hashlib
import subprocess
import wave

import numpy as np
import torch
from demucs.apply import apply_model
from demucs.states import load_model


def write_wav(path, samples, rate):
    interleaved = np.rint(samples.T.clamp(-1, 1).cpu().numpy() * 32767).astype("<i2")
    with wave.open(path, "wb") as stream:
        stream.setnchannels(interleaved.shape[1])
        stream.setsampwidth(2)
        stream.setframerate(rate)
        stream.writeframes(interleaved.tobytes())


def main(options):
    torch.set_num_threads(3)
    # Setup must have completed; never fetch model weights during a project job.
    with torch.inference_mode():
        checkpoint = options.model_dir / "955717e8-8726e21a.th"
        with checkpoint.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != "8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4":
                raise RuntimeError("The pinned Demucs checkpoint failed checksum verification")
        model = load_model(torch.load(checkpoint, map_location="cpu", weights_only=False))
        model.eval()
        model.segment = 4
        if hasattr(model, "models"):
            for part in model.models:
                part.segment = min(part.segment, 4)
        source = subprocess.check_output([options.ffmpeg, "-hide_banner", "-v", "error", "-nostdin",
            "-protocol_whitelist", "file,crypto,data", "-ss", str(options.start),
            "-i", options.input, "-t", str(options.duration), "-map", "0:a:0", "-vn",
            "-ar", str(model.samplerate), "-ac", str(model.audio_channels), "-f", "f32le", "pipe:1"])
        if not source:
            raise RuntimeError("The selected segment has no audio")
        samples = torch.from_numpy(np.frombuffer(source, dtype="<f4").copy()).reshape((-1, model.audio_channels)).T
        mixture = samples.mean(dim=0)
        average, deviation = mixture.mean(), mixture.std()
        normalized = (samples - average) / deviation.clamp_min(1e-8)
        separated = apply_model(model, normalized.unsqueeze(0), device="cpu", shifts=0,
                                split=True, overlap=0.2, progress=False, segment=4)[0]
        separated = separated * deviation
        vocals = separated[model.sources.index("vocals")]
        accompaniment = separated.sum(dim=0) - vocals + average
        peak = max(1.0, float(vocals.abs().max()), float(accompaniment.abs().max()))
        write_wav(options.vocals, vocals / peak, model.samplerate)
        write_wav(options.music, accompaniment / peak, model.samplerate)


if __name__ == "__main__":
    from pathlib import Path

    parser = argparse.ArgumentParser()
    for name in ("ffmpeg", "input", "vocals", "music"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--model-dir", required=True, type=Path)
    parser.add_argument("--start", required=True, type=float)
    parser.add_argument("--duration", required=True, type=float)
    main(parser.parse_args())
