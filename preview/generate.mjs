// Run `node preview/generate.mjs` after editing the POI rules or icons.
// Commit the results so mobile builds do not need Node.js.
import {mkdirSync, readFileSync, writeFileSync} from "node:fs";
import {validateStyleMin} from "@maplibre/maplibre-gl-style-spec";
import {addPlaces, markers} from "./places.mjs";
import {sprite} from "./sprite.mjs";

const assets = new URL("../assets/", import.meta.url);
mkdirSync(new URL("places/", assets), {recursive: true});
writeFileSync(new URL("places/markers.json", assets), JSON.stringify(markers, null, 2) + "\n");
for (const theme of ["light", "dark"]) {
  const file = new URL(`styles/${theme}.json`, assets);
  const style = JSON.parse(readFileSync(file, "utf8"));
  addPlaces(style, theme);
  const errors = validateStyleMin(style);
  if (errors.length) throw new Error(errors.map(error => error.message).join("\n"));
  writeFileSync(file, JSON.stringify(style, null, 2) + "\n");
  for (const scale of [1, 2]) {
    const {index, png} = sprite(theme, scale);
    const base = `places/${theme}${scale === 2 ? "@2x" : ""}`;
    writeFileSync(new URL(`${base}.json`, assets), JSON.stringify(index, null, 2) + "\n");
    writeFileSync(new URL(`${base}.png`, assets), png);
  }
}
