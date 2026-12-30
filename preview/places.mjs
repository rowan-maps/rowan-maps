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

// Sprite name, color group and Rowan categories. Visibility comes from rank.
export const places = [
  ["rail", "transport", "railway_station", "railway_halt"],
  ["rail-metro", "transport", "subway_station", "subway_entrance"],
  ["airport", "transport", "airport"],
  ["rail-light", "transport", "tram_stop"],
  ["bus", "transport", "bus_stop", "bus_station"],
  ["ferry", "transport", "ferry_terminal"],
  ["museum", "culture", "museum"],
  ["theatre", "culture", "theatre"],
  ["monument", "culture", "monument", "castle"],
  ["viewpoint", "culture", "viewpoint", "attraction"],
  ["cinema", "culture", "cinema", "arts_centre"],
  ["hospital", "health", "hospital"],
  ["pharmacy", "health", "pharmacy"],
  ["doctor", "health", "clinic", "doctors"],
  ["dentist", "health", "dentist"],
  ["cafe", "food", "cafe"],
  ["restaurant", "food", "restaurant"],
  ["bakery", "food", "bakery"],
  ["bar", "food", "bar", "pub"],
  ["fast-food", "food", "fast_food"],
  ["grocery", "shop", "supermarket"],
  ["convenience", "shop", "convenience_store"],
  ["shop", "shop", "pickup_point"],
  ["lodging", "stay", "hotel", "hostel", "guest_house"],
  ["post", "services", "post_office"],
  ["bank", "services", "bank", "atm"],
  ["toilet", "services", "toilets"],
  ["stadium", "outdoors", "stadium"],
  ["fitness-centre", "outdoors", "sports_centre", "swimming_pool"],
  ["playground", "outdoors", "playground"],
  ["pitch", "outdoors", "pitch"],
  ["park", "outdoors", "park", "garden"],
  ["bench", "outdoors", "bench"],
  ["drinking-water", "outdoors", "drinking_water", "spring"],
  ["shelter", "outdoors", "shelter", "alpine_hut"],
  ["picnic-site", "outdoors", "picnic_site", "picnic_table"],
  ["campsite", "outdoors", "camp_site"],
  ["bicycle", "transport", "bicycle_parking", "bicycle_repair_station", "bicycle_shop"],
  ["bicycle-share", "transport", "bicycle_rental"],
  ["fuel", "transport", "fuel"],
  ["charging-station", "transport", "charging_station"],
  ["parking", "transport", "parking", "parking_entrance"],
  ["car-repair", "services", "car_repair", "car_wash"],
];

export function palette(theme, category) {
  return colors[theme][category];
}

// Keep native selection pins in sync with the regular map symbols.
export const markers = Object.fromEntries(places.flatMap(([icon, group, ...values]) =>
  values.map(value => [value, {
    icon: `${icon}-circle`, light: palette("light", group)[0], dark: palette("dark", group)[0],
  }])
));

export function addPlaces(style, theme) {
  style.layers = style.layers.filter(layer => !layer.id.startsWith("poi-"));
  style.sources = {
    basemap: {type: "vector", url: "pmtiles://basemap.pmtiles"},
    places: {type: "vector", url: "pmtiles://places.pmtiles"},
  };
  for (const layer of style.layers) {
    if (layer.source) layer.source = "basemap";
  }
  const byCategory = (value, fallback) => ["match", ["get", "category"],
    ...places.flatMap(([icon, group, ...categories]) => [categories, value(icon, group)]), fallback];
  const symbols = {
    id: "poi-places",
    type: "symbol",
    source: "places",
    "source-layer": "places",
    minzoom: 12,
    filter: ["<=", ["get", "rank"], ["zoom"]],
    layout: {
      "symbol-sort-key": ["get", "rank"],
      "icon-image": ["concat", byCategory(icon => icon, "shop"), "-circle"],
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
      "text-color": byCategory((_, group) => palette(theme, group)[1], palette(theme, "services")[1]),
      "text-halo-color": theme === "light" ? "#ffffff" : "#202939",
      "text-halo-width": 1.5,
    },
  };
  // MapLibre places the last symbol layers first. Reserve space for street names.
  const labels = style.layers.findIndex(layer => layer.type === "symbol");
  style.layers.splice(labels, 0, symbols);
  style.sprite = `asset://places/${theme}`;
}
