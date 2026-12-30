use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CategoryGroup {
    Transport,
    Culture,
    Health,
    Food,
    Shopping,
    Accommodation,
    Outdoors,
    Services,
}

/// Discriminants are classification priorities (lower wins), not storage IDs
/// or rendering priorities. Serde persists only the snake_case names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u16)]
pub enum Category {
    SubwayStation = 100,
    RailwayStation = 110,
    RailwayHalt = 120,
    BusStation = 130,
    BusStop = 140,
    TramStop = 150,
    FerryTerminal = 160,
    Museum = 200,
    Theatre = 210,
    Cinema = 220,
    ArtsCentre = 230,
    Castle = 240,
    Monument = 250,
    Viewpoint = 260,
    Attraction = 270,
    Hospital = 300,
    Clinic = 310,
    Doctors = 320,
    Dentist = 330,
    Pharmacy = 340,
    Bakery = 400,
    Cafe = 410,
    Restaurant = 420,
    FastFood = 430,
    Bar = 440,
    Pub = 450,
    Supermarket = 500,
    ConvenienceStore = 510,
    PickupPoint = 520,
    Hotel = 600,
    Hostel = 610,
    GuestHouse = 620,
    Park = 700,
    Garden = 710,
    Stadium = 720,
    SportsCentre = 730,
    SwimmingPool = 740,
    Playground = 750,
    Pitch = 760,
    PostOffice = 800,
    Bank = 810,
    Atm = 820,
    Toilets = 830,
}

impl Category {
    pub(crate) const fn classification_priority(self) -> u16 {
        self as u16
    }

    pub const fn group(self) -> CategoryGroup {
        use Category::*;
        match self {
            SubwayStation | RailwayStation | RailwayHalt | BusStation | BusStop | TramStop
            | FerryTerminal => CategoryGroup::Transport,
            Museum | Theatre | Cinema | ArtsCentre | Castle | Monument | Viewpoint | Attraction => {
                CategoryGroup::Culture
            }
            Hospital | Clinic | Doctors | Dentist | Pharmacy => CategoryGroup::Health,
            Bakery | Cafe | Restaurant | FastFood | Bar | Pub => CategoryGroup::Food,
            Supermarket | ConvenienceStore | PickupPoint => CategoryGroup::Shopping,
            Hotel | Hostel | GuestHouse => CategoryGroup::Accommodation,
            Park | Garden | Stadium | SportsCentre | SwimmingPool | Playground | Pitch => {
                CategoryGroup::Outdoors
            }
            PostOffice | Bank | Atm | Toilets => CategoryGroup::Services,
        }
    }
}
