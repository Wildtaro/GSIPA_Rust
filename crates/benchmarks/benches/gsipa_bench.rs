use ark_ff::UniformRand;
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use gsipa_core::{msg_gen_vector, Fr, CRS};
use rand::thread_rng;

fn bench(c: &mut Criterion) {
    let q: usize = std::env::var("GSIPA_MICRO_Q")
        .map(|s| s.parse().unwrap())
        .unwrap_or(8);
    let mut group = c.benchmark_group(format!("GSIPA/q={q}"));
    let mut rng = thread_rng();
    let (crs, _) = CRS::generate(q, &mut rng);
    let messages = msg_gen_vector(&crs, &mut rng);
    let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
    let com = gsfc::commit(&crs, &messages, &mut rng);
    let y = gsfc::evaluate(&messages, &b);
    let prove = || gsipa::prove(&crs, &messages, &b, &com.r, &com.com);
    let (pi, ca, cb) = prove();
    group.bench_function("ProofWithCb", |ben| ben.iter(prove));
    group.bench_function("Verify", |ben| {
        ben.iter(|| assert!(gsipa::verify(&crs, &ca, &cb, &y, black_box(&pi))))
    });
    group.finish();
}
criterion_group!(benches, bench);
criterion_main!(benches);
