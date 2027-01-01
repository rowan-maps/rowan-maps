use rowan_features::Category::{self, *};
use std::{collections::HashMap, sync::LazyLock};

// Category targets, Russian aliases, English aliases. Both languages are
// available regardless of UI language. Phrases use normalized, whole words.
#[rustfmt::skip]
const RULES: &[(&[Category], &str, &str)] = &[
    (&[Cafe, Restaurant, FastFood], "еда|поесть|где поесть|перекусить", "food|eat|places to eat"),
    (&[Supermarket, ConvenienceStore], "магазин|магазины|продукты|продуктовый магазин", "shop|store|groceries|grocery store"),
    (&[Hotel, Hostel, GuestHouse], "жилье|ночлег", "lodging|accommodation"),
    (&[SubwayStation, SubwayEntrance], "метро", "metro|subway"),
    (&[BusStop, TramStop], "остановка|остановки", "transit stop"),
    (&[SubwayStation], "станция метро|станции метро", "subway station|metro station"),
    (&[SubwayEntrance], "вход в метро", "subway entrance|metro entrance"),
    (&[RailwayStation], "вокзал|вокзалы|железнодорожный вокзал|жд вокзал", "railway station|train station"),
    (&[RailwayHalt], "платформа|жд платформа", "railway halt|train stop"),
    (&[BusStation], "автовокзал|автостанция", "bus station"),
    (&[BusStop], "автобусная остановка|остановка автобуса", "bus stop|bus stops"),
    (&[TramStop], "трамвайная остановка|остановка трамвая", "tram stop|tram stops"),
    (&[FerryTerminal], "паром|паромная переправа|пристань", "ferry|ferry terminal"),
    (&[Airport], "аэропорт|аэропорты", "airport|airports"),
    (&[Museum], "музей|музеи", "museum|museums"),
    (&[Theatre], "театр|театры", "theater|theatre|theaters|theatres"),
    (&[Cinema], "кино|кинотеатр|кинотеатры", "cinema|movie theater"),
    (&[ArtsCentre], "центр искусств|культурный центр", "arts centre|arts center"),
    (&[Castle], "замок|крепость", "castle|fortress"),
    (&[Monument], "памятник|памятники|монумент", "monument|monuments"),
    (&[Viewpoint], "смотровая|смотровая площадка", "viewpoint|observation deck"),
    (&[Attraction], "достопримечательность|достопримечательности", "attraction|attractions"),
    (&[Hospital], "больница|больницы", "hospital|hospitals"),
    (&[Clinic], "клиника|поликлиника|медцентр", "clinic|clinics"),
    (&[Doctors], "врач|врачи", "doctor|doctors"),
    (&[Dentist], "стоматология|стоматолог", "dentist|dental clinic"),
    (&[Pharmacy], "аптека|аптеки", "pharmacy|pharmacies|drugstore"),
    (&[Bakery], "пекарня|пекарни|булочная", "bakery|bakeries"),
    (&[Cafe], "кафе|кофе|кофейня|кофейни", "cafe|café|cafes|cafés|coffee|coffee shop|coffee shops"),
    (&[Restaurant], "ресторан|рестораны", "restaurant|restaurants"),
    (&[FastFood], "фастфуд|фаст фуд|быстрое питание", "fast food|fastfood"),
    (&[Bar], "бар|бары", "bar|bars"),
    (&[Pub], "паб|пабы", "pub|pubs"),
    (&[Supermarket], "супермаркет|супермаркеты", "supermarket|supermarkets"),
    (&[ConvenienceStore], "магазин у дома|минимаркет", "convenience store|minimarket"),
    (&[PickupPoint], "пвз|пункт выдачи|пункт выдачи заказов", "pickup point|parcel pickup"),
    (&[Hotel], "отель|отели|гостиница|гостиницы", "hotel|hotels"),
    (&[Hostel], "хостел|хостелы", "hostel|hostels"),
    (&[GuestHouse], "гостевой дом", "guest house|guesthouse"),
    (&[Park], "парк|парки", "park|parks"),
    (&[Garden], "сад|сады", "garden|gardens"),
    (&[Stadium], "стадион|стадионы", "stadium|stadiums"),
    (&[SportsCentre], "спортзал|спортцентр|спортивный центр", "sports centre|sports center|gym"),
    (&[SwimmingPool], "бассейн|бассейны", "pool|swimming pool"),
    (&[Playground], "детская площадка|детские площадки", "playground|playgrounds"),
    (&[Pitch], "спортивная площадка|спортплощадка", "pitch|sports field"),
    (&[PostOffice], "почта|почтовое отделение", "post office"),
    (&[Bank], "банк|банки", "bank|banks"),
    (&[Atm], "банкомат|банкоматы", "atm|atms|cash machine"),
    (&[Toilets], "туалет|туалеты|общественный туалет", "toilet|toilets|restroom|wc"),
    (&[BicycleParking], "велопарковка|велопарковки|парковка велосипедов", "bike parking|bicycle parking|bike rack"),
    (&[BicycleRental], "велопрокат|прокат велосипедов", "bike rental|bicycle rental"),
    (&[BicycleRepairStation], "велоремонт|ремонт велосипедов", "bike repair|bicycle repair"),
    (&[BicycleShop], "веломагазин|магазин велосипедов", "bike shop|bicycle shop"),
    (&[Fuel], "заправка|заправки|азс|автозаправка", "gas station|petrol station|fuel"),
    (&[ChargingStation], "зарядка|электрозаправка|зарядная станция", "charging station|ev charging"),
    (&[Parking], "парковка|парковки|стоянка|паркинг", "parking|car park|parking lot"),
    (&[ParkingEntrance], "въезд на парковку", "parking entrance"),
    (&[CarWash], "автомойка|мойка", "car wash"),
    (&[CarRepair], "автосервис|ремонт автомобилей|сто", "car repair|auto repair"),
    (&[DrinkingWater], "питьевая вода|питьевой фонтанчик|питьевые фонтанчики", "drinking water|water fountain"),
    (&[Shelter], "укрытие|навес", "shelter"),
    (&[Spring], "родник|родники", "spring|springs"),
    (&[CampSite], "кемпинг|кемпинги", "campsite|camping"),
    (&[PicnicSite], "место для пикника|пикник", "picnic site|picnic area"),
    (&[AlpineHut], "горный приют", "alpine hut|mountain hut"),
    (&[Bench], "скамейка|скамейки|лавочка|лавочки|скамья", "bench|benches"),
    (&[PicnicTable], "стол для пикника", "picnic table"),
];

type Categories = &'static [Category];

static ALIASES: LazyLock<HashMap<&str, Categories>> = LazyLock::new(|| {
    let mut aliases = HashMap::new();
    for &(categories, ru, en) in RULES {
        for alias in ru.split('|').chain(en.split('|')) {
            aliases.insert(alias, categories);
        }
    }
    aliases
});

pub(super) fn phrases() -> impl Iterator<Item = &'static str> {
    ALIASES.keys().copied()
}

/// Prefer the longest complete phrase at either edge: "bike parking"
/// is not a request for a car park named "bike".
pub(super) fn split<'a>(terms: &'a [&str]) -> Option<(Categories, &'a [&'a str])> {
    let text = terms.join(" ");
    if let Some(&categories) = ALIASES.get(text.as_str()) {
        return Some((categories, &[]));
    }
    let mut matched: Option<(Categories, &[&str])> = None;
    for (i, (at, _)) in text.match_indices(' ').enumerate() {
        let (left, right) = (&text[..at], &text[at + 1..]);
        let prefix = ALIASES.get(left);
        let suffix = ALIASES.get(right);
        // Two category expressions alone are ambiguous; keep the literal search.
        if prefix.is_some() && suffix.is_some() {
            return None;
        }
        for (alias, rest) in [(prefix, &terms[i + 1..]), (suffix, &terms[..=i])] {
            if let Some(&categories) = alias
                && matched.is_none_or(|(_, old)| rest.len() < old.len())
            {
                matched = Some((categories, rest));
            }
        }
    }
    matched
}

#[test]
fn aliases_are_unique_normalized_phrases() {
    let mut seen = std::collections::HashSet::new();
    for &(_, ru, en) in RULES {
        for alias in ru.split('|').chain(en.split('|')) {
            assert!(seen.insert(alias), "{alias}");
            let key = rowan_features::search_key(alias);
            assert_eq!(
                rowan_features::search_words(&key)
                    .collect::<Vec<_>>()
                    .join(" "),
                alias
            );
        }
    }
}
