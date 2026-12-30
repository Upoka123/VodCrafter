"""Model download, loading and release. Models load on first use and live in one shared folder."""
import gc
import os
import shutil
import site
import sys
import tarfile
import threading
import urllib.request

import numpy as np

ROOT = os.environ.get("VODCRAFTER_MODELS") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "models")
os.environ.setdefault("HF_HOME", os.path.join(ROOT, "hf"))
os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")
THREADS = max(2, (os.cpu_count() or 4) // 3)
TEXT_MODEL = "sentence-transformers/paraphrase-multilingual-mpnet-base-v2"

SHERPA = "https://github.com/k2-fsa/sherpa-onnx/releases/download/"
FILES = {
    "ced": (SHERPA + "audio-tagging-models/sherpa-onnx-ced-mini-audio-tagging-2024-04-19.tar.bz2", "sherpa-onnx-ced-mini-audio-tagging-2024-04-19/model.int8.onnx"),
    "voice": (SHERPA + "speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx", "campplus.onnx"),
    "faces": ("https://huggingface.co/opencv/face_detection_yunet/resolve/main/face_detection_yunet_2023mar.onnx", "yunet_2023mar.onnx"),
    # U2-Net trained on people (Apache-2.0), used to cut them out for covers.
    "matte": ("https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2net_human_seg.onnx", "u2net_human_seg.onnx"),
}
_loaded = {}
_guard = threading.RLock()


def _add_cuda_dlls():
    if sys.platform != "win32":
        return
    for base in site.getsitepackages():
        nv = os.path.join(base, "nvidia")
        for d in os.listdir(nv) if os.path.isdir(nv) else []:
            b = os.path.join(nv, d, "bin")
            if os.path.isdir(b):
                os.add_dll_directory(b)
                os.environ["PATH"] = b + os.pathsep + os.environ["PATH"]


_add_cuda_dlls()


def file(name, report=None):
    url, rel = FILES[name]
    path = os.path.join(ROOT, rel)
    if os.path.isfile(path):
        return path
    os.makedirs(ROOT, exist_ok=True)
    tmp = os.path.join(ROOT, os.path.basename(url) + ".part")
    with urllib.request.urlopen(url, timeout=60) as r, open(tmp, "wb") as f:
        total, got = int(r.headers.get("content-length") or 0), 0
        while chunk := r.read(1 << 18):
            f.write(chunk)
            got += len(chunk)
            if report and total:
                report(got / total, f"Downloading {os.path.basename(rel)}")
        if total and got != total:
            raise IOError(f"incomplete download of {url}")
    if url.endswith(".tar.bz2"):
        with tarfile.open(tmp) as t:
            t.extractall(ROOT, filter="data")
        os.remove(tmp)
    else:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        shutil.move(tmp, path)
    return path


def get(name, make):
    with _guard:
        if name not in _loaded:
            _loaded[name] = make()
        return _loaded[name]


def release(p, report=None):
    """Frees models so the next stage has the memory to itself."""
    with _guard:
        names = p.get("names") or list(_loaded)
        for n in names:
            _loaded.pop(n, None)
    gc.collect()
    return {"loaded": list(_loaded)}


def cuda():
    import ctranslate2

    try:
        return ctranslate2.get_cuda_device_count() > 0
    except Exception:
        return False


def whisper(model):
    def make():
        from faster_whisper import BatchedInferencePipeline, WhisperModel

        errors = []
        # int8_float16 keeps large-v3-turbo under 3 GB of video memory.
        for device, kind in ([("cuda", "int8_float16")] if cuda() else []) + [("cpu", "int8")]:
            try:
                m = WhisperModel(model, device=device, compute_type=kind, cpu_threads=max(4, (os.cpu_count() or 8) // 2), download_root=os.path.join(ROOT, "whisper"))
                next(iter(m.transcribe(np.zeros(16000, np.float32), language="en")[0]), None)
                print(f"whisper {model} on {device}", file=sys.stderr)
                return BatchedInferencePipeline(model=m), device
            except Exception as e:  # noqa: BLE001 - fall through to the CPU
                errors.append(f"{device}: {e}")
        raise RuntimeError("; ".join(errors))

    return get("whisper", make)


def text_model():
    def make():
        from fastembed import TextEmbedding

        return TextEmbedding(TEXT_MODEL, cache_dir=os.path.join(ROOT, "fastembed"), threads=THREADS)

    return get("text", make)


def clip_image():
    def make():
        from fastembed import ImageEmbedding

        return ImageEmbedding("Qdrant/clip-ViT-B-32-vision", cache_dir=os.path.join(ROOT, "fastembed"), threads=THREADS)

    return get("clip_image", make)


def clip_text():
    def make():
        from fastembed import TextEmbedding

        return TextEmbedding("Qdrant/clip-ViT-B-32-text", cache_dir=os.path.join(ROOT, "fastembed"), threads=THREADS)

    return get("clip_text", make)


def unit(v):
    v = np.asarray(v, np.float32)
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)


def _rounded(m):
    return [[round(float(x), 5) for x in v] for v in m]


def embed(p, report=None):
    return {"vectors": _rounded(unit(list(text_model().embed(p["texts"], batch_size=32))))} if p["texts"] else {"vectors": []}


def embed_image_text(p, report=None):
    return {"vectors": _rounded(unit(list(clip_text().embed(p["texts"]))))}


def hello(p, report=None):
    import ctranslate2, faster_whisper

    return {"python": sys.version.split()[0], "cuda": cuda(), "faster_whisper": faster_whisper.__version__, "ctranslate2": ctranslate2.__version__, "models": ROOT}


def prepare(p, report):
    """Downloads everything the pipeline needs, so analysis itself can run offline."""
    steps = [
        ("speech recognition", lambda: whisper(p.get("whisper") or "large-v3-turbo")),
        ("sound events", lambda: file("ced", report)),
        ("voices", lambda: file("voice", report)),
        ("faces", lambda: file("faces", report)),
        ("cut-outs for covers", lambda: file("matte", report)),
        ("semantic search", text_model),
        ("image understanding", lambda: (clip_image(), clip_text())),
    ]
    for i, (name, fn) in enumerate(steps):
        report(i / len(steps), f"Preparing {name}")
        fn()
        release({"names": None})
    return hello({})
