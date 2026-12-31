# Project status

Last updated: 2026-12-31

## Works, checked end to end

- Import of local files; downloads from Twitch, YouTube and direct `.m3u8` links, including Twitch highlights joined from several pieces; cancel
- Analysis of an 8-hour recording (test footage), resumed after the process was killed; about 2 GB of memory
- Autopilot on a real 48-minute Twitch recording: two different videos, planned, edited and rendered in 12.5 minutes, both passed the automatic check
- Editor: playback, split, titles, effects, undo, history, export dialog; preview compared with the renderer
- Export: H.264 and HEVC on the graphics card, H.264 on the processor, loudness and picture check
- Style learning from a reference video; assistant in the editor through Claude Code
- Upright clips: four found, built and rendered from a real 105-minute stream in 2.5 minutes; following a face, two people, camera above a shared screen or a watched video; ratings steer the next search; learning from TikTok clips by channel name
- MCP: 26 tools, the later ones (packaging, publishing, automation) only partly tried; a complete cut without VodCrafter's own language model, edits, undo, export, deletion
- Joins on a real stream: every cut sits between words, sentences are finished, and the story may leave the order of the recording
- Packaging on a real film: titles, description, chapters and three covers with the person cut out
- 74 effects and transitions, 33 built-in sounds; the newer pictures were looked at in rendered stills
- First start of the installed app and installation of the AI components from the app
- The older screens in dark and light theme without accessibility violations (axe, WCAG A/AA)
- Automatic update with a test build: broken download, retry, silent installation, restart; the previous version comes back when an installer fails or the new version does not start
- Titles, descriptions and covers learned for the whole channel from pasted texts, pictures and a video link

## Not checked

- Upload and scheduling on YouTube (needs a Google client of your own)
- Watching a live Twitch channel until the stream ends
- Publish and Automation in the light theme with a connected channel or a watched stream (the empty pages are fine)
- Upright clips of a game with a camera picture, and clips started by a watched channel
- The new sounds by ear
- Anthropic API key and OpenAI-compatible providers (only Claude Code was used)
- Dropping files on the window of the installed app
- Colour of untagged HD footage in preview against export after the last fix
- Sound of music ducking by ear
- An 8-hour recording with real footage

## Known limits

- Joined Twitch highlights cannot resume a download; they start again
- The first search by meaning loads models for 10 to 30 seconds; word matches appear at once
- Without a language model, proposed videos follow simple rules and are clearly weaker
- The installer is not signed, so Windows may show a warning

## Data on this computer

- `.cache/fresh` is a real library in use, despite its folder. Do not delete it with the build caches
- `.vodcrafter-dev` is the library for development, with test media

## Next

1. Check the items above
2. Better proposals for recordings with little speech
