import { CalendarClock, Clapperboard, Copy, Ellipsis, Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { rpc, useQuery } from "../lib/api";
import { attempt, confirm, go } from "../lib/store";
import type { Project, ProjectSummary } from "../lib/types";
import { Page } from "../ui/common";
import { Button, Dialog, Empty, Failure, Field, IconButton, Select, TextInput, useMenu } from "../ui/kit";
import { ProjectCard } from "./Home";

const SIZES: [string, string][] = [
  ["1920x1080", "1920 × 1080, landscape"],
  ["2560x1440", "2560 × 1440, landscape"],
  ["3840x2160", "3840 × 2160, landscape"],
  ["1080x1920", "1080 × 1920, vertical"],
  ["1080x1080", "1080 × 1080, square"],
];

function NewProject({ onClose }: { onClose: () => void }) {
  const [name, setName] = useState("Untitled");
  const [size, setSize] = useState("1920x1080");
  const [fps, setFps] = useState("60");
  const create = () =>
    attempt(async () => {
      const [width, height] = size.split("x").map(Number);
      const p = await rpc<Project>("projects.create", { name });
      await rpc("projects.edit", { id: p.id, label: "Set format", ops: [{ op: "update_settings", patch: { width, height, fps_num: Number(fps), fps_den: 1 } }] });
      go("editor", p.id);
    });
  return (
    <Dialog
      title="New project"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={!name.trim()} onClick={() => void create()}>
            Create
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <Field label="Name">
          <TextInput autoFocus value={name} live={setName} />
        </Field>
        <Field label="Picture size">
          <Select value={size} options={SIZES} onChange={setSize} />
        </Field>
        <Field label="Frames per second">
          <Select value={fps} options={["24", "25", "30", "50", "60"]} onChange={setFps} />
        </Field>
      </div>
    </Dialog>
  );
}

function Rename({ p, onClose }: { p: ProjectSummary; onClose: () => void }) {
  const [name, set] = useState(p.name);
  const save = async () => {
    if (await attempt(rpc("projects.rename", { id: p.id, name }))) onClose();
  };
  return (
    <Dialog
      title="Rename project"
      onClose={onClose}
      footer={
        <Button kind="primary" disabled={!name.trim()} onClick={() => void save()}>
          Rename
        </Button>
      }
    >
      <TextInput autoFocus aria-label="Name" value={name} live={set} onKeyDown={(e) => e.key === "Enter" && name.trim() && void save()} />
    </Dialog>
  );
}

export function Projects() {
  const q = useQuery<ProjectSummary[]>("projects.list", {}, ["project"]);
  const [fresh, setFresh] = useState(false);
  const [rename, setRename] = useState<ProjectSummary | null>(null);
  const [find, setFind] = useState("");
  const menu = useMenu();
  const list = q.data?.filter((p) => p.name.toLowerCase().includes(find.toLowerCase()));
  const remove = async (p: ProjectSummary) => {
    if (await confirm("Delete this project?", `“${p.name}” and its edit history are removed for good. The recording and exported files stay.`, "Delete project")) await attempt(rpc("projects.delete", { id: p.id }));
  };
  return (
    <Page
      title="Projects"
      wide
      actions={
        <>
          {(q.data?.length ?? 0) > 6 && <TextInput aria-label="Find a project" placeholder="Find" value={find} live={setFind} className="w-48" />}
          <Button kind="primary" icon={Plus} onClick={() => setFresh(true)}>
            New project
          </Button>
        </>
      }
    >
      {q.error && <Failure text={q.error} retry={q.refresh} />}
      {q.data?.length === 0 && (
        <Empty icon={Clapperboard} title="No projects yet" action={<Button onClick={() => go("library")}>Open the VOD library</Button>}>
          Projects appear here when VodCrafter edits a video from a recording. You can also start from an empty timeline.
        </Empty>
      )}
      {list?.length === 0 && !!q.data?.length && <p className="text-muted">No project is called “{find}”.</p>}
      <div className="stagger grid grid-cols-[repeat(auto-fill,minmax(230px,1fr))] gap-x-5 gap-y-7">
        {list?.map((p) => {
          const items = [
            { label: "Rename", icon: Pencil, run: () => setRename(p) },
            { label: "Prepare for YouTube", icon: CalendarClock, run: () => go("publish", p.id) },
            { label: "Duplicate", icon: Copy, run: () => void attempt(rpc("projects.duplicate", { id: p.id })) },
            "-" as const,
            { label: "Delete", icon: Trash2, danger: true, run: () => void remove(p) },
          ];
          return (
            <div key={p.id} onContextMenu={(e) => menu.open(e, items)}>
              <ProjectCard p={p}>
                <IconButton icon={Ellipsis} label={`Actions for ${p.name}`} onClick={(e) => menu.open(e, items)} />
              </ProjectCard>
            </div>
          );
        })}
      </div>
      {menu.node}
      {fresh && <NewProject onClose={() => setFresh(false)} />}
      {rename && <Rename p={rename} onClose={() => setRename(null)} />}
    </Page>
  );
}
