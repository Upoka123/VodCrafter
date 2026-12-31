"""Picture analysis: scene changes, adaptive key frames, faces, on-screen text, visual tags."""
import os

import cv2
import numpy as np

import vc_models as models

# Zero-shot descriptions of what a stream can look like.
TAGS = {
    "talking": "a streamer talking to a webcam",
    "gameplay": "a screenshot of video game gameplay",
    "menu": "a video game menu or inventory screen",
    "victory": "a victory screen in a video game",
    "defeat": "a game over or you died screen",
    "loading": "a loading screen",
    "browser": "a web page in a browser",
    "video": "watching a video on a website",
    "chat": "a chat window with messages",
    "waiting": "a stream starting soon or be right back screen",
    "desktop": "a computer desktop with application windows",
    "outdoors": "a real life street or outdoor scene",
    "people": "several people in a room",
    "black": "a black empty screen",
}


def frames(path, start, dur, max_side=1280):
    """Yields (t, bgr). Decodes only keyframes when they are dense enough, which makes a day-long
    recording cost about as much as reading the file."""
    import av

    with av.open(path) as c:
        v = c.streams.video[0]
        v.thread_type = "AUTO"
        t_origin = float(v.start_time * v.time_base) if v.start_time else 0.0

        def scan(keys, step):
            v.codec_context.skip_frame = "NONKEY" if keys else "DEFAULT"
            c.seek(int((start + t_origin) / v.time_base), stream=v, backward=True)
            nxt = start
            for f in c.decode(v):
                if f.time is None:
                    continue
                t = f.time - t_origin
                if t >= start + dur:
                    break
                if t < start - 1e-3 or t + 1e-3 < nxt:
                    continue
                nxt = t + step
                k = min(1.0, max_side / max(f.width, f.height))
                yield t, f.reformat(int(f.width * k) // 2 * 2, int(f.height * k) // 2 * 2, "bgr24").to_ndarray()

        got = 0
        first = []
        for item in scan(True, 1.0):
            got += 1
            first.append(item)
            if got >= 4 or item[0] - start > 24:
                break
        dense = len(first) >= 2 and (first[-1][0] - start) / len(first) <= 5.5
        first = None
        yield from scan(dense, 1.0 if dense else 2.0)


def signature(img):
    small = cv2.resize(img, (96, 54), interpolation=cv2.INTER_AREA)
    hsv = cv2.cvtColor(small, cv2.COLOR_BGR2HSV)
    hist = cv2.calcHist([hsv], [0, 1, 2], None, [12, 4, 4], [0, 180, 0, 256, 0, 256]).flatten()
    return hist / max(hist.sum(), 1), cv2.cvtColor(small, cv2.COLOR_BGR2GRAY).astype(np.int16)


def difference(a, b):
    """0 = same picture, 1 = completely different; combines colour distribution and layout."""
    return float(0.5 * np.abs(a[0] - b[0]).sum() / 2 + 0.5 * min(1.0, np.abs(a[1] - b[1]).mean() / 64))


def faces(img):
    h, w = img.shape[:2]
    det = models.get("faces", lambda: cv2.FaceDetectorYN.create(models.file("faces"), "", (320, 320), 0.75, 0.3, 50))
    det.setInputSize((w, h))
    _, found = det.detect(img)
    out = []
    for f in found if found is not None else []:
        x, y, fw, fh = [float(v) for v in f[:4]]
        out.append([round(x / w, 4), round(y / h, 4), round(fw / w, 4), round(fh / h, 4), round(float(f[14]), 3)])
    return sorted(out, key=lambda f: -f[2] * f[3])[:6]


def ocr(img):
    """[(text, box as x,y,w,h fractions, confidence)]"""
    def make():
        from rapidocr_onnxruntime import RapidOCR

        return RapidOCR(intra_op_num_threads=models.THREADS)

    h, w = img.shape[:2]
    res, _ = models.get("ocr", make)(img)
    out = []
    for box, text, conf in res or []:
        xs, ys = [p[0] for p in box], [p[1] for p in box]
        if float(conf) > 0.6 and len(text.strip()) > 1:
            out.append((text.strip(), [min(xs) / w, min(ys) / h, (max(xs) - min(xs)) / w, (max(ys) - min(ys)) / h], float(conf)))
    return out


def tag_images(vectors):
    names = list(TAGS)
    text = models.get("tag_vectors", lambda: models.unit(list(models.clip_text().embed([TAGS[n] for n in names]))))
    logits = 100 * vectors @ text.T
    prob = np.exp(logits - logits.max(1, keepdims=True))
    prob /= prob.sum(1, keepdims=True)
    return [{names[i]: round(float(row[i]), 3) for i in np.argsort(-row)[:3] if row[i] > 0.12} for row in prob]


def visual(p, report):
    from PIL import Image

    start, dur, outdir = p["start"], p["duration"], p["out"]
    os.makedirs(outdir, exist_ok=True)
    scenes, kept = [], []
    prev = last = None
    last_t = last_ocr = -1e9
    for t, img in frames(p["path"], start, dur):
        sig = signature(img)
        step = difference(prev, sig) if prev is not None else 0.0
        prev = sig
        if step > 0.35:
            scenes.append({"t": round(t, 3), "score": round(step, 3)})
        # Adaptive sampling: often while things change, rarely while they do not.
        change = difference(last, sig) if last is not None else 1.0
        if not (t - last_t >= 20 or (change > 0.22 and t - last_t >= 2) or (change > 0.12 and t - last_t >= 8)):
            continue
        last, last_t = sig, t
        name = f"{int(round(t * 1000)):010d}.jpg"
        h, w = img.shape[:2]
        small = cv2.resize(img, (640, max(2, round(h * 640 / w))), interpolation=cv2.INTER_AREA)
        ok, jpg = cv2.imencode(".jpg", small, [cv2.IMWRITE_JPEG_QUALITY, 80])
        with open(os.path.join(outdir, name), "wb") as f:
            f.write(jpg.tobytes())
        rec = {"t": round(t, 3), "file": name, "change": round(change, 3), "faces": faces(img), "ocr": "", "_img": small}
        if p.get("ocr") and (t - last_ocr >= 30 or (change > 0.3 and t - last_ocr >= 8)):
            last_ocr = t
            seen = dict.fromkeys(x[0] for x in sorted(ocr(img), key=lambda x: (round(x[1][1], 1), x[1][0])))
            rec["ocr"] = " | ".join(seen)[:600]
        kept.append(rec)
        report(min(1.0, (t - start) / max(dur, 1e-3)))
    if kept:
        images = [Image.fromarray(cv2.cvtColor(k.pop("_img"), cv2.COLOR_BGR2RGB)) for k in kept]
        vec = models.unit(list(models.clip_image().embed(images, batch_size=16)))
        for k, v, tags in zip(kept, vec, tag_images(vec)):
            k["embedding"] = [round(float(x), 4) for x in v]
            k["tags"] = tags
    return {"frames": kept, "scenes": scenes}


def _matte(bgr):
    """Foreground of a picture with people in it, 0-1, at the size of the picture."""
    import onnxruntime as ort

    net = models.get("matte", lambda: ort.InferenceSession(models.file("matte"), providers=["CPUExecutionProvider"]))
    h, w = bgr.shape[:2]
    x = cv2.cvtColor(cv2.resize(bgr, (320, 320), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2RGB).astype(np.float32)
    x = (x / max(float(x.max()), 1.0) - (0.485, 0.456, 0.406)) / (0.229, 0.224, 0.225)
    m = net.run(None, {net.get_inputs()[0].name: x.transpose(2, 0, 1)[None].astype(np.float32)})[0][0, 0]
    m = (m - m.min()) / max(float(m.max() - m.min()), 1e-6)
    return cv2.resize(m, (w, h), interpolation=cv2.INTER_CUBIC).clip(0, 1)


def _follow_edges(gray, m, r, eps=1e-4):
    """Guided filter: moves the soft low-resolution edge of the mask onto the edges of the picture."""
    f = lambda v: cv2.blur(v, (r, r))
    mi, mm = f(gray), f(m)
    a = (f(gray * m) - mi * mm) / (f(gray * gray) - mi * mi + eps)
    return (f(a) * gray + f(mm - a * mi)).clip(0, 1)


def cutout(p, report=None):
    """Cuts the person with the largest face out of a picture and saves them as a PNG."""
    img = cv2.imdecode(np.fromfile(p["path"], np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        raise ValueError("the picture cannot be read")
    h, w = img.shape[:2]
    det = cv2.FaceDetectorYN.create(models.file("faces", report), "", (w, h), 0.6)
    faces = det.detect(img)[1]
    if faces is None:
        return {"found": False}
    x, y, fw, fh = max((f[:4] for f in faces), key=lambda f: f[2] * f[3])
    # Head and upper body, as far as the picture shows them.
    x0, x1 = max(0, int(x - 1.9 * fw)), min(w, int(x + 2.9 * fw))
    y0, y1 = max(0, int(y - 1.0 * fh)), min(h, int(y + 4.2 * fh))
    crop = img[y0:y1, x0:x1]
    m = _matte(crop)
    # Only what belongs to this face, not a second person beside them.
    n, labels = cv2.connectedComponents((m > 0.4).astype(np.uint8))
    face = labels[int(y - y0 + fh * 0.2):int(y - y0 + fh * 0.9), int(x - x0 + fw * 0.2):int(x - x0 + fw * 0.8)]
    ids = np.bincount(face.ravel(), minlength=n)[1:] if face.size else np.zeros(0)
    if not len(ids) or ids.max() < face.size * 0.3:
        return {"found": False}
    keep = cv2.dilate((labels == int(ids.argmax()) + 1).astype(np.uint8), np.ones((9, 9), np.uint8))
    m = m * keep
    # Small webcam pictures are enlarged before the edge is refined, so it stays smooth.
    k = min(4.0, max(1.0, 1000 / crop.shape[0]))
    if k > 1:
        crop = cv2.resize(crop, None, fx=k, fy=k, interpolation=cv2.INTER_LANCZOS4)
        m = cv2.resize(m, (crop.shape[1], crop.shape[0]), interpolation=cv2.INTER_CUBIC).clip(0, 1)
    gray = cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY).astype(np.float32) / 255
    m = _follow_edges(gray, m.astype(np.float32), max(5, crop.shape[0] // 90))
    m = ((m - 0.35) / 0.4).clip(0, 1)
    ys, xs = np.where(m > 0.5)
    if len(ys) < m.size * 0.08:
        return {"found": False}
    a, b, c, d = ys.min(), ys.max() + 1, xs.min(), xs.max() + 1
    out = np.dstack([crop, (m * 255).astype(np.uint8)])[a:b, c:d]
    cv2.imencode(".png", out)[1].tofile(p["out"])
    return {"found": True, "size": [int(d - c), int(b - a)]}


def track(p, report=None):
    """Faces twice a second, exact picture changes and the place of a small camera picture, for
    turning a wide recording into an upright one. One result per span."""
    import av

    out = []
    with av.open(p["path"]) as c:
        v = c.streams.video[0]
        v.thread_type = "AUTO"
        origin = float(v.start_time * v.time_base) if v.start_time else 0.0
        for n, (a, b) in enumerate(p["spans"]):
            c.seek(int((a + origin) / v.time_base), stream=v, backward=True)
            samples, cuts, edges, prev, nxt, nxt_small, ring = [], [], [], None, a, a, []
            for f in c.decode(v):
                if f.time is None:
                    continue
                t = f.time - origin
                if t >= b:
                    break
                if t < a - 1e-3 or t + 1e-3 < nxt_small:
                    continue
                nxt_small = t + 1 / 31
                small = f.reformat(96, 54, "gray").to_ndarray().astype(np.int16)
                if prev is not None and np.abs(small - prev).mean() > 26:
                    cuts.append(round(t, 3))
                    nxt, ring = t, []
                prev = small
                # Streams also switch with a short fade or slide: compare with half a second ago.
                ring = [r for r in ring if r[0] > t - 0.6] + [(t, small)]
                if t - ring[0][0] > 0.5 and np.abs(small - ring[0][1]).mean() > 30:
                    # The middle of the change is where the picture is as far from both ends.
                    mid = min(ring, key=lambda r: abs(np.abs(r[1] - small).mean() - np.abs(r[1] - ring[0][1]).mean()))[0]
                    cuts.append(round(mid, 3))
                    nxt, ring = t, []
                if t + 1e-3 < nxt:
                    continue
                nxt = t + 0.45
                k = min(1.0, 960 / max(f.width, f.height))
                img = f.reformat(int(f.width * k) // 2 * 2, int(f.height * k) // 2 * 2, "bgr24").to_ndarray()
                samples.append({"t": round(t, 3), "faces": faces(img)})
                if len(edges) < 40 and any(0.03 < f[3] < 0.2 for f in samples[-1]["faces"]) and not any(f[3] >= 0.2 for f in samples[-1]["faces"]):
                    g = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY).astype(np.int16)
                    edges.append((np.abs(np.diff(g, axis=1)).astype(np.uint8), np.abs(np.diff(g, axis=0)).astype(np.uint8)))
            out.append({"samples": samples, "cuts": cuts, "camera": _camera(samples, edges)})
            if report:
                report((n + 1) / len(p["spans"]), "Following the faces")
    return {"spans": out}


def _living(small):
    """Leaves out faces on still pictures, such as a video's cover, when somebody else moves."""
    groups = []
    for i, s in enumerate(small):
        for f in s:
            x, y = f[0] + f[2] / 2, f[1] + f[3] / 2
            g = next((g for g in groups if abs(g[-1][1] - x) < f[3] * 0.8 and abs(g[-1][2] - y) < f[3] * 0.8), None)
            if g is None:
                groups.append(g := [])
            g.append((i, x, y, f[3], f))
    # How far a face wanders, measured in its own height.
    groups = [(float(np.std([[p[1], p[2]] for p in g], axis=0).max() / np.median([p[3] for p in g])), g) for g in groups if len(g) > 1]
    if not any(m > 0.04 and len(g) * 3 >= len(small) for m, g in groups):
        return small
    still = {id(p[4]) for m, g in groups if m < 0.02 for p in g}
    return [[f for f in s if id(f) not in still] for s in small]


def _camera(samples, edges):
    """The rectangle of a camera picture laid over a game or screen: its border stays while
    everything else moves. None without small faces that keep their place."""
    small = _living([[f for f in s["faces"] if 0.03 < f[3] < 0.2] for s in samples if not any(f[3] >= 0.2 for f in s["faces"])])
    seen = [s for s in small if s]
    if len(seen) < 2 or len(edges) < 2 or len(seen) * 3 < len(samples):
        return None
    fh = float(np.median([s[0][3] for s in seen]))
    mids = [np.array([[f[0] + f[2] / 2, f[1] + f[3] / 2] for f in s]) for s in seen]
    # The place where most pictures have a face: of two people now one, now the other looks larger.
    there = lambda c: np.mean([np.abs(m - c).max(1).min() < fh * 1.2 for m in mids])
    centre = max((m[0] for m in mids), key=there)
    if there(centre) < 0.7:
        return None
    centre = np.median([m[np.abs(m - centre).max(1).argmin()] for m in mids], 0)
    # Everybody sitting in the same camera picture.
    near = np.array([[f[0], f[1], f[0] + f[2], f[1] + f[3]] for s in seen for f in s if abs(f[1] + f[3] / 2 - centre[1]) < fh * 1.5 and abs(f[0] + f[2] / 2 - centre[0]) < fh * 2.5])
    x0, y0, x1, y1 = np.percentile(near[:, 0], 10), np.percentile(near[:, 1], 10), np.percentile(near[:, 2], 90), np.percentile(near[:, 3], 90)
    dx, dy = (np.median(np.stack([e[i] for e in edges]), 0) for i in (0, 1))
    H, W = dy.shape[0] + 1, dx.shape[1] + 1
    rows, cols = slice(int(y0 * H), max(int(y1 * H), int(y0 * H) + 4)), slice(int(x0 * W), max(int(x1 * W), int(x0 * W) + 4))
    # A border runs along the whole side, so its weak end counts and not its mean.
    vert, horz = np.percentile(dx[rows], 25, axis=0), np.percentile(dy[:, cols], 25, axis=1)

    def border(line, frm, to, edge):
        lo, hi = sorted((int(np.clip(frm, 0, 1) * len(line)), int(np.clip(to, 0, 1) * len(line))))
        if hi - lo < 2:
            return edge
        i = lo + int(line[lo:hi].argmax())
        return i / len(line) if line[i] >= 7 else None

    w = fh * 9 / 16
    left, right = border(vert, x0 - 5 * w, x0 - 0.3 * w, 0.0), border(vert, x1 + 0.3 * w, x1 + 5 * w, 1.0)
    top, bottom = border(horz, y0 - 1.6 * fh, y0 - 0.1 * fh, 0.0), border(horz, y1 + 0.2 * fh, y1 + 3 * fh, 1.0)
    # Without a visible border: as much as a camera usually shows around a face.
    left = max(0.0, x0 - 1.1 * w) if left is None else left
    right = min(1.0, x1 + 1.1 * w) if right is None else right
    top = max(0.0, y0 - 0.6 * fh) if top is None else top
    bottom = min(1.0, y1 + 1.0 * fh) if bottom is None else bottom
    # It sits at the side of the picture; a face in the middle belongs to the content.
    if min(left, top, 1 - right, 1 - bottom) > 0.12:
        return None
    return [round(float(x), 4) for x in (left, top, right - left, bottom - top)]
