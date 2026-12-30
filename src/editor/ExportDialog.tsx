import { useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { bytes, clock, length, SEC } from "../lib/format";
import { attempt, go, toast } from "../lib/store";
import type { ExportSettings, SystemInfo } from "../lib/types";
import { Button, Dialog, Field, Scrub, Select, Switch, TextInput } from "../ui/kit";
import { fps, total, useEditor } from "./state";

const saved = (): Partial<ExportSettings> => JSON.parse(localStorage.getItem("export") ?? "{}");
// Bits per pixel and frame that the quality presets land on, for the size estimate only.
const BPP = { draft: 0.05, high: 0.1, master: 0.18 };

export function ExportDialog({ onClose }: { onClose: () => void }) {
  const { tl, project, range } = useEditor();
  const doc = tl!;
  const info = useQuery<SystemInfo>("system.info");
  const [s, set] = useState<ExportSettings>({ codec: "h264", height: 0, fps: 0, quality: "high", bitrate_kbps: 0, audio_kbps: 256, encoder: "auto", loudness: -14, start: null, end: null, ...saved(), name: project!.name });
  const [part, setPart] = useState(false);
  const [custom, setCustom] = useState(s.bitrate_kbps > 0);
  const put = (p: Partial<ExportSettings>) => set((x) => ({ ...x, ...p }));
  const short = Math.min(doc.width, doc.height);
  const span = part && range ? range[1] - range[0] : total(doc);
  const h = s.height || doc.height;
  const px = (h * h * doc.width) / doc.height;
  const kbps = custom ? s.bitrate_kbps : ((px * (s.fps || fps(doc)) * BPP[s.quality]) / 1000) * (s.codec === "hevc" ? 0.65 : 1);
  const size = ((kbps + s.audio_kbps) * 125 * span) / SEC;
  const start = async () => {
    const settings = { ...s, bitrate_kbps: custom ? s.bitrate_kbps : 0, start: part && range ? range[0] : null, end: part && range ? range[1] : null };
    const { name: _n, start: _s, end: _e, ...keep } = settings;
    localStorage.setItem("export", JSON.stringify(keep));
    if (!(await attempt(rpc("export.start", { id: project!.id, settings })))) return;
    onClose();
    toast("Export started. You can keep editing; it uses the timeline as it is now.", "info", { label: "Show", run: () => go("exports") });
  };
  const heights = [2160, 1440, 1080, 720].filter((x) => doc.height !== x && x <= Math.max(2160, short));
  return (
    <Dialog
      title="Export video"
      onClose={onClose}
      footer={
        <>
          <span className="mr-auto self-center text-sm text-muted">
            {length(span)}, about {bytes(size)}
          </span>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={!s.name.trim() || !span} onClick={() => void start()}>
            Export
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <Field label="File name" hint={info.data && `Saved in ${info.data.export_dir}`}>
          <TextInput value={s.name} live={(name) => put({ name })} />
        </Field>
        <div className="grid grid-cols-2 gap-4">
          <Field label="Picture">
            <Select value={String(s.height)} options={[["0", `${doc.width} × ${doc.height}, as edited`], ...heights.map((x) => [String(x), `${Math.round((x * doc.width) / doc.height / 2) * 2} × ${x}`] as [string, string])]} onChange={(v) => put({ height: Number(v) })} />
          </Field>
          <Field label="Frames per second">
            <Select value={String(s.fps)} options={[["0", `${Number(fps(doc).toFixed(2))}, as edited`], ["30", "30"], ["60", "60"]]} onChange={(v) => put({ fps: Number(v) })} />
          </Field>
          <Field label="Format">
            <Select value={s.codec} options={[["h264", "H.264, plays everywhere"], ["hevc", "H.265, smaller file"]]} onChange={(v) => put({ codec: v as ExportSettings["codec"] })} />
          </Field>
          <Field label="Quality">
            <Select
              value={custom ? "custom" : s.quality}
              options={[["draft", "Draft, small file"], ["high", "High, for YouTube"], ["master", "Master, for archiving"], ["custom", "Set the bitrate"]]}
              onChange={(v) => {
                setCustom(v === "custom");
                if (v === "custom") put({ bitrate_kbps: s.bitrate_kbps || 16000 });
                else put({ quality: v as ExportSettings["quality"] });
              }}
            />
          </Field>
          {custom && (
            <Field label="Bitrate">
              <Scrub label="Bitrate" value={s.bitrate_kbps / 1000} min={1} max={150} step={0.5} unit="Mbit/s" commit={(v) => put({ bitrate_kbps: Math.round(v * 1000) })} className="w-32" />
            </Field>
          )}
          <Field label="Encoder">
            <Select value={s.encoder} options={[["auto", info.data?.nvenc ? "Automatic (graphics card)" : "Automatic (processor)"], ...(info.data?.nvenc ? [["nvenc", "Graphics card"] as [string, string]] : []), ["cpu", "Processor, slower"]]} onChange={(v) => put({ encoder: v as ExportSettings["encoder"] })} />
          </Field>
        </div>
        <Switch label="Even out loudness for YouTube" hint="−14 LUFS with a −1 dB ceiling" on={s.loudness !== null} onChange={(v) => put({ loudness: v ? -14 : null })} />
        {range && <Switch label={`Only the marked range, ${clock(range[0])}–${clock(range[1])}`} on={part} onChange={setPart} />}
      </div>
    </Dialog>
  );
}
