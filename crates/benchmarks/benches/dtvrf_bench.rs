//! Complete Scheme 4 on a pre-registered directory, with fresh measurements
//! of the four operations. See src/main.rs for independent Table 4 trials.
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gsipa_core::Fr;
use rand::thread_rng;

fn bench(c: &mut Criterion) {
    let q: usize = std::env::var("GSIPA_MICRO_Q")
        .map(|s| s.parse().unwrap())
        .unwrap_or(8);
    let t = q / 2 + 1;
    let mut group = c.benchmark_group(format!("DT-VRF/q={q}/t={t}"));
    let mut rng = thread_rng();
    let crs = dtvrf::setup(q, &mut rng).crs;
    let (messages, keys) = dtvrf::keygen_all(&crs, &mut rng);
    let registry = dtvrf::prepare_registry(&crs, messages, vec![Fr::from(1u64); q], &mut rng);
    let x = b"DT-VRF component benchmark";
    let shares: Vec<_> = (1..=t).map(|i| (i, dtvrf::eval(&keys[i - 1], x))).collect();
    let first = &shares[0].1;
    let vk = &registry.messages.messages[0].m0;
    let threshold = Fr::from(t as u64);
    let aggregate = || dtvrf::aggregate(&crs, x, &registry, &shares, threshold);
    let (y, proof) = aggregate();
    group.bench_function("EvalAndProof", |ben| {
        ben.iter(|| dtvrf::eval(&keys[0], black_box(x)))
    });
    group.bench_function("Verify", |ben| {
        ben.iter(|| assert!(dtvrf::verify_eval(&crs, vk, x, &first.y, &first.pi)))
    });
    group.bench_function("AggKeyAndAggProof", |ben| ben.iter(aggregate));
    group.bench_function("AggVerify", |ben| {
        ben.iter(|| {
            assert!(dtvrf::agg_verify(
                &crs,
                &registry.vk,
                x,
                threshold,
                &y,
                black_box(&proof)
            ))
        })
    });
    group.finish();
}
criterion_group!(benches, bench);
criterion_main!(benches);
