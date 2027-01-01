use super::addresses::{building, numbers, parent, street_id, tag};
use anyhow::{Result, ensure};
use geo::{BoundingRect, Contains, MultiPolygon, Point};
use rowan_features::{Category, CategoryGroup, Feature, Position};
use rowan_region::format::{TagDecoder, Tags};
use rstar::{AABB, RTree, primitives::GeomWithData};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

struct Source {
    street: i64,
    number: String,
    building: i64,
}

#[derive(Default)]
pub(super) struct PlaceAddresses {
    tenants: RTree<GeomWithData<[f64; 2], i64>>,
    // None is a permanent conflict, even if a later polygon matches again.
    inferred: BTreeMap<i64, Option<Source>>,
}

fn tenant(category: Category) -> bool {
    matches!(
        category.group(),
        CategoryGroup::Food
            | CategoryGroup::Shopping
            | CategoryGroup::Health
            | CategoryGroup::Accommodation
    ) || matches!(
        category,
        Category::Atm
            | Category::Bank
            | Category::PostOffice
            | Category::BicycleShop
            | Category::CarRepair
            | Category::CarWash
            | Category::SportsCentre
            | Category::SwimmingPool
            | Category::Museum
            | Category::Cinema
            | Category::Theatre
            | Category::ArtsCentre
    )
}

fn has_address(tags: &Tags) -> bool {
    parent(tags).is_some()
        || tag(tags, "addr:housenumber").is_some()
        || tag(tags, "addr:full").is_some()
}

impl PlaceAddresses {
    pub(super) fn place(
        &mut self,
        db: &Connection,
        feature: &Feature,
        position: Position,
        categories: &[Category],
    ) -> Result<()> {
        if !categories.iter().any(|c| c.is_place()) {
            return Ok(());
        }
        let id = feature.id.raw();
        if let Some(name) = parent(&feature.tags) {
            db.prepare_cached("INSERT INTO place_addresses VALUES (?,?,NULL)")?
                .execute(params![street_id(db, name)?, id])?;
        } else if !has_address(&feature.tags) && categories.iter().copied().any(tenant) {
            self.tenants.insert(GeomWithData::new(
                [f64::from(position.lon_e7), f64::from(position.lat_e7)],
                id,
            ));
        }
        Ok(())
    }

    pub(super) fn building(
        &mut self,
        db: &Connection,
        feature: &Feature,
        shape: &MultiPolygon,
    ) -> Result<()> {
        let tags = &feature.tags;
        if !building(tags) {
            return Ok(());
        }
        let Some(name) = parent(tags) else {
            return Ok(());
        };
        let mut keys = numbers(tags);
        let Some(number) = keys.next() else {
            return Ok(());
        };
        let ambiguous = keys.any(|key| key != number);
        let Some(rect) = shape.bounding_rect() else {
            return Ok(());
        };
        let envelope = AABB::from_corners(rect.min().into(), rect.max().into());
        let id = feature.id.raw();
        let mut inside = self
            .tenants
            .locate_in_envelope(envelope)
            .filter(|point| shape.contains(&Point::from(*point.geom())))
            .peekable();
        if inside.peek().is_none() {
            return Ok(());
        }
        let street = street_id(db, name)?;
        for point in inside {
            if ambiguous {
                self.inferred.insert(point.data, None);
                continue;
            }
            self.inferred
                .entry(point.data)
                .and_modify(|candidate| {
                    if let Some(previous) = candidate {
                        if previous.street == street && previous.number == number {
                            previous.building = previous.building.min(id);
                        } else {
                            *candidate = None;
                        }
                    }
                })
                .or_insert_with(|| {
                    Some(Source {
                        street,
                        number: number.clone(),
                        building: id,
                    })
                });
        }
        Ok(())
    }

    pub(super) fn finish(self, db: &Connection) -> Result<()> {
        let mut insert = db.prepare("INSERT INTO place_addresses VALUES (?,?,?)")?;
        for (place, source) in self.inferred {
            if let Some(source) = source {
                insert.execute(params![source.street, place, source.building])?;
            }
        }
        db.execute_batch(
            "INSERT INTO metadata VALUES ('place_address_version',1),
            ('place_address_count',(SELECT count(*) FROM place_addresses))",
        )?;
        Ok(())
    }
}

pub fn check(db: &Connection) -> Result<()> {
    let version: Option<i64> = db.query_row(
        "SELECT (SELECT value FROM metadata WHERE key='place_address_version')",
        [],
        |row| row.get(0),
    )?;
    if version.is_none() {
        ensure!(
            !db.table_exists(None, c"place_addresses")?,
            "missing place address version"
        );
        return Ok(());
    }
    ensure!(version == Some(1), "unsupported place address version");
    let valid = db.query_row(
        "SELECT count(*)=count(DISTINCT place_id) AND count(*) IS
        (SELECT value FROM metadata WHERE key='place_address_count') FROM place_addresses",
        [],
        |r| r.get::<_, bool>(0),
    )?;
    ensure!(valid, "place address count mismatch");
    let mut decoder = TagDecoder::new(db)?;
    let mut source_exists = db.prepare(
        "SELECT 1 FROM addresses WHERE street_id=? AND number=? AND feature_id=? AND building=1",
    )?;
    let mut stmt = db.prepare(
        "SELECT a.place_id,s.name,t.codec,t.tags,a.building_id,b.geometry_type,u.codec,u.tags,a.street_id
        FROM place_addresses a JOIN streets s ON s.id=a.street_id
        JOIN features f ON f.id=a.place_id JOIN tag_sets t ON t.id=f.tag_set_id
        LEFT JOIN features b ON b.id=a.building_id LEFT JOIN tag_sets u ON u.id=b.tag_set_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let tags = decoder.decode(row.get(2)?, row.get_ref(3)?.as_blob()?)?;
        let street = Some(row.get_ref(1)?.as_str()?);
        let valid = if let Some(id) = row.get::<_, Option<i64>>(4)? {
            let source = decoder.decode(row.get(6)?, row.get_ref(7)?.as_blob()?)?;
            let mut keys = numbers(&source);
            let Some(number) = keys.next() else {
                anyhow::bail!("missing house number for building {id}");
            };
            !has_address(&tags)
                && row.get::<_, i64>(5)? == 2
                && building(&source)
                && parent(&source) == street
                && keys.all(|key| key == number)
                && source_exists.exists(params![row.get::<_, i64>(8)?, number, id])?
        } else {
            parent(&tags) == street
        };
        ensure!(
            valid,
            "place address mismatch for feature {}",
            row.get::<_, i64>(0)?
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite::{addresses, insert_feature, insert_place};
    use geo::{MultiPolygon, polygon};
    use rowan_features::{Category, Feature, FeatureId, GeometryType, Place, Position};
    use rusqlite::Connection;

    #[test]
    fn link_only_unambiguous_tenants_and_preserve_explicit_addresses() -> anyhow::Result<()> {
        let mut db = Connection::open_in_memory()?;
        let tx = db.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.execute_batch(include_str!("addresses.sql"))?;
        let mut links = PlaceAddresses::default();
        for (id, x, category, street) in [
            (4, 1, Category::Cafe, None),
            (8, 2, Category::Pharmacy, Some("Other")),
            (12, 3, Category::Bench, None),
            (16, 5, Category::Atm, None),  // courtyard
            (20, 8, Category::Cafe, None), // conflicting house numbers
            (24, 0, Category::Cafe, None), // boundary
            (28, 15, Category::Restaurant, None),
            (32, 1, Category::Bank, None),
            (36, 1, Category::Restaurant, None),
        ] {
            let mut feature = Feature {
                id: FeatureId::from_raw(id).unwrap(),
                osm_version: None,
                geometry_type: GeometryType::Point,
                tags: Default::default(),
            };
            if let Some(name) = street {
                feature.tags.insert("addr:street".into(), name.into());
            }
            if id == 32 {
                feature.tags.insert("addr:full".into(), "Other 2".into());
            }
            if id == 36 {
                feature.tags.insert("addr:place".into(), "Village".into());
            }
            let position = Position {
                lon_e7: x,
                lat_e7: 5,
            };
            insert_feature(&tx, &feature, Some(position))?;
            insert_place(
                &tx,
                &feature,
                &Place {
                    feature_id: feature.id,
                    position,
                    categories: vec![category],
                },
            )?;
            links.place(&tx, &feature, position, &[category])?;
        }
        let shell = polygon!(exterior:[(x:0.,y:0.),(x:10.,y:0.),(x:10.,y:10.),(x:0.,y:10.)],
            interiors:[[(x:4.,y:4.),(x:6.,y:4.),(x:6.,y:6.),(x:4.,y:6.)]]);
        let overlap = polygon![(x:7.,y:0.),(x:10.,y:0.),(x:10.,y:10.),(x:7.,y:10.)];
        for (id, number, shape) in [
            (37, "1", shell.clone()),
            (33, "1", shell),
            (41, "2", overlap),
        ] {
            let feature = Feature {
                id: FeatureId::from_raw(id).unwrap(),
                osm_version: None,
                geometry_type: GeometryType::Area,
                tags: [
                    ("building", "yes"),
                    ("addr:street", "Main"),
                    ("addr:housenumber", number),
                ]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            };
            insert_feature(&tx, &feature, None)?;
            addresses::insert(
                &tx,
                &feature,
                Position {
                    lon_e7: 8,
                    lat_e7: 5,
                },
            )?;
            links.building(&tx, &feature, &MultiPolygon(vec![shape]))?;
        }
        links.finish(&tx)?;
        let rows = tx
            .prepare(
                "SELECT place_id,name,building_id FROM place_addresses
             JOIN streets ON street_id=streets.id ORDER BY place_id",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(
            rows,
            [
                (4, "Main".into(), Some(33)),
                (8, "Other".into(), None),
                (36, "Village".into(), None)
            ]
        );
        check(&tx)?;
        tx.execute(
            "UPDATE place_addresses SET building_id=41 WHERE place_id=8",
            [],
        )?;
        assert!(check(&tx).is_err());
        Ok(())
    }
}
