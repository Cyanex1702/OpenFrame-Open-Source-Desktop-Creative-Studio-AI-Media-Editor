"""Run the installed local image restoration, interpolation and speech models."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def run(command, cwd=None):
    result = subprocess.run(
        [str(item) for item in command], cwd=cwd, capture_output=True,
        timeout=3600, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    if result.returncode:
        error = result.stderr.decode(errors="replace").strip()
        raise RuntimeError(error[-1600:] or f"{Path(command[0]).name} exited with {result.returncode}")


def enhance(args, work):
    input_args = ["-ss", args.start, "-i", args.input]

    def ffmpeg(*commands):
        run([args.ffmpeg, "-v", "error", "-nostdin", "-y", *commands])

    if args.mode == "dereverb":
        try:
            import numpy as np
            import soundfile as sf
            from nara_wpe.utils import istft, stft
            from nara_wpe.wpe import wpe_v8
        except ImportError as error:
            raise RuntimeError("Run Setup-OpenFrame-Enhancement.bat to install room echo reduction") from error

        original = work / "room.wav"
        ffmpeg(*input_args, "-t", args.duration, "-map", "0:a:0", "-ar", "48000", "-af",
               "aformat=channel_layouts=mono|stereo", "-c:a", "pcm_s16le", original)
        audio, rate = sf.read(original, dtype="float32", always_2d=True)
        if len(audio) < rate // 2:
            raise ValueError("Echo reduction needs at least half a second of audio")
        cleaned = np.empty_like(audio)
        size, shift = 2048, 480
        for channel in range(audio.shape[1]):
            samples = audio[:, channel]
            if np.max(np.abs(samples)) < 1e-5:
                cleaned[:, channel] = samples
                continue
            spectrum = stft(samples, size=size, shift=shift)
            signal = wpe_v8(spectrum.T[:, None, :], taps=22, delay=3, iterations=3, psd_context=3)
            estimated = istft(signal[:, 0, :].T, size=size, shift=shift)[:len(samples)]
            cleaned[:, channel] = 0.25 * samples + 0.75 * estimated
        if not np.isfinite(cleaned).all():
            raise RuntimeError("Room echo reduction failed on this input")
        sf.write(args.output, np.clip(cleaned, -1, 1), rate, subtype="PCM_16", format="WAV")
        return 0

    if args.mode == "deepfilter":
        original = work / "speech.wav"
        ffmpeg(*input_args, "-map", "0:a:0", "-ar", "48000", "-c:a", "pcm_s16le",
               "-af", "apad", "-t", str(float(args.duration) + 0.08), original)
        run([args.install / "deepfilter" / "deep-filter.exe", "-D", "-o", work / "clean", original])
        ffmpeg("-i", work / "clean" / "speech.wav", "-af", "apad", "-t", args.duration,
               "-c:a", "pcm_s16le", args.output)
        return 0

    inputs, outputs = work / "frames", work / "enhanced"
    inputs.mkdir()
    outputs.mkdir()
    size = f"scale={args.width}:{args.height}"
    ffmpeg(*input_args, "-t", args.duration, "-an", "-vf", f"fps={args.rate},{size},setsar=1",
           "-threads", "1", inputs / "%08d.png")
    frame_count = len(list(inputs.glob("*.png")))
    if frame_count < (2 if args.mode == "rife" else 1):
        raise ValueError("Select a longer segment with more video frames")
    package = args.install / args.mode
    if args.mode == "esrgan":
        run([package / "realesrgan-ncnn-vulkan.exe", "-i", inputs, "-o", outputs,
             "-n", "realesrgan-x4plus", "-s", "4", "-m", package / "models", "-j", "1:1:1", "-f", "png"],
            cwd=package)
        expected = frame_count
    else:
        expected = frame_count * 2
        run([package / "rife-ncnn-vulkan.exe", "-i", inputs, "-o", outputs,
             "-n", expected, "-m", package / "rife-v4.6", "-j", "1:1:1", "-f", "%08d.png"], cwd=package)
    frames = sorted(outputs.glob("*.png"))
    if len(frames) != expected or any(path.stat().st_size == 0 for path in frames):
        raise RuntimeError(f"Enhancement produced {len(frames)} usable frame paths, expected {expected}")
    for number, path in enumerate(frames, 1):
        path.rename(outputs / f"render-{number:08d}.png")
    audio_filter = ["-af", "atempo=0.5"] if args.mode == "rife" and args.audio else []
    ffmpeg("-framerate", args.rate, "-start_number", "1", "-i", outputs / "render-%08d.png",
           "-ss", args.start, "-t", args.duration, "-i", args.input, "-map", "0:v:0", "-map", "1:a:0?",
           *audio_filter, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "fast",
           "-c:a", "aac", "-movflags", "+faststart", args.output)
    return expected


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["esrgan", "rife", "deepfilter", "dereverb"], required=True)
    for name in ["ffmpeg", "input", "output", "install"]:
        parser.add_argument("--" + name, type=Path, required=True)
    for name in ["width", "height", "rate", "start", "duration"]:
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--audio", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="openframe-enhance-", dir=args.output.parent) as folder:
        frames = enhance(args, Path(folder))
    print(json.dumps({"frames": frames}))


if __name__ == "__main__":
    main()
