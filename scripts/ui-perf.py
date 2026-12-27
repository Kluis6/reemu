#!/usr/bin/env python3
"""Mede a interface do build local com controle simulado. Ver docs/perf/README.md."""

import argparse
import json
import math
import runpy
import statistics
from pathlib import Path

render = runpy.run_path(str(Path(__file__).with_name("ui-render.py")))

SCENARIO = """
MOCKS.list_gamepads = [{guid: 'pad', name: 'Controle'}];
MOCKS.list_core_catalog = Array.from({length: 216}, (_, i) => ({
  coreId: 'core' + i, name: 'Core ' + String(i).padStart(3, '0'),
  systems: 'SNES', license: 'MIT', installed: true, hw: 'software',
  renderers: [], hasPrevious: false
}));
"""

MEASURE = """
(async () => {
  const frame = () => new Promise(requestAnimationFrame);
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
  async function waitFor(ready) {
    const start = performance.now();
    while (!ready()) {
      if (performance.now() - start > 15000) throw Error('Tempo esgotado em ' + location.hash);
      await frame();
    }
  }
  await waitFor(() => document.querySelector('[data-nav-content] [data-nav-group] .fui-Card')
    && window.__listeners['menu-nav']?.length);
  await frame();
  await frame();
  const home = performance.now();
  location.hash = '/settings/emuladores/nucleos';
  await waitFor(() => document.querySelector('#core-catalog-results')?.childElementCount === 216);
  await document.fonts.ready;
  await sleep(600);

  const list = document.querySelector('#core-catalog-results');
  const actions = [...list.querySelectorAll('button[aria-haspopup="dialog"]')];
  if (actions.length !== 216) throw Error('Catálogo incompleto');
  actions[0].focus();
  const focus = [], frames = [];
  let start, lastFrame, lastScroll = list.scrollTop;
  list.addEventListener('focusin', () => focus.push(performance.now() - start));
  function sample() {
    const time = performance.now();
    if (list.scrollTop !== lastScroll) {
      frames.push(time - lastFrame);
      lastScroll = list.scrollTop;
    }
    lastFrame = time;
    requestAnimationFrame(sample);
  }
  await frame();
  lastFrame = performance.now();
  requestAnimationFrame(sample);
  for (let i = 1; i <= 40; i++) {
    start = performance.now();
    window.__emit('menu-nav', 'down');
    await sleep(120);
    if (document.activeElement !== actions[i] || focus.length !== i)
      throw Error('O foco não chegou à linha ' + (i + 1));
  }
  await sleep(300);
  if (!frames.length || list.scrollTop <= 0) throw Error('Sem amostras de rolagem');
  return {home, focus, frames};
})()
"""


def measure(url, port):
    smoke = render["smoke"]
    init = render["INIT"] % (smoke.MOCKS.replace("__THEME__", "reemu"), SCENARIO, '"reemu"')
    with render["open_page"](init, 1280, 720, port) as page:
        page.call("Page.navigate", url=url.rstrip("/") + "/#/")
        response = page.call("Runtime.evaluate", expression=MEASURE, returnByValue=True, awaitPromise=True)
        result = response["result"]
        if "exceptionDetails" in result:
            raise SystemExit(result["exceptionDetails"]["exception"]["description"])
        return result["result"]["value"]


def summary(values):
    return dict(n=len(values), median_ms=round(statistics.median(values), 2),
                p95_ms=round(sorted(values)[math.ceil(len(values) * 0.95) - 1], 2),
                max_ms=round(max(values), 2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://127.0.0.1:1433")
    parser.add_argument("--port", type=int, default=9398)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if args.runs < 1 or args.port == 1420 or ":1420" in args.url:
        parser.error("use pelo menos uma execução e uma porta separada do tauri dev")
    runs = [measure(args.url, args.port) for _ in range(args.runs)]
    print(json.dumps({
        "home": summary([run["home"] for run in runs]),
        "focus": summary([ms for run in runs for ms in run["focus"]]),
        "frames": summary([ms for run in runs for ms in run["frames"]]),
    }, indent=2))


if __name__ == "__main__":
    main()
