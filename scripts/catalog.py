"""Build small waveform previews so browsing the library never fetches all WAVs."""
from pathlib import Path
import array
import json
import sys
import wave

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "samples"


def preview(path):
    with wave.open(str(path), "rb") as wav:
        frames = wav.getnframes()
        seconds = frames / wav.getframerate()
        if not 0.1 <= seconds <= 10 or wav.getsampwidth() != 2:
            raise ValueError(f"Invalid 16-bit preview source: {path}")
        data = array.array("h", wav.readframes(frames))
        if sys.byteorder == "big":
            data.byteswap()
        channels = wav.getnchannels()
        if len(data) != channels * frames:
            raise ValueError(f"Truncated source: {path}")
    # Twelve peak-to-peak measurements are enough for a 34 px thumbnail.
    peaks = []
    for i in range(12):
        chunk = data[channels*(frames*i//12):channels*(frames*(i+1)//12)]
        peaks.append(max(chunk) - min(chunk))
    return round(seconds, 3), [round(100*p / max(1, max(peaks))) for p in peaks]


def main():
    rows = []
    seen = set()
    group = None
    for line in (SOURCE / "catalog.txt").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        if line.startswith("["):
            group = line[1:-1].split("|")
            continue
        name, zh, en = line.split(" ", 2)
        key = name if group[1] == "Examples" else "archmage/" + name
        if key in seen:
            raise ValueError(f"Duplicate sound: {key}")
        seen.add(key)
        seconds, peaks = preview(SOURCE / (key + ".wav"))
        rows.append(dict(id=key, zh=zh, en=en, group=group, seconds=seconds, peaks=peaks))
    expected = {f.relative_to(SOURCE).with_suffix("").as_posix() for f in SOURCE.rglob("*.wav")}
    if seen != expected:
        raise ValueError(f"Missing sounds: {expected - seen}")
    text = json.dumps(rows, ensure_ascii=False, separators=(",", ":"))
    (ROOT / "target/site/catalog.js").write_text("export default " + text + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
