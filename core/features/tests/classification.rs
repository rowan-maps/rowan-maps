use rowan_features::{
    Category, CategoryGroup, Feature, FeatureId, GeometryType, OsmId, OsmType, classify,
};

#[test]
fn primary_category_is_independent_of_tag_order() {
    let tags = [("amenity", "cafe"), ("shop", "bakery"), ("building", "yes")];
    let expected = [Category::Bakery, Category::Cafe, Category::Building];
    assert_eq!(classify(tags), expected);
    assert_eq!(classify(tags.into_iter().rev()), expected);
    assert_eq!(expected[0].group(), CategoryGroup::Food);
    assert_eq!(Category::SubwayStation.group(), CategoryGroup::Transport);
}

#[test]
fn editing_tags_reclassifies_the_same_feature() {
    let id = FeatureId::from_osm(OsmId {
        osm_type: OsmType::Way,
        osm_id: 184,
    })
    .unwrap();
    let mut feature = Feature {
        id,
        osm_version: Some(3),
        geometry_type: GeometryType::Area,
        tags: [("shop".into(), "convenience".into())].into(),
    };
    assert_eq!(classify(&feature.tags), [Category::ConvenienceStore]);
    feature.tags.remove("shop");
    feature.tags.insert("amenity".into(), "cafe".into());
    assert_eq!(classify(&feature.tags), [Category::Cafe]);
    assert_eq!(feature.id, id);
}

#[test]
fn a_line_can_exist_without_a_catalog_entry() {
    let fence = Feature {
        id: FeatureId::from_osm(OsmId {
            osm_type: OsmType::Way,
            osm_id: 123,
        })
        .unwrap(),
        osm_version: None,
        geometry_type: GeometryType::Line,
        tags: [("barrier".into(), "fence".into())].into(),
    };
    let categories = classify(&fence.tags);
    assert_eq!(categories, [Category::Fence]);
    assert!(!categories.iter().any(|c| c.is_place()));
    assert_eq!(fence.tags["barrier"], "fence");
}

#[test]
fn classify_infrastructure_independently_of_display_and_access() {
    use Category::*;
    for (key, value, category, group, place) in [
        (
            "amenity",
            "bench",
            Bench,
            CategoryGroup::StreetFurniture,
            true,
        ),
        (
            "highway",
            "street_lamp",
            StreetLamp,
            CategoryGroup::StreetFurniture,
            false,
        ),
        (
            "amenity",
            "bicycle_parking",
            BicycleParking,
            CategoryGroup::Cycling,
            true,
        ),
        (
            "amenity",
            "charging_station",
            ChargingStation,
            CategoryGroup::Driving,
            true,
        ),
        (
            "railway",
            "subway_entrance",
            SubwayEntrance,
            CategoryGroup::Transport,
            true,
        ),
        (
            "aeroway",
            "aerodrome",
            Airport,
            CategoryGroup::Transport,
            true,
        ),
        (
            "tourism",
            "alpine_hut",
            AlpineHut,
            CategoryGroup::Tourism,
            true,
        ),
        ("natural", "tree", Tree, CategoryGroup::Nature, false),
        ("natural", "water", WaterBody, CategoryGroup::Nature, false),
        (
            "power",
            "line",
            PowerLine,
            CategoryGroup::Infrastructure,
            false,
        ),
    ] {
        assert_eq!(classify([(key, value), ("access", "private")]), [category]);
        assert_eq!(category.group(), group);
        assert_eq!(category.is_place(), place);
    }
    assert!(classify([("building", "no"), ("amenity", "no")]).is_empty());
    assert_eq!(
        classify([("highway", "footway"), ("footway", "crossing")]),
        [Crossing, Road]
    );
}
