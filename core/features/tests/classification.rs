use rowan_features::{
    Category, CategoryGroup, Feature, FeatureId, GeometryType, OsmId, OsmType, classify,
};

#[test]
fn primary_category_is_independent_of_tag_order() {
    let tags = [("amenity", "cafe"), ("shop", "bakery"), ("building", "yes")];
    let expected = [Category::Bakery, Category::Cafe];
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
    assert!(classify(&fence.tags).is_empty());
    assert_eq!(fence.tags["barrier"], "fence");
}
