import {readFileSync} from "node:fs";
import {Resvg} from "@resvg/resvg-js";
import {palette, places} from "./places.mjs";

// Both variants share a 19px box so switching icons preserves label placement.
const size = 19;
const icons = places.map(([name, category]) => {
  const path = new URL(name === "bench" ? "bench.svg" : `node_modules/@mapbox/maki/icons/${name}.svg`, import.meta.url);
  const svg = readFileSync(path, "utf8");
  return {name, category, shape: svg.slice(svg.indexOf(">", svg.indexOf("<svg")) + 1, svg.indexOf("</svg>"))};
});

export function sprite(theme, variant) {
  // MapLibre requests only standard and @2x URLs. The index's pixelRatio
  // determines the logical size independently of the filename.
  const scale = variant === 2 ? 4 : 1;
  const index = {};
  const halo = theme === "light" ? "#ffffff" : "#202939";
  const cells = icons.map(({name, category, shape}, i) => {
    const width = size * scale;
    const cell = {width, height: width, x: i * width, y: 0, pixelRatio: scale};
    index[name] = cell;
    index[`${name}-circle`] = {...cell, y: width};
    const color = palette(theme, category)[0];
    return `<g transform="translate(${i * size + 2} 2)">
      <g fill="${halo}" stroke="${halo}" stroke-width="2.2" stroke-linejoin="round">${shape}</g>
      <g fill="${color}">${shape}</g>
      <g transform="translate(7.5 ${size + 7.5})">
        <circle r="9" fill="${color}" stroke="${halo}" stroke-width="1"/>
        <g transform="scale(.8) translate(-7.5 -7.5)" fill="${halo}">${shape}</g>
      </g>
    </g>`;
  });
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${size * icons.length}" height="${size * 2}">${cells.join("")}</svg>`;
  const png = new Resvg(svg, {fitTo: {mode: "zoom", value: scale}}).render().asPng();
  return {index, png};
}
