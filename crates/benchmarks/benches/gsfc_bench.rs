//! Optional microbenchmarks. For the fresh-setup Table 3 trials use src/main.rs.
use ark_ff::UniformRand;
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gsipa_core::{msg_gen, msg_gen_vector, Fr, CRS};
use rand::thread_rng;

fn bench(c: &mut Criterion) {
    let q: usize = std::env::var("GSIPA_MICRO_Q")
        .map(|s| s.parse().unwrap())
        .unwrap_or(8);
    let mut group = c.benchmark_group(format!("GSFC/q={q}"));
    let mut rng = thread_rng();
    let (crs, _) = CRS::generate(q, &mut rng);
    let messages = msg_gen_vector(&crs, &mut rng);
    let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
    let com = gsfc::commit(&crs, &messages, &mut rng);
    let (y, pi) = gsfc::open(&crs, &com, &messages, &b);
    let cb = gsfc::prepare_b(&crs, &b);
    group.bench_function("Setup", |ben| ben.iter(|| CRS::generate(q, &mut rng)));
    group.bench_function("MsgGenOne", |ben| ben.iter(|| msg_gen(&crs, 1, &mut rng)));
    group.bench_function("Commit", |ben| {
        ben.iter(|| gsfc::commit(&crs, &messages, &mut rng))
    });
    group.bench_function("Open", |ben| {
        ben.iter(|| gsfc::open(&crs, &com, &messages, &b))
    });
    group.bench_function("PrepareB", |ben| {
        ben.iter(|| gsfc::prepare_b(&crs, black_box(&b)))
    });
    group.bench_function("VerifyPrepared", |ben| {
        ben.iter(|| {
            assert!(gsfc::verify_prepared(
                &crs,
                &com.com,
                black_box(&pi),
                &cb,
                &y
            ))
        })
    });
    group.bench_function("VerifyFull", |ben| {
        ben.iter(|| assert!(gsfc::verify(&crs, &com.com, black_box(&pi), &b, &y)))
    });
    group.finish();
}
criterion_group!(benches, bench);
criterion_main!(benches);
