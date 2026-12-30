use anyhow::Result;
use rusqlite::{Transaction, params};

const DICT_SIZE: usize = 64 * 1024;
const SAMPLE_BYTES: usize = 64 * DICT_SIZE;

pub(super) fn compress_tags(tx: &Transaction<'_>) -> Result<()> {
    // Stage raw tags in SQLite, not in an in-memory copy of the entire region.
    let count: usize = tx.query_row("SELECT count(*) FROM places", [], |r| r.get(0))?;
    let mut samples = Vec::new();
    let mut bytes = 0;
    let mut query = tx.prepare("SELECT tags FROM places ORDER BY id")?;
    let stride = count.div_ceil(16_384).max(1);
    let mut rows = query.query([])?;
    let mut index = 0usize;
    while let Some(row) = rows.next()? {
        index += 1;
        if !(index - 1).is_multiple_of(stride) {
            continue;
        }
        let sample = row.get_ref(0)?.as_blob()?;
        bytes += sample.len();
        samples.push(sample.to_vec());
        if bytes >= SAMPLE_BYTES {
            break;
        }
    }
    drop(rows);
    if bytes < DICT_SIZE * 8 || samples.len() < 256 {
        return Ok(());
    }
    let dict = zstd::dict::from_samples(&samples, DICT_SIZE)?;
    drop(samples);
    let mut compressor = zstd::bulk::Compressor::with_dictionary(3, &dict)?;
    // Finish each SELECT before updating the rows it returned.
    let mut batch = tx.prepare("SELECT id,tags FROM places WHERE id>? ORDER BY id LIMIT 512")?;
    let mut update = tx.prepare("UPDATE places SET codec=1,tags=? WHERE id=?")?;
    let mut last_id = 0i64;
    loop {
        let records = batch
            .query_map([last_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if records.is_empty() {
            break;
        }
        for (id, raw) in records {
            let compressed = compressor.compress(&raw)?;
            if compressed.len() < raw.len() {
                update.execute(params![compressed, id])?;
            }
            last_id = id;
        }
    }
    tx.execute(
        "INSERT INTO metadata VALUES ('compression_dictionary', ?)",
        [dict],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn compressed_and_raw_rows_survive_multiple_batches() {
        let mut db = Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch(include_str!("schema.sql")).unwrap();
        let tags = |i: i64| {
            if i % 100 == 0 {
                b"{}".to_vec()
            } else {
                serde_json::to_vec(&serde_json::json!({
                    "name": format!("Кофейня {i}"),
                    "description": "a".repeat(220),
                    "custom": "☕"
                }))
                .unwrap()
            }
        };
        for i in 1..=2400 {
            tx.prepare_cached("INSERT INTO places VALUES(?,NULL,0,0,'cafe',NULL,0,?)")
                .unwrap()
                .execute(params![i * 4, tags(i)])
                .unwrap();
        }
        compress_tags(&tx).unwrap();
        let dict: Vec<u8> = tx
            .query_row(
                "SELECT value FROM metadata WHERE key='compression_dictionary'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let mut decoder = zstd::bulk::Decompressor::with_dictionary(&dict).unwrap();
        let mut stmt = tx.prepare("SELECT id,codec,tags FROM places").unwrap();
        let mut rows = stmt.query([]).unwrap();
        let mut seen = [0; 2];
        while let Some(row) = rows.next().unwrap() {
            let codec: usize = row.get(1).unwrap();
            let data: Vec<u8> = row.get(2).unwrap();
            let original = tags(row.get::<_, i64>(0).unwrap() / 4);
            seen[codec] += 1;
            let decoded = if codec == 1 {
                decoder.decompress(&data, original.len()).unwrap()
            } else {
                data
            };
            assert_eq!(decoded, original);
        }
        assert_eq!(seen, [24, 2376]);
    }
}
