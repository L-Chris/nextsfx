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
                assert 15 <= size <= budget and 0 <= after < before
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
            assert 15 <= size <= 1024
            expect(loc("#playB")).to_be_enabled()
            print(key, size, loc("#error").inner_text(), flush=True)
    assert not errors, errors
    page.close()
    print("Localization, library and stable layout checks passed")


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
        finally:
            browser.close()


if __name__ == "__main__":
    main()
