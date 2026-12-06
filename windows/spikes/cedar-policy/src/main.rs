use std::io::Write;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--idle-probe") {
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
