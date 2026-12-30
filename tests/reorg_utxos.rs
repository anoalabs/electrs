#![cfg(not(feature = "liquid"))]

use bitcoind::bitcoincore_rpc::RpcApi;
use serde_json::{json, Value};

use electrs::chain::BlockHash;

pub mod common;

use common::Result;

/// A coin orphaned in a block above the one it is confirmed in again, together with the
/// transaction that spends it, must not come back as unspent.
#[test]
fn test_utxos_after_reorg() -> Result<()> {
    let (rest_handle, rest_addr, mut tester) = common::init_rest_tester().unwrap();
    let get_json = |path: &str| -> Result<Value> {
        Ok(ureq::get(&format!("http://{}{}", rest_addr, path))
            .call()?
            .into_json::<Value>()?)
    };

    let addr = tester.newaddress()?;
    let dest = tester.newaddress()?;

    // Let the oldest coinbase stay mature when blocks are rolled back
    for _ in 0..5 {
        tester.mine()?;
    }

    // An empty block, then a block with the payment
    let fork = tester.mine()?;
    let payment = tester.send_mature(&addr, 49.999)?;
    tester.mine()?;
    let orphaned_height = tester.node_client().get_block_count()?;
    let path = format!("/tx/{}/status", payment);
    assert_eq!(
        get_json(&path)?["block_height"].as_u64(),
        Some(orphaned_height)
    );

    // Orphan both. The payment returns to the mempool, and is spent there
    tester
        .node_client()
        .call::<Value>("invalidateblock", &[json!(fork)])?;
    tester.spend(&payment, 0, &dest, 49.998)?;

    // Both are confirmed in ONE block, one lower than the block the payment was orphaned in.
    // More blocks follow, so that the orphaned height is part of the chain again.
    let miner = tester.newaddress()?;
    let blocks: Vec<BlockHash> = tester
        .node_client()
        .call("generatetoaddress", &[json!(3), json!(miner.to_string())])?;
    tester.sync()?;
    let status = get_json(&path)?;
    assert_eq!(status["block_hash"], json!(blocks[0]));
    assert_eq!(status["block_height"].as_u64(), Some(orphaned_height - 1));

    // The totals and the list of coins agree: nothing is left on the address
    let stats = &get_json(&format!("/address/{}", addr))?["chain_stats"];
    assert_eq!(stats["funded_txo_count"].as_u64(), Some(1));
    assert_eq!(stats["spent_txo_count"].as_u64(), Some(1));
    let utxos = get_json(&format!("/address/{}/utxo", addr))?;
    assert_eq!(utxos, json!([]), "a spent coin is listed");

    // The spender's own output is listed once, where it was confirmed
    let utxos = get_json(&format!("/address/{}/utxo", dest))?;
    assert_eq!(utxos.as_array().map(|list| list.len()), Some(1));
    assert_eq!(
        utxos[0]["status"]["block_height"].as_u64(),
        Some(orphaned_height - 1)
    );

    rest_handle.stop();
    Ok(())
}
