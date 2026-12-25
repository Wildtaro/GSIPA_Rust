//! The Python runner passes one group to each worker. CSV only on stdout.
use benchmarks::{sample, Group};
use std::{env, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = "benchmarks <single|masked|aggregate|fold|masked_fold> N q L seed runs warmup";
    if args == ["--help"] {
        println!("{usage}");
        return Ok(());
    }
    if args.len() != 7 {
        return Err(usage.into());
    }
    sample(
        Group {
            name: &args[0],
            n: args[1].parse()?,
            q: args[2].parse()?,
            l: args[3].parse()?,
            seed: args[4].parse()?,
            runs: args[5].parse()?,
            warmup: args[6].parse()?,
        },
        io::stdout().lock(),
    )
}
