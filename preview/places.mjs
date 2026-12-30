// Icon, label. Keep the text quieter than the pictogram on both backgrounds.
const colors = {
  light: {
    food: ["#dc6a21", "#a94c17"],
    shop: ["#377ac9", "#2b61a0"],
    culture: ["#9057ca", "#7341a7"],
    outdoors: ["#23965b", "#197346"],
    health: ["#e04b5c", "#b9344b"],
    transport: ["#008bc0", "#086c97"],
    stay: ["#7862ce", "#6449a3"],
    services: ["#637788", "#495e70"],
  },
  dark: {
    food: ["#ffac62", "#ffc088"],
    shop: ["#77b6ff", "#9acaff"],
    culture: ["#c59aff", "#dbbaff"],
    outdoors: ["#6bd89a", "#94dfb2"],
    health: ["#ff8294", "#ffa4ae"],
    transport: ["#58ccff", "#8bdcff"],
    stay: ["#ac9bff", "#c5baff"],
    services: ["#a2b9cb", "#c1d1dc"],
  },
};

// Highest priority first. Shortbread uses "kind" on the public_transport layer.
export const places = [
  // icon, category, minimum zoom, tag, accepted values
  ["rail", "transport", 14, "kind", "station", "halt"],
  ["museum", "culture", 14, "tourism", "museum"],
  ["theatre", "culture", 14, "amenity", "theatre"],
  ["monument", "culture", 14, "historic", "monument", "castle"],
  ["viewpoint", "culture", 14, "tourism", "viewpoint", "attraction"],
  ["stadium", "outdoors", 14, "leisure", "stadium"],
  ["hospital", "health", 14, "amenity", "hospital"],
  ["ferry", "transport", 15, "kind", "ferry_terminal"],
  ["cinema", "culture", 15, "amenity", "cinema", "arts_centre"],
  ["grocery", "shop", 15, "shop", "supermarket"],
  ["pharmacy", "health", 15, "amenity", "pharmacy"],
  ["cafe", "food", 15, "amenity", "cafe"],
  ["restaurant", "food", 15, "amenity", "restaurant"],
  ["lodging", "stay", 15, "tourism", "hotel", "hostel", "guest_house"],
  ["rail-light", "transport", 16, "kind", "tram_stop"],
  ["bus", "transport", 16, "kind", "bus_stop", "bus_station"],
  ["bakery", "food", 16, "shop", "bakery"],
  ["bar", "food", 16, "amenity", "bar", "pub"],
  ["fast-food", "food", 16, "amenity", "fast_food"],
  ["convenience", "shop", 16, "shop", "convenience"],
  ["fitness-centre", "outdoors", 16, "leisure", "sports_centre", "swimming_pool"],
  ["doctor", "health", 16, "amenity", "clinic", "doctors"],
  ["post", "services", 16, "amenity", "post_office"],
  ["bank", "services", 16, "amenity", "bank", "atm"],
  ["playground", "outdoors", 17, "leisure", "playground"],
  ["pitch", "outdoors", 17, "leisure", "pitch"],
];

export function palette(theme, category) {
  return colors[theme][category];
}

export function addPlaces(style, theme) {
  style.layers = style.layers.filter(layer => !layer.id.startsWith("poi-"));
  const layers = places.map(([icon, category, minzoom, tag, ...values]) => ({
    id: `poi-${icon}`,
    type: "symbol",
    source: "spb",
    "source-layer": tag === "kind" ? "public_transport" : "pois",
    minzoom,
    filter: ["in", ["get", tag], ["literal", values]],
    layout: {
      "icon-image": `${icon}-circle`,
      "icon-size": ["interpolate", ["linear"], ["zoom"], 14, 0.9, 17, 1.1],
      "icon-padding": ["interpolate", ["linear"], ["zoom"], 14, 15, 16, 8, 18, 4],
      "text-field": ["coalesce", ["get", "name"], ""],
      "text-font": ["OpenSans"],
      "text-size": ["interpolate", ["linear"], ["zoom"], 14, 11, 17, 13],
      "text-max-width": 9,
      "text-variable-anchor": ["left", "right", "top", "bottom"],
      "text-radial-offset": 1.05,
      "text-padding": 3,
      "text-optional": true,
    },
    paint: {
      "text-color": palette(theme, category)[1],
      "text-halo-color": theme === "light" ? "#ffffff" : "#202939",
      "text-halo-width": 1.5,
    },
  }));
  // MapLibre places the last symbol layers first. Reserve space for street names.
  const labels = style.layers.findIndex(layer => layer.type === "symbol");
  style.layers.splice(labels, 0, ...layers.reverse());
  style.sprite = `asset://places/${theme}`;
}
