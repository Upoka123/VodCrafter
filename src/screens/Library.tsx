import { useState } from "react";
import { useQuery } from "../lib/api";
import { Library } from "lucide-react";
import type { Media } from "../lib/types";
import { Page } from "../ui/common";
import { Empty, Failure } from "../ui/kit";
import { AutopilotDialog } from "./Autopilot";
import { AddRecording, VodRow } from "./Home";
import { Vod } from "./Vod";

export function LibraryScreen({ id }: { id?: string }) {
  return id ? <Vod key={id} id={id} /> : <List />;
}

function List() {
  const q = useQuery<Media[]>("media.list", { role: "vod" }, ["media"]);
  const [auto, setAuto] = useState<Media | null>(null);
  return (
    <Page title="VOD library">
      <AddRecording />
      {q.error && <Failure text={q.error} retry={q.refresh} />}
      {q.data?.length === 0 && (
        <Empty icon={Library} title="No recordings yet">
          Open a file above, paste a link, or drop recordings anywhere on this window. Files stay where they are; VodCrafter only reads them.
        </Empty>
      )}
      <ul className="-mx-2 mt-5">
        {q.data?.map((m) => (
          <VodRow key={m.id} m={m} onAutopilot={() => setAuto(m)} />
        ))}
      </ul>
      {auto && <AutopilotDialog media={auto} onClose={() => setAuto(null)} />}
    </Page>
  );
}
