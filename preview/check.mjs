import {readFileSync} from "node:fs";
import assert from "node:assert/strict";
import {validateStyleMin} from "@maplibre/maplibre-gl-style-spec";
import {addPlaces, markers, places as categories} from "./places.mjs";
import {sprite} from "./sprite.mjs";

const read = path => readFileSync(new URL("../" + path, import.meta.url));
assert.deepEqual(JSON.parse(read("assets/places/markers.json")), markers);
for (const theme of ["light", "dark"]) {
  const installed = JSON.parse(read(`assets/styles/${theme}.json`));
  const style = structuredClone(installed);
  addPlaces(style, theme);
  assert.equal(installed.sprite, `asset://places/${theme}`);
  assert.deepEqual(installed, style, "Regenerate POI layers with node preview/generate.mjs");
  assert.deepEqual(validateStyleMin(style).map(error => error.message), []);
  assert.ok(style.layers.some(layer => layer["source-layer"] === "infrastructure"));
  assert.ok(style.layers.some(layer => layer["source-layer"] === "ferries" &&
    layer.type === "line" && layer.layout?.visibility !== "none" && (layer.minzoom ?? 0) <= 14));
  const places = style.layers.filter(layer => layer.id.startsWith("poi-"));
  assert.ok(places.length > 0);
  assert.deepEqual(new Set(places.map(layer => layer["source-layer"])), new Set(["places"]));
  for (const layer of style.layers.filter(layer => layer.type !== "background")) {
    assert.equal(layer.source, layer.id.startsWith("poi-") ? "places" : "basemap");
  }
  for (const scale of [1, 2]) {
    const {index, png} = sprite(theme, scale);
    const base = `assets/places/${theme}${scale === 2 ? "@2x" : ""}`;
    assert.deepEqual(JSON.parse(read(`${base}.json`)), index);
    assert.ok(read(`${base}.png`).equals(png), `Outdated sprite: ${base}`);
    for (const [name] of categories) {
      const icon = index[`${name}-circle`];
      assert.ok(icon && index[name], `Missing sprite: ${name}`);
      assert.equal(icon.width / icon.pixelRatio, 19);
      assert.equal(icon.height / icon.pixelRatio, 19);
      if (scale === 2) {
        // A 3x display at the largest icon zoom must not upscale the bitmap.
        assert.ok(icon.width >= Math.ceil(19 * 3 * places[0].layout["icon-size"].at(-1)),
          `Insufficient resolution: ${name} (${icon.width}px)`);
      }
      assert.ok(icon.x + icon.width <= png.readUInt32BE(16));
      assert.ok(icon.y + icon.height <= png.readUInt32BE(20));
    }
  }
  for (const source of ["basemap", "places"]) {
    assert.equal(style.sources[source].url, `pmtiles://${source}.pmtiles`);
  }
  for (const layer of style.layers.filter(layer => layer.type === "symbol")) {
    for (const range of ["0-255", "1024-1279"]) {
      const path = style.glyphs.replace("{fontstack}", layer.layout["text-font"].join(","))
        .replace("{range}", range).replace("asset://", "assets/");
      assert.ok(read(path).length > 1000, path);
    }
  }
  console.log(`${theme}: ${style.layers.length} layers, ${categories.length} icons, two local sources`);
}
