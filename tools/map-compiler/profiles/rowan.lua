-- Shortbread normally loads a static list of languages. Use the actual OSM
-- tags instead, so clients can choose the fallback language offline.
package.loaded.languages = {}
dofile("shortbread.lua")

-- A separate Rust-generated source owns place and transit symbols. Returning
-- false keeps Shortbread's address handling active on buildings with POIs.
function process_pois() return false end
function process_public_transport_layer() end

function setNameAttributes()
    local name = Find("name")
    if name ~= "" then Attribute("name", name) end
    for _, key in ipairs(AllKeys()) do
        -- Exclude non-language keys like name:signed and name:etymology:wikidata.
        local locale = key:match("^name:(%l%l%l?)$") or key:match("^name:(%l%l%l?%-%w[%w%-]*)$")
        if locale then
            local value = Find(key)
            if value ~= "" and value ~= name then
                Attribute("name_" .. locale, value)
            end
        end
    end
end

-- Tilemaker registers its native bindings after loading this script. Keep the
-- original 64-bit MVT ID: ModifyId takes a 32-bit int in the tested revision.
local init = init_function
function init_function(...)
    init(...)
    local layer, centroid = Layer, LayerAsCentroid
    function Layer(...)
        layer(...)
        Attribute("osm_type", OsmType())
    end
    function LayerAsCentroid(...)
        centroid(...)
        Attribute("osm_type", OsmType())
    end
end

local way = way_function
function way_function()
    way()
    if OsmType() ~= "way" then return end
    -- Unclassified by the mapper, but still a road in Valhalla.
    if Find("highway") == "road" and Find("area") ~= "yes" then
        Layer("streets", false)
        MinZoom(13)
        Attribute("kind", "road")
    end
    local power = Find("power")
    if Find("barrier") == "fence" or power == "line" or power == "minor_line" then
        Layer("infrastructure", false)
        Attribute("kind", Find("barrier") == "fence" and "fence" or "power_line")
    end
end
