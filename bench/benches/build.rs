//! One-off costs: recording the contract at startup and generating the TypeScript files.

use axum_contract_bench as apps;
use axum_contract_codegen::{Targets, generate};

fn main() {
    divan::main();
}

/// `ContractRouter::split`: the router and the contract, as an app does once at startup.
#[divan::bench]
fn split() -> impl Sized {
    apps::tracked().split().unwrap()
}

/// `generate` with types.ts and client.ts only, then with zod and valibot too.
#[divan::bench(args = [false, true])]
fn codegen(bencher: divan::Bencher, schemas: bool) {
    let (_, contract) = apps::tracked().split().unwrap();
    let targets = Targets::new("out").zod(schemas).valibot(schemas);
    bencher.bench_local(|| generate(&contract, &targets).unwrap());
}
