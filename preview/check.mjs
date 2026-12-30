import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
import {validateStyleMin} from "@maplibre/maplibre-gl-style-spec";
import {addPlaces} from "./places.mjs";
import {sprite} from "./sprite.mjs";

const read = path => readFileSync(new URL("../" + path, import.meta.url));
for (const theme of ["light", "dark"]) {
  const installed = JSON.parse(read(`assets/styles/${theme}.json`));
  const style = structuredClone(installed);
  addPlaces(style, theme);
  assert.equal(installed.sprite, `asset://places/${theme}`);
  assert.deepEqual(installed, style, "Regenerate POI layers with node preview/generate.mjs");
  assert.deepEqual(validateStyleMin(style).map(error => error.message), []);
  const places = style.layers.filter(layer => layer.id.startsWith("poi-"));
  assert.deepEqual(new Set(places.map(layer => layer["source-layer"])), new Set(["pois", "public_transport"]));
  for (const scale of [1, 2]) {
    const {index, png} = sprite(theme, scale);
    const base = `assets/places/${theme}${scale === 2 ? "@2x" : ""}`;
    assert.deepEqual(JSON.parse(read(`${base}.json`)), index);
    assert.ok(read(`${base}.png`).equals(png), `Outdated sprite: ${base}`);
    for (const layer of places) {
      const icon = index[layer.layout["icon-image"]];
      assert.equal(icon.width / icon.pixelRatio, 19);
      assert.equal(icon.height / icon.pixelRatio, 19);
      if (scale === 2) {
        // A 3x display at the largest icon zoom must not upscale the bitmap.
        assert.ok(icon.width >= Math.ceil(19 * 3 * layer.layout["icon-size"].at(-1)),
          `Insufficient resolution: ${layer.id} (${icon.width}px)`);
      }
      assert.ok(icon.x + icon.width <= png.readUInt32BE(16));
      assert.ok(icon.y + icon.height <= png.readUInt32BE(20));
    }
  }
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
