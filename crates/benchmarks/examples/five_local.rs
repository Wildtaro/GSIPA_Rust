//! Five local processes, connected only by stdio pipes. One also aggregates.
//! This measures the Table 5 workflow without a WAN, VMs or geographic latency.
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use dtvrf::{
    agg_verify, aggregate, eval, keygen_all, prepare_registry, setup, DTVRFAggProof, PartyEval,
};
use gsipa_core::{Fr, GT};
use rand::{rngs::StdRng, seq::SliceRandom, RngCore, SeedableRng};
use std::{
    env,
    fs::OpenOptions,
    io::{self, Read, Write},
    process::{Child, Command, Stdio},
    time::Instant,
};

fn encode<T: CanonicalSerialize>(value: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    value.serialize_compressed(&mut bytes).unwrap();
    bytes
}
fn decode<T: CanonicalDeserialize>(bytes: &[u8]) -> T {
    let mut src = bytes;
    let result = T::deserialize_compressed(&mut src).unwrap();
    assert!(src.is_empty());
    result
}
fn evaluate(keys: &[Fr], x: &[u8; 32]) -> Vec<PartyEval> {
    keys.iter().map(|sk| eval(sk, x)).collect()
}
fn read_exact(input: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0; n];
    input.read_exact(&mut buf)?;
    Ok(buf)
}
fn send(output: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    output.write_all(bytes)?;
    output.flush()
}
fn worker(rounds: usize) -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut length = [0; 8];
    input.read_exact(&mut length)?;
    let keys: Vec<Fr> = decode(&read_exact(
        &mut input,
        u64::from_le_bytes(length) as usize,
    )?);
    // A transport-only control with the same byte counts as the actual request.
    let control = vec![0; 8 + keys.len() * 672];
    send(&mut output, &[1])?;
    for _ in 0..rounds {
        let mut x = [0; 32];
        input.read_exact(&mut x)?;
        send(&mut output, &control)?;
        input.read_exact(&mut x)?;
        send(&mut output, &encode(&evaluate(&keys, &x)))?;
    }
    Ok(())
}
fn spawn(keys: &[Fr], rounds: usize) -> io::Result<Child> {
    let mut child = Command::new(env::current_exe()?)
        .arg("--worker")
        .arg(rounds.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let payload = encode(&keys.to_vec());
    let input = child.stdin.as_mut().unwrap();
    input.write_all(&(payload.len() as u64).to_le_bytes())?;
    send(input, &payload)?;
    assert_eq!(read_exact(child.stdout.as_mut().unwrap(), 1)?, [1]);
    Ok(child)
}

const HELP: &str = "\
用法: five_local OUTPUT.csv ROUNDS [--sizes 128,512,1024]

  OUTPUT.csv     新建的逐次记录文件，不会覆盖已有文件。
  ROUNDS         每个 q 的本机五进程请求数，范围为 1..=1000000。
  --sizes        逗号分隔的 q，取值 8..=1024，不可重复。
  -h, --help     显示此说明。

五个进程使用同一台主机的本地管道。每个 q 复用一套登记表，t=floor(q/2)+1。";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let out = args.next().ok_or_else(|| invalid(HELP))?;
    if out == "--help" || out == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    let rounds = args
        .next()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| (1..=1_000_000).contains(n))
        .ok_or_else(|| invalid(format!("ROUNDS 需要 1 到 1000000 的整数。\n{HELP}")))?;
    if out == "--worker" {
        return worker(rounds);
    }
    if out.is_empty() || out.starts_with('-') {
        return Err(invalid(HELP));
    }
    let text = match args.next().as_deref() {
        None => "128,512,1024".to_string(),
        Some("--sizes") => args.next().ok_or_else(|| invalid("--sizes 需要参数值"))?,
        _ => return Err(invalid(HELP)),
    };
    if args.next().is_some() {
        return Err(invalid(HELP));
    }
    let mut sizes = Vec::new();
    for item in text.split(',') {
        let q = item
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|q| (8..=1024).contains(q))
            .ok_or_else(|| invalid("--sizes 要求 8 至 1024 的整数，确保 5 个进程都有参与者"))?;
        if sizes.contains(&q) {
            return Err(invalid(format!("--sizes 中的 q={q} 重复")));
        }
        sizes.push(q);
    }
    if let Some(parent) = std::path::Path::new(&out).parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(&out)?;
    writeln!(file,"q,t,trial,registry_seed,request_seed,remote_parties,pipe_bytes,pipe_control_ns,collect_ns,decode_ns,aggregate_ns,response_codec_ns,e2e_ns,response_bytes")?;
    let start = Instant::now();
    for q in sizes {
        let seed = 811000 + q as u64;
        let t = q / 2 + 1;
        let threshold = Fr::from(t as u64);
        let mut rng = StdRng::seed_from_u64(seed);
        let crs = setup(q, &mut rng).crs;
        let (messages, sks) = keygen_all(&crs, &mut rng);
        let registry = prepare_registry(&crs, messages, vec![Fr::from(1u64); q], &mut rng);
        let mut order: Vec<_> = (1..=q).collect();
        order.shuffle(&mut rng);
        let ids: Vec<Vec<_>> = (0..5)
            .map(|j| order[..t].iter().copied().skip(j).step_by(5).collect())
            .collect();
        let subset = |v: &[usize]| v.iter().map(|&i| sks[i - 1]).collect::<Vec<_>>();
        let local = subset(&ids[0]);
        let mut workers = Vec::new();
        for v in &ids[1..] {
            workers.push(spawn(&subset(v), rounds)?);
        }
        drop(sks);
        let sizes: Vec<_> = ids[1..].iter().map(|v| 8 + 672 * v.len()).collect();
        let remote = t - local.len();
        let pipe_bytes = 4 * 32 + sizes.iter().sum::<usize>();
        for trial in 1..=rounds {
            let request_seed = 1_000_000_000 + q as u64 * 1_000_000 + trial as u64;
            let mut x = [0; 32];
            StdRng::seed_from_u64(request_seed).fill_bytes(&mut x);
            // Control runs independently of the measured protocol, and is never subtracted.
            let control = Instant::now();
            for c in &mut workers {
                send(c.stdin.as_mut().unwrap(), &x)?;
            }
            for (c, &n) in workers.iter_mut().zip(&sizes) {
                read_exact(c.stdout.as_mut().unwrap(), n)?;
            }
            let control_ns = control.elapsed().as_nanos();
            let clock = Instant::now();
            for c in &mut workers {
                send(c.stdin.as_mut().unwrap(), &x)?;
            }
            let own = evaluate(&local, &x);
            let mut buffers = Vec::new();
            for (c, &n) in workers.iter_mut().zip(&sizes) {
                buffers.push(read_exact(c.stdout.as_mut().unwrap(), n)?);
            }
            let collect = clock.elapsed().as_nanos();
            let mut all: Vec<_> = ids[0].iter().copied().zip(own).collect();
            for (buf, indices) in buffers.iter().zip(&ids[1..]) {
                let values: Vec<PartyEval> = decode(buf);
                assert_eq!(values.len(), indices.len());
                all.extend(indices.iter().copied().zip(values));
            }
            assert_eq!(all.len(), t);
            let decoded = clock.elapsed().as_nanos();
            let response = aggregate(&crs, &x, &registry, &all, threshold);
            let aggregated = clock.elapsed().as_nanos();
            let bytes = encode(&response);
            let (y, proof): (GT, DTVRFAggProof) = decode(&bytes);
            let total = clock.elapsed().as_nanos();
            assert!(agg_verify(&crs, &registry.vk, &x, threshold, &y, &proof));
            writeln!(file,"{q},{t},{trial},{seed},{request_seed},{remote},{pipe_bytes},{control_ns},{collect},{},{},{},{total},{}",decoded-collect,aggregated-decoded,total-aggregated,bytes.len())?;
        }
        for mut c in workers {
            assert!(c.wait()?.success());
        }
        eprintln!(
            "q={q} {rounds} local requests checked, {:.2}s elapsed",
            start.elapsed().as_secs_f64()
        );
    }
    Ok(())
}
