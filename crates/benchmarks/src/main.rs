//! Reproduce the local Rust measurements in Tables 3 and 4.
//! One row per independent trial. Setup and message generation are never cached across rows.
use ark_ff::UniformRand;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use gsipa_core::{msg_gen, msg_gen_vector, Fr, CRS};
use rand::{rngs::StdRng, seq::SliceRandom, RngCore, SeedableRng};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

const SIZES: [usize; 3] = [128, 512, 1024];
const HEADER3: &str = "q,trial,seed,setup_ns,msg_index,msg_single_ns,msg_vector_ns,commit_ns,open_ns,prepare_b_ns,verify_prepared_ns,verify_full_ns,prove_ns,verify_ipa_ns,commit_bytes,opening_bytes,ipa_commit_bytes,statement_bytes,proof_bytes";
const HEADER4: &str = "q,t,trial,seed,setup_ns,keygen_all_ns,registry_ns,eval_all_ns,verify_all_ns,aggregate_ns,agg_verify_ns,partial_proof_bytes,output_bytes,proof_bytes,combined_bytes";

fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let result = f();
    (result, start.elapsed().as_nanos())
}

fn round_trip<T: CanonicalSerialize + CanonicalDeserialize>(obj: &T) -> (T, usize) {
    let mut bytes = Vec::new();
    obj.serialize_compressed(&mut bytes).unwrap();
    let mut slice = bytes.as_slice();
    let decoded = T::deserialize_compressed(&mut slice).unwrap();
    assert!(slice.is_empty());
    (decoded, bytes.len())
}

fn table3(q: usize, trial: usize, seed: u64) -> String {
    let mut rng = StdRng::seed_from_u64(seed);
    let ((crs, _), setup) = timed(|| CRS::generate(q, &mut rng));
    // Eq. 1 defines MsgGen on a single position. Also record the full q-message cost.
    let index = 1 + (seed % q as u64) as usize;
    let ((sample, x), msg) = timed(|| msg_gen(&crs, index, &mut rng));
    assert_eq!(sample.m0, crs.g1_base * x);
    assert_eq!(sample.tags.len(), q - 1);
    let (messages, vector) = timed(|| msg_gen_vector(&crs, &mut rng));
    assert!(messages.messages.iter().all(|m| m.tags.len() == q - 1));
    let b: Vec<_> = (0..q).map(|_| Fr::rand(&mut rng)).collect();
    let (com, commit) = timed(|| gsfc::commit(&crs, &messages, &mut rng));
    let ((y, pi), open) = timed(|| gsfc::open(&crs, &com, &messages, &b));
    let (cb, prep) = timed(|| gsfc::prepare_b(&crs, &b));
    let (ok, prepared) = timed(|| gsfc::verify_prepared(&crs, &com.com, &pi, &cb, &y));
    assert!(ok);
    let (ok, full) = timed(|| gsfc::verify(&crs, &com.com, &pi, &b, &y));
    assert!(ok);
    // Section 6: C_A is available. The cost of forming Ĉ_b is inside Prove.
    let ((proof, com_a, cb_hat), prove) =
        timed(|| gsipa::prove(&crs, &messages, &b, &com.r, &com.com));
    assert_eq!((com_a, cb_hat, proof.pi_y), (com.com, cb, pi));
    let statement = gsipa::Statement { y, com_a, cb_hat };
    let (ok, verify) = timed(|| gsipa::verify_statement(&crs, &statement, &proof));
    assert!(ok);

    // Recompute Y independently, with a plain linear combination.
    let expected = messages
        .messages
        .iter()
        .zip(&b)
        .fold(gsipa_core::G1::default(), |s, (m, v)| s + m.m0 * v);
    assert_eq!(expected, y);
    let (c, c_bytes) = round_trip(&com.com);
    let (opening, o_bytes) = round_trip(&pi);
    assert!(gsfc::verify_prepared(&crs, &c, &opening, &cb, &y));
    let (_, ac_bytes) = round_trip(&(com_a, cb_hat));
    let (instance, x_bytes) = round_trip(&statement);
    let (decoded, p_bytes) = round_trip(&proof);
    assert!(gsipa::verify_statement(&crs, &instance, &decoded));
    format!("{q},{trial},{seed},{setup},{index},{msg},{vector},{commit},{open},{prep},{prepared},{full},{prove},{verify},{c_bytes},{o_bytes},{ac_bytes},{x_bytes},{p_bytes}")
}

fn table4(q: usize, trial: usize, seed: u64) -> String {
    let t = q / 2 + 1;
    let mut rng = StdRng::seed_from_u64(seed);
    let (params, setup) = timed(|| dtvrf::setup(q, &mut rng));
    let crs = &params.crs;
    let ((messages, keys), keygen) = timed(|| dtvrf::keygen_all(crs, &mut rng));
    let weights = vec![Fr::from(1u64); q];
    let (registry, registration) =
        timed(|| dtvrf::prepare_registry(crs, messages, weights, &mut rng));
    let mut x = [0u8; 32];
    rng.fill_bytes(&mut x);
    let mut indices: Vec<_> = (1..=q).collect();
    indices.shuffle(&mut rng);
    indices.truncate(t);
    let threshold = Fr::from(t as u64);
    // Save sums of t individual measurements, avoiding a rounded per-party average.
    let mut eval_ns = 0;
    let mut verify_ns = 0;
    let mut evals = Vec::with_capacity(t);
    for i in indices {
        let (ev, elapsed) = timed(|| dtvrf::eval(&keys[i - 1], &x));
        eval_ns += elapsed;
        let vk = &registry.messages.messages[i - 1].m0;
        let (ok, elapsed) = timed(|| dtvrf::verify_eval(crs, vk, &x, &ev.y, &ev.pi));
        assert!(ok);
        verify_ns += elapsed;
        evals.push((i, ev));
    }
    drop(keys);
    let ((y, proof), aggregate) = timed(|| dtvrf::aggregate(crs, &x, &registry, &evals, threshold));
    let (ok, verify) = timed(|| dtvrf::agg_verify(crs, &registry.vk, &x, threshold, &y, &proof));
    assert!(ok);
    let (_, partial_bytes) = round_trip(&evals[0].1.pi);
    let (_, output_bytes) = round_trip(&y);
    let (_, proof_bytes) = round_trip(&proof);
    let ((out, decoded), combined) = round_trip(&(y, proof));
    assert_eq!(combined, output_bytes + proof_bytes);
    assert!(dtvrf::agg_verify(
        crs,
        &registry.vk,
        &x,
        threshold,
        &out,
        &decoded
    ));
    format!("{q},{t},{trial},{seed},{setup},{keygen},{registration},{eval_ns},{verify_ns},{aggregate},{verify},{partial_bytes},{output_bytes},{proof_bytes},{combined}")
}

const HELP: &str = "\
用法: benchmarks [--runs 20] [--jobs 1] [--seed 410000] [--sizes 128,512,1024] [--out replica]
      benchmarks --smoke [--sizes 2,5,8] [--seed 410000]

  --sizes  逗号分隔的 q，取值 2..=1024，不可重复。顺序影响每个 q 对应的种子。
  --runs   表 3 和表 4 每个 q 的独立试验次数。
  --jobs   并行试验数。q=1024 时每个并发试验仅消息就需约 150 MiB。
  --seed   表 3 和表 4 的起始种子，范围为 u64，须给后续试验留出空间。
  --out    保存 table3_raw.csv 和 table4_raw.csv 的目录，拒绝覆盖已有原始文件。
  --smoke  执行一次小规模核验，输出到终端，不能与 --out、--jobs、--runs 一起使用。
  -h, --help  显示此说明。";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn parse_sizes(text: &str) -> io::Result<Vec<usize>> {
    let mut sizes = Vec::new();
    for item in text.split(',') {
        let value = item
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|q| (2..=1024).contains(q))
            .ok_or_else(|| invalid("--sizes 要求 2 至 1024 的整数，例如 8,16,32"))?;
        if sizes.contains(&value) {
            return Err(invalid(format!("--sizes 中的 q={value} 重复")));
        }
        sizes.push(value);
    }
    Ok(sizes)
}

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mut out = PathBuf::from("replica");
    let mut jobs = 1usize;
    let mut seed = 410000u64;
    let mut runs = 20usize;
    let mut smoke = false;
    let mut custom = None;
    let mut supplied = std::collections::HashSet::new();
    while let Some(k) = args.next() {
        if !supplied.insert(k.clone()) {
            return Err(invalid(format!("重复参数 {k}")));
        }
        let mut value = || {
            args.next()
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or_else(|| invalid(format!("{k} 需要参数值。使用 --help 查看说明。")))
        };
        match k.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--jobs" => jobs = value()?.parse().map_err(|_| invalid("--jobs 需要正整数"))?,
            "--runs" => runs = value()?.parse().map_err(|_| invalid("--runs 需要正整数"))?,
            "--seed" => {
                seed = value()?
                    .parse()
                    .map_err(|_| invalid("--seed 需要无符号 64 位整数"))?
            }
            "--sizes" => custom = Some(parse_sizes(&value()?)?),
            "--out" => out = value()?.into(),
            "--smoke" => smoke = true,
            _ => return Err(invalid(format!("未知参数 {k}。使用 --help 查看说明。"))),
        }
    }
    if runs == 0 || jobs == 0 {
        return Err(invalid("--runs 和 --jobs 需要正整数"));
    }
    if smoke {
        if ["--runs", "--out", "--jobs"]
            .iter()
            .any(|k| supplied.contains(*k))
        {
            return Err(invalid("--smoke 不能与 --runs、--out、--jobs 一起使用"));
        }
        let next_seed = seed
            .checked_add(1)
            .ok_or_else(|| invalid("种子超出 u64 范围"))?;
        for q in custom.unwrap_or_else(|| vec![2, 5, 8]) {
            println!("{}", table3(q, 1, seed));
            println!("{}", table4(q, 1, next_seed));
        }
        return Ok(());
    }
    let sizes = custom.as_deref().unwrap_or(&SIZES);
    let per_run = 2 * sizes.len();
    let count = runs
        .checked_mul(per_run)
        .ok_or_else(|| invalid("--runs 过大"))?;
    seed.checked_add((count - 1) as u64)
        .ok_or_else(|| invalid("最后一轮的种子超出 u64 范围"))?;
    let mut tasks = Vec::new();
    tasks
        .try_reserve_exact(count)
        .map_err(|_| invalid("无法分配任务列表，请减小 --runs"))?;
    tasks.extend(0..count);
    tasks.shuffle(&mut StdRng::seed_from_u64(!seed));
    fs::create_dir_all(&out)?;
    let files = [out.join("table3_raw.csv"), out.join("table4_raw.csv")];
    if files.iter().any(|f| f.exists()) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "choose a new output directory",
        ));
    }
    let mut logs: Vec<_> = files
        .iter()
        .map(|f| OpenOptions::new().create_new(true).write(true).open(f))
        .collect::<io::Result<_>>()?;
    writeln!(logs[0], "{HEADER3}")?;
    writeln!(logs[1], "{HEADER4}")?;
    let next = AtomicUsize::new(0);
    let start = Instant::now();
    thread::scope(|scope| -> io::Result<()> {
        let (tx, rx) = mpsc::channel();
        for _ in 0..jobs.min(count) {
            let tx = tx.clone();
            let (next, tasks) = (&next, &tasks);
            thread::Builder::new().spawn_scoped(scope, move || {
                while let Some(&id) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let table = id % 2;
                    let q = sizes[(id / 2) % sizes.len()];
                    let trial = id / per_run + 1;
                    let run = if table == 0 { table3 } else { table4 };
                    let row = run(q, trial, seed + id as u64);
                    if tx.send((table, row)).is_err() {
                        break;
                    }
                }
            })?;
        }
        drop(tx);
        let mut done = 0;
        for (table, row) in rx {
            writeln!(logs[table], "{row}")?;
            done += 1;
            if done % 5 == 0 || done == count {
                eprintln!(
                    "{done}/{count} trials checked, {:.2} s",
                    start.elapsed().as_secs_f64()
                );
            }
        }
        assert_eq!(done, count);
        Ok(())
    })
}
