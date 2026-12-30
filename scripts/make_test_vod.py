"""Builds a small synthetic "stream" with two stories whose parts lie minutes apart, plus filler.
Usage: python make_test_vod.py OUT.mp4   (Windows; uses the built-in speech voices)"""
import json, os, subprocess, sys, tempfile

# (time, scene colour/label, voice index, rate, line)
LINES = [
    (4, "JUST CHATTING", 0, 1, "Hello everyone, welcome back to the stream. Today is going to be a long one."),
    (14, "JUST CHATTING", 0, 1, "Before we start, I am making a promise. Today I will beat the Iron Dragon without using any healing potions. If I fail, I have to eat the hottest chili pepper in the world, live on camera."),
    (36, "JUST CHATTING", 1, 1, "There is no way you can do that. Nobody beats the Iron Dragon without potions."),
    (46, "JUST CHATTING", 0, 1, "Watch me. The chili pepper is right here on the desk. Remember this moment."),
    (70, "INVENTORY", 0, 0, "Okay, let me just sort my inventory. Swords here, shields there. This is a bit boring, sorry."),
    (100, "INVENTORY", 0, 0, "I also need to update my graphics driver later. Anyway."),
    (130, "TOWN", 0, 1, "By the way, somebody stole my horse yesterday. I parked it right here in town, and now it is gone. I will find out who did it."),
    (150, "TOWN", 1, 1, "I did not see any horse. I know nothing about a horse."),
    (160, "TOWN", 0, 2, "That sounds very suspicious, Zira. Very suspicious."),
    (200, "DRAGON FIGHT", 0, 3, "Here we go! The Iron Dragon! No potions! Come on, come on!"),
    (215, "DRAGON FIGHT", 0, 4, "He is at half health! Oh my god, I can actually do this! Dodge, dodge, dodge!"),
    (232, "DRAGON FIGHT", 0, 5, "No! No no no no no! One hit! He had one hit left! I cannot believe it!"),
    (242, "YOU DIED", 1, 1, "Ha ha ha ha! You were so close! You know what that means. Chili time."),
    (262, "LOADING", 0, 0, "Give me a second. I need some water first."),
    (300, "TOWN", 0, 1, "Wait a minute. What is that behind your house, Zira? Is that my horse? That is my horse!"),
    (314, "TOWN", 1, 2, "Okay, okay, I admit it. I stole the horse. I am sorry. It was just so beautiful."),
    (326, "TOWN", 0, 2, "I knew it! I knew it from the beginning! You are banned from my town forever! Just kidding. But I want my horse back."),
    (370, "JUST CHATTING", 0, 1, "All right. A promise is a promise. I lost to the Iron Dragon, so now I am eating the chili pepper."),
    (384, "JUST CHATTING", 0, 4, "Oh no. Oh no. It burns! It burns so much! Water! Why did I promise this at the start of the stream!"),
    (402, "JUST CHATTING", 1, 1, "Ha ha ha! This is the best thing I have ever seen."),
    (430, "DRAGON FIGHT", 0, 2, "One last try before we end the stream. For my honor. Iron Dragon, no potions."),
    (446, "DRAGON FIGHT", 0, 5, "Yes! Yes! Yes! I did it! The Iron Dragon is dead! No potions! I am the champion!"),
    (460, "VICTORY", 1, 2, "I cannot believe it. You actually did it!"),
    (480, "JUST CHATTING", 0, 1, "What a day. I ate a chili pepper, found my stolen horse, and killed the Iron Dragon. Thank you for watching, good night everyone."),
]
END = 500
SCENES = {"JUST CHATTING": "0x3b2f4a", "INVENTORY": "0x2c3e50", "TOWN": "0x3f7d3a", "DRAGON FIGHT": "0x8b1a1a", "YOU DIED": "0x120000", "LOADING": "0x101010", "VICTORY": "0xc9a227"}


def main(out):
    tmp = tempfile.mkdtemp()
    with open(os.path.join(tmp, "lines.json"), "w", encoding="utf-8") as f:
        json.dump([{"i": i, "v": l[2], "r": l[3], "t": l[4]} for i, l in enumerate(LINES)], f)
    ps = f"""
Add-Type -AssemblyName System.Speech
$voices = (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | % {{ $_.VoiceInfo }} | ? {{ $_.Culture.Name -like 'en-*' }} | % {{ $_.Name }}
$voices = @($voices)
foreach ($l in (Get-Content -Raw -Encoding UTF8 '{tmp}\\lines.json' | ConvertFrom-Json)) {{
  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $s.SelectVoice($voices[[Math]::Min($l.v, $voices.Count - 1)]); $s.Rate = $l.r
  $s.SetOutputToWaveFile('{tmp}\\' + $l.i + '.wav'); $s.Speak($l.t); $s.Dispose()
}}"""
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], check=True)
    # Scene changes follow the spoken lines.
    marks = [(0, LINES[0][1])] + [(b[0] - 2, b[1]) for a, b in zip(LINES, LINES[1:]) if a[1] != b[1]]
    args, vf = [], []
    for i, (t, name) in enumerate(marks):
        d = (marks[i + 1][0] if i + 1 < len(marks) else END) - t
        args += ["-f", "lavfi", "-t", str(d), "-i", f"color={SCENES[name]}:s=1280x720:r=30"]
        moving = 260 if name in ("DRAGON FIGHT", "TOWN") else 40
        vf.append(f"[{i}:v]drawgrid=w=160:h=120:t=3:c=white@0.12,drawbox=x='mod(t*{moving}\\,1100)':y='300+120*sin(t*3)':w=120:h=120:c=orange:t=fill,"
                  f"drawtext=fontfile='C\\:/Windows/Fonts/arialbd.ttf':text='{name}':fontsize=72:fontcolor=white:x=(w-tw)/2:y=80[v{i}]")
    n = len(marks)
    af = []
    for i, l in enumerate(LINES):
        args += ["-i", os.path.join(tmp, f"{i}.wav")]
        gain = 1.0 + 0.6 * max(0, l[3] - 2)
        af.append(f"[{n + i}:a]aresample=48000,volume={gain},adelay={l[0] * 1000}:all=1[a{i}]")
    graph = ";".join(vf + af) + ";" + "".join(f"[v{i}]" for i in range(n)) + f"concat=n={n}:v=1:a=0,format=yuv420p[v];"
    graph += "".join(f"[a{i}]" for i in range(len(LINES))) + f"amix=inputs={len(LINES)}:normalize=0:duration=longest,apad=whole_dur={END}[a]"
    script = os.path.join(tmp, "graph.txt")
    open(script, "w").write(graph)
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args, "-/filter_complex", script, "-map", "[v]", "-map", "[a]", "-t", str(END), "-c:v", "libx264", "-preset", "veryfast", "-g", "60", "-c:a", "aac", "-b:a", "160k", out], check=True)


main(sys.argv[1])
