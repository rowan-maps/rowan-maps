use crate::Category::{self, *};

/// Accept either borrowed PBF tags or a local tag map. An empty result means
/// the feature has no supported category, not that it is invalid.
pub fn classify<K: AsRef<str>, V: AsRef<str>>(
    tags: impl IntoIterator<Item = (K, V)>,
) -> Vec<Category> {
    let mut categories = Vec::new();
    let mut subway = false;
    for (key, value) in tags {
        let category = match (key.as_ref(), value.as_ref()) {
            ("station", "subway") => {
                subway = true;
                continue;
            }
            ("railway", "station") => RailwayStation,
            ("railway", "halt") => RailwayHalt,
            ("railway", "tram_stop") => TramStop,
            ("railway", "subway_entrance") => SubwayEntrance,
            ("aeroway", "aerodrome") => Airport,
            ("highway", "bus_stop") => BusStop,
            ("amenity", "bus_station") => BusStation,
            ("amenity", "ferry_terminal") => FerryTerminal,
            ("tourism", "museum") => Museum,
            ("tourism", "viewpoint") => Viewpoint,
            ("tourism", "attraction") => Attraction,
            ("tourism", "hotel") => Hotel,
            ("tourism", "hostel") => Hostel,
            ("tourism", "guest_house") => GuestHouse,
            ("historic", "castle") => Castle,
            ("historic", "monument") => Monument,
            ("amenity", "theatre") => Theatre,
            ("amenity", "cinema") => Cinema,
            ("amenity", "arts_centre") => ArtsCentre,
            ("amenity", "hospital") => Hospital,
            ("amenity", "clinic") => Clinic,
            ("amenity", "doctors") => Doctors,
            ("amenity", "dentist") => Dentist,
            ("amenity", "pharmacy") => Pharmacy,
            ("shop", "bakery") => Bakery,
            ("shop", "supermarket") => Supermarket,
            ("shop", "convenience") => ConvenienceStore,
            ("shop", "outpost") => PickupPoint,
            ("amenity", "cafe") => Cafe,
            ("amenity", "restaurant") => Restaurant,
            ("amenity", "fast_food") => FastFood,
            ("amenity", "bar") => Bar,
            ("amenity", "pub") => Pub,
            ("leisure", "park") => Park,
            ("leisure", "garden") => Garden,
            ("leisure", "stadium") => Stadium,
            ("leisure", "sports_centre") => SportsCentre,
            ("leisure", "swimming_pool") => SwimmingPool,
            ("leisure", "playground") => Playground,
            ("leisure", "pitch") => Pitch,
            ("amenity", "post_office") => PostOffice,
            ("amenity", "bank") => Bank,
            ("amenity", "atm") => Atm,
            ("amenity", "toilets") => Toilets,
            ("amenity", "bench") => Bench,
            ("amenity", "waste_basket") => WasteBasket,
            ("leisure", "picnic_table") => PicnicTable,
            ("highway", "street_lamp") => StreetLamp,
            ("highway", "crossing") | ("footway" | "cycleway", "crossing") => Crossing,
            ("barrier", "bollard") => Bollard,
            ("barrier", "gate") => Gate,
            ("barrier", "lift_gate") => LiftGate,
            ("barrier", "cycle_barrier") => CycleBarrier,
            ("barrier", "fence") => Fence,
            ("power", "pole") => PowerPole,
            ("power", "line" | "minor_line") => PowerLine,
            ("man_made", "utility_pole") => UtilityPole,
            ("emergency", "fire_hydrant") => FireHydrant,
            ("amenity", "drinking_water") => DrinkingWater,
            ("amenity", "shelter") => Shelter,
            ("amenity", "bicycle_parking") => BicycleParking,
            ("amenity", "bicycle_rental") => BicycleRental,
            ("amenity", "bicycle_repair_station") => BicycleRepairStation,
            ("shop", "bicycle") => BicycleShop,
            ("amenity", "fuel") => Fuel,
            ("amenity", "charging_station") => ChargingStation,
            ("amenity", "parking") => Parking,
            ("amenity", "parking_entrance") => ParkingEntrance,
            ("amenity", "car_wash") => CarWash,
            ("shop", "car_repair") => CarRepair,
            ("natural", "spring") => Spring,
            ("tourism", "camp_site") => CampSite,
            ("tourism", "picnic_site") => PicnicSite,
            ("tourism", "alpine_hut") => AlpineHut,
            ("natural", "tree") => Tree,
            ("natural", "water")
            | ("waterway", "riverbank")
            | ("landuse", "reservoir" | "basin") => WaterBody,
            ("waterway", "river" | "canal" | "stream" | "ditch" | "drain") => Waterway,
            ("building", value) if !matches!(value, "" | "no") => Building,
            (
                "highway" | "area:highway",
                "motorway" | "trunk" | "primary" | "secondary" | "tertiary" | "motorway_link"
                | "trunk_link" | "primary_link" | "secondary_link" | "tertiary_link"
                | "unclassified" | "residential" | "living_street" | "service" | "road"
                | "pedestrian" | "track" | "footway" | "path" | "steps" | "cycleway" | "bridleway"
                | "corridor" | "raceway",
            ) => Road,
            _ => continue,
        };
        categories.push(category);
    }
    if subway && let Some(station) = categories.iter_mut().find(|c| **c == RailwayStation) {
        *station = SubwayStation;
    }
    categories.sort_unstable_by_key(|category| category.classification_priority());
    categories.dedup();
    categories
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bank_with_an_atm_is_not_a_standalone_atm() {
        assert_eq!(classify([("amenity", "bank"), ("atm", "yes")]), [Bank]);
        assert_eq!(classify([("amenity", "atm")]), [Atm]);
    }

    #[test]
    fn transport_qualifiers_are_order_independent() {
        let tags = [("railway", "station"), ("station", "subway")];
        assert_eq!(classify(tags), [SubwayStation]);
        assert_eq!(classify(tags.into_iter().rev()), [SubwayStation]);
        assert!(classify([("station", "subway")]).is_empty());
    }
}
