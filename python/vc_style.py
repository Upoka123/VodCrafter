"""Measures how a reference video is edited. Only numbers and short labels leave this module; no
footage, music or graphics are kept."""
import re
from collections import Counter

import cv2
import numpy as np

import vc_audio
import vc_vision

FPS = 8.0


def _sampled(path, report):
    """(t, small grey, small bgr) at about 8 fps for the whole file."""
    import av

    with av.open(path) as c:
        v = c.streams.video[0]
        v.thread_type = "AUTO"
        origin = float(v.start_time * v.time_base) if v.start_time else 0.0
        total = float(c.duration or 0) / 1e6 or 1.0
        nxt = 0.0
        for f in c.decode(v):
            t = (f.time or 0) - origin
            if t + 1e-3 < nxt:
                continue
            nxt = t + 1 / FPS
            img = f.reformat(384, max(2, f.height * 384 // f.width // 2 * 2), "bgr24").to_ndarray()
            report(min(1.0, t / total))
            yield t, cv2.cvtColor(img, cv2.COLOR_BGR2GRAY), img


def _scale_between(a, b):
    """Zoom factor from picture a to b, or None when they are not the same shot."""
    pts = cv2.goodFeaturesToTrack(a, 160, 0.01, 8)
    if pts is None or len(pts) < 20:
        return None
    nxt, ok, _ = cv2.calcOpticalFlowPyrLK(a, b, pts, None, winSize=(21, 21), maxLevel=3)
    good = ok.ravel() == 1
    if good.sum() < 16:
        return None
    m, inl = cv2.estimateAffinePartial2D(pts[good], nxt[good], ransacReprojThreshold=2.0)
    if m is None or inl.mean() < 0.55:
        return None
    return float(np.hypot(m[0, 0], m[1, 0]))


_orb = cv2.ORB_create(500)


def _punch(a, b):
    """Scale change across a cut if both sides show the same subject (a punch-in/out)."""
    ka, da = _orb.detectAndCompute(a, None)
    kb, db = _orb.detectAndCompute(b, None)
    if da is None or db is None or len(ka) < 30 or len(kb) < 30:
        return None
    m = sorted(cv2.BFMatcher(cv2.NORM_HAMMING, crossCheck=True).match(da, db), key=lambda x: x.distance)[:120]
    if len(m) < 25:
        return None
    M, inl = cv2.estimateAffinePartial2D(np.float32([ka[x.queryIdx].pt for x in m]), np.float32([kb[x.trainIdx].pt for x in m]), ransacReprojThreshold=4.0)
    if M is None or inl.sum() < 18 or inl.mean() < 0.35:
        return None
    return float(np.hypot(M[0, 0], M[1, 0]))


def _pct(x, q):
    return round(float(np.percentile(x, q)), 3) if len(x) else 0.0


def reference(p, report):
    from scenedetect import AdaptiveDetector, detect

    path = p["path"]
    report(0.01, "Finding cuts")
    scenes = detect(path, AdaptiveDetector(adaptive_threshold=3.0, min_scene_len=6))
    dur = float(p["duration"])
    cuts = [s[0].get_seconds() if hasattr(s[0], "get_seconds") else float(s[0].seconds) for s in scenes[1:]]
    edges = [0.0] + cuts + [dur]
    shots = np.diff(edges)

    # One pass for motion, transitions and caption samples.
    report(0.35, "Measuring zooms and transitions")
    ts, grey, luma, zoom_steps, colour_stats, ocr_frames = [], [], [], [], [], []
    ring, before_cut, after_cut = [], {}, {}
    ci, ocr_gap, last_ocr = 0, max(min(2.0, dur / 24), dur / 180), -10.0
    prev = None
    for t, g, img in _sampled(path, lambda x: report(0.35 + 0.3 * x, "Measuring zooms and transitions")):
        while ci < len(cuts) and t >= cuts[ci]:
            before_cut[ci] = [x for x in ring if x[0] < cuts[ci]][-4:]
            after_cut[ci] = []
            ci += 1
        if ci and len(after_cut[ci - 1]) < 4:
            after_cut[ci - 1].append((t, g))
        ring = (ring + [(t, g)])[-6:]
        ts.append(t)
        luma.append(float(g.mean()))
        same = prev is not None and not (ci and prev[0] < cuts[ci - 1] <= t)
        zoom_steps.append(_scale_between(prev[1], g) if same else None)
        prev = (t, g)
        if len(ts) % 16 == 0:
            hsv = cv2.cvtColor(img, cv2.COLOR_BGR2HSV)
            colour_stats.append([hsv[..., 1].mean() / 255, g.mean() / 255, g.std() / 128])
        if t - last_ocr >= ocr_gap:
            last_ocr = t
            ocr_frames.append(t)

    # Slow pushes: scale keeps moving one way for at least 0.6 s inside a shot.
    pushes, run = [], []
    for t, z in list(zip(ts, zoom_steps)) + [(dur, None)]:
        moving = z is not None and 0.001 < abs(z - 1) < 0.2 and (not run or (z > 1) == (run[0][1] > 1))
        if moving:
            run.append((t, z))
            continue
        if len(run) >= 0.6 * FPS:
            total = float(np.prod([r[1] for r in run]))
            if abs(total - 1) > 0.04:
                pushes.append((run[0][0], run[-1][0] - run[0][0], total))
        run = []

    punches, fades, flashes, dissolves = [], 0, 0, 0
    for i in range(len(cuts)):
        a, b = before_cut.get(i) or [], after_cut.get(i) or []
        if not a or not b:
            continue
        z = _punch(a[-1][1], b[0][1])
        if z and abs(z - 1) > 0.06:
            punches.append(z)
        around = [float(x[1].mean()) for x in a + b]
        edge = min(around[0], around[-1])
        if min(around) < 14 and edge > 30:
            fades += 1
        elif max(around) > 225 and max(around[0], around[-1]) < 190:
            flashes += 1
        elif len(a) >= 3 and len(b) >= 3 and z is None:
            # In a dissolve the frame before the cut already contains the next shot.
            A, B, M = (x.astype(np.float32) for x in (a[0][1], b[-1][1], a[-1][1]))
            mix = np.abs(M - (A + B) / 2).mean()
            if mix < 0.6 * min(np.abs(M - A).mean(), np.abs(M - B).mean()):
                dissolves += 1

    report(0.68, "Reading captions")
    caps = _captions(path, ocr_frames, report)

    report(0.85, "Listening to the mix")
    audio = _audio(path, dur, report)

    n = max(len(cuts), 1)
    minutes = max(dur / 60, 1e-6)
    curve = np.histogram(cuts, bins=10, range=(0, dur))[0] / (dur / 600) if cuts else np.zeros(10)
    intro = [c for c in cuts if c < min(30, dur * 0.1)]
    col = np.mean(colour_stats, 0) if colour_stats else [0, 0, 0]
    return {
        "duration": dur,
        "cuts_per_minute": round(len(cuts) / minutes, 2),
        "shot_median": _pct(shots, 50), "shot_p20": _pct(shots, 20), "shot_p80": _pct(shots, 80), "shot_mean": round(float(shots.mean()), 3),
        "rhythm": [round(float(x), 2) for x in curve],
        "intro_cuts_per_minute": round(len(intro) / max(min(30, dur * 0.1) / 60, 1e-6), 2),
        "punch_in_ratio": round(len([z for z in punches if z > 1]) / n, 3),
        "punch_in_scale": round(float(np.median([max(z, 1 / z) for z in punches])), 3) if punches else 0.0,
        "slow_zooms_per_minute": round(len(pushes) / minutes, 2),
        "slow_zoom_scale": round(float(np.median([max(z[2], 1 / z[2]) for z in pushes])), 3) if pushes else 0.0,
        "slow_zoom_seconds": round(float(np.median([z[1] for z in pushes])), 2) if pushes else 0.0,
        "fade_ratio": round(fades / n, 3), "flash_ratio": round(flashes / n, 3), "dissolve_ratio": round(dissolves / n, 3),
        "saturation": round(float(col[0]), 3), "brightness": round(float(col[1]), 3), "contrast": round(float(col[2]), 3),
        "captions": caps, "audio": audio,
    }


def _captions(path, times, report):
    """Finds the running caption: text that changes constantly while its position does not."""
    import av

    rows, seen = [], Counter()
    with av.open(path) as c:
        v = c.streams.video[0]
        v.thread_type = "AUTO"
        origin = float(v.start_time * v.time_base) if v.start_time else 0.0
        for i, t in enumerate(times):
            c.seek(int((t + origin) / v.time_base), stream=v, backward=True)
            f = next(c.decode(v), None)
            if f is None:
                continue
            k = min(1.0, 960 / f.width)
            img = f.reformat(int(f.width * k) // 2 * 2, int(f.height * k) // 2 * 2, "bgr24").to_ndarray()
            for text, box, conf in vc_vision.ocr(img):
                seen[text] += 1
                rows.append((i, text, box, img if conf > 0.8 else None))
            report(0.68 + 0.17 * i / max(len(times), 1), "Reading captions")
    n = max(len(times), 1)
    # Static overlays repeat; captions do not.
    moving = [r for r in rows if seen[r[1]] <= max(2, n * 0.03) and r[2][3] > 0.025 and abs(r[2][0] + r[2][2] / 2 - 0.5) < 0.14 and re.search(r"\w", r[1])]
    if len({r[0] for r in moving}) < max(4, n * 0.15):
        return {"present": 0.0}
    ys = np.array([r[2][1] + r[2][3] / 2 for r in moving])
    hist, e = np.histogram(ys, bins=12, range=(0, 1))
    band = e[int(hist.argmax())]
    group = [r for r in moving if band - 0.06 <= r[2][1] + r[2][3] / 2 <= band + 0.143]
    letters = "".join(ch for r in group for ch in r[1] if ch.isalpha())
    colours, boxed = Counter(), 0
    for _, _, (x, y, w, h), img in group[:80]:
        if img is None:
            continue
        H, W = img.shape[:2]
        crop = img[int(y * H):int((y + h) * H), int(x * W):int((x + w) * W)]
        if crop.size < 300:
            continue
        g = cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY)
        mask = g > max(150, np.percentile(g, 75))
        if mask.sum() < 20:
            continue
        b, gg, r = np.median(crop[mask], 0)
        hsv = cv2.cvtColor(np.uint8([[[b, gg, r]]]), cv2.COLOR_BGR2HSV)[0, 0].astype(int)
        name = "white" if hsv[1] < 60 else ["red", "yellow", "green", "cyan", "blue", "magenta", "red"][int(((hsv[0] * 2 + 30) % 360) // 60)]
        colours[name] += 1
        border = np.concatenate([g[:2].ravel(), g[-2:].ravel()])
        boxed += border.std() < 12
    per_frame = Counter(r[0] for r in group)
    words = Counter()
    for r in group:
        words[r[0]] += len(r[1].split())
    return {
        "present": round(len(per_frame) / n, 3),
        "y": round(float(np.median([r[2][1] + r[2][3] / 2 for r in group])), 3),
        "height": round(float(np.median([r[2][3] for r in group])), 4),
        "uppercase": round(sum(ch.isupper() for ch in letters) / max(len(letters), 1), 3),
        "words": round(float(np.mean(list(words.values()))), 2),
        "colors": [c for c, k in colours.most_common(3)],
        "boxed": round(boxed / max(sum(colours.values()), 1), 2),
    }


def _audio(path, dur, report):
    # Up to 12 minutes, spread over the video, are enough to characterise the mix.
    windows = [(0.0, dur)] if dur <= 720 else [(i * (dur - 60) / 11, 60.0) for i in range(12)]
    ev, loud, total, heard = [], [], 0.0, True
    for i, (a, d) in enumerate(windows):
        try:
            x = vc_audio.load(path, a, d)
        except RuntimeError:
            heard = False
            break
        total += len(x) / vc_audio.SR
        loud += vc_audio.loudness(x)
        ev += vc_audio.tag(x, a)
        report(0.85 + 0.14 * i / len(windows), "Listening to the mix")
    if not heard or total <= 0:
        return {"present": False}
    share = lambda l: round(min(1.0, sum(e["end"] - e["start"] for e in ev if e["label"] == l) / total), 3)
    rate = lambda l: round(sum(e["label"] == l for e in ev) / (total / 60), 2)
    q = np.array(loud)
    return {
        "present": True, "music": share("music"),
        "effects_per_minute": round(rate("effect") + rate("impact"), 2), "laughter_per_minute": rate("laughter"), "shouts_per_minute": rate("shout"),
        "pauses": round(float((q < np.percentile(q, 80) - 25).mean()), 3), "dynamics": round(float(np.percentile(q, 95) - np.percentile(q, 20)), 1),
    }
