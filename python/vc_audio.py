"""Speech, speakers and sound events."""
import os
import re
import subprocess
import sys
import threading

import numpy as np

import vc_models as models

SR = 16000
FFMPEG = os.environ.get("VODCRAFTER_FFMPEG", "ffmpeg")
_cache = {}
_cache_lock = threading.Lock()


def load(path, start, dur, stream=0):
    """Mono 16 kHz samples of [start, start+dur). The last segment is shared between stages."""
    key = (path, round(start, 3), round(dur, 3), stream)
    with _cache_lock:
        if key in _cache:
            return _cache[key]
        flags = {"creationflags": 0x08000000} if sys.platform == "win32" else {}
        out = subprocess.run(
            [FFMPEG, "-nostdin", "-v", "error", "-ss", f"{start:.6f}", "-vn", "-t", f"{dur:.6f}", "-i", path, "-map", f"0:a:{stream}", "-af", f"aresample={SR}:async=1:first_pts=0", "-ac", "1", "-f", "f32le", "-"],
            capture_output=True, **flags)
        if out.returncode != 0 and not out.stdout:
            raise RuntimeError(out.stderr.decode("utf-8", "replace")[-400:])
        audio = np.frombuffer(out.stdout, np.float32).copy()
        _cache.clear()
        _cache[key] = audio
        return audio


# Phrases Whisper invents over music or silence.
GHOSTS = re.compile(r"^(köszönöm,? hogy (megnézte|meghallgatta)d?.*|feliratok.*(amara|közösség).*|thanks for watching.*|thank you for watching.*|subtitles by.*|iratkozz(on)? fel.*csatorná.*|\W*)$", re.I)


def _voice(audio, a, b):
    import sherpa_onnx

    ex = models.get("voice", lambda: sherpa_onnx.SpeakerEmbeddingExtractor(
        sherpa_onnx.SpeakerEmbeddingExtractorConfig(model=models.file("voice"), num_threads=2, provider="cpu")))
    b = min(b, a + 8.0)
    s = ex.create_stream()
    s.accept_waveform(SR, audio[int(a * SR):int(b * SR)])
    s.input_finished()
    return models.unit(ex.compute(s)) if ex.is_ready(s) else None


def speech(p, report):
    """Transcribes one segment. `pad` seconds either side give context; words are kept only when
    their middle lies inside the segment, so neighbouring segments never duplicate speech."""
    start, dur, pad = p["start"], p["duration"], p.get("pad", 6.0)
    a0 = max(0.0, start - pad)
    audio = load(p["path"], a0, start + dur + pad - a0, p.get("stream", 0))
    if len(audio) < SR // 2 or float(np.abs(audio).max()) < 1e-3:
        return {"language": None, "probability": 0, "utterances": []}
    pipe, device = models.whisper(p.get("model") or "large-v3-turbo")
    segs, info = pipe.transcribe(audio, language=p.get("language") or None, batch_size=8 if device == "cuda" else 4, word_timestamps=True, vad_filter=True,
                                 vad_parameters={"min_silence_duration_ms": 400, "speech_pad_ms": 200}, condition_on_previous_text=False)
    out, last = [], ""
    for s in segs:
        report(min(1.0, s.end / (dur + 2 * pad)))
        words = [w for w in (s.words or []) if start <= a0 + (w.start + w.end) / 2 < start + dur]
        text = "".join(w.word for w in words).strip()
        if not words or GHOSTS.match(text) or s.compression_ratio > 2.6 or (s.no_speech_prob > 0.7 and s.avg_logprob < -0.8) or (text == last and len(text) > 12):
            continue
        last = text
        # Long decoder windows are cut at real pauses and sentence ends.
        group = []
        for i, w in enumerate(words):
            group.append(w)
            nxt = words[i + 1] if i + 1 < len(words) else None
            span = w.end - group[0].start
            stop = nxt is None or nxt.start - w.end > 0.7 or (w.word.strip()[-1:] in ".?!…" and span > 1.2) or span > 14
            if stop:
                out.append(_utterance(group, a0, s, info))
                group = []
    if p.get("speakers"):
        for u in out:
            a, b = u["start"] - a0, u["end"] - a0
            if b - a >= 1.2:
                v = _voice(audio, a, b)
                if v is not None:
                    u["voice"] = [round(float(x), 4) for x in v]
    return {"language": info.language, "probability": info.language_probability, "utterances": out}


def _utterance(ws, a0, s, info):
    return {
        "start": round(a0 + ws[0].start, 3),
        "end": round(a0 + ws[-1].end, 3),
        "text": "".join(w.word for w in ws).strip(),
        "words": [[round(a0 + w.start, 3), round(a0 + w.end, 3), w.word.strip()] for w in ws if w.word.strip()],
        "confidence": round(float(np.mean([w.probability for w in ws])), 3),
    }


# AudioSet classes that matter for editing: (our label, minimum probability)
SOUND = {}
for label, floor, names in [
    ("laughter", 0.18, ["Laughter", "Giggle", "Snicker", "Belly laugh", "Chuckle, chortle", "Baby laughter"]),
    ("shout", 0.18, ["Shout", "Yell", "Screaming", "Whoop", "Bellow", "Battle cry", "Children shouting"]),
    ("crowd", 0.3, ["Cheering", "Applause", "Clapping", "Crowd", "Hubbub, speech noise, speech babble"]),
    ("crying", 0.3, ["Crying, sobbing", "Wail, moan", "Whimper"]),
    ("gasp", 0.2, ["Gasp", "Sigh", "Groan"]),
    ("singing", 0.35, ["Singing", "Rapping", "Humming"]),
    ("music", 0.35, ["Music", "Background music", "Theme music", "Video game music", "Electronic music", "Hip hop music", "Rock music", "Pop music"]),
    ("gunfire", 0.3, ["Gunshot, gunfire", "Machine gun", "Fusillade", "Artillery fire", "Cap gun"]),
    ("explosion", 0.3, ["Explosion", "Boom", "Eruption", "Fireworks"]),
    ("alarm", 0.35, ["Alarm", "Siren", "Smoke detector, smoke alarm", "Buzzer", "Alarm clock"]),
    ("impact", 0.35, ["Smash, crash", "Breaking", "Shatter", "Slam", "Thump, thud"]),
    ("effect", 0.3, ["Whoosh, swoosh, swish", "Ding", "Boing", "Cash register", "Sound effect", "Chime", "Bell", "Pop", "Zing"]),
]:
    for n in names:
        SOUND[n] = (label, floor)


def _tagger():
    import sherpa_onnx

    def make():
        model = models.file("ced")
        cfg = sherpa_onnx.AudioTaggingConfig(
            model=sherpa_onnx.AudioTaggingModelConfig(ced=model, num_threads=3, provider="cpu"),
            labels=os.path.join(os.path.dirname(model), "class_labels_indices.csv"), top_k=12)
        return sherpa_onnx.AudioTagging(cfg)

    return models.get("ced", make)


def tag(audio, t0, hop=1.0, win=2.0, report=None):
    """Merged sound events over an array; times are offset by t0."""
    tagger, active, out = _tagger(), {}, []
    n = max(1, int(np.ceil(len(audio) / SR / hop)))
    for i in range(n):
        chunk = audio[int(i * hop * SR):int((i * hop + win) * SR)]
        found = {}
        if len(chunk) > SR // 2 and float(np.sqrt(np.mean(chunk ** 2))) > 0.002:
            s = tagger.create_stream()
            s.accept_waveform(SR, chunk)
            for e in tagger.compute(s):
                if e.name in SOUND:
                    label, floor = SOUND[e.name]
                    if e.prob >= floor:
                        found[label] = max(found.get(label, 0), float(e.prob))
        for label, prob in found.items():
            if label in active:
                active[label][1], active[label][2] = i, max(active[label][2], prob)
            else:
                active[label] = [i, i, prob]
        for label in [l for l, a in active.items() if a[1] < i - 1]:
            a = active.pop(label)
            out.append((a[0], a[1], label, a[2]))
        if report and i % 20 == 0:
            report(i / n)
    out += [(a[0], a[1], label, a[2]) for label, a in active.items()]
    end = t0 + len(audio) / SR
    return [{"start": round(t0 + a * hop, 2), "end": round(min(end, t0 + b * hop + win), 2), "label": label, "score": round(s, 3)} for a, b, label, s in sorted(out)]


def loudness(audio, hop=0.5):
    n = int(SR * hop)
    k = len(audio) // n
    if k == 0:
        return []
    x = audio[: k * n].reshape(k, n)
    return [round(float(v), 1) for v in 20 * np.log10(np.sqrt((x ** 2).mean(1)) + 1e-6)]


def sounds(p, report):
    audio = load(p["path"], p["start"], p["duration"], p.get("stream", 0))
    return {"events": tag(audio, p["start"], report=report) if len(audio) else [], "loudness": loudness(audio), "hop": 0.5}
