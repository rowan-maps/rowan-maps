import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
import {validateStyleMin} from "@maplibre/maplibre-gl-style-spec";

const read = path => readFileSync(new URL("../" + path, import.meta.url));
for (const theme of ["light", "dark"]) {
  const style = JSON.parse(read(`assets/styles/${theme}.json`));
  assert.deepEqual(validateStyleMin(style).map(error => error.message), []);
  assert.equal(style.sources.spb.url, "pmtiles://asset://spb.pmtiles");
  assert.equal(read("data/maps/spb.pmtiles").subarray(0, 8).toString(), "PMTiles\x03");
  for (const layer of style.layers.filter(layer => layer.type === "symbol")) {
    for (const range of ["0-255", "1024-1279"]) {
      const path = style.glyphs.replace("{fontstack}", layer.layout["text-font"].join(","))
        .replace("{range}", range).replace("asset://", "assets/");
      assert.ok(read(path).length > 1000, path);
    }
  }
  console.log(`${theme}: ${style.layers.length} layers, local tiles and glyphs`);
}
