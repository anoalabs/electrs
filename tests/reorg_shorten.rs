#![cfg(not(feature = "liquid"))]

use bitcoind::bitcoincore_rpc::RpcApi;
use serde_json::{json, Value};

pub mod common;

use common::Result;

fn get_json(addr: std::net::SocketAddr, path: &str) -> Result<Value> {
    Ok(ureq::get(&format!("http://{}{}", addr, path))
        .call()?
        .into_json::<Value>()?)
}

/// A reorg seen before its replacement blocks shortens the chain.
#[test]
fn test_reorg_shortens_chain() -> Result<()> {
    let (rest_handle, rest_addr, mut tester) = common::init_rest_tester().unwrap();
    let tip_height = || get_json(rest_addr, "/blocks/tip/height").map(|h| h.as_u64());

    let addr = tester.newaddress()?;
    // Let the oldest coinbase stay mature when blocks are rolled back
    for _ in 0..5 {
        tester.mine()?;
    }

    let height = tester.node_client().get_block_count()?;
    let first = tester.mine()?;
    let txid = tester.send_mature(&addr, 49.999)?;
    tester.mine()?;
    tester.mine()?;
    assert_eq!(tip_height()?, Some(height + 3));

    // Three blocks are rolled back, nothing replaces them yet
    tester
        .node_client()
        .call::<Value>("invalidateblock", &[json!(first)])?;
    tester.sync()?;
    assert_eq!(tip_height()?, Some(height));
    let status = get_json(rest_addr, &format!("/tx/{}/status", txid))?;
    assert_eq!(status["confirmed"].as_bool(), Some(false));
    let stats = get_json(rest_addr, &format!("/address/{}", addr))?;
    assert_eq!(stats["chain_stats"]["funded_txo_count"].as_u64(), Some(0));
    assert_eq!(stats["mempool_stats"]["funded_txo_count"].as_u64(), Some(1));

    // The chain goes on from there
    let block = tester.mine()?;
    assert_eq!(tip_height()?, Some(height + 1));
    let status = get_json(rest_addr, &format!("/tx/{}/status", txid))?;
    assert_eq!(status["block_hash"], json!(block));
    let utxos = get_json(rest_addr, &format!("/address/{}/utxo", addr))?;
    assert_eq!(utxos.as_array().map(|list| list.len()), Some(1));

    rest_handle.stop();
    Ok(())
}
