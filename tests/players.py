"""Reproduce playback measurements on a loopback server with a built target/player-tests."""
import argparse
import csv
import json
import statistics
import threading
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]


class Handler(SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def blank(browser, url):
    page = browser.new_page()
    page.route("**/blank.html", lambda route: route.fulfill(content_type="text/html", body="<html></html>"))
    page.goto(url + "blank.html")
    return page


def startup(browser, url):
    # New, non-persistent contexts, alternating order. Preload just the patch.
    for i in range(10):
        for engine in (["js", "rust"] if i % 2 == 0 else ["rust", "js"]):
            page = blank(browser, url)
            result = page.evaluate("""async engine => {
              const data = await (await fetch('./patches/archmage/charge.sfx')).arrayBuffer()
              const bytes = new Uint8Array(data)
              const start = performance.now()
              const module = await import(engine === 'js' ? './resfx.js' : './rust-player.js')
              if (engine === 'rust') await module.default()
              const ready = performance.now()
              const pcm = module.render(bytes)
              const end = performance.now()
              if (pcm.length !== 96000) throw Error('wrong length')
              return {load_ms: ready - start, first_ms: end - ready, total_ms: end - start}
            }""", engine)
            page.context.close()
            yield {"round": i + 1, "engine": engine, **result}


def warmed(browser, url):
    page = blank(browser, url)
    result = page.evaluate("""async () => {
        const files = await (await fetch('./patches/index.json')).json()
        const worker = new Worker('./player-worker.js', {type:'module'})
        const rows = []
        for (const id of files) {
            const buf = await (await fetch('./patches/' + id + '.sfx')).arrayBuffer()
            const bytes = new Uint8Array(buf)
            const result = await new Promise((resolve, reject) => {
                worker.onmessage = ({data}) => {
                    if (data.error) reject(Error(data.error))
                    if (data.result) resolve(data.result)
                }
                worker.onerror = e => reject(Error(e.message))
                worker.postMessage({bytes})
            })
            const samples = new DataView(buf).getUint32(9, true)
            rows.push({name: id.split("/").at(-1), bytes:bytes.length, samples, ...result})
        }
        worker.terminate()
        return rows
    }""")
    page.context.close()
    assert len(result) == len(json.loads((ROOT / "samples/patches/index.json").read_text()))
    assert max(r["peak"] for r in result) < 1e-5
    return result


def save(path, rows):
    with path.open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=rows[0].keys(), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", choices=["chromium", "webkit", "firefox"], action="append")
    parser.add_argument("--out", type=Path, default=ROOT / "target/players")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=ROOT / "target/player-tests"))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/"
    cold, warm = [], []
    with sync_playwright() as pw:
        for name in args.browser or ["chromium", "webkit"]:
            browser = getattr(pw, name).launch()
            meta = {"browser": name, "version": browser.version}
            print(name, browser.version, flush=True)
            times = list(startup(browser, url))
            cold.extend({**meta, **row} for row in times)
            rows = warmed(browser, url)
            warm.extend({**meta, **row} for row in rows)
            browser.close()
            for key in ["js", "rust"]:
                total = sum(row[key] for row in rows)
                start = statistics.median(row["total_ms"] for row in times if row["engine"] == key)
                print(f"{key}: load + first {start:.2f} ms, warm set {total:.2f} ms", flush=True)
            print("Max sample error", max(row["peak"] for row in rows), flush=True)
    server.shutdown()
    save(args.out / "startup.csv", cold)
    save(args.out / "players.csv", warm)


if __name__ == "__main__":
    main()
