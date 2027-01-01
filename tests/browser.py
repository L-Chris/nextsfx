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
    expect.set_options(timeout=120000)

    def done():
        expect(loc("#status")).to_have_text("拟合完成")
        rounds = loc("#rounds").input_value()
        expect(loc("#progress")).to_have_text(f"{rounds} / {rounds}")
        expect(loc("#bar")).to_have_attribute("max", rounds)

    def download(fmt):
        loc("#export").click()
        with page.expect_download() as event:
            loc(f'[data-save="{fmt}"]').click()
        path = temp / event.value.suggested_filename
        event.value.save_as(path)
        return path

    page.goto(url)
    expect(loc("#rounds option")).to_have_text(["200", "500", "1000"])
    expect(loc("#rounds")).to_have_value("500")
    done()
    expect(loc("#language")).to_have_value("zh")
    expect(loc("#language option")).to_have_text(["中文", "English"])
    expect(loc("footer, .local")).to_have_count(0)
    expect(loc(".sample")).to_have_count(7)
    expect(loc("#filename")).to_have_text("laser.wav")
    assert 16 <= int(loc("#packed").inner_text().split()[0]) <= 1024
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
    # Exercise the file picker and native drag/drop with a stereo MP3, then
    # verify a bad file cannot replace the last usable result.
    mp3 = ROOT / "tests/fixtures/button.mp3"
    assert ".mp3" in loc("#file").get_attribute("accept")
    loc("#file").set_input_files(mp3)
    expect(loc("#title")).to_have_text(mp3.name, timeout=15000)
    done()
    expect(loc("#sourceSize")).to_have_text(f"{mp3.stat().st_size / 1024:.1f} KB")
    assert download("sfx").read_bytes()[:4] == b"SFX2"
    with wave.open(str(download("wav"))) as pcm:
        assert pcm.getframerate() == 24000 and pcm.getnframes() == 6240
    page.evaluate("""array => {
        const dataTransfer = new DataTransfer()
        dataTransfer.items.add(new File([new Uint8Array(array)], 'drop.MP3', {type:'audio/mpeg'}))
        window.dispatchEvent(new DragEvent('drop', {dataTransfer}))
    }""", list(mp3.read_bytes()))
    expect(loc("#title")).to_have_text("drop.MP3", timeout=15000)
    done()
    loc("#file").set_input_files({"name": "broken.mp3", "mimeType": "audio/mpeg", "buffer": b"bad"})
    expect(loc("#notice")).to_contain_text("MP3", timeout=10000)
    expect(loc("#title")).to_have_text("drop.MP3")
    expect(loc("#playB")).to_be_enabled()
    loc("#file").set_input_files(ROOT / "samples/metal.wav")
    expect(loc("#title")).to_have_text("metal.wav")
    done()
    loc('[data-budget="256"]').click()
    done()
    baseline = download("sfx").read_bytes()
    assert baseline.startswith(b"SFX2") and 16 <= len(baseline) <= 256
    expect(loc("#packed")).to_have_text(f"{len(baseline)} B")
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
    expect(loc("#packed")).to_have_text(f"{edited.stat().st_size} B")
    loc("#playB").click()
    page.wait_for_function("!document.querySelector('#cursor').hidden")
    loc("#file").set_input_files(text)
    expect(loc("#title")).to_have_text(text.name)
    assert download("sfx").read_bytes() == edited.read_bytes()
    # Exercise variable time grids, modulation and independent attacks with
    # every source WAV still blocked, including editing and quantized export.
    v2 = {
        "budget": "K1", "seed": 4, "samples": 24000, "tones": [],
        "noises": [{
            "times": [0, 6000, 65535], "amp": [0.0, 0.25, 0.01],
            "texture": {"rate": 7, "depth": 0.45, "phase": 0, "sharp": True},
            "center": 2000, "bandwidth": 900, "decay": 0,
        }],
        "transients": [{
            "start": 0.23, "gain": 0.3, "attack_ms": 1, "release_ms": 22,
            "center": 4000, "bandwidth": 1800,
        }],
    }
    extra = temp / "layers.json"
    extra.write_text(json.dumps(v2))
    loc("#file").set_input_files(extra)
    expect(loc("#title")).to_have_text(extra.name)
    expect(loc("#component option")).to_have_count(2)
    loc("#node").fill("2")
    loc("#node").press("Enter")
    expect(loc("#hint")).to_contain_text("9.2%")
    loc("#modulation").click()
    expect(loc(".texture-mode")).to_be_visible()
    loc(".texture-mode").click()
    expect(loc(".texture-mode")).to_have_text("平缓带通")
    expect(loc("#status")).to_have_text("已编辑")
    loc("#component").select_option(index=1)
    expect(loc("#points")).to_be_hidden()
    loc('[aria-label="增益数值"]').fill("0.6")
    loc('[aria-label="增益数值"]').press("Enter")
    expect(loc("#export")).to_be_enabled()
    updated = json.loads(download("json").read_text())
    assert not updated["noises"][0]["texture"]["sharp"]
    assert abs(updated["transients"][0]["gain"] - 0.6) < 0.001
    stand_alone = download("sfx")
    loc("#file").set_input_files(stand_alone)
    expect(loc("#title")).to_have_text(stand_alone.name)
    expect(loc("#playA")).to_be_disabled()
    expect(loc("#playB")).to_be_enabled()
    old = temp / "legacy.sfx"
    old.write_bytes(b"SFX1" + bytes(16))
    loc("#file").set_input_files(old)
    expect(loc("#notice")).to_contain_text("SFX1")
    page.unroute("**/samples/*.wav")
    page.reload()
    done()
    loc("#rounds").select_option("1000")
    loc("#fit").click()
    expect(loc("#status")).to_have_text("优化中")
    reference = loc("#waveA").evaluate("c => c.toDataURL()")
    page.wait_for_function("document.getElementById('bar').value >= 5")
    assert reference == loc("#waveA").evaluate("c => c.toDataURL()")
    loc("#fit").click()
    expect(loc("#status")).to_contain_text("已停止")
    expect(loc("#playB")).to_be_enabled()
    expect(loc("#export")).to_be_enabled()
    loc("#rounds").select_option("200")
    loc("#fit").click()
    done()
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
                assert 16 <= size <= budget and 0 <= after < before
                print(name, budget, size, before, after, flush=True)
    page.set_viewport_size({"width": 390, "height": 844})
    assert page.evaluate("document.body.scrollWidth <= innerWidth")
    assert not errors, errors
    print(f"Browser checks passed at {url}")


def check_archmage(browser, url, all_sounds):
    """Unsupported preferences fall back to English. Switching UI keeps the current patch."""
    page = browser.new_page(locale="fr-FR", viewport={"width": 1400, "height": 900})
    page.set_default_timeout(30000)
    requests, errors = [], []
    page.on("request", lambda req: requests.append(req.url) if req.url.endswith(".wav") else None)
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    loc = page.locator
    page.goto(url)
    expect(loc("html")).to_have_attribute("lang", "en")
    expect(loc("#language")).to_have_value("en")
    expect(loc("#status")).to_have_text("Fit complete")
    assert len(requests) == 1 and requests[0].endswith("/laser.wav")

    def change_browser_language(tag):
        page.evaluate("""tag => {
            Object.defineProperty(navigator, 'languages', { configurable: true, value: [tag] })
            window.dispatchEvent(new Event('languagechange'))
        }""", tag)

    change_browser_language("zh-Hant")
    expect(loc("#language")).to_have_value("zh")
    expect(loc("#status")).to_have_text("拟合完成")
    change_browser_language("fr-FR")
    expect(loc("#language")).to_have_value("en")
    expect(loc("#status")).to_have_text("Fit complete")
    for width, height in [(1400, 900), (390, 844)]:
        page.set_viewport_size({"width": width, "height": height})
        page.evaluate("""() => {
            window.heights = new Set()
            function measure() {
                heights.add(document.documentElement.scrollHeight)
                window.probe = requestAnimationFrame(measure)
            }
            measure()
        }""")
        for name, title in [("explosion", "Explosion"), ("laser", "Laser")]:
            loc(f'[data-id="{name}"]').click()
            expect(loc("#title")).to_have_text(title)
            expect(loc("#status")).to_have_text("Fit complete")
        sizes = page.evaluate("() => {cancelAnimationFrame(probe); return [...heights]}")
        assert len(sizes) == 1, (width, sizes)
        assert page.evaluate("document.body.scrollWidth <= innerWidth")

    loc("#archmage").click()
    expect(loc(".sample")).to_have_count(125)
    loc("#group").select_option("Summons & flight")
    loc("#search").fill("龙吟")
    expect(loc(".sample")).to_have_count(1)
    before = len(requests)
    loc(".sample").click()
    expect(loc("#title")).to_have_text("Dragon roar")
    expect(loc("#status")).to_have_text("Fit complete")
    assert len(requests) == before + 1
    loc("#value").fill("0.36")
    loc("#value").press("Enter")
    expect(loc("#status")).to_have_text("Edited")
    loss = loc("#error").inner_text()
    loc("#language").select_option("zh")
    expect(loc("#title")).to_have_text("龙吟")
    expect(loc("#status")).to_have_text("已编辑")
    assert loc("#error").inner_text() == loss and loc("#value").input_value() == "0.360"
    page.reload()
    expect(loc("#status")).to_have_text("拟合完成")
    change_browser_language("en-US")
    expect(loc("#language")).to_have_value("zh")
    loc("#language").select_option("en")
    expect(loc("#status")).to_have_text("Fit complete")
    assert page.evaluate("""async () => {
        const { detect } = await import('./i18n.js')
        return [detect(['de','zh-Hant','en']), detect(['en-GB','zh']), detect(['ja','de']), detect([])]
    }""") == ["zh", "en", "en", "en"]
    if all_sounds:
        page.set_viewport_size({"width": 1366, "height": 768})
        loc("#archmage").click()
        items = loc(".sample").evaluate_all("els => els.map(e => [e.dataset.id, e.children[1].textContent])")
        assert len(set(k for k, _ in items)) == 125
        for key, title in items:
            loc(f'[data-id="{key}"]').click()
            expect(loc("#title")).to_have_text(title)
            expect(loc("#status")).to_have_text("Fit complete")
            size = int(loc("#packed").inner_text().split()[0])
            assert 16 <= size <= 1024
            expect(loc("#playB")).to_be_enabled()
            print(key, size, loc("#error").inner_text(), flush=True)
    page.goto(url.rstrip("/") + "/compare.html#archmage/current")
    expect(loc("#choice option")).to_have_count(17)
    expect(loc("#choice")).to_have_value("archmage/current")
    expect(loc("#percent")).to_contain_text("%")
    for side in "ABC":
        button = loc(f'[data-side="{side}"]')
        button.click()
        expect(button).to_have_attribute("aria-pressed", "true")
    loc("#stop").click()
    expect(loc("#clock")).to_have_text("0.000 s")
    loc("#choice").select_option("archmage/charge")
    expect(loc("#percent")).to_contain_text("%")
    loc("#language").select_option("zh")
    expect(loc('[data-side="C"]')).to_have_text("新版")
    page.set_viewport_size({"width": 320, "height": 780})
    assert page.evaluate("document.body.scrollWidth <= innerWidth")
    assert not errors, errors
    page.close()
    print("Localization, library and stable layout checks passed")


def check_players(browser, url):
    page = browser.new_page(locale="en-US", viewport={"width": 390, "height": 844})
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    loc = page.locator
    player_url = url.rstrip("/") + "/player.html#archmage/charge"
    page.goto(player_url)
    expect(loc("#again")).to_be_enabled()
    expect(loc("#jsMs")).to_contain_text("ms")
    expect(loc("#rustMs")).to_contain_text("ms")
    for side in ["js", "rust"]:
        loc("#" + side).click()
        expect(loc("#" + side)).to_have_attribute("aria-pressed", "true")
    loc("#stop").click()
    with page.expect_download() as event:
        loc("a.download").click()
    assert event.value.path().read_bytes() == (ROOT / "web/nextsfx.js").read_bytes()
    loc("#run").click()
    expect(loc("#batchProgress")).to_be_visible()
    loc("#run").click()
    expect(loc("#batchProgress")).to_be_hidden()
    loc("#file").set_input_files(ROOT / "samples/pairs/current-after.sfx")
    expect(loc("#choice")).to_have_value("file")
    expect(loc("#again")).to_be_enabled()
    expect(loc("#info")).to_contain_text("960 B")
    loc("#language").select_option("zh")
    expect(loc("#again")).to_have_text("重新测速")
    assert page.evaluate("document.body.scrollWidth <= innerWidth")
    report = page.evaluate((ROOT / "tests/playback.js").read_text())
    assert report["cases"] == 41
    print("JS and Rust playback checks", report)
    # JS remains playable when the network disallows all WASM downloads.
    page.route("**/*.wasm", lambda route: route.abort())
    page.reload()
    expect(loc("#message")).to_contain_text("Rust 不可用", timeout=20000)
    loc("#js").click()
    expect(loc("#js")).to_have_attribute("aria-pressed", "true")
    expect(loc("#rust")).to_be_disabled()
    assert not errors, errors
    page.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--url")
    parser.add_argument("--browser", default="chromium", choices=["chromium", "webkit"])
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--game", action="store_true")
    args = parser.parse_args()
    if not args.url:
        handler = partial(SimpleHTTPRequestHandler, directory=ROOT / "target/site")
        server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        args.url = f"http://127.0.0.1:{server.server_port}/"
    with sync_playwright() as pw, tempfile.TemporaryDirectory() as temp:
        browser = getattr(pw, args.browser).launch()
        try:
            check(browser.new_page(locale="zh-CN"), args.url, Path(temp), args.full)
            check_archmage(browser, args.url, args.game)
            check_players(browser, args.url)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
