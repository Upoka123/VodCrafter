"""VodCrafter media-intelligence worker.

Speaks JSON lines: one request per line on stdin ({"id", "method", "params"}), and on stdout any
number of {"id", "progress", "message"} followed by {"id", "result"} or {"id", "error"}. All
timestamps in results are seconds of the *original* media.
"""
import json
import os
import sys
import threading
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
_real_out = os.fdopen(os.dup(sys.stdout.fileno()), "w", encoding="utf-8", newline="\n")
os.dup2(sys.stderr.fileno(), sys.stdout.fileno())  # Libraries that print must not corrupt the protocol.
_lock = threading.Lock()


def send(obj):
    with _lock:
        _real_out.write(json.dumps(obj, ensure_ascii=False, separators=(",", ":")) + "\n")
        _real_out.flush()


def methods():
    import vc_audio, vc_vision, vc_models, vc_style

    return {
        "hello": vc_models.hello,
        "prepare": vc_models.prepare,
        "release": vc_models.release,
        "speech": vc_audio.speech,
        "sounds": vc_audio.sounds,
        "visual": vc_vision.visual,
        "cutout": vc_vision.cutout,
        "track": vc_vision.track,
        "embed": vc_models.embed,
        "embed_image_text": vc_models.embed_image_text,
        "reference": vc_style.reference,
    }


def serve():
    table = methods()

    def run(req):
        rid = req.get("id")
        try:
            fn = table[req["method"]]
            result = fn(req.get("params") or {}, lambda p, m="": send({"id": rid, "progress": p, "message": m}))
            send({"id": rid, "result": result})
        except BaseException as e:  # noqa: BLE001 - every failure must be reported to the caller
            traceback.print_exc()
            send({"id": rid, "error": f"{type(e).__name__}: {e}"})

    for line in sys.stdin.buffer:
        if line.strip():
            # Requests run concurrently: speech uses the GPU while vision uses the CPU.
            threading.Thread(target=run, args=(json.loads(line),), daemon=True).start()
    os._exit(0)


if __name__ == "__main__":
    serve()
