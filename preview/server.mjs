import {createServer} from "node:http";
import {createReadStream, statSync} from "node:fs";

const paths = {
  "/": "preview/index.html",
  "/manifest.json": "data/ru-saint-petersburg/manifest.json",
  "/basemap.pmtiles": "data/ru-saint-petersburg/basemap.pmtiles",
  "/places.pmtiles": "data/ru-saint-petersburg/places.pmtiles",
  "/styles/light.json": "assets/styles/light.json",
  "/styles/dark.json": "assets/styles/dark.json",
  "/node_modules/maplibre-gl/dist/maplibre-gl.js": "preview/node_modules/maplibre-gl/dist/maplibre-gl.js",
  "/node_modules/maplibre-gl/dist/maplibre-gl.css": "preview/node_modules/maplibre-gl/dist/maplibre-gl.css",
  "/node_modules/pmtiles/dist/pmtiles.js": "preview/node_modules/pmtiles/dist/pmtiles.js"
};
const types = {html:"text/html", css:"text/css", js:"text/javascript", png:"image/png", json:"application/json"};
createServer((request, response) => {
  const route = request.url;
  response.setHeader("Cache-Control", "no-store");
  const asset = /^\/fonts\/OpenSans\/\d+-\d+\.pbf$/.test(route)
    || /^\/places\/(light|dark)(@2x)?\.(png|json)$/.test(route);
  const path = asset ? "assets" + route : paths[route];
  const file = path && new URL("../" + path, import.meta.url);
  const size = file && statSync(file, {throwIfNoEntry:false})?.size;
  if (!size) return response.writeHead(404).end();
  response.setHeader("Content-Type", types[path.split(".").pop()] ?? "application/octet-stream");
  const range = /^bytes=(\d+)-(\d+)$/.exec(request.headers.range);
  const start = range ? Number(range[1]) : 0;
  const end = range ? Math.min(Number(range[2]), size - 1) : size - 1;
  if (start > end) return response.writeHead(416).end();
  response.setHeader("Content-Length", end - start + 1);
  if (range) response.writeHead(206, {"Content-Range":`bytes ${start}-${end}/${size}`});
  createReadStream(file, {start,end}).pipe(response);
}).listen(8080, "127.0.0.1", () => console.log("http://127.0.0.1:8080/"));
