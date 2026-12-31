# How VodCrafter works inside

For people who want to see what is under the hood. What the program is for stands in the [README](../README.md).

## Run it

Needs Rust (MSVC), Node 22 or newer, [FFmpeg](https://ffmpeg.org) in `PATH`, and WebView2 (part of Windows 11). An NVIDIA card speeds up analysis and export; without one everything runs on the processor.

```sh
npm install
node scripts/sidecar.mjs --debug   # companion program, once and after changes to it
npm run tauri dev                  # the app
npm run tauri build                # installer in target/release/bundle/nsis
```

In the app, **Settings → Speech and picture models → Install** sets up the local models (about 6 GB). For planning, editing and the assistant, connect Claude Code, a Claude API key or a local server that speaks the OpenAI format. Without one, videos are found by simple rules.

The library lives in the local application data folder, or on the roomiest drive when the system drive is nearly full. `VODCRAFTER_DATA` overrides it.

## Use it from Claude Code

Settings shows the exact command, of this form:

```sh
claude mcp add vodcrafter -- "C:\…\vodcrafter-cli.exe" mcp
```

The 26 tools cover the whole workflow: library and downloads, reference folders, automations, analysis, transcripts and search, styles, concepts, upright clips, timelines, all edit operations, checks, exports, titles and covers, publishing, jobs, preferences and deletion. API keys and folders can only be changed in the app.

To keep token use low, lists come back as short lines, clip ids are shortened, several frames arrive as one picture, and the details of the edit operations are only read when needed. A client can also do the thinking itself, so that no second model is paid: `analyze_recording` with `use_llm=false`, then `read_recording`, then `create_timeline` with its own `cuts`.

`delete` is a separate tool, so a client can allow everything else without asking. The assistant in the editor does not get it.

The in-app assistant and the MCP server share one set of tools (`vodcrafter-cli tools` lists them). Every edit is validated, saved and undoable. The tools give no access to a shell or to arbitrary files.

## How it is built

| Part | Where | What |
|---|---|---|
| Core | `crates/core` | Library, jobs, analysis, planning, timeline operations, renderer, export, tools, local server |
| Companion | `crates/cli` | MCP server, headless server (`serve --ui dist`), single tool calls |
| Window | `src-tauri` | Starts the core and tells the interface its port and key |
| Interface | `src` | React; the preview draws with WebGPU |
| Models | `python` | One worker process: speech, voices, sounds, pictures, on-screen text |

- **Preview and export match** because both run the same WGSL shaders (`crates/core/effects`) and the same text bitmaps. `src/lib/eval.ts` mirrors `timeline/eval.rs`; both are tested against `src/lib/golden.json`. A new effect is one `.wgsl` file with its parameters in the header.
- **Analysis** runs in 5-minute segments that are saved as they finish. The language model gets transcripts, measurements and a few stills, never the recording.
- **Jobs** are stored in SQLite. After a crash or a restart they continue; analysis and downloads resume where they stopped, an export starts again.
- **The local server** listens only on 127.0.0.1 and requires a random key made at each start.

## Releases and updates

`node scripts/release.mjs 0.3.0 --notes "What is new"` sets the version, builds and signs the installer, tags the commit and publishes the GitHub release together with `latest.json`. `--dry` only builds.

Installed apps read `latest.json` shortly after the start and every four hours. The download is checked against the public key in `src-tauri/tauri.conf.json`; the private key stays on the publisher's computer. Installation waits until no job is running and nobody is using the app, or until the app is closed. A copy of the companion program then runs the installer with a time limit and starts the app again even if the installer fails. A version that could not be installed twice is only offered by hand.

## Checks

```sh
cargo test -p vodcrafter-core      # timeline, renderer, planning helpers
npm test                           # preview against renderer values
node scripts/shot.mjs <address> <out-dir> <steps.mjs>   # drive the interface in Edge
```
