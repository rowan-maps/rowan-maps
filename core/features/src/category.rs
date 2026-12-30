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
    Cycling,
    Driving,
    StreetFurniture,
    Pedestrian,
    Tourism,
    Nature,
    Infrastructure,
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
    Airport = 170,
    SubwayEntrance = 180,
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
    BicycleParking = 900,
    BicycleRental = 910,
    BicycleRepairStation = 920,
    BicycleShop = 930,
    Fuel = 1000,
    ChargingStation = 1010,
    Parking = 1020,
    ParkingEntrance = 1030,
    CarWash = 1040,
    CarRepair = 1050,
    DrinkingWater = 1100,
    Shelter = 1110,
    Spring = 1200,
    CampSite = 1210,
    PicnicSite = 1220,
    AlpineHut = 1230,
    Bench = 1300,
    PicnicTable = 1310,
    WasteBasket = 1320,
    StreetLamp = 1330,
    Bollard = 1400,
    Gate = 1410,
    LiftGate = 1420,
    CycleBarrier = 1430,
    Crossing = 1440,
    FireHydrant = 1500,
    PowerPole = 1510,
    UtilityPole = 1520,
    PowerLine = 1530,
    Tree = 1600,
    WaterBody = 1610,
    Waterway = 1620,
    Building = 1700,
    Road = 1710,
    Fence = 1720,
}

impl Category {
    pub(crate) const fn classification_priority(self) -> u16 {
        self as u16
    }

    pub const fn group(self) -> CategoryGroup {
        use Category::*;
        match self {
            SubwayStation | RailwayStation | RailwayHalt | BusStation | BusStop | TramStop
            | FerryTerminal | Airport | SubwayEntrance => CategoryGroup::Transport,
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
            BicycleParking | BicycleRental | BicycleRepairStation | BicycleShop | CycleBarrier => {
                CategoryGroup::Cycling
            }
            Fuel | ChargingStation | Parking | ParkingEntrance | CarWash | CarRepair => {
                CategoryGroup::Driving
            }
            Bench | PicnicTable | WasteBasket | StreetLamp => CategoryGroup::StreetFurniture,
            DrinkingWater | Shelter | Crossing => CategoryGroup::Pedestrian,
            CampSite | PicnicSite | AlpineHut => CategoryGroup::Tourism,
            Tree | Spring | WaterBody | Waterway => CategoryGroup::Nature,
            Bollard | Gate | LiftGate | FireHydrant | PowerPole | UtilityPole | PowerLine
            | Building | Road | Fence => CategoryGroup::Infrastructure,
        }
    }

    /// Eligibility for catalog lookup (including category searches), independent
    /// of rendering, access restrictions, and whether a name is available.
    pub const fn is_place(self) -> bool {
        use Category::*;
        !matches!(
            self,
            WasteBasket
                | StreetLamp
                | Bollard
                | Gate
                | LiftGate
                | CycleBarrier
                | Crossing
                | FireHydrant
                | PowerPole
                | UtilityPole
                | PowerLine
                | Tree
                | WaterBody
                | Waterway
                | Building
                | Road
                | Fence
        )
    }
}
