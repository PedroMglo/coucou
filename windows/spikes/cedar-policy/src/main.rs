use std::io::Write;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    if command.as_deref() == Some(std::ffi::OsStr::new("--admission-snapshot")) {
        let result = args
            .map(|path| {
                let data = std::fs::read(path).map_err(|error| error.to_string())?;
                serde_json::from_slice(&data).map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, _>>()
            .and_then(|snapshots| coucou_cedar_spike::admission::compare(&snapshots));
        match result {
            Ok(report) => {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                if !report["mismatches"].as_array().unwrap().is_empty() {
                    std::process::exit(1);
                }
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if command.as_deref() == Some(std::ffi::OsStr::new("--idle-probe")) {
        let (_, owner, policy, query) = coucou_cedar_spike::experiment::fixtures().remove(0);
        let captured = coucou_cedar_spike::ScopedPolicy {
            owner,
            policy: &policy,
        };
        let _policies = coucou_cedar_spike::compile(&captured).unwrap();
        let scope = coucou_cedar_spike::Scope {
            pet: owner,
            current: &policy,
            retired: false,
        };
        assert!(coucou_cedar_spike::strict_decision(
            &_policies,
            &coucou_cedar_spike::request(&captured, &scope, &query).unwrap()
        ));
        println!("READY");
        std::io::stdout().flush().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        return;
    }
    let differential = coucou_cedar_spike::experiment::differential();
    let report = serde_json::json!({"schema":1,"cedarVersion":"4.14.0","productionAdopted":false,
        "scope":"five existing per-pet System grant shapes; not complete goal admission, native provenance, budget or installed acceptance",
        "differential":differential,"measurement":coucou_cedar_spike::experiment::measure(1000)});
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    if !differential["mismatches"].as_array().unwrap().is_empty() {
        std::process::exit(1);
    }
}
