"""Playwright checks for a local Web build or a deployed project URL."""
import argparse
import json
import tempfile
import threading
import wave
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
SAMPLES = ("metal", "glass", "button", "laser", "explosion", "wind", "magic")


def check(page, url, temp, full):
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    loc = page.locator
    expect.set_options(timeout=30000)

    def done():
        expect(loc("#status")).to_have_text("拟合完成")
        expect(loc("#progress")).to_have_text("96 / 96")

    def download(fmt):
        loc("#export").click()
        with page.expect_download() as event:
            loc(f'[data-save="{fmt}"]').click()
        path = temp / event.value.suggested_filename
        event.value.save_as(path)
        return path

    page.goto(url)
    done()
    expect(loc(".sample")).to_have_count(7)
    expect(loc("#filename")).to_have_text("laser.wav")
    expect(loc("#packed")).to_have_text("694 B")
    loc("#loss").click()
    expect(loc("#delta")).to_contain_text("→")
    loc("#spectrum").click()
    # Use a rolling loop so even a short source is still playing at the switch.
    loc("#loop").click()
    loc("#playA").click()
    expect(loc("#playA")).to_have_class("playing")
    page.wait_for_function("!document.querySelector('#cursor').hidden")
    loc("#switch").click()
    expect(loc("#playB")).to_have_class("violet playing")
    loc("#playB").click()
    loc("#loop").click()
    loc("#file").set_input_files(ROOT / "samples/metal.wav")
    expect(loc("#title")).to_have_text("metal.wav")
    done()
    loc('[data-budget="256"]').click()
    done()
    expect(loc("#packed")).to_have_text("243 B")
    baseline = download("sfx").read_bytes()
    assert baseline.startswith(b"SFX1") and len(baseline) == 243
    loc("#value").fill("0.72")
    loc("#value").press("Enter")
    expect(loc("#status")).to_have_text("已编辑")
    edited = download("sfx")
    assert edited.read_bytes() != baseline
    text = download("json")
    assert json.loads(text.read_text())["budget"] == "B256"
    with wave.open(str(download("wav"))) as pcm:
        assert pcm.getframerate() == 24000 and pcm.getnframes() == 15600
    # Disallow all source WAVs on a fresh load. The patch must stand alone.
    page.route("**/samples/*.wav", lambda route: route.abort())
    page.reload()
    loc("#file").set_input_files(edited)
    expect(loc("#status")).to_have_text("已导入独立参数")
    expect(loc("#playA")).to_be_disabled()
    expect(loc("#playB")).to_be_enabled()
    expect(loc("#packed")).to_have_text("243 B")
    loc("#playB").click()
    page.wait_for_function("!document.querySelector('#cursor').hidden")
    loc("#file").set_input_files(text)
    expect(loc("#title")).to_have_text(text.name)
    assert download("sfx").read_bytes() == edited.read_bytes()
    page.unroute("**/samples/*.wav")
    page.reload()
    done()
    loc("#rounds").select_option("1000")
    loc("#fit").click()
    expect(loc("#status")).to_have_text("优化中")
    loc("#fit").click()
    expect(loc("#status")).to_contain_text("已停止")
    expect(loc("#playB")).to_be_enabled()
    expect(loc("#export")).to_be_enabled()
    loc("#rounds").select_option("96")
    if full:
        for budget in (256, 1024, 4096):
            loc(f'[data-budget="{budget}"]').click()
            done()
            for name in SAMPLES:
                loc(f'[data-id="{name}"]').click()
                expect(loc("#filename")).to_have_text(name + ".wav")
                done()
                size = int(loc("#packed").inner_text().split()[0])
                before, after = map(float, loc("#delta").text_content().split(" → "))
                assert 15 <= size <= budget and 0 <= after < before
                print(name, budget, size, before, after, flush=True)
    page.set_viewport_size({"width": 390, "height": 844})
    assert page.evaluate("document.body.scrollWidth <= innerWidth")
    assert not errors, errors
    print(f"Browser checks passed at {url}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--url")
    parser.add_argument("--browser", default="chromium", choices=["chromium", "webkit"])
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    if not args.url:
        handler = partial(SimpleHTTPRequestHandler, directory=ROOT / "target/site")
        server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        args.url = f"http://127.0.0.1:{server.server_port}/"
    with sync_playwright() as pw, tempfile.TemporaryDirectory() as temp:
        browser = getattr(pw, args.browser).launch()
        try:
            check(browser.new_page(), args.url, Path(temp), args.full)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
