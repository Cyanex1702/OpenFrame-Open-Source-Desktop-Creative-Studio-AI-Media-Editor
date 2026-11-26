import argparse
import json
import subprocess

import cv2
import numpy as np


def read_frame(stream, length):
    data = stream.read(length)
    if not data:
        return None
    if len(data) != length:
        raise RuntimeError("FFmpeg returned an incomplete video frame")
    return data


def classifier(name):
    result = cv2.CascadeClassifier(cv2.data.haarcascades + name)
    if result.empty():
        raise RuntimeError("The installed OpenCV package is missing " + name)
    return result


def rasterize(frame, boxes):
    height, width = frame.shape[:2]
    if not len(boxes):
        return cv2.resize(cv2.resize(frame, (12, 8), interpolation=cv2.INTER_AREA), (width, height))
    for x, y, w, h in boxes:
        left, right = max(0, x - w // 4), min(width, x + w + w // 4)
        top, bottom = max(0, y - h // 4), min(height, y + h + h // 4)
        region = frame[top:bottom, left:right]
        region[:] = cv2.resize(cv2.resize(region, (5, 4), interpolation=cv2.INTER_AREA),
                               (right - left, bottom - top), interpolation=cv2.INTER_NEAREST)
    return frame


def setup_matte(model):
    import onnxruntime as ort

    settings = ort.SessionOptions()
    settings.intra_op_num_threads = 3
    settings.inter_op_num_threads = 1
    engine = ort.InferenceSession(model, settings, providers=["CPUExecutionProvider"])
    recurrent = [np.zeros((1, 1, 1, 1), dtype=np.float32) for _ in range(4)]
    factor = np.array([0.5], dtype=np.float32)

    def matte(frame):
        nonlocal recurrent
        values = {"src": np.ascontiguousarray(frame[:, :, ::-1].transpose(2, 0, 1)[None], dtype=np.float32) / 255,
                  "downsample_ratio": factor}
        values.update({f"r{i}i": value for i, value in enumerate(recurrent, 1)})
        foreground, alpha, *recurrent = engine.run(None, values)
        rgba = np.concatenate((foreground[0].transpose(1, 2, 0), alpha[0].transpose(1, 2, 0)), axis=2)
        return np.rint(np.clip(rgba, 0, 1) * 255).astype(np.uint8)

    return matte


def run(options):
    cv2.setNumThreads(2)
    common = [options.ffmpeg, "-hide_banner", "-v", "error", "-nostdin", "-threads", "2", "-filter_threads", "2"]
    bounds = ["-protocol_whitelist", "file,crypto,data", "-ss", str(options.start), "-i", options.input]
    dimensions = f"{options.width}x{options.height}"
    filters = f"fps={options.rate},scale={options.width}:{options.height}"
    detection = options.mode in {"face", "privacy"}
    faces = classifier("haarcascade_frontalface_default.xml") if detection else None
    plates = classifier("haarcascade_russian_plate_number.xml") if options.mode == "privacy" else None
    matte = setup_matte(options.model) if options.mode in {"matte", "face"} else None
    tracker = cv2.TrackerCSRT_create() if options.mode == "track" else None
    reader = subprocess.Popen(common + bounds + [
        "-t", str(options.duration), "-map", "0:V:0", "-vf", filters, "-pix_fmt", "bgr24",
        "-an", "-f", "rawvideo", "pipe:1"], stdout=subprocess.PIPE)
    writer = None
    points = []
    detected_frames = 0
    total = 0
    subject_frames = 0
    try:
        if options.mode in {"privacy", "matte"}:
            alpha = options.mode == "matte"
            codec = (["-c:v", "libvpx-vp9", "-pix_fmt", "yuva420p", "-deadline", "realtime", "-cpu-used", "5",
                      "-auto-alt-ref", "0", "-c:a", "libopus"] if alpha else
                     ["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            writer = subprocess.Popen(common + ["-y", "-f", "rawvideo", "-pix_fmt", "rgba" if alpha else "bgr24",
                 "-s", dimensions, "-r", str(options.rate), "-i", "pipe:0"] + bounds +
                 ["-map", "0:v:0", "-map", "1:a:0?", "-af", "apad", "-shortest"] + codec + [options.output], stdin=subprocess.PIPE)
        while (raw := read_frame(reader.stdout, options.width * options.height * 3)) is not None:
            frame = np.frombuffer(raw, dtype=np.uint8).reshape((options.height, options.width, 3)).copy()
            if tracker is not None:
                if total == 0:
                    fx, fy, fw, fh = map(float, options.region.split(","))
                    box = (int(fx * options.width), int(fy * options.height),
                           max(2, int(fw * options.width)), max(2, int(fh * options.height)))
                    tracker.init(frame, box)
                    found = True
                else:
                    found, box = tracker.update(frame)
                if found:
                    x, y, w, h = box
                    points.append({"timeUs": round(total * 1_000_000 / options.rate),
                                   "x": min(1, max(0, (x + w / 2) / options.width)),
                                   "y": min(1, max(0, (y + h / 2) / options.height)), "confidence": 1})
            elif detection:
                gray = cv2.equalizeHist(cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY))
                found = faces.detectMultiScale(gray, scaleFactor=1.12, minNeighbors=5, minSize=(20, 20))
                detected_frames += bool(len(found))
                if options.mode == "face":
                    if len(found):
                        x, y, w, h = max(found, key=lambda box: box[2] * box[3])
                        center = ((x + w / 2) / options.width, (y + h / 2) / options.height, 1)
                    else:
                        alpha = matte(frame)[:, :, 3]
                        mask = cv2.inRange(alpha, 170, 255)
                        moments = cv2.moments(mask, binaryImage=True)
                        count = moments["m00"]
                        center = None
                        if 0.012 * alpha.size <= count <= 0.88 * alpha.size:
                            center = (moments["m10"] / count / options.width,
                                      moments["m01"] / count / options.height, 0.6)
                            subject_frames += 1
                    if center:
                        points.append({"timeUs": round(total * 1_000_000 / options.rate),
                                       "x": center[0], "y": center[1], "confidence": center[2]})
                else:
                    tags = plates.detectMultiScale(gray, scaleFactor=1.09, minNeighbors=4, minSize=(24, 8))
                    writer.stdin.write(rasterize(frame, [*found, *tags]).tobytes())
            else:
                writer.stdin.write(matte(frame).tobytes())
            total += 1
        if reader.wait() != 0 or total == 0:
            raise RuntimeError("FFmpeg could not decode the selected clip segment")
        if writer:
            writer.stdin.close()
            if writer.wait() != 0:
                raise RuntimeError("FFmpeg could not encode the derivative")
    finally:
        if reader.stdout:
            reader.stdout.close()
        for process in (reader, writer):
            if process and process.poll() is None:
                process.kill()
                process.wait()
    print(json.dumps({"points": points, "frames": total, "faceFrames": detected_frames, "subjectFrames": subject_frames}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["face", "privacy", "matte", "track"], required=True)
    parser.add_argument("--region", default="0.25,0.25,0.5,0.5")
    for name in ("ffmpeg", "input", "output", "model"):
        parser.add_argument("--" + name, default="")
    for name in ("width", "height", "rate"):
        parser.add_argument("--" + name, required=True, type=int)
    for name in ("start", "duration"):
        parser.add_argument("--" + name, required=True, type=float)
    run(parser.parse_args())
