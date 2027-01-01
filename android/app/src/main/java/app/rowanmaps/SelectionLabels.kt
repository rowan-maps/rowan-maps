package app.rowanmaps

internal val Selection.kind: String
    get() = when (hit.source) {
        "places" -> placeType(feature.place?.categories?.firstOrNull())
        "buildings" -> "Здание"
        "addresses" -> feature.place?.categories?.firstOrNull()?.let(::placeType) ?: "Адрес"
        "streets", "street_labels", "street_polygons", "streets_polygons_labels" ->
            when {
                "railway" in feature.tags -> "Железная дорога"
                feature.tags["highway"] in listOf("footway", "path", "pedestrian") -> "Пешеходная дорожка"
                feature.tags["highway"] == "cycleway" -> "Велодорожка"
                else -> "Улица"
            }
        "infrastructure" -> if (feature.tags["barrier"] == "fence") "Забор" else "Линия электропередачи"
        "water_lines", "water_lines_labels" -> "Водоток"
        "water_polygons" -> "Водоём"
        "bridges" -> "Мост"
        "pier_polygons" -> "Причал"
        "place_labels" -> "Населённый пункт или район"
        else -> when (feature.tags["leisure"]) {
            "park" -> "Парк"
            "garden" -> "Сад"
            else -> "Территория"
        }
    }

internal val Selection.title: String
    get() {
        val tags = feature.tags
        if (feature.place?.categories?.firstOrNull() == "building") {
            buildingTitle(tags)?.let { return it }
        }
        tags["name"]?.takeIf { it.isNotBlank() }?.let { return it }
        if (hit.source == "buildings" || hit.source == "addresses") {
            feature.card.address?.let { return it }
            tags["addr:housenumber"]?.let { return "Дом $it" }
        }
        return kind
    }

private val buildingNames = listOf("name", "name:ru", "building:name", "addr:housename",
    "official_name", "loc_name", "short_name", "alt_name", "name:en")
private val localizedName = Regex("name:[a-z]{2,3}(-[A-Za-z0-9]+)*")

internal fun buildingTitle(tags: Map<String, String>): String? =
    buildingNames.firstNotNullOfOrNull { tags[it]?.takeIf(String::isNotBlank) }
        ?: tags.keys.sorted().firstNotNullOfOrNull { key ->
            if (localizedName.matches(key)) tags[key]?.takeIf(String::isNotBlank) else null
        }
        ?: tags["old_name"]?.takeIf(String::isNotBlank)?.let { "Ранее: $it" }

internal fun placeType(category: String?) = when (category) {
    "building" -> "Здание"
    "airport" -> "Аэропорт"
    "railway_station" -> "Железнодорожная станция"
    "railway_halt" -> "Железнодорожная платформа"
    "subway_station" -> "Станция метро"
    "subway_entrance" -> "Вход в метро"
    "bus_station" -> "Автовокзал"
    "bus_stop", "tram_stop" -> "Остановка"
    "ferry_terminal" -> "Паромная переправа"
    "museum" -> "Музей"
    "theatre" -> "Театр"
    "monument" -> "Памятник"
    "castle" -> "Замок или крепость"
    "viewpoint" -> "Смотровая площадка"
    "attraction" -> "Достопримечательность"
    "cinema" -> "Кинотеатр"
    "arts_centre" -> "Культурный центр"
    "hospital" -> "Больница"
    "pharmacy" -> "Аптека"
    "clinic", "doctors" -> "Клиника"
    "dentist" -> "Стоматология"
    "cafe" -> "Кафе"
    "restaurant" -> "Ресторан"
    "fast_food" -> "Быстрое питание"
    "bakery" -> "Пекарня"
    "bar", "pub" -> "Бар"
    "supermarket" -> "Супермаркет"
    "convenience_store" -> "Магазин"
    "pickup_point" -> "Пункт выдачи"
    "hotel" -> "Гостиница"
    "hostel" -> "Хостел"
    "guest_house" -> "Гостевой дом"
    "post_office" -> "Почта"
    "bank" -> "Банк"
    "atm" -> "Банкомат"
    "toilets" -> "Туалет"
    "stadium" -> "Стадион"
    "sports_centre" -> "Спортивный центр"
    "swimming_pool" -> "Бассейн"
    "playground" -> "Детская площадка"
    "pitch" -> "Спортивная площадка"
    "park" -> "Парк"
    "garden" -> "Сад"
    "bench" -> "Скамейка"
    "drinking_water" -> "Питьевая вода"
    "spring" -> "Родник"
    "shelter" -> "Укрытие"
    "alpine_hut" -> "Горный приют"
    "picnic_site", "picnic_table" -> "Место для пикника"
    "camp_site" -> "Кемпинг"
    "bicycle_parking" -> "Велопарковка"
    "bicycle_rental" -> "Велопрокат"
    "bicycle_repair_station" -> "Ремонт велосипедов"
    "bicycle_shop" -> "Веломагазин"
    "fuel" -> "АЗС"
    "charging_station" -> "Зарядная станция"
    "parking" -> "Парковка"
    "parking_entrance" -> "Въезд на парковку"
    "car_repair" -> "Автосервис"
    "car_wash" -> "Автомойка"
    else -> "Место"
}
